//! Buscar en un libro: sin tildes, sin mayúsculas y sin que importen los saltos de línea.

use std::ops::Range;

use undaload_engines::taller::lectura::{Bloque, Libro, Sitio};

/// Con más, la palabra no ayuda a encontrar nada.
pub(crate) const MAX: usize = 2000;
/// Letras que se enseñan a cada lado.
const ALREDEDOR: usize = 46;

/// Un sitio en el que está lo que se busca.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Hallazgo {
    pub sitio: Sitio,
    /// Bytes que ocupa.
    pub mide: u32,
    /// La frase en la que está, y qué parte es lo buscado.
    pub frase: String,
    pub en: Range<usize>,
}

/// Una letra, sin tilde y en minúscula. La eñe es una letra suya: «ano» no encuentra «año».
pub(crate) fn llana(c: char) -> char {
    let c = c.to_lowercase().next().unwrap_or(c);
    match c {
        'á' | 'à' | 'â' | 'ä' | 'ã' | 'å' => 'a',
        'é' | 'è' | 'ê' | 'ë' => 'e',
        'í' | 'ì' | 'î' | 'ï' => 'i',
        'ó' | 'ò' | 'ô' | 'ö' | 'õ' => 'o',
        'ú' | 'ù' | 'û' | 'ü' => 'u',
        'ç' => 'c',
        '‘' | '’' => '\'',
        '“' | '”' | '«' | '»' => '"',
        '\u{a0}' | '\n' | '\t' => ' ',
        c => c,
    }
}

/// Lo que no se ve por sí solo: una tilde escrita aparte de su letra, o dónde se puede partir una palabra.
fn no_cuenta(c: char) -> bool {
    matches!(
        c,
        '\u{300}'..='\u{36f}' | '\u{ad}' | '\u{200b}' | '\u{2060}'
    )
}

/// Las letras que se imprimen juntas y algunos PDF guardan como una sola.
fn juntas(c: char) -> Option<&'static str> {
    Some(match c {
        'ﬀ' => "ff",
        'ﬁ' => "fi",
        'ﬂ' => "fl",
        'ﬃ' => "ffi",
        'ﬄ' => "ffl",
        'ﬅ' | 'ﬆ' => "st",
        _ => return None,
    })
}

/// La letra llana, sabiendo la que la sigue: una ene con su virgulilla aparte es una eñe.
fn llana_con(c: char, sigue: Option<char>) -> char {
    match llana(c) {
        'n' if sigue == Some('\u{303}') => 'ñ',
        c => c,
    }
}

/// Cuánto ocupa `que` al principio de `texto`, si está. Una palabra partida al final del renglón está entera.
fn casa(texto: &str, que: &[char]) -> Option<usize> {
    let mut que = que.iter().copied().peekable();
    let mut va = texto.char_indices().peekable();
    let mut tras_guion = false;
    while let Some(q) = que.peek().copied() {
        let (i, c) = va.next()?;
        if no_cuenta(c) {
            continue;
        }
        let sigue = va.peek().map(|(_, c)| *c);
        if c == '-' && q != '-' && sigue == Some('\n') {
            let despues = texto[i + 2..].chars().next();
            if despues.is_some_and(char::is_lowercase) {
                va.next();
                continue;
            }
        }
        if c == '\n' && tras_guion && q != ' ' {
            continue;
        }
        tras_guion = c == '-';
        if let Some(letras) = juntas(c) {
            for l in letras.chars() {
                // Lo que se busca puede acabar en medio de ellas.
                match que.next_if_eq(&l) {
                    None if que.peek().is_some() => return None,
                    _ => {}
                }
            }
        } else if llana_con(c, sigue) == q {
            que.next();
        } else {
            return None;
        }
    }
    // La tilde que va aparte de la última letra es suya.
    while va.next_if(|(_, c)| no_cuenta(*c)).is_some() {}
    Some(va.next().map_or(texto.len(), |(i, _)| i))
}

/// Dónde está `que` dentro de `texto`, en bytes. `que` ya va llana.
pub(crate) fn en_texto(texto: &str, que: &[char], sale: &mut Vec<Range<usize>>) {
    let Some(primera) = que.first() else { return };
    let mut desde = texto.char_indices();
    while let Some((i, c)) = desde.next() {
        let empieza = match juntas(c) {
            Some(letras) => letras.starts_with(*primera),
            None => llana_con(c, desde.clone().next().map(|(_, c)| c)) == *primera,
        };
        if !empieza {
            continue;
        }
        if let Some(mide) = casa(&texto[i..], que) {
            let fin = i + mide;
            sale.push(i..fin);
            // Los que se solapan son el mismo.
            while desde.clone().next().is_some_and(|(n, _)| n < fin) {
                desde.next();
            }
        }
    }
}

pub(crate) fn llanas(que: &str) -> Vec<char> {
    let mut letras = que.trim().chars().peekable();
    let mut sale = Vec::new();
    while let Some(c) = letras.next() {
        if let Some(juntas) = juntas(c) {
            sale.extend(juntas.chars());
        } else if !no_cuenta(c) {
            sale.push(llana_con(c, letras.peek().copied()));
        }
    }
    sale
}

pub(super) fn en_libro(libro: &Libro, que: &str) -> Vec<Hallazgo> {
    let que = llanas(que);
    let mut hay = Vec::new();
    let mut suyos = Vec::new();
    for (c, capitulo) in libro.capitulos.iter().enumerate() {
        for (b, bloque) in capitulo.bloques.iter().enumerate() {
            let tabla;
            let texto = match bloque {
                Bloque::Parrafo(p) => p.texto.as_str(),
                Bloque::Tabla(filas) => {
                    tabla = filas
                        .iter()
                        .flatten()
                        .map(|c| c.texto.as_str())
                        .collect::<Vec<_>>()
                        .join(" · ");
                    &tabla
                }
                _ => continue,
            };
            suyos.clear();
            en_texto(texto, &que, &mut suyos);
            for r in &suyos {
                let (frase, en) = alrededor(texto, r);
                hay.push(Hallazgo {
                    sitio: Sitio {
                        capitulo: c as u32,
                        bloque: b as u32,
                        // De una tabla se va a la tabla.
                        byte: if bloque.texto().is_some() {
                            r.start as u32
                        } else {
                            0
                        },
                    },
                    mide: if bloque.texto().is_some() {
                        r.len() as u32
                    } else {
                        0
                    },
                    frase,
                    en,
                });
                if hay.len() >= MAX {
                    return hay;
                }
            }
        }
    }
    hay
}

/// Lo que hay a los lados, cortado por palabras.
pub(crate) fn alrededor(texto: &str, r: &Range<usize>) -> (String, Range<usize>) {
    let antes = &texto[..r.start];
    let desde = antes
        .char_indices()
        .rev()
        .nth(ALREDEDOR)
        .map_or(0, |(i, _)| antes[i..].find(' ').map_or(i, |e| i + e + 1));
    let despues = &texto[r.end..];
    let hasta = despues
        .char_indices()
        .nth(ALREDEDOR * 2)
        .map_or(texto.len(), |(i, _)| {
            r.end + despues[..i].rfind(' ').unwrap_or(i)
        });
    let mut frase = String::new();
    if desde > 0 {
        frase.push('…');
    }
    let corre = frase.len();
    frase.push_str(&texto[desde..hasta].replace('\n', " "));
    if hasta < texto.len() {
        frase.push('…');
    }
    (frase, r.start - desde + corre..r.end - desde + corre)
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn se_encuentra_sin_tildes_y_la_ene_es_suya() {
        let texto = "Ínsula y camión.\nEl AÑO del Camión, «así»";
        let en = |que: &str| {
            let mut sale = Vec::new();
            en_texto(texto, &llanas(que), &mut sale);
            sale.iter().map(|r| &texto[r.clone()]).collect::<Vec<_>>()
        };
        assert_eq!(en("camion"), ["camión", "Camión"]);
        assert_eq!(en("INSULA"), ["Ínsula"]);
        assert_eq!(en("ano"), Vec::<&str>::new());
        assert_eq!(en("año"), ["AÑO"]);
        assert_eq!(en("camion. el"), ["camión.\nEl"]);
        assert_eq!(en("\"asi\""), ["«así»"]);
        assert!(en("  ").is_empty() && en("zzz").is_empty());
        let mut solapados = Vec::new();
        en_texto("aaaa", &['a', 'a'], &mut solapados);
        assert_eq!(solapados, [0..2, 2..4]);
    }

    /// Como lo guardan algunos PDF y algunos libros: la palabra, partida al final del renglón; la tilde, aparte de su
    /// letra; y «fi», en una sola.
    #[test]
    fn se_encuentra_aunque_este_escrita_de_otra_manera() {
        let texto = "Un puerto opti-\nmizado, una oﬁcina, una cancio\u{301}n, el an\u{303}o y franco-\nespañol.";
        let en = |que: &str| {
            let mut sale = Vec::new();
            en_texto(texto, &llanas(que), &mut sale);
            sale.iter().map(|r| &texto[r.clone()]).collect::<Vec<_>>()
        };
        assert_eq!(en("optimizado"), ["opti-\nmizado"]);
        assert_eq!(en("opti-"), ["opti-"]);
        assert_eq!(en("oficina"), ["oﬁcina"]);
        assert_eq!(en("of"), ["oﬁ"]);
        assert_eq!(en("canción"), ["cancio\u{301}n"]);
        assert_eq!(en("cancio"), ["cancio\u{301}"]);
        assert_eq!(en("cancio\u{301}n"), ["cancio\u{301}n"]);
        // La segunda es la de «español», que la lleva dentro.
        assert_eq!(en("año"), ["an\u{303}o", "año"]);
        assert!(en("ano").is_empty() && en("fizado").is_empty());
        assert_eq!(en("franco-español"), ["franco-\nespañol"]);
        assert_eq!(en("francoespañol"), ["franco-\nespañol"]);
    }

    #[test]
    fn la_frase_se_corta_por_palabras() {
        let texto = format!("{}ñandú {}", "palabra ".repeat(40), "otra ".repeat(60));
        let i = texto.find("ñandú").expect("está");
        let (frase, en) = alrededor(&texto, &(i..i + "ñandú".len()));
        assert_eq!(&frase[en], "ñandú");
        assert!(frase.starts_with("…palabra ") && frase.ends_with("otra…"));
    }
}
