//! Perla, la voz de Undine: sus sílabas grabadas en cada idioma y su manera de hablar.

use crate::{Banco, Caracter, Idioma, Voz, mac};

/// La pentatónica mayor, la misma en la que están afinados los sonidos: ninguna nota choca con otra.
const ESCALA: &[i32] = &[0, 2, 4, 7, 9];

/// Clara y pequeña, casi canta.
pub(crate) const CARACTER: Caracter = Caracter {
    tono: 345.0,
    silaba: 0.124,
    vaiven: 1.15,
    brinco: 0.3,
    ligado: 0.022,
    escala: Some(ESCALA),
};

/// La voz, lista para hablar en un idioma. Nada, si macOS no entiende la grabación.
#[must_use]
pub fn perla(idioma: Idioma) -> Option<Voz> {
    let (lista, grabacion): (&str, &'static [u8]) = match idioma {
        Idioma::Espanol => (
            include_str!("../audios/perla/es.txt"),
            include_bytes!("../audios/perla/es.m4a"),
        ),
        Idioma::Ingles => (
            include_str!("../audios/perla/en.txt"),
            include_bytes!("../audios/perla/en.m4a"),
        ),
        Idioma::Chino => (
            include_str!("../audios/perla/zh.txt"),
            include_bytes!("../audios/perla/zh.m4a"),
        ),
    };
    let sonido = mac::descomprimir(grabacion, 1)?;
    Some(Voz {
        banco: Banco::cortar(lista, &sonido).ok()?,
        caracter: CARACTER,
    })
}
