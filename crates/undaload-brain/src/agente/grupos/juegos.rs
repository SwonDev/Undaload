//! Juegos de Windows y lo comprado.

use serde_json::Value;

use crate::agente::orden::las_de_nombre;

pub(super) const LINEA: &str = "Windows games and programs, and what they have bought in shops";

pub(super) fn herramientas() -> Vec<Value> {
    las_de_nombre(&["juego_de_windows", "compras", "guardar_compras"])
}
