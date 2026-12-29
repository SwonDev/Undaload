//! Los párrafos de una página de un PDF, que solo dice dónde va cada letra: con ellos se lee en voz alta y se pasa a
//! un libro.

use std::ops::Range;

use crate::mensajes::PaginaPdf;

/// Un párrafo de una página: lo que dice, dónde está y qué letras son.
#[derive(Clone, Debug, PartialEq)]
pub struct Trozo {
    /// Lo que dice.
    pub dice: String,
    /// Dónde está, como en [`PaginaPdf::letras`].
    pub caja: [f32; 4],
    /// Más grande que lo demás y corto: un título.
    pub titulo: bool,
    /// De cada byte de lo que dice, su letra en la página.
    de_letra: Vec<usize>,
}

impl Trozo {
    /// Las letras de la página que son esos bytes de lo que dice.
    #[must_use]
    pub fn letras(&self, bytes: &Range<usize>) -> Range<usize> {
        let de = self.de_letra.get(bytes.start).copied().unwrap_or(0);
        let a = bytes
            .end
            .checked_sub(1)
            .and_then(|b| self.de_letra.get(b))
            .map_or(de, |l| l + 1);
        de..a.max(de)
    }
}

/// Un PDF no dice dónde acaba un párrafo. Se sabe por el hueco, por el cuerpo de la letra, por la sangría y por un
/// renglón que acaba antes de tiempo.
#[must_use]
pub fn trozos(t: &PaginaPdf) -> Vec<Trozo> {
    struct Renglon {
        tramo: Range<usize>,
        caja: [f32; 4],
    }
    let letras: Vec<char> = t.texto.chars().collect();
    let mut renglones_de = Vec::new();
    let mut de = 0;
    for i in 0..=letras.len() {
        if i == letras.len() || letras[i] == '\n' {
            let caja = t
                .letras
                .get(de..i.min(t.letras.len()))
                .into_iter()
                .flatten()
                .copied()
                .filter(|c| c[2] > 0.0)
                .reduce(|a, b| {
                    let (x, y) = (a[0].min(b[0]), a[1].min(b[1]));
                    let (x1, y1) = (
                        (a[0] + a[2]).max(b[0] + b[2]),
                        (a[1] + a[3]).max(b[1] + b[3]),
                    );
                    [x, y, x1 - x, y1 - y]
                });
            if let Some(caja) = caja {
                renglones_de.push(Renglon { tramo: de..i, caja });
            }
            de = i + 1;
        }
    }
    let mut altos: Vec<f32> = renglones_de.iter().map(|r| r.caja[3]).collect();
    altos.sort_by(f32::total_cmp);
    let normal = altos.get(altos.len() / 2).copied().unwrap_or(0.0);
    let ancho = renglones_de.iter().map(|r| r.caja[2]).fold(0.0, f32::max);
    let mut grupos: Vec<Vec<Renglon>> = Vec::new();
    for r in renglones_de {
        let mismo = grupos
            .last()
            .and_then(|g| g.last().map(|u| (g, u)))
            .is_some_and(|(g, u)| {
                let hueco = r.caja[1] - (u.caja[1] + u.caja[3]);
                let cuerpo = (r.caja[3] - u.caja[3]).abs() < normal.max(0.001) * 0.35;
                let acaba = letras[..u.tramo.end]
                    .last()
                    .is_some_and(|c| matches!(c, '.' | ':' | '?' | '!' | '»' | '”'));
                let corto = u.caja[0] + u.caja[2] < g[0].caja[0].min(u.caja[0]) + ancho * 0.82;
                let sangrado = r.caja[0] > u.caja[0] + normal * 0.6 && g.len() > 1;
                let al_lado = hueco < -u.caja[3];
                cuerpo && !al_lado && hueco < normal * 0.95 && !(acaba && (corto || sangrado))
            });
        match grupos.last_mut().filter(|_| mismo) {
            Some(g) => g.push(r),
            None => grupos.push(vec![r]),
        }
    }
    grupos
        .into_iter()
        .filter_map(|g| {
            let (primero, ultimo) = (g.first()?, g.last()?);
            let caja = g.iter().map(|r| r.caja).reduce(|a, b| {
                let (x, y) = (a[0].min(b[0]), a[1].min(b[1]));
                [
                    x,
                    y,
                    (a[0] + a[2]).max(b[0] + b[2]) - x,
                    (a[1] + a[3]).max(b[1] + b[3]) - y,
                ]
            })?;
            let (dice, de_letra) = de_corrido(&letras, primero.tramo.start..ultimo.tramo.end);
            let titulo = primero.caja[3] > normal * 1.35 && g.len() <= 3 && dice.len() < 200;
            (!dice.is_empty()).then_some(Trozo {
                dice,
                caja,
                titulo,
                de_letra,
            })
        })
        .collect()
}

/// El texto de un párrafo sin los saltos de cada renglón, y de qué letra sale cada byte.
fn de_corrido(letras: &[char], tramo: Range<usize>) -> (String, Vec<usize>) {
    let (mut dice, mut de_letra) = (String::new(), Vec::new());
    let poner = |c: char, i: usize, dice: &mut String, de_letra: &mut Vec<usize>| {
        dice.push(c);
        de_letra.extend(std::iter::repeat_n(i, c.len_utf8()));
    };
    for i in tramo {
        match letras[i] {
            '\u{ad}' => {}
            '\n' => {
                let minuscula = letras.get(i + 1).is_some_and(|c| c.is_lowercase());
                if dice.ends_with('-') && minuscula {
                    dice.pop();
                    de_letra.pop();
                } else if !dice.is_empty() && !dice.ends_with(char::is_whitespace) {
                    poner(' ', i, &mut dice, &mut de_letra);
                }
            }
            c if dice.is_empty() && c.is_whitespace() => {}
            c => poner(c, i, &mut dice, &mut de_letra),
        }
    }
    let limpio = dice.trim_end().len();
    dice.truncate(limpio);
    de_letra.truncate(limpio);
    (dice, de_letra)
}

/// En qué lengua está un texto, por las palabras que más se repiten. Un PDF no suele decirlo, y la voz lo necesita.
#[must_use]
pub fn lengua(texto: &str) -> Option<&'static str> {
    const PALABRAS: [(&str, &[&str]); 7] = [
        (
            "es",
            &[
                "el", "los", "las", "y", "del", "una", "con", "para", "por", "como",
            ],
        ),
        (
            "en",
            &[
                "the", "of", "and", "to", "is", "that", "for", "with", "was", "are",
            ],
        ),
        (
            "fr",
            &[
                "le", "les", "et", "des", "une", "est", "dans", "pour", "que", "du",
            ],
        ),
        (
            "pt",
            &[
                "os", "e", "do", "da", "uma", "com", "não", "em", "para", "ao",
            ],
        ),
        (
            "it",
            &[
                "il", "di", "che", "e", "una", "per", "non", "gli", "della", "sono",
            ],
        ),
        (
            "de",
            &[
                "der", "die", "und", "das", "ist", "nicht", "mit", "ein", "den", "von",
            ],
        ),
        (
            "ca",
            &[
                "els", "i", "les", "amb", "una", "per", "dels", "és", "del", "va",
            ],
        ),
    ];
    let mut suman = [0_usize; PALABRAS.len()];
    let mut hay = 0;
    for palabra in texto.split(|c: char| !c.is_alphabetic()).take(4000) {
        if palabra.is_empty() {
            continue;
        }
        hay += 1;
        let palabra = palabra.to_lowercase();
        for (suma, (_, suyas)) in suman.iter_mut().zip(PALABRAS) {
            *suma += usize::from(suyas.contains(&palabra.as_str()));
        }
    }
    let (i, suma) = suman.iter().enumerate().max_by_key(|(_, n)| **n)?;
    // Con cuatro palabras, o si ninguna es de ellas, no se sabe.
    (hay >= 12 && suma * 20 > hay).then_some(PALABRAS[i].0)
}
