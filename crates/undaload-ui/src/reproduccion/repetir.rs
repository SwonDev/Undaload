//! Repetir un trozo o el vídeo entero.

use undaload_reproductor::{Orden, Repeticion};

use super::Viendo;
use crate::formato;
use crate::state::State;

/// Un trozo más corto que esto es haber pulsado dos veces sin querer.
const MINIMO: f64 = 0.2;

/// Lo que se repite de un vídeo.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Repite {
    /// Nada.
    #[default]
    No,
    /// Entero.
    Entero,
    /// Marcado dónde empieza; falta dónde acaba.
    Desde(f64),
    /// De un segundo a otro.
    Trozo(f64, f64),
}

impl Repite {
    /// Lo que hay que decirle al reproductor.
    pub fn orden(self) -> Repeticion {
        match self {
            Self::No | Self::Desde(_) => Repeticion::No,
            Self::Entero => Repeticion::Entero,
            Self::Trozo(desde, hasta) => Repeticion::Trozo { desde, hasta },
        }
    }
}

fn poner(v: &mut Viendo, que: Repite, dicho: String) {
    v.repite = que;
    v.ordenar(Orden::Repetir(que.orden()));
    v.decir(dicho);
}

/// La primera vez marca dónde empieza; la segunda, dónde acaba; la tercera lo quita.
pub fn marcar(s: &mut State) {
    let Some(v) = &mut s.viendo else { return };
    let ahora = v.ahora();
    let reloj = |t: f64| formato::reloj(t as u64);
    match v.repite {
        Repite::Desde(otro) if (ahora - otro).abs() >= MINIMO => {
            // Si se ha vuelto atrás, el trozo es el mismo del revés.
            let (desde, hasta) = (otro.min(ahora), otro.max(ahora));
            let dicho = tf!("Se repite de {} a {}", reloj(desde), reloj(hasta));
            poner(v, Repite::Trozo(desde, hasta), dicho);
        }
        Repite::Desde(_) | Repite::Trozo(..) => {
            poner(v, Repite::No, t!("Ya no se repite").to_owned());
        }
        Repite::No | Repite::Entero => {
            let dicho = tf!("Se repetirá desde {}. Marca dónde acaba", reloj(ahora));
            poner(v, Repite::Desde(ahora), dicho);
        }
    }
}

/// Repetirlo entero, o dejar de hacerlo.
pub fn alternar_entero(s: &mut State) {
    let Some(v) = &mut s.viendo else { return };
    if v.repite == Repite::Entero {
        poner(v, Repite::No, t!("Ya no se repite").to_owned());
    } else {
        poner(v, Repite::Entero, t!("Se repite entero").to_owned());
    }
}

/// Lo que hará [`marcar`] ahora.
pub fn siguiente_paso(s: &State) -> &'static str {
    match s.viendo.as_ref().map(|v| v.repite) {
        Some(Repite::Desde(_)) => t!("Repetir hasta aquí"),
        Some(Repite::Trozo(..)) => t!("Dejar de repetir el trozo"),
        _ => t!("Repetir desde aquí"),
    }
}

/// Hay un trozo marcado, entero o a medias.
pub fn hay_trozo(s: &State) -> bool {
    s.viendo
        .as_ref()
        .is_some_and(|v| matches!(v.repite, Repite::Desde(_) | Repite::Trozo(..)))
}

/// Se repite entero.
pub fn entero(s: &State) -> bool {
    s.viendo
        .as_ref()
        .is_some_and(|v| v.repite == Repite::Entero)
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;

    #[test]
    fn tres_pulsaciones_marcan_repiten_y_quitan() {
        let mut s = State::default();
        let mut v = Viendo::nuevo(7, "aa", 0, Path::new("Sintel.mkv"));
        v.mostrar(40.0, 90.0, 0.5);
        let ordenes = v.de_prueba();
        s.viendo = Some(v);
        let ultima = || ordenes.borrow().last().cloned();
        marcar(&mut s);
        assert_eq!(ultima(), Some(Orden::Repetir(Repeticion::No)));
        assert_eq!(siguiente_paso(&s), "Repetir hasta aquí");
        // Marcado hacia atrás vale igual.
        s.viendo.as_mut().expect("abierto").tiempo = 31.5;
        marcar(&mut s);
        let trozo = Repeticion::Trozo {
            desde: 31.5,
            hasta: 40.0,
        };
        assert_eq!(ultima(), Some(Orden::Repetir(trozo)));
        assert!(hay_trozo(&s) && !entero(&s));
        marcar(&mut s);
        assert_eq!(ultima(), Some(Orden::Repetir(Repeticion::No)));
        assert!(!hay_trozo(&s));
        // Dos pulsaciones en el mismo sitio no dejan un trozo de nada.
        marcar(&mut s);
        marcar(&mut s);
        assert!(!hay_trozo(&s));
        alternar_entero(&mut s);
        assert_eq!(ultima(), Some(Orden::Repetir(Repeticion::Entero)));
    }
}
