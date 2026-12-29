//! Volver de un salto y saltar de frase en frase.
//!
//! Con subtítulos las frases son las suyas, y las sabe mpv. Una canción tiene los versos de su letra. En lo que solo
//! se oye, un audiolibro o un pódcast, son lo que va entre dos pausas de quien habla.

use std::time::{Duration, Instant};

use undaload_engines::componentes::Componente;
use undaload_engines::frases::{self, Donde, Frases};
use undaload_reproductor::{Orden, Sentido};

use super::detras::Noticia;
use super::{Viendo, llevar, salto};
use crate::formato;
use crate::runtime::Evento;
use crate::state::State;

/// Saltos de los que se puede volver.
const MAX: usize = 30;
/// Varios seguidos, como dejar pulsada una flecha, son uno.
const SEGUIDOS: Duration = Duration::from_millis(1_500);
/// Volver a menos de esto de donde se está no es volver.
const AQUI: f64 = 0.8;

/// De dónde se ha saltado, y las frases que se conocen de lo que se oye.
#[derive(Debug, Default)]
pub struct Saltos {
    de: Vec<f64>,
    ultimo: Option<Instant>,
    frases: Option<Frases>,
    /// Lo último que se ha mandado escuchar: lo que llegue de antes no vale.
    pide: u64,
}

impl Saltos {
    /// Se va a saltar desde ahí.
    pub(super) fn apuntar(&mut self, desde: f64) {
        let seguido = self.ultimo.is_some_and(|t| t.elapsed() < SEGUIDOS);
        self.ultimo = Some(Instant::now());
        if seguido && !self.de.is_empty() {
            return;
        }
        if self.de.len() == MAX {
            self.de.remove(0);
        }
        self.de.push(desde);
    }

    /// De dónde se vino la última vez, estando ahora en `ahora`.
    fn sacar(&mut self, ahora: f64) -> Option<f64> {
        self.ultimo = None;
        while let Some(t) = self.de.pop() {
            if (t - ahora).abs() > AQUI {
                return Some(t);
            }
        }
        None
    }
}

/// Vuelve a donde se estaba antes del último salto.
pub fn volver(s: &mut State) {
    let Some(v) = &mut s.viendo else { return };
    let ahora = v.segundo_de_verdad();
    let Some(a) = v.saltos.sacar(ahora) else {
        v.decir(t!("No hay ningún salto del que volver"));
        return;
    };
    llevar(s, a, true);
    if let Some(v) = &mut s.viendo {
        v.decir(tf!("De vuelta en {}", formato::reloj(v.ahora() as u64)));
    }
}

/// Hay un salto del que volver.
pub fn se_puede_volver(v: &Viendo) -> bool {
    v.saltos
        .de
        .iter()
        .any(|t| (t - v.segundo_de_verdad()).abs() > AQUI)
}

/// Va a la frase siguiente o, hacia atrás, al principio de la que se dice; recién empezada, a la de antes.
pub fn frase(s: &mut State, sentido: Sentido) {
    let adelante = sentido == Sentido::Adelante;
    let Some(v) = &mut s.viendo else { return };
    if v.con_subtitulos() && !v.en_la_tele() {
        let desde = v.segundo_de_verdad();
        v.saltos.apuntar(desde);
        v.ofrece = None;
        v.acabado = false;
        v.ordenar(Orden::Frase(sentido));
        v.decir(if adelante {
            t!("Frase siguiente")
        } else {
            t!("Al principio de la frase")
        });
        return;
    }
    let ahora = v.segundo_de_verdad();
    if v.es_musica() && s.musica.letra.letra.con_tiempos() {
        let versos = &s.musica.letra.letra.0;
        let mut suyos = versos
            .iter()
            .filter(|x| !x.texto.is_empty())
            .filter_map(|x| x.desde);
        let destino = if adelante {
            suyos.find(|t| *t > ahora + 0.15)
        } else {
            suyos.rfind(|t| *t < ahora - AQUI).or(Some(0.0))
        };
        if let Some(t) = destino {
            super::ir_a(s, t, true);
        }
        return;
    }
    if !v.de_audio {
        v.decir(t!("Sin subtítulos no se sabe dónde empieza cada frase"));
        return;
    }
    let sabido = v.saltos.frases.as_ref().map(|f| f.desde(ahora, adelante));
    match sabido {
        Some(Donde::En(t)) => super::ir_a(s, t, true),
        Some(Donde::Ninguna) => {}
        Some(Donde::Mas) | None => escuchar(s, ahora, adelante),
    }
}

/// Lo que se avanza cuando no se puede saber dónde está la frase.
fn a_ciegas(s: &mut State, adelante: bool) {
    let paso = salto(s);
    super::saltar(s, if adelante { paso } else { -paso });
}

fn escuchar(s: &mut State, segundo: f64, adelante: bool) {
    let conversor = s
        .entorno
        .componentes()
        .and_then(|c| c.detectar(Componente::Conversor));
    let pide = s.entorno.numero();
    let buzon = s.entorno.buzon();
    let Some(v) = &mut s.viendo else { return };
    // Por esto no se baja nada, y lo que no está en el disco no se puede leer dos veces.
    let (Some(conversor), Some(audio)) = (conversor, v.en_disco()) else {
        a_ciegas(s, adelante);
        return;
    };
    v.saltos.pide = pide;
    s.entorno.lanzar(async move {
        let oido = frases::escuchar(&conversor.ruta, &audio, segundo, adelante).await;
        let oido = oido.map_err(|e| undaload_sistema::diario::anotar("frases", e));
        buzon.enviar(Evento::Cine(Noticia::Frases {
            pide,
            segundo,
            adelante,
            oido: oido.ok(),
        }));
    });
}

/// Se han escuchado las que hay alrededor de donde se iba.
pub(super) fn recibir(
    s: &mut State,
    pide: u64,
    (segundo, adelante): (f64, bool),
    oido: Option<Frases>,
) {
    let Some(v) = s.viendo.as_mut().filter(|v| v.saltos.pide == pide) else {
        return;
    };
    let donde = oido.as_ref().map(|f| f.desde(segundo, adelante));
    v.saltos.frases = oido;
    match donde {
        Some(Donde::En(t)) => super::ir_a(s, t, true),
        Some(Donde::Ninguna) => {}
        // Ni siquiera callan en todo ese trozo: es música, o no se ha podido leer.
        Some(Donde::Mas) | None => a_ciegas(s, adelante),
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;
    use crate::escenas::pista;
    use undaload_reproductor::Tipo;

    fn viendo(archivo: &str) -> (State, std::rc::Rc<std::cell::RefCell<Vec<Orden>>>) {
        let mut s = State::default();
        let mut v = Viendo::nuevo(7, "aa", 0, Path::new(archivo));
        v.mostrar(20.0, 900.0, 0.5);
        let ordenes = v.de_prueba();
        s.viendo = Some(v);
        (s, ordenes)
    }

    fn va_por(s: &State) -> f64 {
        s.viendo.as_ref().expect("abierto").segundo_de_verdad()
    }

    fn pasa_un_rato(s: &mut State) {
        s.viendo.as_mut().expect("abierto").saltos.ultimo = None;
    }

    #[test]
    fn se_vuelve_de_cada_salto_y_unas_flechas_seguidas_son_uno() {
        let (mut s, _) = viendo("Sintel.mkv");
        for _ in 0..3 {
            super::super::saltar(&mut s, 10.0);
        }
        assert_eq!(va_por(&s), 50.0);
        pasa_un_rato(&mut s);
        super::super::ir_a(&mut s, 600.0, true);
        assert!(se_puede_volver(s.viendo.as_ref().expect("abierto")));
        volver(&mut s);
        assert_eq!(va_por(&s), 50.0);
        volver(&mut s);
        assert_eq!(va_por(&s), 20.0, "volver no es otro salto");
        volver(&mut s);
        assert_eq!(va_por(&s), 20.0, "ya no queda ninguno");
        let v = s.viendo.as_ref().expect("abierto");
        assert_eq!(v.letrero(), Some("No hay ningún salto del que volver"));
        assert!(!se_puede_volver(v));
    }

    #[test]
    fn de_arrastrar_se_vuelve_a_donde_se_empezo() {
        let (mut s, _) = viendo("Sintel.mkv");
        super::super::arrastrar(&mut s, 200.0, false);
        // Mientras se arrastra, mpv ya cuenta por dónde pasa.
        s.viendo.as_mut().expect("abierto").tiempo = 200.0;
        super::super::arrastrar(&mut s, 400.0, false);
        pasa_un_rato(&mut s);
        super::super::arrastrar(&mut s, 500.0, true);
        assert_eq!(va_por(&s), 500.0);
        volver(&mut s);
        assert_eq!(va_por(&s), 20.0);
    }

    #[test]
    fn con_subtitulos_las_frases_las_sabe_el_reproductor() {
        let (mut s, ordenes) = viendo("Sintel.mkv");
        frase(&mut s, Sentido::Adelante);
        assert!(ordenes.borrow().is_empty(), "sin ellos no se sabe");
        s.viendo.as_mut().expect("abierto").pistas =
            vec![pista(1, Tipo::Subtitulos, "spa", "", true)];
        frase(&mut s, Sentido::Atras);
        assert_eq!(ordenes.borrow().last(), Some(&Orden::Frase(Sentido::Atras)));
        // Y se puede volver a donde se estaba.
        s.viendo.as_mut().expect("abierto").tiempo = 12.0;
        volver(&mut s);
        assert_eq!(va_por(&s), 20.0);
    }

    #[test]
    fn lo_que_llega_de_otra_peticion_no_mueve_nada() {
        let (mut s, _) = viendo("Capítulo 1.mp3");
        s.viendo.as_mut().expect("abierto").saltos.pide = 4;
        recibir(&mut s, 3, (20.0, true), None);
        assert_eq!(va_por(&s), 20.0);
        // La que se esperaba, sin haber podido leerlo, salta lo que las flechas.
        recibir(&mut s, 4, (20.0, true), None);
        assert_eq!(va_por(&s), 30.0);
    }
}
