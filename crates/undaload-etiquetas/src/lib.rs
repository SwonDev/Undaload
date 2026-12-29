//! Lo que un audio dice de sí mismo, y lo que lo acompaña: etiquetas, letras y listas.
//!
//! Aquí no se abre ningún archivo ni se sale a la red: quien llama da los bytes. Las etiquetas las lee y las
//! escribe el taller, que es un proceso encerrado; las letras y las listas son texto. Todo lo que entra es
//! hostil, así que cada cosa tiene un tope de tamaño y de número.

#![forbid(unsafe_code)]

#[cfg(test)]
use undaload_encierro as _;

mod apple;
mod etiquetas;
mod letra;
mod lista;

pub use apple::{DeApple, Exportada, ListaDeApple, es_de_apple, leer_de_apple};
pub use etiquetas::{Cambios, Etiquetas, Fallo, Ganancia, caratula, escribir, leer};
pub use letra::{Letra, Verso};
pub use lista::{DeFuera, Entrada, Leida, escribir_m3u, leer_lista};

/// Un texto en una línea, sin caracteres de control y sin pasar de `tope` letras. Nada si queda vacío.
fn limpio(texto: &str, tope: usize) -> Option<String> {
    let claro: String = texto
        .chars()
        .take(tope.saturating_mul(4))
        .map(|c| if c.is_control() { ' ' } else { c })
        // Marcas que cambian el sentido de lo que va detrás.
        .filter(|c| !matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' | '\u{feff}'))
        .collect();
    let claro = claro.split_whitespace().collect::<Vec<_>>().join(" ");
    let claro: String = claro.chars().take(tope).collect();
    (!claro.is_empty()).then_some(claro)
}
