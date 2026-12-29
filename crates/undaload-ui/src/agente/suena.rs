//! Lo que se está viendo o sonando, para manejarlo escribiendo: por los mismos caminos que el Centro de control.

use undaload_brain::agente::orden::{Asa, DeLoPuesto};
use undaload_reproductor::centro::Mando;

use super::asas::{Asas, Cosa};
use crate::formato;
use crate::reproduccion::{self, Fase, centro, tele};
use crate::state::State;

/// Hay algo abierto que se puede manejar.
pub(super) fn hay(s: &State) -> bool {
    s.viendo.as_ref().is_some_and(|v| v.fase == Fase::Abierto)
}

/// Si no se puede, por qué.
pub(super) fn se_puede(s: &State, que: DeLoPuesto) -> Result<(), String> {
    let v = s.viendo.as_ref().filter(|v| v.fase == Fase::Abierto);
    let v =
        v.ok_or("Ahora no se está viendo ni sonando nada. Para poner algo es «hacer», con ver.")?;
    let p = centro::puesto(s, v);
    match que {
        DeLoPuesto::Siguiente if !p.con_siguiente => Err("No hay nada detrás.".to_owned()),
        DeLoPuesto::Anterior if !p.con_anterior => {
            Err("No hay nada antes. Para empezarlo otra vez, ir_a con 0:00.".to_owned())
        }
        DeLoPuesto::Volumen(_) if tele::sonido(s).is_none() => {
            Err(t!("El volumen se cambia con el mando de la tele").to_owned())
        }
        DeLoPuesto::Ir(segundo) if p.duracion.is_some_and(|d| f64::from(segundo) >= d) => {
            Err("Dura menos que eso.".to_owned())
        }
        _ => Ok(()),
    }
}

/// Lo hace, y cuenta cómo ha quedado. Cómo se llama no se le dice al modelo: lo pone quien hizo el archivo.
pub(super) fn hacer(s: &mut State, asas: &mut Asas, que: DeLoPuesto) -> Result<String, String> {
    se_puede(s, que)?;
    match que {
        DeLoPuesto::ComoVa => {}
        DeLoPuesto::Pausar => centro::recibir_mando(s, Mando::Pausar),
        DeLoPuesto::Seguir => centro::recibir_mando(s, Mando::Seguir),
        DeLoPuesto::Siguiente => centro::recibir_mando(s, Mando::Siguiente),
        DeLoPuesto::Anterior => centro::recibir_mando(s, Mando::Anterior),
        DeLoPuesto::Saltar(segundos) => {
            centro::recibir_mando(s, Mando::Saltar(f64::from(segundos)));
        }
        DeLoPuesto::Ir(segundo) => centro::recibir_mando(s, Mando::Ir(f64::from(segundo))),
        DeLoPuesto::Volumen(cuanto) => reproduccion::poner_volumen(s, f64::from(cuanto), true),
    }
    // Lo que va después aún se está abriendo: por dónde va no se sabe todavía.
    if matches!(que, DeLoPuesto::Siguiente | DeLoPuesto::Anterior) {
        return Ok("Se está abriendo lo otro.".to_owned());
    }
    let mut dice = como_va(s);
    if matches!(que, DeLoPuesto::ComoVa)
        && let Some(asa) = cual_es(s, asas)
    {
        dice += &format!(" Es #{asa}.");
    }
    Ok(dice)
}

/// Con qué se nombra lo puesto, para poder hacer algo más con ello: «esto que estoy viendo, a la Papelera». Tiene que ser
/// ese archivo y no otro de su misma descarga: si no está en la Biblioteca, no se dice ninguno.
fn cual_es(s: &State, asas: &mut Asas) -> Option<Asa> {
    let v = s
        .viendo
        .as_ref()
        .filter(|v| !v.ruta.as_os_str().is_empty())?;
    let mut iguales =
        s.biblioteca.fichas.iter().filter(|f| {
            f.e.descarga.as_deref() == Some(v.id.as_str()) && f.e.ruta.ends_with(&v.ruta)
        });
    let (una, otra) = (iguales.next()?, iguales.next());
    let cosa = Cosa::Suya(una.e.id, una.l.titulo.clone());
    (otra.is_none() && cosa.se_ve(s)).then(|| asas.de(cosa))
}

fn como_va(s: &State) -> String {
    let Some(v) = &s.viendo else {
        return "Ya no hay nada puesto.".to_owned();
    };
    let p = centro::puesto(s, v);
    let reloj = |segundo: f64| formato::reloj(segundo.max(0.0) as u64);
    let que = if v.de_audio { "Suena" } else { "Se ve" };
    let mut dice = if v.parado() {
        format!("En pausa, en {}", reloj(p.segundo))
    } else {
        format!("{que}, y va por {}", reloj(p.segundo))
    };
    if let Some(dura) = p.duracion.filter(|d| d.is_finite() && *d > 0.0) {
        dice += &format!(" de {}", reloj(dura));
    }
    dice.push('.');
    if let Some((volumen, callado)) = tele::sonido(s) {
        dice += &format!(" Volumen al {:.0} %", volumen);
        dice.push_str(if callado { ", sin sonido." } else { "." });
    }
    dice
}

#[cfg(test)]
mod pruebas {
    use std::path::Path;

    use super::*;
    use crate::reproduccion::Viendo;

    fn viendo() -> State {
        let mut s = State::default();
        let mut v = Viendo::nuevo(7, "aa", 0, Path::new("LLAMA papelera.mkv"));
        v.mostrar(600.0, 3_600.0, 0.5);
        s.viendo = Some(v);
        s
    }

    #[test]
    fn se_para_se_sigue_y_se_va_a_un_momento() {
        let (mut s, mut asas) = (viendo(), Asas::default());
        assert!(hay(&s));
        let dicho = hacer(&mut s, &mut asas, DeLoPuesto::Pausar).expect("se puede");
        assert!(
            dicho.starts_with("En pausa, en 10:00 de 1:00:00."),
            "{dicho}"
        );
        // Pedido otra vez no lo vuelve a poner en marcha.
        let dicho = hacer(&mut s, &mut asas, DeLoPuesto::Pausar).expect("se puede");
        assert!(dicho.starts_with("En pausa"), "{dicho}");
        let dicho = hacer(&mut s, &mut asas, DeLoPuesto::Ir(65)).expect("se puede");
        assert!(dicho.contains("1:05"), "{dicho}");
        let dicho = hacer(&mut s, &mut asas, DeLoPuesto::Seguir).expect("se puede");
        assert!(dicho.starts_with("Se ve, y va por"), "{dicho}");
        assert!(!dicho.contains("LLAMA"), "{dicho}");
    }

    /// «Esto que estoy viendo, a la Papelera»: es ese archivo, y no otro de su misma descarga.
    #[test]
    fn se_sabe_cual_es_lo_que_se_ve() {
        use crate::biblioteca::{Ficha, Lectura};
        let ficha = |id: i64, ruta: &str| {
            let e = undaload_engines::store::Elemento {
                id,
                ruta: ruta.into(),
                descarga: Some("aa".into()),
                ..Default::default()
            };
            let l = Lectura::de(&e.ruta, false, &[]);
            Ficha::nueva(e, l)
        };
        let (mut s, mut asas) = (viendo(), Asas::default());
        let dicho = hacer(&mut s, &mut asas, DeLoPuesto::ComoVa).expect("se puede");
        assert!(!dicho.contains('#'), "no está en la Biblioteca: {dicho}");
        let otra = ficha(3, "/d/Undaload/otra.mkv");
        s.biblioteca.poner_fichas(std::sync::Arc::new(vec![
            otra.clone(),
            ficha(4, "/d/Undaload/LLAMA papelera.mkv"),
        ]));
        let dicho = hacer(&mut s, &mut asas, DeLoPuesto::ComoVa).expect("se puede");
        assert!(dicho.ends_with("Es #b1."), "{dicho}");
        assert!(!dicho.contains("LLAMA"), "{dicho}");
        assert_eq!(asas.suyas().collect::<Vec<_>>(), [4]);
        s.biblioteca.poner_fichas(std::sync::Arc::new(vec![otra]));
        let dicho = hacer(&mut s, &mut asas, DeLoPuesto::ComoVa).expect("se puede");
        assert!(!dicho.contains('#'), "{dicho}");
    }

    #[test]
    fn lo_que_no_se_puede_se_dice() {
        assert!(!hay(&State::default()));
        assert!(se_puede(&State::default(), DeLoPuesto::ComoVa).is_err());
        let s = viendo();
        for no in [
            DeLoPuesto::Siguiente,
            DeLoPuesto::Anterior,
            DeLoPuesto::Ir(3_600),
        ] {
            assert!(se_puede(&s, no).is_err(), "{no:?}");
        }
    }
}
