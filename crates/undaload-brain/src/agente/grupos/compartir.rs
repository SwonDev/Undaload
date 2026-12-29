//! Lo que se comparte con otras personas y lo que va a otros aparatos.

use serde_json::{Value, json};

pub(super) const LINEA: &str = "sharing: what they share and with whom, share a folder, make or withdraw an invitation, send something to another device or person, what has arrived";

pub(super) fn herramientas() -> Vec<Value> {
    let una = |nombre: &str, dice: &str, campos: Value, hacen_falta: &[&str]| {
        json!({"type": "function", "function": {
            "name": nombre, "description": dice,
            "parameters": {"type": "object", "properties": campos, "required": hacen_falta}}})
    };
    let texto = |dice: &str| json!({"type": "string", "description": dice});
    let si = |dice: &str| json!({"type": "boolean", "description": dice});
    vec![
        una(
            "que_se_comparte",
            "The folders they share and who is invited, the ones others share with them, the devices in sight, what is coming and going, and what has arrived. Look here first: it gives the s and i numbers.",
            json!({}),
            &[],
        ),
        una(
            "compartir_una_carpeta",
            "Share one of their folders with the people they invite. It opens the box with what would go out, and they press.",
            json!({"carpeta": texto("its name as they said it, or b1… from que_tengo if it is a folder")}),
            &["carpeta"],
        ),
        una(
            "invitacion",
            "The invitations of a folder they already share. crear: one for somebody. quitar: that one stops working. ensenar: its link on screen, for them to copy. The link never comes to you.",
            json!({
                "accion": {"type": "string", "enum": ["crear", "quitar", "ensenar"]},
                "id": texto("to make one, the folder: s1…; for the others, the invitation: i1…"),
                "para": texto("to make one: who it is for"),
                "dias": {"type": "integer", "description": "to make one: how many days it works, 1, 7 or 30; 0 for no end"},
                "una_vez": si("to make one: it ends as soon as they have taken it"),
            }),
            &["accion", "id"],
        ),
        una(
            "con_carpeta_compartida",
            "parar: nobody gets in until it goes on. seguir: goes on. dejar: stops sharing it for good, with all its invitations; the files stay.",
            json!({
                "accion": {"type": "string", "enum": ["parar", "seguir", "dejar"]},
                "id": texto("s1…"),
            }),
            &["accion", "id"],
        ),
        una(
            "mandar_a",
            "Send something of theirs to a device in the house, or to somebody far away. It opens the box with it already chosen, and they press.",
            json!({
                "ids": {"type": "array", "items": {"type": "string"}, "description": "b1, b2…, from que_tengo"},
                "aparato": texto("which device, if they said it"),
                "lejos": si("for a person who is not at home: a link for one file, that works once"),
                "para": texto("with lejos: who it is for"),
            }),
            &["ids"],
        ),
    ]
}
