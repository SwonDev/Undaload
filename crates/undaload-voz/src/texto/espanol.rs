//! Del español escrito a sílabas.

use super::frase::primera_frase;
use crate::{Frase, Leida, Pausa, Tono};

pub(crate) fn leer(texto: &str) -> Option<Frase> {
    primera_frase(texto, &CIFRAS, palabra)
}

const CIFRAS: [&str; 10] = [
    "cero", "uno", "dos", "tres", "cuatro", "cinco", "seis", "siete", "ocho", "nueve",
];

/// Las sílabas de una palabra en minúsculas, ya con sus sonidos.
pub(crate) fn palabra(palabra: &str) -> Vec<Leida> {
    let partes = self::silabas(palabra);
    let fuerte = acento(&partes);
    let cuantas = partes.len();
    let mut antes = None;
    let mut leidas = Vec::with_capacity(cuantas);
    for (i, parte) in partes.iter().enumerate() {
        let mut leida = sonidos(parte, antes);
        // «de», «la», «lo»: van sin acento, como al hablar.
        leida.fuerte =
            i == fuerte && (cuantas > 1 || parte.chars().count() > 2 || parte.chars().any(tildada));
        leidas.push(leida);
        antes = parte.chars().last();
    }
    leidas
}

fn es_vocal(c: char) -> bool {
    matches!(
        c,
        'a' | 'e' | 'i' | 'o' | 'u' | 'á' | 'é' | 'í' | 'ó' | 'ú' | 'ü'
    )
}

fn tildada(c: char) -> bool {
    matches!(c, 'á' | 'é' | 'í' | 'ó' | 'ú')
}

/// Las que no se juntan con otra igual de abierta.
fn abierta(c: char) -> bool {
    matches!(c, 'a' | 'e' | 'o' | 'á' | 'é' | 'ó' | 'í' | 'ú')
}

/// Las sílabas de una palabra en minúsculas.
///
/// Una sigla sin vocales («dvd») es una sola sílaba.
#[must_use]
pub fn silabas(palabra: &str) -> Vec<String> {
    // En los títulos de fuera, «ph» es efe.
    let mut letras: Vec<char> = palabra.replace("ph", "f").chars().collect();
    // La «y» suena a vocal al final («hoy», «muy», «y») y entre consonantes («cyber»).
    for i in 0..letras.len() {
        let sin_vocal = |c: Option<&char>| c.is_none_or(|&c| !es_vocal(c));
        if letras[i] == 'y' && sin_vocal(letras.get(i + 1)) && (i > 0 || letras.len() == 1) {
            letras[i] = 'i';
        }
    }
    // Dónde empieza el núcleo de cada una.
    let mut nucleos: Vec<(usize, usize)> = Vec::new();
    let mut i = 0;
    while i < letras.len() {
        // La «u» de «que» y de «gui» no se dice.
        let muda = letras[i] == 'u'
            && i > 0
            && matches!(letras[i - 1], 'q' | 'g')
            && letras
                .get(i + 1)
                .is_some_and(|c| matches!(c, 'e' | 'i' | 'é' | 'í'));
        if !es_vocal(letras[i]) || muda {
            i += 1;
            continue;
        }
        let empieza = i;
        while letras.get(i + 1).is_some_and(|&c| es_vocal(c))
            && !(abierta(letras[i]) && abierta(letras[i + 1]))
        {
            i += 1;
        }
        nucleos.push((empieza, i + 1));
        i += 1;
    }
    if nucleos.is_empty() {
        return if letras.is_empty() {
            Vec::new()
        } else {
            vec![letras.iter().collect()]
        };
    }
    let mut cortes = vec![0];
    for par in nucleos.windows(2) {
        let (antes, despues) = (par[0].1, par[1].0);
        cortes.push(despues - se_van(&letras[antes..despues]));
    }
    cortes.push(letras.len());
    cortes
        .windows(2)
        .map(|c| letras[c[0]..c[1]].iter().collect())
        .collect()
}

/// De las consonantes entre dos vocales, cuántas empiezan la sílaba siguiente.
fn se_van(entre: &[char]) -> usize {
    let n = entre.len();
    if n < 2 {
        return n;
    }
    // Con la «u» muda de «que» van dos letras para un solo sonido.
    if entre[n - 1] == 'u' {
        return 2;
    }
    let juntas = matches!(
        (entre[n - 2], entre[n - 1]),
        ('c', 'h')
            | ('l', 'l')
            | ('r', 'r')
            | ('p' | 'b' | 'c' | 'g' | 'f', 'l' | 'r')
            | ('t' | 'd', 'r')
    );
    if juntas { 2 } else { 1 }
}

/// Cuál lleva el acento: la de la tilde o la que dice la regla.
fn acento(partes: &[String]) -> usize {
    if let Some(i) = partes.iter().position(|p| p.chars().any(tildada)) {
        return i;
    }
    let llana = partes
        .last()
        .and_then(|p| p.chars().last())
        .is_some_and(|c| es_vocal(c) || matches!(c, 'n' | 's'));
    partes
        .len()
        .saturating_sub(if llana { 2 } else { 1 })
        .min(partes.len().saturating_sub(1))
}

/// De letras a sonidos. `antes` es la última letra de la sílaba anterior de la palabra, si la hay.
fn sonidos(silaba: &str, antes: Option<char>) -> Leida {
    let letras: Vec<char> = silaba.chars().collect();
    let muda = |i: usize| {
        letras[i] == 'u'
            && i > 0
            && matches!(letras[i - 1], 'q' | 'g')
            && letras.get(i + 1).is_some_and(|c| "eiéí".contains(*c))
    };
    let empieza = (0..letras.len()).find(|&i| es_vocal(letras[i]) && !muda(i));
    let Some(empieza) = empieza else {
        // Una sigla sin vocales se dice como su primera letra: «dvd», «de».
        let arranque = arranque(&letras[..letras.len().min(1)], Some('e'), antes);
        return Leida {
            arranque,
            abre: "e",
            nucleo: "e",
            cierra: "e",
            coda: "",
            tono: Tono::Libre,
            fuerte: false,
            despues: Pausa::Ninguna,
        };
    };
    let acaba = (empieza..letras.len())
        .find(|&i| !es_vocal(letras[i]))
        .unwrap_or(letras.len());
    let (abre, nucleo, cierra) = nucleo(&letras[empieza..acaba]);
    Leida {
        arranque: arranque(&letras[..empieza], Some(sin_tilde(letras[empieza])), antes),
        abre,
        nucleo,
        cierra,
        coda: coda(&letras[acaba..]),
        tono: Tono::Libre,
        fuerte: false,
        despues: Pausa::Ninguna,
    }
}

fn sin_tilde(c: char) -> char {
    match c {
        'á' => 'a',
        'é' => 'e',
        'í' => 'i',
        'ó' => 'o',
        'ú' | 'ü' => 'u',
        _ => c,
    }
}

fn nucleo(vocales: &[char]) -> (&'static str, &'static str, &'static str) {
    const SOLAS: [&str; 5] = ["a", "e", "i", "o", "u"];
    const DOBLES: [&str; 13] = [
        "ia", "ie", "io", "iu", "ua", "ue", "ui", "uo", "ai", "ei", "oi", "au", "eu",
    ];
    let una = |c: char| SOLAS.into_iter().find(|s| s.starts_with(c)).unwrap_or("e");
    let limpias: String = vocales.iter().map(|&c| sin_tilde(c)).collect();
    let (Some(primera), Some(ultima)) = (limpias.chars().next(), limpias.chars().last()) else {
        return ("e", "e", "e");
    };
    // De tres («buey») se oyen bien las dos primeras.
    let doble = DOBLES.into_iter().find(|d| limpias.starts_with(d));
    match doble {
        Some(d) => (una(primera), d, una(ultima)),
        None => (una(primera), una(primera), una(primera)),
    }
}

fn arranque(letras: &[char], sigue: Option<char>, antes: Option<char>) -> &'static str {
    const GRUPOS: [&str; 12] = [
        "tr", "pr", "br", "kr", "gr", "kl", "bl", "pl", "fr", "fl", "gl", "dr",
    ];
    let suave = sigue.is_some_and(|c| matches!(c, 'e' | 'i'));
    let texto: String = letras.iter().collect();
    match texto.as_str() {
        "" | "h" => return "",
        "ch" => return "ch",
        // En «ps» y «sh» manda la ese.
        "ll" | "y" => return "y",
        "qu" | "q" | "k" => return "k",
        "gu" | "gü" => return "g",
        "g" if suave => return "j",
        "c" if suave => return "s",
        "j" => return "j",
        "rr" => return "rr",
        // Fuerte al empezar la palabra y tras ene, ele y ese: «rosa», «enredo».
        "r" if antes.is_none_or(|c| matches!(c, 'n' | 'l' | 's')) => return "rr",
        "r" => return "r",
        _ => {}
    }
    let como_suena = texto.replace(['c', 'q'], "k").replace(['v', 'w'], "b");
    if let Some(grupo) = GRUPOS.into_iter().find(|g| como_suena.ends_with(g)) {
        return grupo;
    }
    match como_suena.chars().last() {
        Some('m') => "m",
        Some('n') => "n",
        Some('ñ') => "ñ",
        Some('l') => "l",
        Some('r') => "r",
        Some('p') => "p",
        Some('b') => "b",
        Some('f') => "f",
        Some('t') => "t",
        Some('d') => "d",
        Some('k') => "k",
        Some('g') => "g",
        Some('s' | 'z' | 'x' | 'ç') => "s",
        Some('h') if como_suena.ends_with("sh") => "ch",
        Some('h') => "j",
        _ => "",
    }
}

fn coda(letras: &[char]) -> &'static str {
    match letras.first() {
        Some('n' | 'm' | 'ñ') => "n",
        Some('s' | 'z' | 'x') => "s",
        Some('r') => "r",
        Some('l') => "l",
        // «Actor», «apto», «red»: la vocal se corta y ya.
        _ => "",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Final;

    #[test]
    fn parte_como_se_habla() {
        for (palabra, partes) in [
            ("hola", "ho-la"),
            ("encontrado", "en-con-tra-do"),
            ("quieres", "quie-res"),
            ("película", "pe-lí-cu-la"),
            ("busque", "bus-que"),
            ("leer", "le-er"),
            ("día", "dí-a"),
            ("ciudad", "ciu-dad"),
            ("chillar", "chi-llar"),
            ("muy", "mui"),
            ("dvd", "dvd"),
            ("instante", "ins-tan-te"),
        ] {
            assert_eq!(silabas(palabra).join("-"), partes, "{palabra}");
        }
    }

    #[test]
    fn el_acento_cae_donde_toca() {
        for (palabra, fuerte) in [
            ("hola", 0),
            ("terminar", 2),
            ("película", 1),
            ("descargas", 1),
            ("ya", 0),
        ] {
            assert_eq!(acento(&silabas(palabra)), fuerte, "{palabra}");
        }
    }

    #[test]
    fn cada_letra_suena_a_lo_suyo() {
        for (palabra, suena) in [
            ("tienes", "t-ie- n-e-s"),
            ("guitarra", "g-i- t-a- rr-a-"),
            ("pingüino", "p-i-n g-ui- n-o-"),
            ("enredo", "-e-n rr-e- d-o-"),
            ("quiero", "k-ie- r-o-"),
            ("gente", "j-e-n t-e-"),
            ("cine", "s-i- n-e-"),
            ("español", "-e-s p-a- ñ-o-l"),
            ("hablar", "-a- bl-a-r"),
            ("actriz", "-a- tr-i-s"),
            ("whisper", "j-i-s p-e-r"),
            ("dvd", "d-e-"),
            ("yo", "y-o-"),
            ("muy", "m-ui-"),
        ] {
            let frase = leer(palabra).expect("hay letras");
            let suenan: Vec<String> = frase
                .silabas
                .iter()
                .map(|s| format!("{}-{}-{}", s.arranque, s.nucleo, s.coda))
                .collect();
            assert_eq!(suenan.join(" "), suena, "{palabra}");
        }
    }

    #[test]
    fn solo_lee_la_primera_frase() {
        let frase = leer("¿Qué te apetece ver? Dime algo.").expect("hay letras");
        assert_eq!(frase.acaba, Final::Pregunta);
        assert_eq!(frase.silabas.len(), 7);
        assert_eq!(
            leer("Ya, listo").expect("hay letras").silabas[0].despues,
            Pausa::Coma
        );
        assert!(leer("… ¡!").is_none());
        assert_eq!(
            leer("Es peli.mkv, vale").expect("hay letras").acaba,
            Final::Cuenta
        );
    }
}
