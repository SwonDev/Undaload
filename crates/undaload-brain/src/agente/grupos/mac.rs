//! El Mac.

use serde_json::{Value, json};

use crate::agente::orden::las_de_nombre;

pub(super) const LINEA: &str = "this Mac: what takes up the disk or a folder and what can go, network, sound, disks, why something does not open, macOS settings, router ports";

pub(super) fn herramientas() -> Vec<Value> {
    let mut suyas = las_de_nombre(&[
        "espacio",
        "mirar_mac",
        "arreglar_mac",
        "ajustes_del_mac",
        "puertos",
        "que_falla",
    ]);
    suyas.push(json!({"type": "function", "function": {
        "name": "que_hay_en",
        "description": "What takes up room in one of their folders: each big thing with its name, its size, what it is and when it was last used. Before saying that a folder does not exist, look. What takes up the whole disk is mirar_mac with sitio. To see all its files by name, or tidy it up, archivos, in the group carpetas.",
        "parameters": {"type": "object", "required": ["carpeta"], "properties": {
            "carpeta": {"type": "string", "description": "its name as they said it («Descargas/instaladores viejos»), or its path"}}}}}));
    suyas
}
