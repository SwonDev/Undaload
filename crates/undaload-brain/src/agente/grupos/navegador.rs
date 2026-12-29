//! The app's browser, which the person sees.

use serde_json::Value;

use crate::agente::orden::las_de_nombre;

pub(super) const LINEA: &str = "open a page in the app's browser for them to see, read it, move, click, fill in and download there";

const DE_AQUI: &str = "Es el navegador de Undaload: si nombra otro, como Opera, Safari o Chrome, no es aquí, es en el grupo otras_apps.";

pub(super) fn herramientas() -> Vec<Value> {
    let mut suyas = las_de_nombre(&["ir_a_web", "leer_pagina", "usar_pagina", "pestana"]);
    // «Ábrelo con Opera» no es para este navegador.
    for h in &mut suyas {
        let f = &mut h["function"];
        if ["ir_a_web", "usar_pagina"].iter().any(|n| f["name"] == *n) {
            let dice = f["description"].as_str().unwrap_or_default();
            f["description"] = format!("{dice} {DE_AQUI}").into();
        }
    }
    suyas
}
