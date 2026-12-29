//! Preguntarle algo con respuestas para pulsar. Al preguntar acaba el turno: lo que pulse o escriba es lo siguiente que dice.

use serde::Deserialize;
use undaload_brain::agente::cerebro::Llamada;

use super::Hace;
use crate::state::{Mensaje, Rol, State};

/// Letras de la pregunta y de cada respuesta: tienen que caber en un botón, también en un móvil.
const PREGUNTA: usize = 240;
const RESPUESTA: usize = 60;
const RESPUESTAS: std::ops::RangeInclusive<usize> = 2..=4;

#[derive(Default, Deserialize)]
#[serde(default)]
struct Pide {
    pregunta: String,
    respuestas: Vec<String>,
}

/// Lo que pide, si es preguntar.
pub(super) fn hacer(s: &mut State, l: &Llamada) -> Option<Hace> {
    if l.nombre != "preguntar" {
        return None;
    }
    let p: Pide = serde_json::from_str(&l.argumentos).unwrap_or_default();
    let limpio = |t: &str| t.split_whitespace().collect::<Vec<_>>().join(" ");
    let pregunta = limpio(&p.pregunta);
    let mut respuestas: Vec<String> = Vec::new();
    for r in p.respuestas.iter().map(|r| limpio(r)) {
        if !r.is_empty() && !respuestas.contains(&r) {
            respuestas.push(r);
        }
    }
    let largas = respuestas.iter().any(|r| r.chars().count() > RESPUESTA);
    if pregunta.is_empty()
        || pregunta.chars().count() > PREGUNTA
        || largas
        || !RESPUESTAS.contains(&respuestas.len())
    {
        return Some(Hace::falta(
            "It needs a short pregunta and two to four different respuestas of a few words each.",
        ));
    }
    if super::es_de_fuera(s) {
        return Some(Hace::no("Only Undine asks them things: ask them yourself."));
    }
    let suya = super::sin_codigos(s, &pregunta);
    let opciones = respuestas.iter().map(|r| super::sin_codigos(s, r));
    let opciones = opciones.collect();
    s.mensajes.push(Mensaje {
        opciones,
        ..Mensaje::nuevo(Rol::Asistente, suya)
    });
    // Con la pregunta delante no hay nada más que decir hasta que conteste.
    if let Some(va) = &mut s.directo.va {
        va.pregunta_algo = true;
    }
    Some(Hace::Sabe(
        "They have the question and the answers on their screen, to press one or write something else. What they say next is the answer."
            .to_owned(),
    ))
}
