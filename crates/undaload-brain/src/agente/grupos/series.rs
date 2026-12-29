//! Las series que sigue.

use serde_json::{Value, json};

use crate::agente::orden::las_de_nombre;

pub(super) const LINEA: &str = "the series they follow and getting the episodes that are missing, waiting for a film that is not out yet, having something ready to watch tonight";

pub(super) fn herramientas() -> Vec<Value> {
    let una = |nombre: &str, dice: &str, campos: Value, hacen_falta: &[&str]| {
        json!({"type": "function", "function": {
            "name": nombre, "description": dice,
            "parameters": {"type": "object", "properties": campos, "required": hacen_falta}}})
    };
    let texto = |dice: &str| json!({"type": "string", "description": dice});
    let mut suyas = las_de_nombre(&["series", "seguir_serie"]);
    suyas.extend([
        una(
            "traer_lo_que_falta",
            "Find and download the episodes that are missing from a series they follow.",
            json!({"serie": texto("its name, as series gives it")}),
            &["serie"],
        ),
        una(
            "esperar_pelicula",
            "For a film that is not out yet, or only recorded in a cinema: it is looked for every few hours and, as soon as there is a good copy, it downloads by itself.",
            json!({"titulo": texto("its title"), "ano": {"type": "integer", "description": "its year, checked: with another it would wait for another film"}}),
            &["titulo", "ano"],
        ),
        una(
            "para_esta_noche",
            "Have something ready to watch tonight: the best copy that arrives in time with their connection. The app tells them when it can be watched.",
            json!({"id": texto("the code in brackets of the row"), "hora": {"type": "integer", "description": "at what hour they will watch it, 0 to 23, if they say it"}}),
            &["id"],
        ),
    ]);
    suyas
}
