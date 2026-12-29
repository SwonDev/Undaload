//! Cómo se lee lo que escribe ella: sin que se vea cómo se corrige, y con las duraciones siempre igual.

use std::borrow::Cow;

use crate::topes::busca;

/// Dónde acaba un trozo de frase.
const ACABA: [char; 14] = [
    ',', '.', ';', ':', '!', '?', '\n', '…', '，', '。', '；', '：', '！', '？',
];

/// Hasta donde se puede enseñar mientras lo escribe: el trozo a medias, no. Uno que acaba en puntos suspensivos puede ser que se vaya a
/// corregir, y espera al siguiente.
#[must_use]
pub fn cerrado(dice: &str) -> &str {
    let Some((i, c)) = dice.char_indices().rfind(|(_, c)| ACABA.contains(c)) else {
        return "";
    };
    let hay = &dice[..i + c.len_utf8()];
    // Un punto al final del todo puede ser el primero de tres.
    let puede_seguir = c == '.' && hay.len() == dice.len();
    if !(hay.ends_with("..") || hay.ends_with('…') || puede_seguir) {
        return hay;
    }
    let sin = hay.trim_end_matches(['.', '…']);
    let antes = sin.char_indices().rfind(|(_, c)| ACABA.contains(c));
    antes.map_or("", |(i, c)| &sin[..i + c.len_utf8()])
}

/// «…, y Si se escucha el mar... mejor decir: Marnie» es «…, y Marnie». Se quita lo equivocado y con lo que se corrige.
#[must_use]
pub fn sin_corregirse(dice: &str) -> String {
    /// Con esto siempre se corrige; «perdón», «quiero decir» y las demás, solo detrás de unos puntos suspensivos o de una raya.
    let como = busca!(
        r"(?i)(?:(?:\.{2,}|…+|\s?[—–]|,|\s-)\s*(?:no,\s*)?(?:o\s+)?(?:mejor\s+(?:decir|dicho)|digo|me\s+corrijo|corrijo|or\s+rather|scratch\s+that)|(?:\.{2,}|…+|\s?[—–])\s*(?:no,\s*)?(?:perdón|perdona|espera|(?:quiero|quería)\s+decir|i\s+mean|sorry|wait|rather|mejor))\s*[:,]\s*|(?:\.{2,}|…+)\s*bueno,\s*mejor\b\s*[:,]?\s*|[，…—。]+\s*(?:不对|应该说|更正|我是说)\s*[，：:,]\s*"
    );
    let mut queda = dice.to_owned();
    // Cada vuelta quita una, y no pone ninguna.
    while let Some(m) = como.find(&queda) {
        let (de, a) = (m.start(), m.end());
        let desde = lo_equivocado(&queda[..de]);
        let empieza_frase = {
            let antes = queda[..desde].trim_end();
            antes.is_empty() || antes.ends_with(['.', '!', '?', '…', '\n'])
        };
        // «Es de Murnau — quiero decir, de Lang»: el «de» no se dice dos veces.
        let ultima = queda[..desde].split_whitespace().next_back();
        let resto = &queda[a..];
        let resto = ultima
            .and_then(|u| resto.strip_prefix(u))
            .and_then(|r| r.strip_prefix(' '))
            .unwrap_or(resto);
        let mut sigue = resto.chars();
        let primera = sigue.next().map(|c| {
            if empieza_frase {
                c.to_uppercase().collect::<String>()
            } else {
                c.to_string()
            }
        });
        queda = format!(
            "{}{}{}",
            &queda[..desde],
            primera.unwrap_or_default(),
            sigue.as_str()
        );
    }
    queda
}

/// Dónde empieza lo que se va a corregir, con lo que hay delante de la corrección.
fn lo_equivocado(antes: &str) -> usize {
    let corte = antes
        .char_indices()
        .rfind(|(_, c)| ACABA.contains(c) || matches!(c, '¿' | '¡' | '(' | '（'));
    let (inicio, de_frase) = corte.map_or((0, true), |(i, c)| {
        let nueva = matches!(c, '.' | '!' | '?' | '\n' | '¿' | '¡' | '…');
        (i + c.len_utf8(), nueva)
    });
    let trozo = &antes[inicio..];
    let mut va = inicio + (trozo.len() - trozo.trim_start().len());
    // «…, y Si se escucha el mar»: la «y» se queda.
    for une in ["y ", "e ", "o ", "u ", "and ", "or "] {
        if antes[va..].starts_with(une) {
            return va + une.len();
        }
    }
    // «Te propongo Coco... mejor dicho: Soul»: lo que se corrige es el nombre.
    if de_frase {
        let mut palabras = antes[va..].match_indices(' ').map(|(i, _)| va + i + 1);
        let nombre = palabras
            .find(|i| antes[*i..].starts_with(|c: char| c.is_uppercase() || "«“\"".contains(c)));
        va = nombre.unwrap_or(va);
    }
    va
}

/// «1h37», «97 minutos» y «1 hora y 37 minutos» se escriben «1 h 37». «60 minutos» se queda: es un programa.
#[must_use]
pub fn duraciones(dice: &str) -> String {
    let en_horas = busca!(
        r"\b([1-9])\s?h\s?(?:([0-5]\d)(?:\s?(?:minutos|minutes|min|m)\b|\b)|(\d)\s?(?:minutos|minutes|min|m)\b)"
    );
    let con_letras = busca!(
        r"\b([1-9])\s?(?:horas?|hours?|hrs?)(?:\s?,\s|\s(?:y|and)\s|\s)([0-5]?\d)\s?(?:minutos|minutes|min)\b"
    );
    let en_minutos = busca!(r"\b(\d{2,3})(?:\s|-)?(?:minutos|minutes|mins?)\b");
    let en_chino = busca!(r"(\d{2,3})\s?分钟");
    let pasa = |m: &str| m.parse::<u32>().ok().filter(|m| (61..600).contains(m));
    let dice: Cow<'_, str> = en_horas.replace_all(dice, |c: &regex::Captures<'_>| {
        let minutos = c.get(2).or(c.get(3)).map_or("", |m| m.as_str());
        format!("{} h {minutos:0>2}", &c[1])
    });
    let dice = con_letras.replace_all(&dice, |c: &regex::Captures<'_>| {
        format!("{} h {:0>2}", &c[1], &c[2])
    });
    let dice = en_minutos.replace_all(&dice, |c: &regex::Captures<'_>| {
        pasa(&c[1]).map_or_else(|| c[0].to_owned(), super::undine::dura)
    });
    let dice = en_chino.replace_all(&dice, |c: &regex::Captures<'_>| {
        pasa(&c[1]).map_or_else(
            || c[0].to_owned(),
            |m| format!("{} 小时 {} 分钟", m / 60, m % 60),
        )
    });
    dice.into_owned()
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn no_se_ve_como_se_corrige() {
        for (dice, se_lee) in [
            (
                "Coco (2017) y Soul (2020), de Pixar, cálidas y bonitas, y Si se escucha el mar... mejor decir: Omoide no Marnie (2014), de Ghibli.",
                "Coco (2017) y Soul (2020), de Pixar, cálidas y bonitas, y Omoide no Marnie (2014), de Ghibli.",
            ),
            (
                "Te propongo Coco... mejor dicho: Soul, de 2020.",
                "Te propongo Soul, de 2020.",
            ),
            ("La hizo Hitchcock, digo, Lang.", "La hizo Lang."),
            ("Dura dos horas… perdón, hora y media.", "Hora y media."),
            ("Es de Murnau — quiero decir, de Lang.", "Es de Lang."),
            ("I can offer Coco... I mean, Soul.", "I can offer Soul."),
            // Las tres de las medidas, tal como salieron.
            (
                "Ejemplo: Casablanca Returns... mejor, \"Los Gorros Rojos\".",
                "Ejemplo: \"Los Gorros Rojos\".",
            ),
            (
                "Es de Cheers, y \"Moros y cristianos\"... bueno, mejor \"Better Call Saul\".",
                "Es de Cheers, y \"Better Call Saul\".",
            ),
            ("我推荐可可夜总会，不对，心灵奇旅。", "心灵奇旅。"),
        ] {
            assert_eq!(sin_corregirse(dice), se_lee, "{dice}");
        }
        for bien in [
            "Perdón, me he liado. ¿Cuál quieres?",
            "Como te digo, es corta.",
            "Mejor decirlo ya: no está.",
            "Quiero decir una cosa: es larga.",
            "Bueno... te propongo Coco.",
            "No sé... mejor la corta.",
            "No, espera a que acabe.",
            "你说得不对，它是1927年的。",
            "",
        ] {
            assert_eq!(sin_corregirse(bien), bien);
        }
    }

    /// Letra a letra, como llega: en ningún momento se ha enseñado lo equivocado.
    #[test]
    fn mientras_lo_escribe_tampoco_se_ve() {
        let dice = "Van dos, Soul (2020), y Si se escucha el mar... mejor decir: Marnie (2014). Dime cuál.";
        for (i, c) in dice.char_indices() {
            let hasta = cerrado(&dice[..i + c.len_utf8()]);
            let se_ve = sin_corregirse(hasta);
            assert!(
                !se_ve.contains("escucha") && !se_ve.contains("mejor"),
                "{se_ve}"
            );
        }
        assert_eq!(cerrado("Te propongo dos: Coco"), "Te propongo dos:");
        assert_eq!(cerrado("Coco"), "");
        assert_eq!(cerrado(&format!("{dice} ")), dice);
    }

    #[test]
    fn las_duraciones_se_escriben_igual() {
        for (dice, se_lee) in [
            (
                "Torrente 1h37, la de la bestia 103 minutos y Airbag 125 min.",
                "Torrente 1 h 37, la de la bestia 1 h 43 y Airbag 2 h 05.",
            ),
            ("Dura 1 hora y 5 minutos", "Dura 1 h 05"),
            ("Dura 1 h 37 min. Es corta.", "Dura 1 h 37. Es corta."),
            ("Dura 120 minutos", "Dura 2 h"),
            ("It runs 97 minutes", "It runs 1 h 37"),
            ("片长103分钟", "片长1 小时 43 分钟"),
        ] {
            assert_eq!(duraciones(dice), se_lee, "{dice}");
            assert_eq!(duraciones(se_lee), se_lee, "ya lo está");
        }
        for bien in [
            "Dura 45 minutos",
            "«60 minutos» es un programa",
            "a las 21h30",
            "2 h",
            "en 3 horas 200 personas",
            "Son 2 horas",
            "tengo 2 horas 5 pelis",
            "en 2 horas y 3 días",
            "Hace 1 hora la bajé",
        ] {
            assert_eq!(duraciones(bien), bien);
        }
    }
}
