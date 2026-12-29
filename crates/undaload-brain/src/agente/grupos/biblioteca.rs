//! Lo que la persona ya tiene.

use serde_json::{Value, json};

use crate::agente::orden::las_de_nombre;

pub(super) const LINEA: &str = "what they already have: find it, open, rename, convert, unzip, install, tidy up, move to a folder, undo, bin, subtitles, read a document, repeated files";

pub(super) fn herramientas() -> Vec<Value> {
    let mut suyas = las_de_nombre(&[
        "que_tengo",
        "hacer",
        "con_varias",
        "biblioteca",
        "quitar_repetidas",
        "con_una_descarga",
        "subtitulos",
        "leer_texto",
        "guardar_texto",
    ]);
    suyas.extend([
        json!({"type": "function", "function": {
            "name": "mover_a_carpeta",
            "description": "Moves things of theirs to another folder of the Mac or of a disk. It is not a collection: the files change place, and the Library knows. It can be undone.",
            "parameters": {"type": "object", "required": ["ids", "carpeta"], "properties": {
                "ids": {"type": "array", "items": {"type": "string"}, "description": "b1, b2…, from que_tengo"},
                "carpeta": {"type": "string", "description": "its name as they said it, or its path if they gave it; «disco X» for a disk"},
                "nueva": {"type": "boolean", "description": "true only if they asked for a new folder: it is made inside the one of Undaload"}}}}}),
        json!({"type": "function", "function": {
            "name": "deshacer",
            "description": "Undoes something done in the app: moving, renaming, tidying up the Library, the bin, favourites, collections… Without cual it only says what can be undone, the latest first.",
            "parameters": {"type": "object", "properties": {
                "cual": {"type": "string", "description": "v1, v2…, from this same tool"}}}}}),
    ]);
    suyas
}
