//! Los sitios donde busca.

use serde_json::Value;

use crate::agente::orden::las_de_nombre;

pub(super) const LINEA: &str =
    "the places Undaload searches: list, find new ones on the web, try, add, fix or remove them";

const DE_LAS_QUE_SALEN: &str = "Si no ha dicho qué web, «proponer» la busca y la prueba; una que ya ha salido en internet se añade con su w3 en «donde». Solo está \
     añadida si vuelve en «anadidas».";

pub(super) fn herramientas() -> Vec<Value> {
    let mut suyas = las_de_nombre(&["fuentes"]);
    for h in &mut suyas {
        let f = &mut h["function"];
        let dice = f["description"].as_str().unwrap_or_default();
        f["description"] = format!("{dice} {DE_LAS_QUE_SALEN}").into();
    }
    suyas
}
