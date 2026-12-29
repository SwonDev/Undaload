//! Lo de Undaload que no tenía herramienta: listas de música, qué va a cada carpeta, corregir una ficha, a quién se sigue, quitar una app.

use serde_json::{Value, json};

pub(super) const LINEA: &str = "running Undaload itself: folders it watches, music lists, what goes to which folder, correcting what a film, book or song is, following an author or artist, removing an app, its language, opening at login, eD2k, the block list, what has gone wrong";

pub(super) fn herramientas() -> Vec<Value> {
    let una = |nombre: &str, dice: &str, campos: Value, hacen_falta: &[&str]| {
        json!({"type": "function", "function": {
            "name": nombre, "description": dice,
            "parameters": {"type": "object", "properties": campos, "required": hacen_falta}}})
    };
    let texto = |dice: &str| json!({"type": "string", "description": dice});
    let ids = json!({"type": "array", "items": {"type": "string"}, "description": "b1, b2…, from que_tengo"});
    let puesto = json!({"type": "boolean"});
    vec![
        una(
            "elegir_carpeta",
            "Opens the macOS box for them to choose a folder: one more for the Library or music, or the one Undaload watches for new torrents.",
            json!({"para": {"type": "string", "enum": ["biblioteca", "vigilada"]}}),
            &["para"],
        ),
        una(
            "listas_de_musica",
            "Their music lists: see them, make one, add songs, delete one (it can be recovered), or bring one from a file.",
            json!({
                "accion": {"type": "string", "enum": ["ver", "crear", "anadir", "borrar", "recuperar", "traer"]},
                "nombre": texto("which list"),
                "ids": ids,
            }),
            &["accion"],
        ),
        una(
            "corregir_ficha",
            "Say what something of theirs really is. A song is written at once; for a film, a series or a book it opens a box with the ones there are, and they choose.",
            json!({
                "ids": ids,
                "titulo": texto("title"),
                "ano": texto("year"),
                "artista": texto("only for songs"),
                "disco": texto("only for songs: the album"),
                "genero": texto("only for songs"),
            }),
            &["ids"],
        ),
        una(
            "fondo_de_escritorio",
            "Put one of their pictures as the desktop background.",
            json!({"id": texto("b1…")}),
            &["id"],
        ),
        una(
            "poner_en_carpetas",
            "Opens the box where they see, before anything moves, to which folder each one would go.",
            json!({"ids": ids}),
            &["ids"],
        ),
        una(
            "reglas_de_carpetas",
            "Which folder each thing goes to when it arrives. ver, poner or quitar.",
            json!({
                "accion": {"type": "string", "enum": ["ver", "poner", "quitar"]},
                "de": {"type": "string", "description": "a kind (peliculas, series, videos, musica, comics, libros, imagenes, juegos, programas, documentos), or serie:NAME, or mas_de:20 for more than 20 GB"},
                "carpeta": texto("a name inside their downloads folder; with none, a box to choose it"),
            }),
            &["accion"],
        ),
        una(
            "seguir_a",
            "Follow an author, an artist, a director or a video channel, to be told about new things. If there are several with that name, they choose.",
            json!({"nombre": texto("who")}),
            &["nombre"],
        ),
        una(
            "quitar_una_app",
            "Remove a program or game that Undaload installed. It opens a box with everything that would go, and they press.",
            json!({"nombre": texto("its name")}),
            &["nombre"],
        ),
        una(
            "idioma_de_undaload",
            "The language of the app.",
            json!({"idioma": {"type": "string", "enum": ["es", "en", "zh-Hans", "mac"]}}),
            &["idioma"],
        ),
        una(
            "abrir_al_encender",
            "Whether Undaload opens when the Mac starts, and if so only in the menu bar.",
            json!({"puesto": puesto, "solo_en_la_barra": puesto}),
            &["puesto"],
        ),
        una(
            "red_ed2k",
            "Turn on or off the eD2k network. The first time it downloads what it needs and opens ports.",
            json!({"puesto": puesto}),
            &["puesto"],
        ),
        una(
            "lista_de_bloqueo",
            "The list of addresses that are not let in: turn it off, or open the box where they give the list.",
            json!({"puesto": puesto}),
            &["puesto"],
        ),
        una(
            "que_ha_fallado",
            "What has gone wrong lately in the app and they have not read yet.",
            json!({}),
            &[],
        ),
    ]
}
