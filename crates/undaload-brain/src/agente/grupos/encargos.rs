//! Lo que se hace solo cada cierto tiempo.

use serde_json::{Value, json};

pub(super) const LINEA: &str = "things they want done again and again without asking each time: every Friday tidy up Downloads, every morning look for new episodes";

/// Cada cuánto, tal como lo escribe el modelo. Los días de la semana, desde el lunes.
pub const CADA: [&str; 9] = [
    "dia",
    "lunes",
    "martes",
    "miercoles",
    "jueves",
    "viernes",
    "sabado",
    "domingo",
    "mes",
];

pub(super) fn herramientas() -> Vec<Value> {
    let texto = |dice: &str| json!({"type": "string", "description": dice});
    vec![json!({"type": "function", "function": {
        "name": "cada_tanto",
        "description": "What Undine does by herself every so often. Set one up, see them or take one away. At its time, with the app open, you are asked for it with those same words; what needs their yes still waits for it. If the Mac was off, it is done once when the app opens.",
        "parameters": {"type": "object", "required": ["accion"], "properties": {
            "accion": {"type": "string", "enum": ["poner", "ver", "quitar"]},
            "que": texto("what to do each time, as an order to you, whole and in their language: ordena Descargas"),
            "cada": {"type": "string", "enum": CADA},
            "dia": {"type": "integer", "description": "day of the month, with cada mes"},
            "hora": texto("HH:MM. If they do not say it, leave it out: it is at 10:00"),
            "id": {"type": "integer", "description": "which one to take away, from ver"}}},
    }})]
}
