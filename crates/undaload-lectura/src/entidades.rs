//! Las letras que HTML escribe con nombre: `&eacute;`, `&#8212;`.

/// Las de ISO 8859-1, desde U+00A0 y por orden.
const LATINAS: &str = "nbsp iexcl cent pound curren yen brvbar sect uml copy ordf laquo not shy reg macr deg \
    plusmn sup2 sup3 acute micro para middot cedil sup1 ordm raquo frac14 frac12 frac34 iquest Agrave \
    Aacute Acirc Atilde Auml Aring AElig Ccedil Egrave Eacute Ecirc Euml Igrave Iacute Icirc Iuml ETH \
    Ntilde Ograve Oacute Ocirc Otilde Ouml times Oslash Ugrave Uacute Ucirc Uuml Yacute THORN szlig \
    agrave aacute acirc atilde auml aring aelig ccedil egrave eacute ecirc euml igrave iacute icirc \
    iuml eth ntilde ograve oacute ocirc otilde ouml divide oslash ugrave uacute ucirc uuml yacute \
    thorn yuml";

const OTRAS: &[(&str, char)] = &[
    ("amp", '&'),
    ("lt", '<'),
    ("gt", '>'),
    ("quot", '"'),
    ("apos", '\''),
    ("ndash", '–'),
    ("mdash", '—'),
    ("horbar", '―'),
    ("lsquo", '‘'),
    ("rsquo", '’'),
    ("sbquo", '‚'),
    ("ldquo", '“'),
    ("rdquo", '”'),
    ("bdquo", '„'),
    ("lsaquo", '‹'),
    ("rsaquo", '›'),
    ("hellip", '…'),
    ("bull", '•'),
    ("dagger", '†'),
    ("Dagger", '‡'),
    ("permil", '‰'),
    ("prime", '′'),
    ("Prime", '″'),
    ("trade", '™'),
    ("euro", '€'),
    ("OElig", 'Œ'),
    ("oelig", 'œ'),
    ("Scaron", 'Š'),
    ("scaron", 'š'),
    ("Yuml", 'Ÿ'),
    ("fnof", 'ƒ'),
    ("circ", 'ˆ'),
    ("tilde", '˜'),
    ("ensp", '\u{2002}'),
    ("emsp", '\u{2003}'),
    ("thinsp", '\u{2009}'),
    ("zwnj", '\u{200c}'),
    ("zwj", '\u{200d}'),
    ("lrm", '\u{200e}'),
    ("rlm", '\u{200f}'),
    ("larr", '←'),
    ("uarr", '↑'),
    ("rarr", '→'),
    ("darr", '↓'),
    ("harr", '↔'),
    ("minus", '−'),
    ("infin", '∞'),
    ("ne", '≠'),
    ("le", '≤'),
    ("ge", '≥'),
    ("asymp", '≈'),
    ("radic", '√'),
    ("sum", '∑'),
    ("part", '∂'),
    ("int", '∫'),
    ("alpha", 'α'),
    ("beta", 'β'),
    ("gamma", 'γ'),
    ("delta", 'δ'),
    ("Delta", 'Δ'),
    ("epsilon", 'ε'),
    ("lambda", 'λ'),
    ("mu", 'μ'),
    ("pi", 'π'),
    ("sigma", 'σ'),
    ("omega", 'ω'),
    ("Omega", 'Ω'),
    ("theta", 'θ'),
    ("phi", 'φ'),
    ("loz", '◊'),
    ("hearts", '♥'),
];

/// Lo que mide como mucho el nombre de una, con su punto y coma.
const LARGO: usize = 12;

fn de_nombre(nombre: &str) -> Option<char> {
    if let Some(numero) = nombre.strip_prefix('#') {
        let n = match numero.strip_prefix(['x', 'X']) {
            Some(hexadecimal) => u32::from_str_radix(hexadecimal, 16).ok()?,
            None => numero.parse().ok()?,
        };
        return match n {
            // Quien escribía en Windows ponía aquí sus comillas y sus rayas.
            0x80..=0x9f => encoding_rs::WINDOWS_1252
                .decode_without_bom_handling(&[n as u8])
                .0
                .chars()
                .next(),
            0 => None,
            n => char::from_u32(n),
        };
    }
    if let Some((_, c)) = OTRAS.iter().find(|(n, _)| *n == nombre) {
        return Some(*c);
    }
    let puesto = LATINAS.split_whitespace().position(|n| n == nombre)?;
    char::from_u32(0xa0 + puesto as u32)
}

/// Añade `crudo` a `donde` con sus letras ya puestas. Lo que no se entiende se queda como está.
pub(crate) fn poner(crudo: &str, donde: &mut String) {
    let mut resto = crudo;
    while let Some(aqui) = resto.find('&') {
        donde.push_str(&resto[..aqui]);
        resto = &resto[aqui..];
        let fin = resto.bytes().take(LARGO).position(|b| b == b';');
        match fin.and_then(|fin| Some((fin, de_nombre(&resto[1..fin])?))) {
            Some((fin, letra)) => {
                donde.push(letra);
                resto = &resto[fin + 1..];
            }
            None => {
                donde.push('&');
                resto = &resto[1..];
            }
        }
    }
    donde.push_str(resto);
}

/// Como [`poner`], en una cadena nueva.
pub(crate) fn sin(crudo: &str) -> String {
    let mut limpio = String::with_capacity(crudo.len());
    poner(crudo, &mut limpio);
    limpio
}
