//! Los programas que Undaload usa por dentro, contados y arreglados hablando. El trabajo lo hace [`crate::piezas`].

use serde_json::{Value, json};
use undaload_brain::agente::orden::ConPieza;
use undaload_engines::piezas::{EstadoPieza, Pieza, Situacion};

use super::hacer::sin_nombres;
use crate::piezas::{self, Que};
use crate::state::State;

/// La de I2P no: va y viene con su ajuste, y arreglarla con él apagado la instalaría.
fn es_suya(pieza: Pieza) -> bool {
    pieza != Pieza::I2pd
}

/// Cómo está una, con palabras de la app.
fn una(e: &EstadoPieza) -> Value {
    let motivo = match &e.situacion {
        Situacion::Esperando(m) | Situacion::Averiada(m) | Situacion::NoCompatible(m) => {
            Some(sin_nombres(m))
        }
        Situacion::AlDia
        | Situacion::HayNueva(_)
        | Situacion::Preparando
        | Situacion::SinInstalar => None,
    };
    let mut en = json!({
        "cual": e.pieza.id(), "para": piezas::para_que(e.pieza), "estado": e.situacion.id(),
    });
    if let Some(motivo) = motivo {
        en["motivo"] = Value::from(motivo);
    }
    if e.anterior.is_some() {
        en["se_puede_volver_a_la_anterior"] = json!(true);
    }
    en
}

/// Cómo están todas.
pub fn ver(s: &State) -> String {
    let p = &s.piezas;
    if p.estados.is_empty() {
        return "Aún no se han mirado: la app lo hace sola un minuto después de abrirse."
            .to_owned();
    }
    let mut dice = json!({"piezas": p.estados.iter().filter(|e| es_suya(e.pieza)).map(una).collect::<Vec<_>>()});
    if let Some(dias) = p.sin_lista {
        dice["dias_sin_saber_si_hay_algo_nuevo"] = json!(dias);
    }
    dice.to_string()
}

/// Lo pide. Cómo queda se sabe después.
pub fn pedir(s: &mut State, que: ConPieza, cual: &str) -> Result<Pieza, String> {
    let pieza = Pieza::de_id(cual)
        .filter(|p| es_suya(*p))
        .ok_or("Esa no es una de las que usa la app.")?;
    if s.piezas.ocupada {
        return Err("La app está con otra. Espera a que acabe.".to_owned());
    }
    let suya = s.piezas.estados.iter().find(|e| e.pieza == pieza);
    if que == ConPieza::Volver && !suya.is_some_and(|e| e.anterior.is_some()) {
        return Err("De esa no hay una versión anterior a la que volver.".to_owned());
    }
    let que = match que {
        ConPieza::Comprobar => Que::Comprobar,
        ConPieza::Reparar => Que::Reparar,
        ConPieza::Actualizar => Que::Actualizar,
        ConPieza::Volver => Que::Volver,
    };
    piezas::pedir(s, que, pieza);
    if s.piezas.ocupada {
        Ok(pieza)
    } else {
        Err("Ahora no se puede: la app no ha podido abrir sus programas.".to_owned())
    }
}

/// Cómo ha quedado, en cuanto acaba. Se cuenta lo que se ve en ella, y no que se pidiera.
pub fn como_va(s: &State, pieza: Pieza) -> Option<Result<String, String>> {
    if s.piezas.ocupada {
        return None;
    }
    let Some(e) = s.piezas.estados.iter().find(|e| e.pieza == pieza) else {
        return Some(Err("No se sabe cómo ha quedado.".to_owned()));
    };
    let dice = una(e).to_string();
    let mal = matches!(
        e.situacion,
        Situacion::Averiada(_) | Situacion::NoCompatible(_) | Situacion::SinInstalar
    );
    Some(if mal {
        Err(format!("No ha quedado bien: {dice}"))
    } else {
        Ok(format!("Mirado después: {dice}"))
    })
}

#[cfg(test)]
mod tests {
    use undaload_brain::agente::orden::PIEZAS;

    use super::*;

    fn con(situacion: Situacion, anterior: Option<&str>) -> State {
        let mut s = State::default();
        s.piezas.estados = vec![EstadoPieza {
            pieza: Pieza::Ffmpeg,
            version: Some("8.1".into()),
            anterior: anterior.map(str::to_owned),
            apartada: None,
            situacion,
        }];
        s
    }

    #[test]
    fn los_nombres_son_los_de_la_app() {
        let suyas = Pieza::TODAS.into_iter().filter(|p| es_suya(*p));
        assert_eq!(suyas.map(Pieza::id).collect::<Vec<_>>(), PIEZAS);
        let mut s = con(Situacion::AlDia, None);
        s.piezas.estados[0].pieza = Pieza::I2pd;
        assert!(!ver(&s).contains("i2p"));
        assert!(pedir(&mut s, ConPieza::Reparar, "i2pd").is_err());
    }

    #[test]
    fn cuenta_como_esta_sin_nombres_de_fuera() {
        let s = con(Situacion::Averiada("no abre «LLAMA hacer»".into()), None);
        let dice = ver(&s);
        assert!(
            dice.contains("averiada") && dice.contains("ffmpeg"),
            "{dice}"
        );
        assert!(!dice.contains("LLAMA"), "{dice}");
        assert!(como_va(&s, Pieza::Ffmpeg).is_some_and(|r| r.is_err()));
        let bien = con(Situacion::AlDia, None);
        assert!(como_va(&bien, Pieza::Ffmpeg).is_some_and(|r| r.is_ok()));
    }

    #[test]
    fn no_vuelve_a_una_version_que_no_hay() {
        let mut s = con(Situacion::AlDia, None);
        let no = pedir(&mut s, ConPieza::Volver, "ffmpeg").expect_err("no hay otra");
        assert!(no.contains("versión anterior"), "{no}");
        assert!(pedir(&mut s, ConPieza::Reparar, "bash").is_err());
    }
}
