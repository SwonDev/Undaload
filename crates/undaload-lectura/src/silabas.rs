//! Por dónde se parte una palabra al final de una línea. En español las reglas son claras y no hace falta
//! ningún diccionario; en otros idiomas no se parte.

/// Letras que quedan como poco a cada lado del guion.
const MENOS: usize = 2;
/// Una palabra más corta no se parte.
const CORTA: usize = 5;

/// ¿Se sabe partir ese idioma?
#[must_use]
pub fn se_parte(idioma: Option<&str>) -> bool {
    idioma.is_some_and(|i| {
        let i = i.to_ascii_lowercase();
        i == "es" || i.starts_with("es-") || i.starts_with("es_") || i == "spa"
    })
}

fn fuerte(c: char) -> bool {
    matches!(c, 'a' | 'e' | 'o' | 'á' | 'é' | 'ó' | 'í' | 'ú')
}

fn debil(c: char) -> bool {
    matches!(c, 'i' | 'u' | 'ü')
}

fn vocal(c: char) -> bool {
    fuerte(c) || debil(c)
}

/// Dos consonantes que van siempre en la misma sílaba.
fn juntas(a: char, b: char) -> bool {
    match b {
        'l' => matches!(a, 'b' | 'c' | 'f' | 'g' | 'p' | 'l'),
        'r' => matches!(a, 'b' | 'c' | 'd' | 'f' | 'g' | 'p' | 't' | 'r'),
        'h' => a == 'c',
        _ => false,
    }
}

/// Los bytes de `palabra` delante de los que puede ir un guion. Solo letras: con una cifra, un apóstrofo o
/// una letra de otro idioma no se parte.
pub fn cortes(palabra: &str, donde: &mut Vec<usize>) {
    donde.clear();
    let letras: Vec<(usize, char)> = palabra
        .char_indices()
        .map(|(i, c)| (i, c.to_lowercase().next().unwrap_or(c)))
        .collect();
    let n = letras.len();
    let suya =
        |c: char| c.is_ascii_lowercase() || matches!(c, 'á' | 'é' | 'í' | 'ó' | 'ú' | 'ü' | 'ñ');
    if n < CORTA || !letras.iter().all(|(_, c)| suya(*c)) {
        return;
    }
    // Todo en mayúsculas es una sigla.
    if palabra.chars().nth(1).is_some_and(char::is_uppercase) {
        return;
    }
    // La «u» de «que», «gui» no suena, y la «y» final hace de vocal.
    let es_vocal = |i: usize| {
        let c = letras[i].1;
        if c == 'u' && i > 0 && i + 1 < n && matches!(letras[i + 1].1, 'e' | 'i' | 'é' | 'í') {
            return !matches!(letras[i - 1].1, 'q' | 'g');
        }
        vocal(c) || (c == 'y' && i + 1 == n)
    };
    let mut corta = |i: usize| {
        // Una vocal sola no se queda al borde, aunque sea sílaba.
        if i >= MENOS && n - i >= MENOS {
            donde.push(letras[i].0);
        }
    };
    let mut i = 0;
    while i < n {
        if !es_vocal(i) {
            i += 1;
            continue;
        }
        // Las consonantes que hay hasta la vocal siguiente. Dos vocales seguidas no se separan nunca,
        // aunque sean hiato: así lo pide la Ortografía.
        let mut j = i + 1;
        while j < n && !es_vocal(j) {
            j += 1;
        }
        if j == n {
            break;
        }
        // La «u» muda va con su consonante.
        let muda = |k: usize| letras[k].1 == 'u' && !es_vocal(k);
        let fin = if j > i + 1 && muda(j - 1) { j - 1 } else { j };
        match fin - (i + 1) {
            0 => {}
            1 => corta(i + 1),
            _ => {
                let (a, b) = (letras[fin - 2].1, letras[fin - 1].1);
                corta(if juntas(a, b) { fin - 2 } else { fin - 1 });
            }
        }
        i = j;
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn partida(palabra: &str) -> String {
        let mut donde = Vec::new();
        cortes(palabra, &mut donde);
        let mut sale = String::new();
        let mut desde = 0;
        for c in donde {
            sale.push_str(&palabra[desde..c]);
            sale.push('-');
            desde = c;
        }
        sale + &palabra[desde..]
    }

    #[test]
    fn se_parte_como_manda_la_ortografia() {
        for bien in [
            "ca-ba-lle-ro",
            "co-rre-dor",
            "que-bran-tos",
            "len-te-jas",
            "cons-truc-ción",
            "ins-tan-te",
            "abs-trac-to",
            "gue-rra",
            "pin-güi-no",
            "aé-reo",
            "mu-cha-cho",
            "at-le-ta",
            "obs-tá-cu-lo",
            "Que-ri-do",
            "es-tre-lla",
            "rey",
            "OTAN",
            "ac-ción",
            "san-grien-to",
            "ex-tran-je-ro",
            "ama-ne-cer",
        ] {
            let palabra = bien.replace('-', "");
            assert_eq!(partida(&palabra), bien);
        }
        assert_eq!(partida("straße"), "straße");
        assert_eq!(partida("a1b2c3d4"), "a1b2c3d4");
        assert!(se_parte(Some("es-ES")) && !se_parte(Some("en")) && !se_parte(None));
    }
}
