//! De las páginas de un PDF a un libro que se recoloca. Un PDF dice dónde va cada letra y no qué es: aquí se juntan
//! los párrafos que siguen en la página de al lado y se quita lo que se repite arriba y abajo de cada una.

use std::collections::HashMap;

use crate::modelo::{Bloque, Capitulo, Clase, Libro, Parrafo, Punto, Sitio};

/// Un párrafo de una página.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Suelto {
    pub dice: String,
    /// Más grande que lo demás y corto.
    pub titulo: bool,
}

/// Lo que cuenta el PDF de sí mismo.
#[derive(Clone, Debug, Default)]
pub struct DeUnPdf {
    pub titulo: Option<String>,
    pub autor: Option<String>,
    pub idioma: Option<String>,
    /// Título, lo hondo que está y página desde cero.
    pub indice: Vec<(String, u8, u32)>,
}

/// Páginas que van juntas cuando nada dice dónde empieza un capítulo: con todo en uno, los lectores van a tirones.
const JUNTAS: usize = 30;
/// Más largo que esto no es la cabecera de una página.
const DE_CABECERA: usize = 90;

/// Un renglón de cabecera o de pie, sin lo que cambia de una página a otra.
fn llano(dice: &str) -> Option<String> {
    (dice.chars().count() <= DE_CABECERA).then(|| {
        dice.chars()
            .filter(|c| c.is_alphabetic())
            .flat_map(char::to_lowercase)
            .collect()
    })
}

/// ¿Es solo el número de la página?
fn es_numero(dice: &str) -> bool {
    let dice =
        dice.trim_matches(|c: char| c.is_whitespace() || matches!(c, '-' | '–' | '—' | '·' | '|'));
    let romano = |c: char| matches!(c, 'i' | 'v' | 'x' | 'l' | 'c');
    !dice.is_empty()
        && dice.len() <= 6
        && (dice.chars().all(|c| c.is_ascii_digit()) || dice.chars().all(romano))
}

/// Quita la primera y la última línea de cada página si son su número o se repiten en muchas.
fn sin_cabeceras(paginas: &mut [Vec<Suelto>]) {
    let mut veces: HashMap<(bool, String), usize> = HashMap::new();
    let bordes = |p: &[Suelto]| {
        let de = |t: Option<&Suelto>| t.and_then(|t| llano(&t.dice)).filter(|l| !l.is_empty());
        [de(p.first()), de(p.last())]
    };
    for p in paginas.iter() {
        for (arriba, dicho) in [true, false].into_iter().zip(bordes(p)) {
            if let Some(dicho) = dicho {
                *veces.entry((arriba, dicho)).or_default() += 1;
            }
        }
    }
    // Las de la izquierda y las de la derecha suelen decir cosas distintas, y cada capítulo la suya.
    let muchas = (paginas.len() / 20).max(3);
    for p in paginas.iter_mut() {
        // El número puede ir por fuera de lo que se repite, o por dentro.
        for _ in 0..2 {
            let sobra = |t: Option<&Suelto>, arriba: bool| {
                t.is_some_and(|t| {
                    es_numero(&t.dice)
                        || llano(&t.dice)
                            .is_some_and(|l| veces.get(&(arriba, l)).is_some_and(|n| *n >= muchas))
                })
            };
            if sobra(p.first(), true) {
                p.remove(0);
            }
            if sobra(p.last(), false) {
                p.pop();
            }
        }
    }
}

/// Monta el libro. Nada si no hay ni una letra: son fotos de páginas.
#[must_use]
pub fn de_paginas(mut paginas: Vec<Vec<Suelto>>, datos: DeUnPdf) -> Option<Libro> {
    sin_cabeceras(&mut paginas);
    if paginas.iter().flatten().all(|t| t.dice.trim().is_empty()) {
        return None;
    }
    // Donde empieza cada capítulo, según su índice; de los apartados no se abre página.
    let primeros: Vec<u32> = datos
        .indice
        .iter()
        .filter(|(_, nivel, _)| *nivel == 0)
        .map(|(.., pagina)| *pagina)
        .collect();
    let con_titulos = primeros.is_empty() && paginas.iter().flatten().any(|t| t.titulo);
    let mut libro = Libro {
        titulo: datos.titulo,
        autores: datos.autor.into_iter().collect(),
        idioma: datos.idioma,
        formato: "PDF".to_owned(),
        capitulos: vec![Capitulo::default()],
        ..Libro::default()
    };
    let mut empieza = Vec::with_capacity(paginas.len());
    let mut lleva = 0;
    for (n, pagina) in (0_u32..).zip(paginas) {
        let corta = if con_titulos {
            pagina.first().is_some_and(|t| t.titulo)
        } else if primeros.is_empty() {
            lleva >= JUNTAS
        } else {
            primeros.contains(&n)
        };
        if corta
            && libro
                .capitulos
                .last()
                .is_some_and(|c| !c.bloques.is_empty())
        {
            libro.capitulos.push(Capitulo::default());
            lleva = 0;
        }
        lleva += 1;
        let capitulo = libro.capitulos.len() as u32 - 1;
        let Some(suyo) = libro.capitulos.last_mut() else {
            break;
        };
        empieza.push(Sitio {
            capitulo,
            bloque: suyo.bloques.len() as u32,
            byte: 0,
        });
        for (i, t) in pagina.into_iter().enumerate() {
            if t.dice.trim().is_empty() {
                continue;
            }
            if i == 0
                && !t.titulo
                && let Some(Bloque::Parrafo(antes)) = suyo.bloques.last_mut()
                && sigue(antes, &t.dice)
            {
                if antes.texto.ends_with('-') {
                    antes.texto.pop();
                } else {
                    antes.texto.push(' ');
                }
                antes.texto.push_str(&t.dice);
                continue;
            }
            suyo.bloques.push(Bloque::Parrafo(Parrafo {
                clase: if t.titulo {
                    Clase::Titulo(2)
                } else {
                    Clase::Normal
                },
                texto: t.dice,
                ..Parrafo::default()
            }));
        }
    }
    libro.capitulos.retain(|c| !c.bloques.is_empty());
    let hay = |s: &Sitio| {
        libro
            .capitulos
            .get(s.capitulo as usize)
            .is_some_and(|c| (s.bloque as usize) < c.bloques.len())
    };
    libro.indice = datos
        .indice
        .into_iter()
        .filter_map(|(titulo, nivel, pagina)| {
            // La página puede haberse quedado sin nada: vale la primera que tenga.
            let sitio = empieza.iter().skip(pagina as usize).find(|s| hay(s))?;
            Some(Punto {
                titulo,
                nivel,
                sitio: *sitio,
            })
        })
        .collect();
    if libro.indice.is_empty() {
        libro.indice_de_titulos();
    }
    Some(libro)
}

/// ¿Sigue en esta página el párrafo que quedó a medias en la otra?
fn sigue(antes: &Parrafo, dice: &str) -> bool {
    antes.clase == Clase::Normal
        && dice.starts_with(char::is_lowercase)
        && !antes.texto.ends_with(['.', '?', '!', '…', '»', '”', ':'])
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn suelto(dice: &str) -> Suelto {
        Suelto {
            dice: dice.to_owned(),
            titulo: false,
        }
    }

    #[test]
    fn lo_que_se_repite_en_cada_pagina_no_es_del_libro() {
        let paginas = (1..=8)
            .map(|n| {
                vec![
                    suelto(&format!("El faro {n}")),
                    suelto(&format!("La página {n} empieza y no acaba de")),
                    suelto(&format!("— {n} —")),
                ]
            })
            .collect();
        let l = de_paginas(paginas, DeUnPdf::default()).expect("un libro");
        let dice: Vec<&str> = l.capitulos[0]
            .bloques
            .iter()
            .filter_map(Bloque::texto)
            .collect();
        assert_eq!(dice.len(), 8);
        assert_eq!(dice[0], "La página 1 empieza y no acaba de");
    }

    #[test]
    fn un_parrafo_sigue_en_la_pagina_de_al_lado() {
        let paginas = vec![
            vec![suelto("Entero."), suelto("Se iba ha-")],
            vec![suelto("ciendo tarde y"), suelto("Otro.")],
            vec![suelto("nadie venía.")],
        ];
        let l = de_paginas(paginas, DeUnPdf::default()).expect("un libro");
        let dice: Vec<&str> = l.capitulos[0]
            .bloques
            .iter()
            .filter_map(Bloque::texto)
            .collect();
        assert_eq!(
            dice,
            [
                "Entero.",
                "Se iba haciendo tarde y",
                "Otro.",
                "nadie venía."
            ]
        );
    }

    #[test]
    fn los_capitulos_salen_de_su_indice_y_sin_letras_no_hay_libro() {
        let paginas = vec![
            vec![suelto("Uno.")],
            vec![suelto("Dos.")],
            vec![suelto("Tres.")],
        ];
        let datos = DeUnPdf {
            indice: vec![
                ("Primero".to_owned(), 0, 0),
                ("Segundo".to_owned(), 0, 2),
                ("Fuera".to_owned(), 0, 90),
            ],
            ..DeUnPdf::default()
        };
        let l = de_paginas(paginas, datos).expect("un libro");
        assert_eq!(l.capitulos.len(), 2);
        let va: Vec<(&str, u32)> = l
            .indice
            .iter()
            .map(|p| (p.titulo.as_str(), p.sitio.capitulo))
            .collect();
        assert_eq!(va, [("Primero", 0), ("Segundo", 1)]);
        assert!(de_paginas(vec![Vec::new(), vec![suelto(" ")]], DeUnPdf::default()).is_none());
    }
}
