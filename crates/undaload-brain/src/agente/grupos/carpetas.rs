//! Las carpetas de la persona, las que nombre: no hace falta manejar ninguna app para mirarlas y ordenarlas.

use serde_json::Value;

use crate::agente::orden::las_de_nombre;

pub(super) const LINEA: &str = "the files in any folder of theirs (Downloads, Desktop, Documents, a disk): see them by name, find repeated ones, tidy up, move, rename, bin. It needs no setting";

pub(super) fn herramientas() -> Vec<Value> {
    las_de_nombre(&["archivos"])
}
