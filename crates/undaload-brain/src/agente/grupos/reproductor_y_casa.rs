//! Lo que suena o se está viendo.

use serde_json::Value;

use crate::agente::orden::las_de_nombre;

pub(super) const LINEA: &str = "what is playing now: pause it, go on, jump, volume";

pub(super) fn herramientas() -> Vec<Value> {
    las_de_nombre(&["reproductor"])
}
