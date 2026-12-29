//! Del inglés escrito a sílabas. No es un diccionario: unas reglas y las palabras corrientes que se las saltan. Para
//! un parloteo basta con que la vocal y el arranque sean los que se esperan.

use super::frase::primera_frase;
use crate::{Frase, Leida, Pausa, Tono};

const CIFRAS: [&str; 10] = [
    "zero", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine",
];

pub(crate) fn leer(texto: &str) -> Option<Frase> {
    primera_frase(texto, &CIFRAS, palabra)
}

/// Los sonidos del banco inglés. Vocales: `iy` see, `ih` it, `eh` bed, `ae` cat, `aa` hot, `ah` up, `ao` law,
/// `uw` too, `ey` day, `ay` my, `ow` go, `aw` now, `oy` boy, `er` her, `ar` car.
const VOCALES: [&str; 15] = [
    "iy", "ih", "eh", "ae", "aa", "ah", "ao", "uw", "ey", "ay", "ow", "aw", "oy", "er", "ar",
];
const CONSONANTES: [&str; 21] = [
    "sh", "ch", "jh", "th", "m", "n", "l", "p", "b", "t", "d", "k", "g", "f", "v", "s", "z", "h",
    "w", "r", "y",
];

/// Las que no siguen las reglas, con sus sonidos separados por espacios.
const RARAS: &[(&str, &str)] = &[
    ("a", "ah"),
    ("again", "ah g eh n"),
    ("all", "ao l"),
    ("already", "ao l r eh d iy"),
    ("another", "ah n ah th er"),
    ("any", "eh n iy"),
    ("anything", "eh n iy th ih n"),
    ("are", "ar"),
    ("away", "ah w ey"),
    ("been", "b ih n"),
    ("both", "b ow th"),
    ("can't", "k ae n t"),
    ("come", "k ah m"),
    ("could", "k uw d"),
    ("do", "d uw"),
    ("does", "d ah z"),
    ("don't", "d ow n t"),
    ("done", "d ah n"),
    ("english", "ih n g l ih sh"),
    ("every", "eh v r iy"),
    ("find", "f ay n d"),
    ("folder", "f ow l d er"),
    ("four", "f ao r"),
    ("friend", "f r eh n d"),
    ("from", "f r ah m"),
    ("get", "g eh t"),
    ("gets", "g eh t s"),
    ("give", "g ih v"),
    ("gone", "g ao n"),
    ("good", "g uw d"),
    ("halfway", "h ae f w ey"),
    ("have", "h ae v"),
    ("here", "h iy r"),
    ("i", "ay"),
    ("i'm", "ay m"),
    ("into", "ih n t uw"),
    ("is", "ih z"),
    ("kind", "k ay n d"),
    ("live", "l ih v"),
    ("love", "l ah v"),
    ("many", "m eh n iy"),
    ("most", "m ow s t"),
    ("movie", "m uw v iy"),
    ("movies", "m uw v iy z"),
    ("nothing", "n ah th ih n"),
    ("of", "ah v"),
    ("off", "ao f"),
    ("old", "ow l d"),
    ("one", "w ah n"),
    ("only", "ow n l iy"),
    ("other", "ah th er"),
    ("people", "p iy p ah l"),
    ("put", "p uw t"),
    ("ready", "r eh d iy"),
    ("said", "s eh d"),
    ("search", "s er ch"),
    ("series", "s iy r iy z"),
    ("some", "s ah m"),
    ("something", "s ah m th ih n"),
    ("the", "th ah"),
    ("their", "th eh r"),
    ("there", "th eh r"),
    ("they", "th ey"),
    ("to", "t uw"),
    ("today", "t uw d ey"),
    ("two", "t uw"),
    ("was", "w ah z"),
    ("watch", "w aa ch"),
    ("were", "w er"),
    ("what", "w ah t"),
    ("where", "w eh r"),
    ("who", "h uw"),
    ("words", "w er d z"),
    ("work", "w er k"),
    ("would", "w uw d"),
    ("you", "y uw"),
    ("your", "y ao r"),
    ("yours", "y ao r z"),
];

/// De letras a sonidos, de más largo a más corto. Lo que lleva `$` solo vale al acabar la palabra.
const REGLAS: &[(&str, &str)] = &[
    ("eigh", "ey"),
    ("ough", "ow"),
    ("tion", "sh ah n"),
    ("sion", "sh ah n"),
    ("ture$", "ch er"),
    ("igh", "ay"),
    ("tch", "ch"),
    ("dge", "jh"),
    ("ear", "iy r"),
    ("air", "eh r"),
    ("are$", "eh r"),
    ("ore", "ao r"),
    ("our", "aw r"),
    ("ing", "ih n"),
    ("all", "ao l"),
    ("ch", "ch"),
    ("sh", "sh"),
    ("th", "th"),
    ("ph", "f"),
    ("wh", "w"),
    ("ck", "k"),
    ("ng", "n"),
    ("qu", "k w"),
    ("kn", "n"),
    ("wr", "r"),
    ("gh", ""),
    ("ee", "iy"),
    ("ea", "iy"),
    ("oo", "uw"),
    ("ou", "aw"),
    ("ow$", "ow"),
    ("ow", "aw"),
    ("oi", "oy"),
    ("oy", "oy"),
    ("ai", "ey"),
    ("ay", "ey"),
    ("ey", "iy"),
    ("au", "ao"),
    ("aw", "ao"),
    ("oa", "ow"),
    ("ie", "iy"),
    ("ew", "uw"),
    ("ue", "uw"),
    ("ui", "uw"),
    ("ar", "ar"),
    ("or", "ao r"),
    ("er", "er"),
    ("ir", "er"),
    ("ur", "er"),
    ("le$", "ah l"),
    ("ed$", "d"),
    ("es$", "z"),
];

fn palabra(texto: &str) -> Vec<Leida> {
    let texto = texto.replace('’', "'");
    let sonidos = match RARAS.iter().find(|(p, _)| *p == texto) {
        Some((_, s)) => s.split(' ').filter_map(nombre).collect(),
        None => por_reglas(&texto),
    };
    partir(&sonidos, &texto)
}

/// El nombre fijo de un sonido.
fn nombre(s: &str) -> Option<&'static str> {
    VOCALES.into_iter().chain(CONSONANTES).find(|n| *n == s)
}

fn es_vocal(c: char) -> bool {
    matches!(c, 'a' | 'e' | 'i' | 'o' | 'u')
}

fn por_reglas(texto: &str) -> Vec<&'static str> {
    let letras: Vec<char> = texto.chars().filter(char::is_ascii_alphabetic).collect();
    let limpio: String = letras.iter().collect();
    let mut sonidos: Vec<&'static str> = Vec::new();
    let mut i = 0;
    while i < letras.len() {
        let queda = &limpio[i..];
        let regla = REGLAS
            .iter()
            .find(|(letras, _)| match letras.strip_suffix('$') {
                Some(final_) => queda == final_ && i > 0,
                None => queda.starts_with(letras),
            });
        if let Some((letras, suena)) = regla {
            sonidos.extend(suena.split(' ').filter_map(nombre));
            i += letras.trim_end_matches('$').len();
            continue;
        }
        let (c, sigue) = (letras[i], letras.get(i + 1).copied());
        let ultima = sigue.is_none();
        let suave = sigue.is_some_and(|s| matches!(s, 'e' | 'i' | 'y'));
        // «name», «time», «note»: la «e» muda del final alarga la de antes.
        let larga =
            sigue.is_some_and(|s| !es_vocal(s)) && i + 3 == letras.len() && letras[i + 2] == 'e';
        let hay_vocal = sonidos.iter().any(|s| VOCALES.contains(s));
        let suena = match c {
            'a' if larga => "ey",
            'a' if ultima => "ah",
            'a' => "ae",
            'e' if ultima && hay_vocal => "",
            'e' if ultima || larga => "iy",
            'e' => "eh",
            'i' if larga || ultima => "ay",
            'i' => "ih",
            'o' if larga || ultima => "ow",
            'o' => "aa",
            'u' if larga || ultima => "uw",
            'u' => "ah",
            'y' if i == 0 => "y",
            'y' if ultima && !hay_vocal => "ay",
            'y' => "iy",
            'c' if suave => "s",
            'c' | 'q' => "k",
            'g' if suave => "jh",
            'j' => "jh",
            'x' => "k",
            _ => CONSONANTES
                .into_iter()
                .find(|n| n.len() == 1 && n.starts_with(c))
                .unwrap_or(""),
        };
        if !suena.is_empty() && sonidos.last() != Some(&suena) {
            sonidos.push(suena);
        }
        if c == 'x' {
            sonidos.push("s");
        }
        i += 1;
    }
    sonidos
}

/// Las consonantes que pueden ir juntas delante de una vocal, con el nombre que lleva el grupo en el banco.
const GRUPOS: [(&str, &str, &str); 27] = [
    ("p", "l", "p+l"),
    ("b", "l", "b+l"),
    ("k", "l", "k+l"),
    ("g", "l", "g+l"),
    ("f", "l", "f+l"),
    ("s", "l", "s+l"),
    ("p", "r", "p+r"),
    ("b", "r", "b+r"),
    ("t", "r", "t+r"),
    ("d", "r", "d+r"),
    ("k", "r", "k+r"),
    ("g", "r", "g+r"),
    ("f", "r", "f+r"),
    ("th", "r", "th+r"),
    ("sh", "r", "sh+r"),
    ("s", "p", "s+p"),
    ("s", "t", "s+t"),
    ("s", "k", "s+k"),
    ("s", "m", "s+m"),
    ("s", "n", "s+n"),
    ("s", "w", "s+w"),
    ("t", "w", "t+w"),
    ("k", "w", "k+w"),
    ("d", "w", "d+w"),
    ("h", "y", "h+y"),
    ("f", "y", "f+y"),
    ("m", "y", "m+y"),
];

fn partir(sonidos: &[&'static str], texto: &str) -> Vec<Leida> {
    let nucleos: Vec<usize> = (0..sonidos.len())
        .filter(|&i| VOCALES.contains(&sonidos[i]))
        .collect();
    let cuantas = nucleos.len();
    // Casi todas llevan el acento delante, salvo las que empiezan por un prefijo.
    let prefijo = ["re", "de", "un", "in", "be", "con", "ex", "dis", "a"]
        .iter()
        .any(|p| texto.starts_with(p));
    let fuerte = usize::from(cuantas > 1 && prefijo && texto.len() > 5);
    let mut leidas = Vec::with_capacity(cuantas);
    let mut desde = 0;
    for (n, &i) in nucleos.iter().enumerate() {
        let antes = &sonidos[desde..i];
        let grupo = match antes {
            [.., a, b] => GRUPOS
                .iter()
                .find(|(x, y, _)| x == a && y == b)
                .map(|g| g.2),
            _ => None,
        };
        let arranque = grupo.or_else(|| antes.last().copied()).unwrap_or("");
        let hasta = nucleos.get(n + 1).copied().unwrap_or(sonidos.len());
        let despues = &sonidos[i + 1..hasta];
        // Las que se quedan en esta: todas al final de la palabra y, en medio, las que no empiezan la siguiente.
        let se_van = match despues {
            _ if n + 1 == cuantas => 0,
            [.., a, b] if GRUPOS.iter().any(|(x, y, _)| x == a && y == b) => 2,
            [] => 0,
            _ => 1,
        };
        let quedan = &despues[..despues.len() - se_van];
        desde = hasta - se_van;
        // De los golpes («cat», «stop») no queda más que el corte.
        let coda = ["s", "z", "sh", "ch", "n", "m", "l", "r", "f", "v", "th"]
            .into_iter()
            .find(|c| quedan.contains(c))
            .unwrap_or("");
        let nucleo = sonidos[i];
        leidas.push(Leida {
            arranque,
            abre: match nucleo {
                "iy" | "ih" | "ey" | "eh" => "iy",
                "ow" | "uw" | "ao" | "oy" | "er" => "ow",
                _ => "aa",
            },
            nucleo,
            cierra: nucleo,
            coda,
            tono: Tono::Libre,
            fuerte: n == fuerte && (cuantas > 1 || texto.len() > 3),
            despues: Pausa::Ninguna,
        });
    }
    leidas
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn suena_a_lo_que_se_lee() {
        for (texto, suena) in [
            ("finished", "f-ih- n-ih-sh"),
            ("downloading", "d-aw-n l-ow- d-ih-n"),
            ("train", "t+r-ey-n"),
            ("name", "n-ey-m"),
            ("stopped", "s+t-aa-"),
            ("looking", "l-uw- k-ih-n"),
            ("three", "th+r-iy-"),
            ("quick", "k+w-ih-"),
            ("can't", "k-ae-n"),
        ] {
            let suenan: Vec<String> = palabra(texto)
                .iter()
                .map(|s| format!("{}-{}-{}", s.arranque, s.nucleo, s.coda))
                .collect();
            assert_eq!(suenan.join(" "), suena, "{texto}");
        }
    }
}
