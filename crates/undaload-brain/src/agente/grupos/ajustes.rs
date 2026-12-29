//! Los ajustes de Undaload.

use serde_json::Value;

use crate::agente::orden::las_de_nombre;

pub(super) const LINEA: &str = "Undaload's own settings (private search over Tor and torrents over I2P are there), menus, speed limits, the parts it uses, AI models, past conversations";

pub(super) fn herramientas() -> Vec<Value> {
    las_de_nombre(&[
        "ajustar",
        "ajuste",
        "menu",
        "limitar",
        "piezas",
        "modelos",
        "conversaciones",
    ])
}
