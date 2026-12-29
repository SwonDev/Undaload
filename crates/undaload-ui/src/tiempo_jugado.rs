//! Tiempo jugado de los juegos abiertos desde Undaload. Se guarda solo en este Mac.

use std::time::Instant;

use serde::{Deserialize, Serialize};

use crate::consultor;
use crate::runtime;
use crate::state::State;

/// Tiempo acumulado y sesiones de un juego.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Registro {
    pub segundos: u64,
    pub sesiones: u64,
    pub ultima_vez: Option<i64>,
}

/// Clave para un juego de ScummVM preparado desde aquí.
pub fn de_scummvm(clave: &str) -> String {
    format!("scummvm:{clave}")
}

/// Clave para un juego de Windows abierto desde aquí.
pub fn de_windows(clave: &str) -> String {
    format!("windows:{clave}")
}

/// Marca un juego como abierto en esta sesión.
pub(crate) fn empezar(s: &mut State, clave: String) {
    s.jugando_ahora.insert(clave, Instant::now());
}

/// Cierra la sesión abierta y suma lo que ha durado.
pub(crate) fn acabar(s: &mut State, clave: &str, segundos: u64) {
    s.jugando_ahora.remove(clave);
    let ahora = consultor::ahora();
    let clave = clave.to_owned();
    runtime::preferir(s, move |p| {
        let reg = p.tiempo_jugado.entry(clave).or_default();
        reg.segundos = reg.segundos.saturating_add(segundos);
        reg.sesiones = reg.sesiones.saturating_add(1);
        reg.ultima_vez = Some(ahora);
    });
}

/// Quita la marca de sesión en curso cuando no ha llegado a cerrarse bien.
pub(crate) fn cancelar(s: &mut State, clave: &str) {
    s.jugando_ahora.remove(clave);
}

/// Cómo se enseña el tiempo jugado en la ficha; nada si nunca se ha abierto aquí.
pub fn etiqueta(s: &State, clave: &str) -> Option<String> {
    let jugando = s.jugando_ahora.contains_key(clave);
    let reg = s.preferencias.tiempo_jugado.get(clave);
    if jugando {
        return Some(match reg.filter(|r| r.segundos > 0) {
            Some(r) => tf!("Jugando ahora · {} antes", formatear(r.segundos)),
            None => t!("Jugando ahora").to_owned(),
        });
    }
    let reg = reg.filter(|r| r.sesiones > 0 || r.segundos > 0)?;
    let tiempo = formatear(reg.segundos);
    Some(if reg.sesiones > 1 {
        tf!("{tiempo} · {} sesiones", reg.sesiones)
    } else {
        tiempo
    })
}

/// Segundos en texto corto: «Menos de 1 min», «42 min», «1 h», «2 h 14 min».
pub fn formatear(segundos: u64) -> String {
    if segundos < 60 {
        return t!("Menos de 1 min").to_owned();
    }
    let minutos = segundos / 60;
    if minutos < 60 {
        return tf!("{minutos} min");
    }
    let horas = minutos / 60;
    let resto = minutos % 60;
    if resto == 0 {
        format!("{horas} h")
    } else {
        tf!("{horas} h {resto} min")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formatea_duraciones_y_acumula_sesiones() {
        assert_eq!(formatear(0), "Menos de 1 min");
        assert_eq!(formatear(59), "Menos de 1 min");
        assert_eq!(formatear(60), "1 min");
        assert_eq!(formatear(42 * 60), "42 min");
        assert_eq!(formatear(3600), "1 h");
        assert_eq!(formatear(2 * 3600 + 14 * 60), "2 h 14 min");

        let mut s = State::default();
        let clave = de_scummvm("devilutionx");
        assert_eq!(etiqueta(&s, &clave), None);
        empezar(&mut s, clave.clone());
        assert_eq!(etiqueta(&s, &clave).as_deref(), Some("Jugando ahora"));
        acabar(&mut s, &clave, 42 * 60);
        assert_eq!(etiqueta(&s, &clave).as_deref(), Some("42 min"));
        empezar(&mut s, clave.clone());
        assert_eq!(
            etiqueta(&s, &clave).as_deref(),
            Some("Jugando ahora · 42 min antes")
        );
        acabar(&mut s, &clave, 3600);
        assert_eq!(
            etiqueta(&s, &clave).as_deref(),
            Some("1 h 42 min · 2 sesiones")
        );
    }
}
