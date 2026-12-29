//! Texto que llega de fuera: las entidades HTML que algunas fuentes dejan en sus títulos y las
//! órdenes de dirección con las que un nombre no se lee como es.

use std::borrow::Cow;

pub use undaload_sistema::letras::{cambia_el_sentido, fuerza_el_sentido, no_ocupa};

/// Entidades con nombre que se ven en títulos.
const CON_NOMBRE: [(&str, char); 47] = [
    ("ordf", 'ª'),
    ("ordm", 'º'),
    ("amp", '&'),
    ("quot", '"'),
    ("apos", '\''),
    ("lt", '<'),
    ("gt", '>'),
    ("nbsp", ' '),
    ("ndash", '–'),
    ("mdash", '—'),
    ("hellip", '…'),
    ("lsquo", '‘'),
    ("rsquo", '’'),
    ("ldquo", '“'),
    ("rdquo", '”'),
    ("laquo", '«'),
    ("raquo", '»'),
    ("middot", '·'),
    ("bull", '•'),
    ("times", '×'),
    ("deg", '°'),
    ("copy", '©'),
    ("reg", '®'),
    ("trade", '™'),
    ("euro", '€'),
    ("iexcl", '¡'),
    ("iquest", '¿'),
    ("aacute", 'á'),
    ("eacute", 'é'),
    ("iacute", 'í'),
    ("oacute", 'ó'),
    ("uacute", 'ú'),
    ("Aacute", 'Á'),
    ("Eacute", 'É'),
    ("Iacute", 'Í'),
    ("Oacute", 'Ó'),
    ("Uacute", 'Ú'),
    ("ntilde", 'ñ'),
    ("Ntilde", 'Ñ'),
    ("uuml", 'ü'),
    ("ouml", 'ö'),
    ("auml", 'ä'),
    ("agrave", 'à'),
    ("egrave", 'è'),
    ("ccedil", 'ç'),
    ("szlig", 'ß'),
    ("oslash", 'ø'),
];

/// Resuelve las entidades (`&ndash;`, `&#8220;`, `&#x27;`…); las que no reconoce se quedan como
/// están. Dos pasadas como mucho, porque hay feeds que las escapan dos veces (`&amp;ndash;`).
#[must_use]
pub fn desescapar(texto: &str) -> Cow<'_, str> {
    let Cow::Owned(una) = pasada(texto) else {
        return Cow::Borrowed(texto);
    };
    Cow::Owned(match pasada(&una) {
        Cow::Owned(dos) => dos,
        Cow::Borrowed(_) => una,
    })
}

fn pasada(texto: &str) -> Cow<'_, str> {
    if !texto.contains('&') {
        return Cow::Borrowed(texto);
    }
    let mut salida = String::with_capacity(texto.len());
    let (mut resto, mut cambios) = (texto, false);
    while let Some(i) = resto.find('&') {
        salida.push_str(&resto[..i]);
        resto = &resto[i + 1..];
        // La entidad es corta: un `;` lejano es del texto, no suyo.
        let fin = resto.bytes().take(10).position(|b| b == b';');
        match fin.and_then(|f| Some((f, caracter(&resto[..f])?))) {
            Some((f, c)) => {
                salida.push(c);
                resto = &resto[f + 1..];
                cambios = true;
            }
            None => salida.push('&'),
        }
    }
    salida.push_str(resto);
    if cambios {
        Cow::Owned(salida)
    } else {
        Cow::Borrowed(texto)
    }
}

fn caracter(entidad: &str) -> Option<char> {
    let Some(numero) = entidad.strip_prefix('#') else {
        return CON_NOMBRE
            .iter()
            .find(|(n, _)| *n == entidad)
            .map(|(_, c)| *c);
    };
    let n = match numero.strip_prefix(['x', 'X']) {
        Some(hex) => u32::from_str_radix(hex, 16),
        None => numero.parse(),
    };
    char::from_u32(n.ok()?).filter(|c| !c.is_control())
}

/// «El SeÃ±or» es «El Señor» leído con el alfabeto que no era, y «Tã¡Ctica» es «Táctica» si después alguien puso las
/// mayúsculas a su manera. Se arregla letra a letra; lo que ya se leía bien se queda.
#[must_use]
pub fn bien_leido(texto: &str) -> Cow<'_, str> {
    if !texto.contains(['Ã', 'Â', 'ã', 'â']) || texto.chars().any(|c| de_windows(c).is_none()) {
        return Cow::Borrowed(texto);
    }
    let letras: Vec<char> = texto.chars().collect();
    let mut sale = String::with_capacity(texto.len());
    let mut i = 0;
    while let Some(&c) = letras.get(i) {
        let Some((leida, cuantas)) = mal_leida(&letras[i..]) else {
            sale.push(c);
            i += 1;
            continue;
        };
        sale.push(leida);
        i += cuantas;
        // La que va detrás parecía empezar una palabra.
        if c.is_lowercase()
            && let Some(sigue) = letras.get(i).filter(|s| s.is_uppercase())
            && !letras.get(i + 1).is_some_and(|s| s.is_uppercase())
        {
            sale.extend(sigue.to_lowercase());
            i += 1;
        }
    }
    if sale == texto {
        Cow::Borrowed(texto)
    } else {
        Cow::Owned(sale)
    }
}

/// La letra que hay de verdad en las dos o tres primeras, si son una leída a trozos.
fn mal_leida(letras: &[char]) -> Option<(char, usize)> {
    let detras = |i: usize| {
        let byte = de_windows(*letras.get(i)?)?;
        (0x80..=0xbf).contains(&byte).then_some(byte)
    };
    let primera = *letras.first()?;
    // Unas comillas tipográficas: «â€™».
    if primera == 'â'
        && letras.get(1) == Some(&'€')
        && let Some(ultima) = detras(2)
    {
        let c = char::from_u32(0x2000 | u32::from(ultima & 0x3f))?;
        return (!c.is_control() && !cambia_el_sentido(c)).then_some((c, 3));
    }
    let base = match primera {
        'Ã' | 'ã' => 0xc0,
        'Â' | 'â' => 0x80,
        _ => return None,
    };
    // «Manhã» puede ir delante de un signo; en mayúsculas y pegada a uno de estos, no es de ningún idioma.
    let segunda = *letras.get(1)?;
    let de_un_texto = segunda.is_whitespace()
        || matches!(segunda, '«' | '»' | '·')
        || !(('\u{a0}'..='\u{bf}').contains(&segunda));
    if primera.is_lowercase() && de_un_texto {
        return None;
    }
    let c = char::from_u32(base | u32::from(detras(1)? & 0x3f))?;
    (!c.is_control()).then_some((c, 2))
}

/// El byte de una letra en el alfabeto de Windows, que es como se leyó mal.
fn de_windows(c: char) -> Option<u8> {
    const DE_80_A_9F: [char; 32] = [
        '€', '\u{81}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{8d}', 'Ž',
        '\u{8f}', '\u{90}', '‘', '’', '“', '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ', '\u{9d}',
        'ž', 'Ÿ',
    ];
    let suya = DE_80_A_9F.iter().position(|w| *w == c);
    suya.and_then(|i| u8::try_from(0x80 + i).ok())
        .or_else(|| u8::try_from(u32::from(c)).ok())
}

/// El texto, en el orden en el que está escrito.
#[must_use]
pub fn al_derecho(texto: &str) -> String {
    texto.chars().filter(|c| !cambia_el_sentido(*c)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lo_leido_con_otro_alfabeto_se_arregla_y_lo_demas_se_queda() {
        for (entra, sale) in [
            ("El SeÃ±or de los Anillos", "El Señor de los Anillos"),
            ("Señor", "Señor"),
            ("Ã la carte", "Ã la carte"),
            ("一拳超人 Ã±", "一拳超人 Ã±"),
            // Con las mayúsculas puestas encima, como llegó.
            (
                "Ajedrez, Tã¡Ctica Y Estrategia En El Medio Juego (1992)",
                "Ajedrez, Táctica Y Estrategia En El Medio Juego (1992)",
            ),
            ("Garcã\u{ad}A Mã¡Rquez", "García Márquez"),
            (
                "CanciÃ³n de MarÃ\u{ad}a â€“ LÃ“PEZ",
                "Canción de María – LÓPEZ",
            ),
            ("Donâ€™t Look Up", "Don’t Look Up"),
            // Y lo que ya está bien, igual.
            ("São Paulo, irmã «Manhã» não", "São Paulo, irmã «Manhã» não"),
            ("Ângela, Â e âncora. Manhã…", "Ângela, Â e âncora. Manhã…"),
            ("NÃO SEI", "NÃO SEI"),
        ] {
            assert_eq!(bien_leido(entra), sale, "{entra}");
        }
    }

    #[test]
    fn las_entidades_se_resuelven_y_lo_demas_se_queda() {
        for (entra, sale) in [
            ("VA &ndash; Grand Theft Auto VI", "VA – Grand Theft Auto VI"),
            ("Espa&amp;ntilde;a", "España"),
            ("&#8220;Hola&#x201D; &amp; adi&oacute;s", "“Hola” & adiós"),
            ("AT&T; &noexiste; & ya; &#0;", "AT&T; &noexiste; & ya; &#0;"),
            ("Tom & Jerry", "Tom & Jerry"),
        ] {
            assert_eq!(desescapar(entra), sale, "{entra}");
        }
    }
}
