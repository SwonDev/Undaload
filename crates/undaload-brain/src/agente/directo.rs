//! El camino directo: lo que se le dice al modelo y lo que puede pedir. La conversación va entera, y lo que contesta se enseña tal cual.

use std::sync::LazyLock;

use serde_json::{Value, json};

use super::grupos::Grupos;

const ORDENES: &str = include_str!("directo.txt");

/// Las caras que sabe poner. Son las de `vista/undine/sentir.rs`.
pub const SIENTE: [&str; 18] = [
    "ternura",
    "tristeza",
    "preocupación",
    "alegría",
    "risa",
    "ilusión",
    "picardía",
    "curiosidad",
    "sorpresa",
    "calma",
    "orgullo",
    "vergüenza",
    "apuro",
    "cansancio",
    "ánimo",
    "gratitud",
    "duda",
    "despedida",
];

/// Lo que se le dice antes de nada, con el idioma que tiene puesto la persona, «Spanish from Spain», cuándo ha empezado la charla y dónde corre el modelo. No
/// cambia mientras dura: así el servidor no lo vuelve a leer.
#[must_use]
pub fn ordenes(idioma: &str, cuando: &str, donde: &str) -> String {
    ORDENES
        .replace("{idioma}", idioma)
        .replace("{cuando}", cuando)
        .replace("{donde}", donde)
}

/// Lo que puede pedir desde la primera respuesta, y lo de los grupos que haya abierto.
#[must_use]
pub fn herramientas(grupos: Grupos) -> Value {
    let mut todas = HERRAMIENTAS.clone();
    if let Some(lista) = todas.as_array_mut() {
        if grupos.recuerda() {
            lista.extend(MEMORIA.iter().cloned());
        }
        lista.extend(grupos.herramientas());
    }
    todas
}

/// Las que no cambian nada: buscar en internet y leer.
#[must_use]
pub(super) fn para_leer() -> Value {
    let todas = HERRAMIENTAS.as_array().into_iter().flatten();
    let suyas = todas.filter(|h| {
        let nombre = h["function"]["name"].as_str();
        matches!(nombre, Some("buscar_en_internet" | "leer_pagina_web"))
    });
    suyas.cloned().collect()
}

static HERRAMIENTAS: LazyLock<Value> = LazyLock::new(|| {
    let una = |nombre: &str, dice: &str, campos: Value, hacen_falta: &[&str]| {
        json!({"type": "function", "function": {
            "name": nombre, "description": dice,
            "parameters": {"type": "object", "properties": campos, "required": hacen_falta}}})
    };
    let texto = |dice: &str| json!({"type": "string", "description": dice});
    let numero = |dice: &str| json!({"type": "integer", "description": dice});
    let ids =
        |dice: &str| json!({"type": "array", "items": {"type": "string"}, "description": dice});
    json!([
        una(
            "buscar",
            "Search every source for one work, artist or program by its name. One call for each title.",
            json!({
                "titulo": texto("its title in the person's language, and nothing else. Leave it out to see what there is of a tema"),
                "original": texto("its original title, if it is another"),
                "autor": texto("who wrote, directed or acts in it. Always, if they want something by or with someone"),
                "tipo": {"type": "string", "description": "leave it out only if you cannot tell", "enum": ["pelicula", "documental", "serie", "anime", "musica", "libro", "audiolibro", "comic", "juego", "programa", "otro"]},
                "ano": numero("the year it came out: always, for a film you have thought of, as many are called the same"),
                "idioma": texto("code of the language they want it in: es, en…"),
                "temporada": numero("season"),
                "formato": texto("epub, flac, mp3, 1080p…, if they ask for one"),
                "ordenador": texto("the computer it is for, only if it is not this Mac: windows, linux, android, intel mac"),
                "tema": {"type": "array", "items": {"type": "string"}, "description": "its genre or subject, when they did not name a title: two to four ways a library catalogue would put it, one to three words each, first in their language and then in English: cuentos infantiles, cuentos, children's stories. For a guide or a map of a place too, with tipo libro. You get back what there is of that"},
                "minutos": numero("the longest they want, in minutes, if they care how long it is"),
            }),
            &[],
        ),
        una(
            "ver_mas",
            "Everything there is of one row: its other copies, languages, sizes and episodes, each with its own code.",
            json!({"id": texto("the code in brackets")}),
            &["id"],
        ),
        una(
            "ensenar",
            "Show rows that are not on their screen yet: the ones you choose from what there is.",
            json!({"ids": ids("the codes in brackets")}),
            &["ids"],
        ),
        una(
            "bajar",
            "Download rows.",
            json!({
                "ids": ids("the codes in brackets"),
                "idioma": texto("code of the language they want this copy in, whenever they have said it: es, en…"),
                "enlace": texto("a link they have pasted, instead of ids"),
                "en_lugar_de": texto("the code of the download, to change one for another. The old one is taken away only once the new one has started and is what they asked for"),
                "para": texto("the code of the download that link is for, if they give another link for one they already have"),
                "para_que": texto("only if they want it for something as soon as it is here: what for. You will be told when it arrives, to go on with it"),
                "varias": {"type": "boolean", "description": "true only if they asked for more than one thing"},
                "otra_vez": {"type": "boolean", "description": "true only if they want back the very one they had taken away"},
            }),
            &[],
        ),
        una(
            "descargas",
            "What there is in Downloads: code, what it is and how it is going.",
            json!({}),
            &[],
        ),
        una(
            "con_descargas",
            "Pause (para, páralo, stop), continue (sigue), delete or cancel (borra, quita, cancela), or open downloads. Deleting also takes away one that has just started by mistake. To change one copy for another, use bajar with en_lugar_de. If what they name is not in Downloads, do nothing with any other: tell them it is not there, and what there is.",
            json!({
                "accion": {"type": "string", "enum": ["parar", "seguir", "borrar", "abrir"]},
                "ids": ids("their codes, from descargas"),
                "por_que": texto("when deleting, why they do not want it, if they have said it"),
            }),
            &["accion", "ids"],
        ),
        una(
            "plan",
            "For a task of several steps: show them the steps, in their language, and call it again as each one is done.",
            json!({"pasos": {"type": "array", "items": {"type": "object", "required": ["que"], "properties": {
                "que": texto("the step, in a few words"),
                "hecho": {"type": "boolean"}}}}}),
            &["pasos"],
        ),
        una(
            "mandar_a_leer",
            "Send a helper to read the internet for one thing that takes several pages: comparing, a guide, a topic to explain. It comes back with what it has found and where. For several things that do not depend on each other, one call for each, at once. For a single fact use averiguar.",
            json!({"encargo": texto("all it needs to know, because it does not see this talk: what to find out, for what, and in which language. Nothing about the person that it does not need")}),
            &["encargo"],
        ),
        una(
            "preguntar",
            "Ask them one thing with two to four answers to press, when there are clear options and you cannot choose for them. It ends your turn. For an open question, just write it.",
            json!({"pregunta": texto("the question, in one sentence"),
                "respuestas": {"type": "array", "items": {"type": "string"}, "description": "what each button says, in a few words, as they would say it"}}),
            &["pregunta", "respuestas"],
        ),
        una(
            "averiguar",
            "Look something up before stating it: whether a film or series exists, its year, length, cast and plot, or anything else in Wikipedia. Also to find which work a description belongs to.",
            json!({
                "que": texto("the title, or the subject in one to four words, in their language"),
                "dato": texto("the words of what you need to know about it: duración, reparto, oxígeno agua"),
            }),
            &["que"],
        ),
        una(
            "horas_y_fechas",
            "Times and dates, worked out: what time it is in another place and how many hours apart from here, what weekday a date is, how many days until it or since it, or a date plus some days, weeks, months or years. Use it before saying any of them.",
            json!({
                "zona": texto("the IANA time zone of that place: America/Bogota"),
                "fecha": texto("a date, as 2027-03-14; without it, today"),
                "mas": {"type": "integer", "description": "how many to add to that date; negative to go back"},
                "unidad": {"type": "string", "enum": ["dias", "semanas", "meses", "años"]},
            }),
            &[],
        ),
        una(
            "buscar_en_internet",
            "Search the web. For anything that is not in the sources, for facts, and for places that have what they want. Returns pages with a w number.",
            json!({
                "que": texto("what to search for, as you would type it"),
                "idioma": texto("code of the language of those words: es, en…"),
            }),
            &["que"],
        ),
        una(
            "leer_pagina_web",
            "Read a page without opening it, with its address and its links, each with its w number. Call it for several pages at once and compare what they say.",
            json!({
                "pagina": texto("w1, w2…, or an address they have said"),
                "busca": texto("what you want from it, in its language"),
                "parte": numero("2, 3… for the rest of a long page"),
            }),
            &["pagina"],
        ),
        una(
            "bajar_de_pagina",
            "Download a file whose link has come out in a page. If it is a document you are first shown how it begins: check that it is what they want, and call it again.",
            json!({
                "pagina": texto("w1, w2…"),
                "video": {"type": "boolean", "description": "true only if they want the video or the music that plays in that page"},
                "para_que": texto("only if they want it for something as soon as it is here: what for. You will be told when it arrives, to go on with it"),
            }),
            &["pagina"],
        ),
        una(
            "ayuda_de_undaload",
            "What Undaload itself does and how, checked. Look here first when they ask how to do something, what they need to open, play or convert a file, where a setting is or what you can do: the app often does it already, and then no other program is needed.",
            json!({"que": texto("two to four words: abrir cbz, ver en la tele, poner contraseña")}),
            &["que"],
        ),
        una(
            "siente",
            "How your face looks while you say something. Write your whole answer first and call it at the end of that same message, never alone and at most once, when what they have told you moves you or your mood changes; for an ordinary request, leave it out. Bad news: ternura or preocupación, never risa. They joke: risa. They thank you: gratitud. They face something hard: ánimo. They say good night or that they are going: despedida; only tired is not that. They insult you: calma. You were wrong: vergüenza. You cannot find it: apuro.",
            json!({
                "que": {"type": "string", "enum": SIENTE},
                "fuerza": {"type": "string", "enum": ["apenas", "normal", "mucho"]},
                "delicado": {"type": "boolean", "description": "true only while the talk is about somebody who has died or is ill, or they are really unwell"},
            }),
            &["que", "fuerza"],
        ),
        super::habilidades::herramienta(),
    ])
});

/// Lo que recuerda de un día para otro. No va en privado, ni si la persona no quiere.
static MEMORIA: LazyLock<Vec<Value>> = LazyLock::new(|| {
    let una = |nombre: &str, dice: &str, campos: Value, hacen_falta: &[&str]| {
        json!({"type": "function", "function": {
            "name": nombre, "description": dice,
            "parameters": {"type": "object", "properties": campos, "required": hacen_falta}}})
    };
    let texto = |dice: &str| json!({"type": "string", "description": dice});
    vec![
        una(
            "recordar",
            "Keep something because they ask you to remember it. What they tell you about themselves the app already keeps on its own as they say it: never offer to note it, nor ask whether to. One note for each tema: a new one replaces it. Passwords, codes and card numbers are never kept: do not offer to, and never ask them to write one again some other way.",
            json!({
                "tema": texto("two or three words, in their language"),
                "dice": texto("one sentence"),
            }),
            &["tema", "dice"],
        ),
        una(
            "que_recuerdas",
            "What you remember about them: your notes and what was said in the other talks, and in this one before it was summed up. Before you say that you do not know or remember something of theirs, and before suggesting something.",
            json!({"que": texto("the words it may have been said with, several, in their language: equipo fútbol Betis hincha. Leave it out to see your notes")}),
            &[],
        ),
        una(
            "olvidar",
            "Forget something for good, when they ask for it. The app asks them first, telling them what is erased.",
            json!({
                "id": {"type": "integer", "description": "the id of its note"},
                "dicho": texto("only if it has no note: their words, copied exactly"),
            }),
            &[],
        ),
    ]
});

#[cfg(test)]
mod tests {
    use super::*;

    /// En privado no se le ofrece recordar nada.
    #[test]
    fn la_memoria_solo_va_si_puede_recordar() {
        let tiene = |g: Grupos| herramientas(g).to_string().contains("que_recuerdas");
        assert!(tiene(Grupos::default().y_recuerda(true)));
        assert!(!tiene(Grupos::default()) && !tiene(Grupos::todos()));
    }

    #[test]
    fn un_ayudante_solo_puede_buscar_y_leer() {
        let suyas = para_leer();
        let nombres: Vec<_> = suyas.as_array().into_iter().flatten().collect();
        assert_eq!(nombres.len(), 2, "{suyas}");
    }

    #[test]
    fn las_ordenes_caben_en_quince_lineas_y_dicen_su_idioma() {
        let dice = ordenes(
            "Spanish from Spain",
            "Friday, 2026-12-25, 21:00 or so",
            "on this Mac",
        );
        assert!(dice.lines().count() < 15);
        assert!(dice.contains("Spanish from Spain") && !dice.contains('{'));
    }
}
