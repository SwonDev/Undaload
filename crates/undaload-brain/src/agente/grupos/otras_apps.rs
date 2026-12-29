//! Lo de la persona que no es de Undaload: sus Atajos y cualquier otra app, por su ventana. Sus archivos van en «carpetas».

use serde_json::Value;

use crate::agente::orden::las_de_nombre;

pub(super) const LINEA: &str = "their Shortcuts, and any other app of this Mac used through its window, behind what they are doing: their own browser when they name it (Safari, Chrome, Opera…), Mail, Notes, Calendar, System Settings… A name of theirs you do not know may be one of their apps: ver_app says so.";

pub(super) fn herramientas() -> Vec<Value> {
    las_de_nombre(&["atajos", "ver_app", "tocar_app"])
}
