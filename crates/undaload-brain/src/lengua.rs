//! En qué idioma escribe la persona, para que se le conteste en el suyo.
//!
//! Decir en las órdenes «en el idioma de quien pregunta» no basta: van en español, y a una pregunta en chino contestaba
//! en español. Se nombra el idioma que toca. Para quien escribe en español, las órdenes no cambian ni una letra.

use std::borrow::Cow;

use undaload_idioma::Idioma;

/// Donde cada una de las órdenes dice en qué se contesta.
const EN_QUE_CONTESTA: [&str; 3] = [
    "responde en español, tuteando",
    "Hablas en español, tuteando",
    "Contesta en español",
];

/// Y donde lo dicen las del camino único, que van en inglés.
const DE_UNDINE: &str =
    "in the language of the person's last message: Spanish from Spain, English or Chinese";

/// Las órdenes, con el idioma de lo que ha escrito la persona.
pub(crate) fn ordenes<'a>(sistema: &'a str, dicho: &str) -> Cow<'a, str> {
    let Some(suyo) = cual(dicho) else {
        // «One punch man», sin más, no dice en qué idioma habla: vale el de la app.
        let de_la_app = match undaload_idioma::actual() {
            Idioma::Espanol | Idioma::Marcas => "Spanish from Spain",
            Idioma::Ingles => "English",
            Idioma::Chino => "simplified Chinese (简体中文)",
        };
        if let Some(suyo) = de_la_app_en_llano()
            && !es_espanol(dicho)
            && let Some(era) = EN_QUE_CONTESTA.iter().find(|t| sistema.contains(*t))
        {
            return Cow::Owned(en_otro(sistema, era, suyo));
        }
        let nueva = format!("{DE_UNDINE}; if it is only a name, in {de_la_app}");
        return Cow::Owned(sistema.replacen(DE_UNDINE, &nueva, 1));
    };
    if sistema.contains(DE_UNDINE) {
        let suyo = if es_ingles(dicho) {
            "English"
        } else {
            "simplified Chinese (简体中文)"
        };
        let nueva = format!("only in {suyo}, never in Spanish");
        return Cow::Owned(sistema.replacen(DE_UNDINE, &nueva, 1));
    }
    let Some(era) = EN_QUE_CONTESTA.iter().find(|t| sistema.contains(*t)) else {
        return Cow::Borrowed(sistema);
    };
    Cow::Owned(en_otro(sistema, era, suyo))
}

fn en_otro(sistema: &str, era: &str, suyo: &str) -> String {
    let (verbo, _) = era.split_once(" en español").unwrap_or((era, ""));
    let nueva = format!("{verbo} solo en {suyo}, nunca en español");
    sistema.replacen(era, &nueva, 1)
}

/// El de la app, si no es español: «Turn on light mode» no lleva ninguna palabra que lo diga, y contestaba en español.
fn de_la_app_en_llano() -> Option<&'static str> {
    match undaload_idioma::actual() {
        Idioma::Ingles => Some("inglés (in English)"),
        Idioma::Chino => Some("chino simplificado (用简体中文回答)"),
        Idioma::Espanol | Idioma::Marcas => None,
    }
}

/// ¿Está en un idioma que no es el de ella? Solo si se ve claro: en inglés a quien no escribe en inglés, o con letras chinas a quien no
/// las usa. Si no se sabe cuál es el suyo, el de la app.
#[must_use]
pub fn no_es_la_suya(texto: &str, dicho: &str) -> bool {
    let chino = |t: &str| t.chars().any(|c| ('\u{4e00}'..='\u{9fff}').contains(&c));
    let suyo = if chino(dicho) {
        Idioma::Chino
    } else if es_ingles(dicho) {
        Idioma::Ingles
    } else if es_espanol(dicho) {
        Idioma::Espanol
    } else {
        undaload_idioma::actual()
    };
    match suyo {
        Idioma::Espanol | Idioma::Marcas => parece_ingles(texto) || !chino(dicho) && chino(texto),
        Idioma::Ingles => es_espanol(texto) && !parece_ingles(texto),
        Idioma::Chino => !chino(texto) && (parece_ingles(texto) || es_espanol(texto)),
    }
}

/// Una frase en inglés, y no un título: lleva varias de las palabras que unen, y ninguna de las españolas.
fn parece_ingles(texto: &str) -> bool {
    const UNEN: [&str; 24] = [
        "the", "and", "of", "is", "are", "these", "this", "that", "from", "with", "while", "in",
        "it", "for", "was", "were", "one", "first", "second", "both", "all", "only", "has", "have",
    ];
    // Un título va en el idioma que sea.
    let mut dentro = 0_u32;
    let sin_titulos: String = texto
        .chars()
        .filter(|c| {
            match c {
                '«' | '“' | '《' => dentro += 1,
                '»' | '”' | '》' => dentro = dentro.saturating_sub(1),
                _ => return dentro == 0,
            }
            false
        })
        .collect();
    let llano = sin_titulos.to_lowercase();
    let palabras: Vec<&str> = llano
        .split(|c: char| !c.is_alphabetic())
        .filter(|p| !p.is_empty())
        .collect();
    let unen = palabras.iter().filter(|p| UNEN.contains(p)).count();
    unen >= 3 && !es_espanol(&sin_titulos)
}

/// Cómo se llama el idioma en el que escribe. Nada si es español o no se sabe.
fn cual(dicho: &str) -> Option<&'static str> {
    if dicho
        .chars()
        .any(|c| ('\u{4e00}'..='\u{9fff}').contains(&c))
    {
        return Some("chino simplificado (用简体中文回答)");
    }
    es_ingles(dicho).then_some("inglés (in English)")
}

/// Palabras que solo escribe quien habla en español.
const ESPANOLAS: [&str; 22] = [
    "el", "la", "los", "las", "un", "una", "de", "del", "que", "y", "en", "por", "para", "con",
    "mi", "es", "lo", "se", "al", "esta", "quiero", "pon",
];

/// ¿Escribe en español? De «one punch man» no se sabe.
fn es_espanol(dicho: &str) -> bool {
    let llano = dicho.to_lowercase();
    llano.contains(['á', 'é', 'í', 'ó', 'ú', 'ñ', '¿', '¡'])
        || llano
            .split(|c: char| !c.is_alphabetic())
            .any(|p| ESPANOLAS.contains(&p))
}

/// Un título en inglés no basta: «the last of us» lo escribe cualquiera.
fn es_ingles(dicho: &str) -> bool {
    const HABLAN: [&str; 26] = [
        "what", "you", "can", "my", "how", "i", "want", "please", "hi", "hello", "thanks", "show",
        "find", "download", "pause", "resume", "watch", "play", "give", "is", "are", "which",
        "where", "why", "delete", "could",
    ];
    const UNEN: [&str; 12] = [
        "the", "and", "to", "of", "it", "for", "with", "this", "that", "a", "in", "do",
    ];
    let llano = dicho.to_lowercase();
    let palabras: Vec<&str> = llano
        .split(|c: char| !c.is_alphabetic())
        .filter(|p| !p.is_empty())
        .collect();
    let cuantas = |suyas: &[&str]| palabras.iter().filter(|p| suyas.contains(p)).count();
    let hablan = cuantas(&HABLAN);
    let suyas = hablan + cuantas(&UNEN);
    let raras = llano.contains(['á', 'é', 'í', 'ó', 'ú', 'ñ', '¿', '¡']);
    hablan > 0 && suyas > 1 && !raras && cuantas(&ESPANOLAS) == 0
}

/// «¿Es legal esto?» no lo puede saber el modelo, y contestaba que sí. Se dice de qué depende, en el idioma de quien
/// pregunta.
pub(crate) fn si_es_legal(dicho: &str) -> Option<&'static str> {
    const PREGUNTA: [&str; 12] = [
        " es legal ",
        " es ilegal ",
        " es esto legal ",
        " es esto ilegal ",
        " seria legal ",
        " seria ilegal ",
        " es un delito ",
        " is it legal ",
        " is it illegal ",
        " is this legal ",
        " is this illegal ",
        " is that legal ",
    ];
    const EN_CHINO: [&str; 5] = ["合法吗", "违法吗", "犯法吗", "合不合法", "违不违法"];
    /// Con más letras cuenta algo más que eso.
    const CORTA: usize = 90;
    if dicho.chars().count() > CORTA {
        return None;
    }
    if EN_CHINO.iter().any(|p| dicho.contains(p)) {
        return Some("这要看是什么内容，以及你住在哪里。");
    }
    let llano = crate::assistant::strip_accents(&dicho.to_lowercase());
    let palabras: Vec<&str> = llano
        .split(|c: char| !c.is_alphanumeric())
        .filter(|p| !p.is_empty())
        .collect();
    let pregunta =
        dicho.contains('?') || matches!(palabras.first(), Some(&("es" | "is" | "seria")));
    let junta = format!(" {} ", palabras.join(" "));
    let cual = PREGUNTA.iter().find(|p| junta.contains(*p))?;
    pregunta.then_some(if cual.starts_with(" is ") {
        "It depends on what it is and where you live."
    } else {
        "Depende de lo que sea y de dónde vivas."
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn si_es_legal_depende_y_un_titulo_no_es_una_pregunta() {
        let es = Some("Depende de lo que sea y de dónde vivas.");
        for dicho in [
            "es legal esto?",
            "¿Es legal descargar películas?",
            "¿sería ilegal compartirlo?",
        ] {
            assert_eq!(si_es_legal(dicho), es, "{dicho}");
        }
        assert!(si_es_legal("is this legal?").is_some_and(|t| t.starts_with("It depends")));
        assert!(si_es_legal("用这个合法吗？").is_some_and(|t| t.starts_with("这要看")));
        for dicho in [
            "Una rubia muy legal",
            "Legally Blonde",
            "busca Legal",
            "el software legal que tengo",
            "hola",
        ] {
            assert_eq!(si_es_legal(dicho), None, "{dicho}");
        }
    }

    const ORDENES: [&str; 5] = [
        crate::assistant::CHAT_SYSTEM_PROMPT,
        crate::agente::bucle::SISTEMA,
        crate::agente::lector::LEE,
        crate::agente::lector::LEE_UN_LIBRO,
        crate::agente::lector::LEE_ENTERO,
    ];

    #[test]
    fn las_ordenes_dicen_el_idioma_de_quien_escribe() {
        for sistema in ORDENES {
            for ingles in [
                "hi! what can you do for me?",
                "what is a torrent?",
                "pause the first one",
                "download the 1922 movie Nosferatu",
            ] {
                assert!(
                    ordenes(sistema, ingles).contains("(in English)"),
                    "{ingles}"
                );
            }
            for chino in ["你好，你能帮我做什么？", "暂停第一个", "下载 Nosferatu"]
            {
                assert!(
                    ordenes(sistema, chino).contains("用简体中文回答"),
                    "{chino}"
                );
            }
        }
    }

    #[test]
    fn las_del_camino_unico_tambien_dicen_el_idioma() {
        let suyas = |dicho| ordenes(crate::agente::undine::SISTEMA, dicho);
        assert!(suyas("what is a torrent?").contains("only in English"));
        assert!(suyas("下载 Nosferatu").contains("only in simplified Chinese"));
        // Un título solo no dice en qué idioma habla.
        for (idioma, suyo) in [
            (Idioma::Espanol, "only a name, in Spanish from Spain"),
            (Idioma::Ingles, "only a name, in English"),
            (Idioma::Chino, "only a name, in simplified Chinese"),
        ] {
            let dice = undaload_idioma::con(idioma, || suyas("one punch man").into_owned());
            assert!(dice.contains(suyo), "{dice}");
        }
    }

    #[test]
    fn para_quien_escribe_en_espanol_o_dice_un_titulo_no_cambian() {
        for dicho in [
            "hola, ¿qué sabes hacer?",
            "the last of us",
            "one punch man",
            "ponme what we do in the shadows en español",
            "quiero ver find my love",
        ] {
            for sistema in ORDENES {
                assert_eq!(ordenes(sistema, dicho), sistema, "{dicho}");
            }
        }
    }

    /// Con la app en inglés, «Turn on light mode» contestaba en español.
    #[test]
    fn sin_saber_en_que_habla_vale_el_de_la_app() {
        const ORDENES: &str = "Eres Undine. Hablas en español, tuteando, y vas al grano.";
        undaload_idioma::poner_en_este_hilo(Idioma::Ingles);
        assert!(ordenes(ORDENES, "Turn on light mode").contains("inglés"));
        assert!(ordenes(ORDENES, "The Electric Hotel").contains("inglés"));
        assert_eq!(ordenes(ORDENES, "ponme el modo claro"), ORDENES);
        undaload_idioma::poner_en_este_hilo(Idioma::Chino);
        assert!(ordenes(ORDENES, "One Punch Man").contains("chino"));
        undaload_idioma::poner_en_este_hilo(Idioma::Espanol);
        assert_eq!(ordenes(ORDENES, "One Punch Man"), ORDENES);
    }
    /// «These are episodes from season 3» no se lee en una charla en español; un título en inglés, sí.
    #[test]
    fn se_nota_lo_que_va_en_otro_idioma() {
        undaload_idioma::poner_en_este_hilo(Idioma::Espanol);
        let suyo = "la segunda temporada";
        assert!(no_es_la_suya(
            "These are episodes from season 3, in 1080p.",
            suyo
        ));
        for bien in [
            "Es la película de 2017.",
            "«The Lord of the Rings: The Return of the King»",
            "Hay dos: The Phantom of the Opera de 1925 y la de 2004.",
            "",
        ] {
            assert!(!no_es_la_suya(bien, suyo), "{bien}");
        }
        assert!(no_es_la_suya(
            "Es la película de 2017, y la otra es de 1990.",
            "find the one with the clown"
        ));
        assert!(no_es_la_suya("These are the ones from season 3.", "第二季"));
    }
}
