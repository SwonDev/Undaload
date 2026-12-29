//! Los temas de la persona: los colores de la app, el oleaje, las esquinas y la letra.

use serde_json::{Value, json};

pub(super) const LINEA: &str = "make, change, wear or take away their own colour themes for this app: its colours, waves, corners and lettering";

/// Lo que se le explica de un tema. Los colores son de una receta medida: con siete, lo demás lo calcula la app y se lee siempre.
const RECETA: &str = "One theme per call, with its dark side (oscura) and its light side (clara). Colours are #rrggbb. The app works out every other \
colour and keeps all text readable, so choose freely. acento is also the progress bar: if it looks like the red of errors or the amber of warnings, \
the app moves it just enough. Name: one or two words in the person's language, like a painting or a place; it evokes the \
theme and does not repeat the words they used. pagina is the background: in oscura very dark and with the hue of the theme; in clara a tinted paper, \
never white, and the tint has to show (as far as #f2ecbc straw, #c0efd8 mint, #cce6ff sky, #f2dfce clay, #e7dcf7 lilac, #f9d9e2 pink, #dfe3e6 mist; \
do not copy these). aguas are the four colours of the wave from left to right, the signature of the theme: different from each other, not four shades \
of one. It is put on at once, with a notice to undo it: do not ask first. If they ask for the same thing again, make a clearly different one.";

fn modo(dice: &str) -> Value {
    let color = |dice: &str| json!({"type": "string", "description": dice});
    json!({"type": "object", "description": dice, "properties": {
        "pagina": color("background"),
        "tinta": color("text"),
        "acento": color("buttons and links"),
        "aguas": {"type": "array", "items": {"type": "string"}, "minItems": 4, "maxItems": 4,
            "description": "the four colours of the wave"},
    }})
}

fn campos() -> Value {
    let de_0_a_1 =
        |dice: &str| json!({"type": "number", "minimum": 0, "maximum": 1, "description": dice});
    json!({
        "nombre": {"type": "string", "description": "its name, in the language of their last message: what it evokes, never the words they used (Umbría, and not Night Forest)"},
        "oscura": modo("the dark side"),
        "clara": modo("the light side"),
        "olas": de_0_a_1("the sea: 0 flat, 0.5 as always, 1 rough"),
        "movimiento": de_0_a_1("how fast it moves: 0.5 as always"),
        "transparencia": de_0_a_1("how much shows through the window. Leave it out to keep theirs"),
        "esquinas": {"type": "number", "minimum": 0, "maximum": 1.5, "description": "0 square, 1 as always, 1.5 very round"},
        "letra": {"type": "string", "enum": ["sistema", "redonda", "remates", "fija"],
            "description": "remates is a book serif; fija, a typewriter. Leave it out unless it suits the theme"},
    })
}

pub(super) fn herramientas() -> Vec<Value> {
    let una = |nombre: &str, dice: &str, campos: Value, hacen_falta: &[&str]| {
        json!({"type": "function", "function": {"name": nombre, "description": dice,
            "parameters": {"type": "object", "properties": campos, "required": hacen_falta}}})
    };
    let mut cambia = campos();
    cambia["id"] = json!({"type": "string", "description": "which one, from ver_temas. Leave it out for the one they are wearing"});
    vec![
        una(
            "ver_temas",
            "The themes there are, which one they are wearing, and its colours and settings.",
            json!({}),
            &[],
        ),
        una(
            "crear_tema",
            RECETA,
            campos(),
            &["nombre", "oscura", "clara"],
        ),
        una(
            "cambiar_tema",
            "Change part of a theme: give only what changes, the rest stays. One of the built-in ones is not touched: a copy with the change is made for them.",
            cambia,
            &[],
        ),
        una(
            "con_tema",
            "Wear a theme, take one of theirs away, or undo the last thing done with themes. To share one, they right-click it in Settings › Appearance.",
            json!({
                "accion": {"type": "string", "enum": ["poner", "quitar", "deshacer"]},
                "id": {"type": "string", "description": "from ver_temas"},
            }),
            &["accion"],
        ),
    ]
}
