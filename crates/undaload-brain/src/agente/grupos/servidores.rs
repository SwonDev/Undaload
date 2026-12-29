//! Los servidores que ha añadido la persona.

use serde_json::Value;

use crate::agente::orden::las_de_nombre;

pub(super) const LINEA: &str = "tools of the servers they have added themselves";

pub(super) fn herramientas() -> Vec<Value> {
    las_de_nombre(&["herramientas_de", "usar_de"])
}
