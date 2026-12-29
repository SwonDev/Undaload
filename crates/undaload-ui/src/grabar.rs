//! Los directos: cómo se cuentan, cómo se piden y qué se dice mientras se graban.

use undaload_engines::video::{Directo, Emision, Fase};

use crate::formato;
use crate::state::State;

textos! { /// Lo que hace el botón de una que se está grabando.
pub const TERMINAR: &str = t!("Terminar de grabar"); }

/// ¿Es la grabación de una emisión?
#[must_use]
pub fn es_grabacion(s: &State, id: &str) -> bool {
    id.starts_with("video:")
        && s.entorno
            .motores()
            .videos()
            .is_some_and(|v| v.es_grabacion(id))
}

/// Lo que se dice de una emisión que se graba o se espera.
#[must_use]
pub fn frase(fase: Fase, lleva: Option<u64>, ahora: i64) -> Option<String> {
    match fase {
        Fase::Grabando(desde) => {
            let mut partes = vec![t!("Grabando").to_owned()];
            partes.push(formato::duracion(u64::try_from(ahora - desde).unwrap_or(0)));
            partes.extend(lleva.filter(|b| *b > 0).map(formato::tamano));
            Some(partes.join(" · "))
        }
        Fase::Esperando(empieza) => Some(match empieza {
            Some(cuando) if cuando > ahora => tf!(
                "Empieza en {}. Se grabará sola",
                formato::duracion(u64::try_from(cuando - ahora).unwrap_or(0))
            ),
            _ => t!("Tiene que estar a punto de empezar. Se grabará sola").to_owned(),
        }),
        _ => None,
    }
}

/// Lo que se cuenta de una emisión antes de grabarla.
#[must_use]
pub fn que_es(e: &Emision, ahora: i64) -> String {
    match (e.por_empezar, e.empieza) {
        (true, Some(cuando)) if cuando > ahora => tf!(
            "Empieza en {}: {}",
            formato::duracion(u64::try_from(cuando - ahora).unwrap_or(0)),
            cuando_es(cuando, ahora)
        ),
        (true, _) => t!("Está a punto de empezar").to_owned(),
        (false, Some(cuando)) => tf!(
            "En directo desde hace {}",
            formato::duracion(u64::try_from(ahora - cuando).unwrap_or(0))
        ),
        (false, None) => t!("En directo").to_owned(),
    }
}

/// «hoy a las 20:00», «mañana a las 9:30» o «3 ene a las 18:00».
fn cuando_es(cuando: i64, ahora: i64) -> String {
    let (dia, hora) = formato::dia_y_hora(cuando);
    let dicho = if dia == formato::dia_y_hora(ahora).0 {
        t!("hoy").to_owned()
    } else if dia == formato::dia_y_hora(ahora + 86_400).0 {
        t!("mañana").to_owned()
    } else {
        formato::dia(cuando)
    };
    tf!("{dicho} a las {hora}")
}

/// Cómo se pide.
#[must_use]
pub fn pedir(desde_el_principio: bool, ahora: i64) -> Directo {
    Directo {
        desde_el_principio,
        cuando: ahora,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn se_cuenta_lo_que_lleva_y_lo_que_falta_para_que_empiece() {
        assert_eq!(
            frase(Fase::Grabando(100), Some(12_000_000), 100 + 720).as_deref(),
            Some("Grabando · 12 min · 12 MB")
        );
        assert_eq!(
            frase(Fase::Grabando(100), None, 100).as_deref(),
            Some("Grabando · 0 s")
        );
        assert_eq!(
            frase(Fase::Esperando(Some(7_300)), None, 100).as_deref(),
            Some("Empieza en 2 h 00 min. Se grabará sola")
        );
        assert!(frase(Fase::Esperando(None), None, 100).is_some());
        assert_eq!(frase(Fase::Bajando, None, 100), None);
        let e = |por_empezar, empieza| Emision {
            empieza,
            por_empezar,
            desde_el_principio: false,
        };
        assert_eq!(
            que_es(&e(false, Some(100)), 7_300),
            "En directo desde hace 2 h 00 min"
        );
        assert_eq!(que_es(&e(true, Some(50)), 100), "Está a punto de empezar");
        assert!(que_es(&e(true, Some(7_300)), 100).starts_with("Empieza en 2 h 00 min: "));
    }
}
