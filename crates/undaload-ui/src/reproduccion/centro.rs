//! El Centro de control y las teclas multimedia, mientras se ve algo aquí o en la tele.

use undaload_reproductor::centro::{Centro, Mando, Puesto};

use super::{Fase, Viendo, alternar_pausa, ir_a, saltar, ver_anterior, ver_siguiente};
use crate::musica;
use crate::runtime::Evento;
use crate::state::State;

/// Lo que se desvía el segundo que calcula macOS antes de corregirlo.
const DESVIO: f64 = 1.5;

/// Lo que hay puesto en el Centro de control. Al soltarlo se retira.
#[derive(Debug, Default)]
pub struct EnElCentro {
    centro: Option<Centro>,
    /// Lo último contado, y cuándo.
    contado: Option<(Puesto, f64)>,
}

impl Viendo {
    /// No avanza: en pausa, acabado o con el panel de la tele abierto sin haber elegido.
    pub fn parado(&self) -> bool {
        self.pausa || self.acabado || (self.tele.is_some() && !self.en_la_tele())
    }

    fn puesto(&self) -> Puesto {
        let espera = self.esperando && !self.en_la_tele();
        Puesto {
            titulo: self.titulo.clone(),
            duracion: self.duracion,
            segundo: self.ahora(),
            en_marcha: self.fase == Fase::Abierto && !self.parado() && !espera,
            velocidad: if self.en_la_tele() {
                1.0
            } else {
                self.velocidad
            },
            de_audio: self.de_audio,
            con_siguiente: self.siguiente.is_some(),
            con_anterior: self.anterior.is_some(),
            con_saltos: true,
            ..Puesto::default()
        }
    }
}

/// Lo que se cuenta de lo que hay abierto. Si es de la cola, con su artista, su disco y su carátula.
pub(crate) fn puesto(s: &State, v: &Viendo) -> Puesto {
    let mut p = v.puesto();
    let Some(t) = v.tema.and_then(|_| s.musica.cola.actual()) else {
        return p;
    };
    let dicho = |que: &str| (!que.is_empty()).then(|| que.to_owned());
    // En un audiolibro se pasa de capítulo y también se retrocede un poco; en una canción, solo de una a otra.
    let capitulos = musica::capitulo(s).is_some();
    p.titulo.clone_from(&t.titulo);
    p.artista = dicho(&t.artista);
    p.album = dicho(&t.album);
    p.caratula = musica::archivo_de_caratula(s, &t.pieza.ruta);
    p.con_saltos = capitulos;
    p.con_siguiente = capitulos || s.musica.cola.quedan() > 0;
    p.con_anterior = true;
    p
}

/// ¿Hay que volver a contarlo? Con lo mismo puesto, macOS lleva la cuenta del tiempo solo.
fn ha_cambiado(antes: Option<&(Puesto, f64)>, hay: &Puesto, ahora: f64) -> bool {
    let Some((antes, cuando)) = antes else {
        return true;
    };
    let pasado = if antes.en_marcha {
        (ahora - cuando) * antes.velocidad
    } else {
        0.0
    };
    let calculado = Puesto {
        segundo: hay.segundo,
        ..antes.clone()
    };
    calculado != *hay || (antes.segundo + pasado - hay.segundo).abs() > DESVIO
}

/// Pone al día el Centro de control con lo que se ve, o lo retira si ya no se ve nada.
pub(super) fn contar(s: &mut State, ahora: f64) {
    let Some(v) = s
        .viendo
        .as_ref()
        .filter(|v| !matches!(v.fase, Fase::Fallo(_)))
    else {
        s.en_el_centro = EnElCentro::default();
        return;
    };
    // Sin ventana, en pruebas y capturas, no se toca lo que suene en este Mac.
    if v.fase != Fase::Abierto || !crate::sistema::con_ventana() {
        return;
    }
    let hay = puesto(s, v);
    let buzon = s.entorno.buzon();
    let puesto = &mut s.en_el_centro;
    if puesto.centro.is_none() {
        // Si no se puede, quedan las teclas de la propia ventana.
        puesto.centro = Centro::nuevo(move |m| buzon.enviar(Evento::Mando(m))).ok();
        puesto.contado = None;
    }
    if let Some(centro) = &puesto.centro
        && ha_cambiado(puesto.contado.as_ref(), &hay, ahora)
    {
        centro.contar(&hay);
        puesto.contado = Some((hay, ahora));
    }
}

/// Se ha pulsado una tecla multimedia o un botón del Centro de control.
pub fn recibir_mando(s: &mut State, mando: Mando) {
    let Some(v) = &s.viendo else { return };
    let parado = v.parado();
    match mando {
        Mando::Seguir if parado => alternar_pausa(s),
        Mando::Pausar if !parado => alternar_pausa(s),
        Mando::Seguir | Mando::Pausar => {}
        Mando::Alternar => alternar_pausa(s),
        Mando::Saltar(segundos) => saltar(s, segundos),
        Mando::Ir(segundo) if segundo.is_finite() => ir_a(s, segundo, true),
        Mando::Ir(_) => {}
        Mando::Siguiente | Mando::Anterior if v.tema.is_some() => {
            let adelante = mando == Mando::Siguiente;
            match (musica::capitulo(s).is_some(), adelante) {
                (true, _) => musica::saltar_capitulo(s, if adelante { 1 } else { -1 }),
                (false, true) => musica::siguiente(s),
                (false, false) => musica::anterior(s),
            }
        }
        Mando::Siguiente => ver_siguiente(s),
        Mando::Anterior => ver_anterior(s),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::reproduccion::{EnTele, FaseTele};
    use std::path::Path;

    fn viendo() -> State {
        let mut s = State::default();
        let mut v = Viendo::nuevo(7, "aa", 0, Path::new("Sintel.mkv"));
        v.mostrar(600.0, 3_600.0, 0.5);
        s.viendo = Some(v);
        s
    }

    #[test]
    fn solo_se_cuenta_lo_que_macos_no_puede_calcular() {
        let hay = |segundo, en_marcha| Puesto {
            titulo: "Sintel".into(),
            segundo,
            en_marcha,
            velocidad: 1.0,
            ..Puesto::default()
        };
        let deprisa = |segundo| Puesto {
            velocidad: 2.0,
            ..hay(segundo, true)
        };
        assert!(!ha_cambiado(
            Some(&(deprisa(100.0), 10.0)),
            &deprisa(120.2),
            20.0
        ));
        let antes = (hay(100.0, true), 10.0);
        assert!(ha_cambiado(None, &hay(0.0, true), 0.0));
        assert!(!ha_cambiado(Some(&antes), &hay(105.2, true), 15.0));
        assert!(
            ha_cambiado(Some(&antes), &hay(160.0, true), 15.0),
            "un salto"
        );
        assert!(
            ha_cambiado(Some(&antes), &hay(105.0, false), 15.0),
            "en pausa"
        );
        let quieto = (hay(100.0, false), 10.0);
        assert!(!ha_cambiado(Some(&quieto), &hay(100.0, false), 900.0));
    }

    #[test]
    fn las_teclas_multimedia_hacen_lo_que_dicen_y_repetidas_no_cambian_nada() {
        let mut s = viendo();
        let mira = |s: &State| {
            let v = s.viendo.as_ref().expect("abierto");
            (v.pausa, v.ahora())
        };
        for _ in 0..2 {
            recibir_mando(&mut s, Mando::Pausar);
            assert_eq!(mira(&s), (true, 600.0));
        }
        for _ in 0..2 {
            recibir_mando(&mut s, Mando::Seguir);
            assert_eq!(mira(&s), (false, 600.0));
        }
        recibir_mando(&mut s, Mando::Alternar);
        recibir_mando(&mut s, Mando::Saltar(-10.0));
        assert_eq!(mira(&s), (true, 590.0));
        recibir_mando(&mut s, Mando::Ir(1_200.0));
        recibir_mando(&mut s, Mando::Ir(f64::NAN));
        assert_eq!(mira(&s), (true, 1_200.0));
        // Sin nada abierto, una que llega tarde no hace nada.
        s.viendo = None;
        recibir_mando(&mut s, Mando::Alternar);
    }

    #[test]
    fn en_la_tele_cuenta_lo_que_pasa_en_ella() {
        let mut s = viendo();
        let v = s.viendo.as_mut().expect("abierto");
        assert!(v.puesto().en_marcha);
        v.tele = Some(EnTele::de_muestra(FaseTele::Eligiendo));
        assert!(
            !v.puesto().en_marcha,
            "hasta que se elija, aquí está quieto"
        );
        v.tele = Some(EnTele::de_muestra(FaseTele::Viendose));
        v.esperando = true;
        assert!(v.puesto().en_marcha, "lo que espera es lo de aquí");
    }
}
