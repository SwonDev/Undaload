//! Todo lo demás que hace la app: la Biblioteca, el Mac, el navegador, las fuentes, los juegos, los ajustes. Las herramientas son las de
//! siempre, con sus permisos y sus pasos a la vista. Aquí solo se les pasa lo que pide el modelo.

use serde_json::{Value, json};
use undaload_brain::agente::cerebro::Llamada;
use undaload_brain::agente::grupos;
use undaload_brain::agente::orden::Asa;

use super::Hace;
use crate::agente::suelta;
use crate::state::State;
use crate::unico::suyas;

/// Hace lo que pide esa llamada. Nada, si no es de ningún grupo.
pub(super) fn hacer(s: &mut State, l: &Llamada) -> Option<Hace> {
    if !grupos::es_de_alguno(&l.nombre) {
        return None;
    }
    let pregunta = s.directo.va.as_ref()?.pregunta;
    let Ok(mut pide) = serde_json::from_str::<Value>(if l.argumentos.trim().is_empty() {
        "{}"
    } else {
        &l.argumentos
    }) else {
        return Some(Hace::Sabe("The arguments are not valid JSON.".to_owned()));
    };
    let mut sale = None;
    match l.nombre.as_str() {
        // Lo que se lee lo cuenta quien lleva la conversación.
        "leer_texto" | "leer_pagina" => pide["para_seguir"] = json!(true),
        // «w3» es una que ya ha salido en internet.
        "ir_a_web" | "ver_app" => {
            let campo = if l.nombre == "ir_a_web" {
                "donde"
            } else {
                "abre"
            };
            let donde = pide[campo].as_str().unwrap_or_default().to_owned();
            if let Some(suya) = s.directo.internet.la_del(&donde) {
                pide[campo] = json!(suya);
                sale = Some(suya);
            }
        }
        _ => {}
    }
    con_su_numero(s, &mut pide);
    let l = Llamada {
        argumentos: pide.to_string(),
        ..l.clone()
    };
    suelta::pedir(s, pregunta, l, sale);
    Some(Hace::Luego(String::new()))
}

/// Las descargas se le dan con un código; a las herramientas de siempre, con su número: «d2».
fn con_su_numero(s: &State, pide: &mut Value) {
    let traduce = |v: &mut Value| {
        let Some(escrito) = v.as_str().filter(|t| Asa::leer(t).is_none()) else {
            return;
        };
        let clave = suyas::cual_es(s, escrito);
        let n = clave.and_then(|c| s.unico.suyas.iter().position(|x| *x == c));
        if let Some(n) = n {
            *v = json!(format!("d{}", n + 1));
        }
    };
    for campo in ["id", "archivo"] {
        if let Some(v) = pide.get_mut(campo) {
            traduce(v);
        }
    }
    if let Some(Value::Array(varios)) = pide.get_mut("ids") {
        varios.iter_mut().for_each(traduce);
    }
}
