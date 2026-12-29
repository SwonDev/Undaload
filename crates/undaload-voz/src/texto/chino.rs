//! Del pinyin a sílabas. Los caracteres los pasa a pinyin quien llama.

use super::espanol;
use super::frase::{primera_frase, repartir};
use crate::{Frase, Leida, Pausa, Tono};

const CIFRAS: [&str; 10] = [
    "líng", "yī", "èr", "sān", "sì", "wǔ", "liù", "qī", "bā", "jiǔ",
];

pub(crate) fn leer(pinyin: &str) -> Option<Frase> {
    let mut frase = primera_frase(pinyin, &CIFRAS, palabra)?;
    for i in 1..frase.silabas.len() {
        // Dos terceros tonos seguidos: el primero se dice como segundo.
        if frase.silabas[i].tono == Tono::Bajo && frase.silabas[i - 1].tono == Tono::Bajo {
            frase.silabas[i - 1].tono = Tono::Sube;
        }
    }
    Some(frase)
}

/// Dónde acaba en lo escrito cada una de las sílabas leídas: un carácter, una; lo que no es chino, las que tenga.
pub(crate) fn donde_acaban(texto: &str, cuantas: usize) -> Vec<usize> {
    let mut hasta: Vec<usize> = Vec::with_capacity(cuantas);
    let mut signos = texto.char_indices().peekable();
    while let Some((i, c)) = signos.next() {
        let mut sigue = i + c.len_utf8();
        if c.is_ascii_alphabetic() {
            while let Some((j, l)) = signos.next_if(|(_, l)| l.is_ascii_alphabetic()) {
                sigue = j + l.len_utf8();
            }
            let suyas = palabra(&texto[i..sigue].to_lowercase()).len();
            hasta.extend(repartir(&texto[i..sigue], suyas).map(|n| i + n));
        } else if c.is_alphanumeric() {
            hasta.push(sigue);
        } else if !c.is_whitespace()
            && hasta.len() <= cuantas
            && let Some(ultima) = hasta.last_mut().filter(|h| **h == i)
        {
            *ultima = sigue;
        }
    }
    // Si la cuenta no cuadra, lo que falte sale con lo último.
    hasta.resize(cuantas, texto.len());
    hasta
}

/// Primero los de dos letras: «zh» antes que «z».
const INICIALES: [&str; 21] = [
    "zh", "ch", "sh", "b", "p", "m", "f", "d", "t", "n", "l", "g", "k", "h", "j", "q", "x", "r",
    "z", "c", "s",
];

/// Cómo se escribe cada final, cómo se llama en el banco y con qué vocal se junta.
const FINALES: [(&str, &str, &str); 37] = [
    ("a", "a", "a"),
    ("o", "uo", "u"),
    ("e", "e", "a"),
    ("i", "i", "i"),
    ("u", "u", "u"),
    ("v", "v", "v"),
    ("ai", "ai", "a"),
    ("ei", "ei", "a"),
    ("ao", "ao", "a"),
    ("ou", "ou", "u"),
    ("an", "an", "a"),
    ("en", "en", "a"),
    ("ang", "ang", "a"),
    ("eng", "en", "a"),
    ("ong", "ong", "u"),
    ("er", "er", "a"),
    ("ia", "ia", "i"),
    ("ie", "ie", "i"),
    ("iao", "iao", "i"),
    ("iu", "iu", "i"),
    ("ian", "ian", "i"),
    ("in", "in", "i"),
    ("iang", "iang", "i"),
    ("ing", "ing", "i"),
    ("iong", "iong", "i"),
    ("ua", "ua", "u"),
    ("uo", "uo", "u"),
    ("uai", "uai", "u"),
    ("ui", "ui", "u"),
    ("uan", "uan", "u"),
    ("un", "un", "u"),
    ("uang", "uang", "u"),
    ("ve", "ve", "v"),
    ("van", "van", "v"),
    ("vn", "vn", "v"),
    ("ih", "ih", "ih"),
    ("iz", "iz", "iz"),
];

fn palabra(texto: &str) -> Vec<Leida> {
    let (limpio, tonos) = sin_tildes(texto);
    let mut leidas = Vec::new();
    let mut desde = 0;
    while desde < limpio.len() {
        // La sílaba más larga que se entienda: «xian» antes que «xi».
        let larga = (desde + 1..=limpio.len().min(desde + 6))
            .rev()
            .filter(|&h| limpio.is_char_boundary(h))
            .find_map(|h| una(&limpio[desde..h]).map(|s| (h, s)));
        let Some((hasta, mut leida)) = larga else {
            // No es pinyin: un título de fuera. Se lee como se escribe.
            return espanol::palabra(texto).into_iter().map(prestada).collect();
        };
        leida.tono = tonos[desde..hasta]
            .iter()
            .copied()
            .find(|&t| t != Tono::Suelto)
            .unwrap_or(Tono::Suelto);
        leida.fuerte = leida.tono != Tono::Suelto;
        leidas.push(leida);
        desde = hasta;
    }
    leidas
}

/// Quita las tildes y apunta qué tono da cada letra.
fn sin_tildes(texto: &str) -> (String, Vec<Tono>) {
    const TILDES: [(&str, char); 6] = [
        ("āáǎà", 'a'),
        ("ēéěè", 'e'),
        ("īíǐì", 'i'),
        ("ōóǒò", 'o'),
        ("ūúǔù", 'u'),
        ("ǖǘǚǜ", 'v'),
    ];
    const TONOS: [Tono; 4] = [Tono::Alto, Tono::Sube, Tono::Bajo, Tono::Cae];
    let mut limpio = String::new();
    let mut tonos = Vec::new();
    for c in texto.chars().filter(|c| c.is_alphabetic()) {
        let con = TILDES
            .iter()
            .find_map(|(t, letra)| t.chars().position(|x| x == c).map(|n| (*letra, TONOS[n])));
        let (letra, tono) = con.unwrap_or((if c == 'ü' { 'v' } else { c }, Tono::Suelto));
        limpio.push(letra);
        // Uno por byte, para que casen con los cortes del texto.
        tonos.extend(std::iter::repeat_n(tono, letra.len_utf8()));
    }
    (limpio, tonos)
}

fn una(silaba: &str) -> Option<Leida> {
    let inicial = INICIALES
        .into_iter()
        .find(|i| silaba.starts_with(i))
        .unwrap_or("");
    let resto = &silaba[inicial.len()..];
    let final_ = match (inicial, resto) {
        // La «y» y la «w» solo dicen que no hay consonante.
        ("", "yi") => "i",
        ("", "yin") => "in",
        ("", "ying") => "ing",
        ("", "you") => "iu",
        ("", "yu") => "v",
        ("", "yue") => "ve",
        ("", "yuan") => "van",
        ("", "yun") => "vn",
        ("", "ye") => "ie",
        ("", "yong") => "iong",
        ("", "wu") => "u",
        ("", "wei") => "ui",
        ("", "wen" | "weng") => "un",
        ("", "ya") => "ia",
        ("", "yao") => "iao",
        ("", "yan") => "ian",
        ("", "yang") => "iang",
        ("", "wa") => "ua",
        ("", "wo") => "uo",
        ("", "wai") => "uai",
        ("", "wan") => "uan",
        ("", "wang") => "uang",
        ("j" | "q" | "x", "u") => "v",
        ("j" | "q" | "x", "ue") => "ve",
        ("j" | "q" | "x", "uan") => "van",
        ("j" | "q" | "x", "un") => "vn",
        ("zh" | "ch" | "sh" | "r", "i") => "ih",
        ("z" | "c" | "s", "i") => "iz",
        // Solas no van con consonante.
        ("", "i" | "u" | "v") => return None,
        (_, otro) => otro,
    };
    let (_, nucleo, abre) = FINALES
        .into_iter()
        .find(|(escrito, _, _)| *escrito == final_)?;
    Some(Leida {
        arranque: inicial,
        abre,
        nucleo,
        cierra: nucleo,
        coda: "",
        tono: Tono::Suelto,
        fuerte: false,
        despues: Pausa::Ninguna,
    })
}

/// Una sílaba leída a la española, con los sonidos que hay en el banco chino.
fn prestada(s: Leida) -> Leida {
    let arranque = match s.arranque {
        "tr" | "dr" => "t",
        "pr" | "pl" => "p",
        "br" | "bl" => "b",
        "kr" | "kl" => "k",
        "gr" | "gl" => "g",
        "fr" | "fl" => "f",
        "ñ" => "n",
        "rr" | "r" => "l",
        "y" => "",
        "j" => "h",
        otro => otro,
    };
    let (nucleo, abre) = match s.nucleo {
        "o" | "oi" => ("ou", "u"),
        "au" => ("ao", "a"),
        "eu" => ("ou", "u"),
        "io" => ("iong", "i"),
        "ue" => ("ui", "u"),
        // El chino no tiene «e» suelta como la nuestra: la que más se acerca es «ei».
        "e" => ("ei", "a"),
        otro => (otro, s.abre),
    };
    let tono = if s.fuerte { Tono::Cae } else { Tono::Alto };
    Leida {
        arranque,
        abre,
        nucleo,
        cierra: nucleo,
        coda: if s.coda == "n" { "n" } else { "" },
        tono,
        ..s
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Final;

    fn suena(texto: &str) -> String {
        let frase = leer(texto).expect("hay letras");
        frase
            .silabas
            .iter()
            .map(|s| format!("{}{}{}", s.arranque, s.nucleo, s.tono as u8))
            .collect::<Vec<_>>()
            .join(" ")
    }

    #[test]
    fn cada_silaba_con_su_tono() {
        assert_eq!(
            suena("nǐ hǎo， jīn tiān xiǎng kàn shén me？"),
            "ni2 hao3 jin1 tian1 xiang3 kan4 shen2 me5"
        );
        assert_eq!(
            suena("yuán yuè qù zhī zì wǒ yǒu"),
            "van2 ve4 qv4 zhih1 ziz4 uo2 iu3"
        );
        assert_eq!(suena("xiàzài 3 běn"), "xia4 zai4 san1 ben3");
    }

    #[test]
    fn acaba_en_los_signos_chinos() {
        assert_eq!(
            leer("yào wǒ jì xù zhǎo ma？ hǎo")
                .expect("hay letras")
                .acaba,
            Final::Pregunta
        );
        assert_eq!(leer("zhǎo dào le。").expect("hay letras").silabas.len(), 3);
    }

    #[test]
    fn un_titulo_de_fuera_se_lee_igual() {
        assert_eq!(leer("Undaload").expect("hay letras").silabas.len(), 4);
    }
}
