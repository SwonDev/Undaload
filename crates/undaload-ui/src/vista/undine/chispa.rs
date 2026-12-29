//! Lo que le da el modelo cuando ya está cargado: otra manera de decir lo que iba a decir. Lo suyo de siempre se guarda
//! mientras tanto y sale igual si el modelo tarda, está ocupado o contesta algo que no vale: no se nota.
//!
//! Nunca lo carga ni lo mantiene cargado: solo se le pregunta si la persona acaba de usarlo. Y se aparta en cuanto hay
//! una pregunta de verdad.

use std::sync::Arc;
use std::time::{Duration, Instant};

use undaload_brain::ocurrente::{self, CABEN, HUECO, Ocurrente, PLAZO, Pedido};
use undaload_sources::veto::{self, Donde};

use super::Noticia;
use super::emocion::Emocion;
use super::iniciativa::Ocurrencia;
use crate::modelo::{Modelo, Propio};
use crate::runtime::Evento;
use crate::state::State;

/// Lo menos que pasa entre dos preguntas.
const ENTRE: Duration = Duration::from_secs(120);
/// Hace más que esto que la persona no lo usa: preguntarle lo tendría despierto por nada.
const EN_USO: Duration = Duration::from_secs(300);
/// Lo que espera lo que iba a decir si a mitad se pone a escribir. Después ya no viene a cuento.
const CADUCA: f32 = 30.0;

struct Guardada {
    o: Ocurrencia,
    /// Lo que falta para dejar de esperar al modelo.
    queda: f32,
    lleva: f32,
}

#[derive(Default)]
pub struct Chispa {
    guardada: Option<Guardada>,
    tarea: Option<tokio::task::AbortHandle>,
    vez: u64,
    ultima: Option<Instant>,
}

impl Chispa {
    pub fn espera(&self) -> bool {
        self.guardada.is_some()
    }

    /// Deja libre el modelo. Lo que iba a decir lo dirá con sus palabras.
    pub fn ceder(&mut self) {
        if let Some(tarea) = self.tarea.take() {
            tarea.abort();
        }
        self.vez += 1;
        if let Some(g) = &mut self.guardada {
            g.queda = 0.0;
        }
    }

    /// Pasan `dt` segundos en los que podría hablar. Da lo que tiene que decir, si ya no espera a nadie.
    pub fn pasa(&mut self, dt: f32) -> Option<Ocurrencia> {
        let g = self.guardada.as_mut()?;
        g.queda -= dt;
        if g.queda > 0.0 {
            return None;
        }
        self.ceder();
        self.guardada.take().map(|g| g.o)
    }

    /// Se ha puesto en privado: lo que lleva el nombre de algo ya no se dice.
    pub fn sin_nombres(&mut self) {
        if self
            .guardada
            .as_ref()
            .is_some_and(|g| !g.o.titulo.is_empty())
        {
            self.ceder();
            self.guardada = None;
        }
    }

    /// Pasan sin que pueda hablar.
    pub fn envejece(&mut self, dt: f32) {
        if let Some(g) = &mut self.guardada {
            g.lleva += dt;
            if g.lleva > CADUCA {
                self.guardada = None;
            }
        }
    }

    /// Ha contestado, o no hay nada que contestar.
    pub fn recibir(&mut self, vez: u64, dicho: Option<Ocurrente>) {
        if vez != self.vez {
            return;
        }
        self.tarea = None;
        let Some(g) = &mut self.guardada else {
            return;
        };
        g.queda = 0.0;
        if let Some((emocion, texto)) = dicho.and_then(|d| con_su_nombre(&d, &g.o.titulo)) {
            (g.o.emocion, g.o.texto) = (emocion, texto);
        }
    }

    /// Hay una pregunta en marcha.
    #[cfg(test)]
    pub fn ocupa(&self) -> bool {
        self.tarea.is_some()
    }

    #[cfg(test)]
    pub fn vez(&self) -> u64 {
        self.vez
    }
}

/// La frase con el nombre puesto, si aún cabe y se puede decir.
fn con_su_nombre(d: &Ocurrente, titulo: &str) -> Option<(Emocion, String)> {
    let emocion = Emocion::TODAS
        .into_iter()
        .find(|e| e.nombre() == d.emocion && !e.es_de_un_suceso())?;
    let texto = d.frase.replace(HUECO, titulo);
    let vale = texto.chars().count() < CABEN
        && !veto::vetado(&texto, Donde::Corriente)
        && !crate::avisos_del_mac::es_de_adultos(&texto);
    vale.then_some((emocion, texto))
}

/// Quién puede contestar ahora mismo, si alguien puede.
fn a_mano(s: &State) -> Option<Arc<Propio>> {
    let ocupada = s.pensando || crate::agente::trabaja_sin_esperar(s);
    if s.modelo != Modelo::Listo
        // El que ha elegido la persona puede ser de otro equipo, o de Internet.
        || s.asistente.motor_elegido
        || s.preferencias.privada
        || s.tranquilo
        || ocupada
        || s.undine.chispa.ultima.is_some_and(|u| u.elapsed() < ENTRE)
        || crate::bandeja::vivo::ahorra_energia()
    {
        return None;
    }
    let propio = s.entorno.modelo_propio()?;
    propio.usado_hace(EN_USO).then_some(propio)
}

/// Le pide otra manera de decirlo y se la guarda mientras. Devuelve lo que iba a decir si no hay a quién.
pub fn pedir(s: &mut State, o: Ocurrencia) -> Option<Ocurrencia> {
    let Some((que, propio)) = o.de.zip(a_mano(s)) else {
        return Some(o);
    };
    let pedido = Pedido {
        que,
        emociones: Emocion::TODAS
            .iter()
            .filter(|e| !e.es_de_un_suceso())
            .map(|e| e.nombre())
            .collect(),
        idioma: undaload_idioma::actual(),
        dichas: s.undine.dichas.iter().cloned().collect(),
    };
    let modelo = s.asistente.chat_model.clone();
    let buzon = s.entorno.buzon();
    let c = &mut s.undine.chispa;
    c.ceder();
    c.ultima = Some(Instant::now());
    c.guardada = Some(Guardada {
        o,
        queda: PLAZO.as_secs_f32(),
        lleva: 0.0,
    });
    let vez = c.vez;
    let tarea = s.entorno.lanzar_cortable(async move {
        // El plazo es uno para todo: ver si está cargado también cuenta.
        let preguntar = async {
            let config = propio.ya_cargado(&modelo).await?;
            ocurrente::ocurrir(&config, &pedido).await
        };
        let dicho = tokio::time::timeout(PLAZO, preguntar).await.ok().flatten();
        buzon.enviar(Evento::DeUndine(Noticia::Ocurre(vez, dicho)));
    });
    s.undine.chispa.tarea = Some(tarea);
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lo_de_siempre() -> Ocurrencia {
        Ocurrencia {
            texto: "¿Qué tal «Metrópolis»?".to_owned(),
            accion: None,
            emocion: Emocion::Cine,
            fuerza: crate::vista::undine::emocion::Fuerza::Normal,
            de: Some("la persona acaba de ver {t} y vuelve"),
            titulo: "Metrópolis".to_owned(),
            propone: None,
        }
    }

    fn esperando() -> Chispa {
        Chispa {
            guardada: Some(Guardada {
                o: lo_de_siempre(),
                queda: PLAZO.as_secs_f32(),
                lleva: 0.0,
            }),
            ..Chispa::default()
        }
    }

    fn dice(emocion: &str, frase: &str) -> Option<Ocurrente> {
        Some(Ocurrente {
            emocion: emocion.to_owned(),
            frase: frase.to_owned(),
        })
    }

    #[test]
    fn si_contesta_a_tiempo_lo_dice_con_su_cara() {
        let mut c = esperando();
        assert_eq!(c.pasa(0.3), None);
        c.recibir(
            c.vez(),
            dice("asombro", "¡Menudos rascacielos los de «{t}»!"),
        );
        let o = c.pasa(0.01).expect("ya puede");
        assert_eq!(o.texto, "¡Menudos rascacielos los de «Metrópolis»!");
        assert_eq!(o.emocion, Emocion::Asombro);
        assert!(!c.espera());
    }

    #[test]
    fn si_tarda_no_contesta_o_no_vale_sale_lo_de_siempre() {
        let mut c = esperando();
        assert_eq!(c.pasa(1.4), None);
        assert_eq!(c.pasa(0.2), Some(lo_de_siempre()));
        let larga = format!("«{{t}}» {}", "olas ".repeat(12));
        for malo in [
            None,
            dice("euforia", "¿Y «{t}»?"),
            dice("cine", &larga),
            dice("cine", "«{t}», hardcore porn xxx"),
        ] {
            let mut c = esperando();
            c.recibir(c.vez(), malo.clone());
            assert_eq!(c.pasa(0.01), Some(lo_de_siempre()), "{malo:?}");
        }
    }

    #[test]
    fn al_ceder_ya_no_vale_lo_que_llegue_tarde() {
        let mut c = esperando();
        let vez = c.vez();
        c.ceder();
        c.recibir(vez, dice("asombro", "¿Y «{t}»?"));
        assert_eq!(c.pasa(0.01), Some(lo_de_siempre()));
        let mut c = esperando();
        c.envejece(CADUCA + 1.0);
        assert!(!c.espera(), "media hora después ya no viene a cuento");
    }

    /// Sin modelo, con uno elegido a mano, en privado o con calma, ni se intenta.
    #[test]
    fn sin_un_modelo_de_aqui_ya_cargado_lo_dice_ella() {
        for prepara in [
            (|_| {}) as fn(&mut State),
            |s| s.modelo = Modelo::EnReposo,
            |s| s.asistente.motor_elegido = true,
            |s| s.preferencias.privada = true,
            |s| s.tranquilo = true,
            |s| s.pensando = true,
        ] {
            let mut s = State {
                modelo: Modelo::Listo,
                ..State::default()
            };
            prepara(&mut s);
            assert_eq!(pedir(&mut s, lo_de_siempre()), Some(lo_de_siempre()));
            assert!(!s.undine.chispa.espera());
        }
    }
}
