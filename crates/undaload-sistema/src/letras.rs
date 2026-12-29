//! Letras que no se ven o que cambian lo que se lee. Lo que viene de fuera las usa para parecer otra cosa.

/// Órdenes de dirección de Unicode: con ellas «película[U+202E]gpj.app» se lee «películappa.jpg».
#[must_use]
pub const fn cambia_el_sentido(c: char) -> bool {
    matches!(c, '\u{61c}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
}

/// Las que dan la vuelta a las letras a la fuerza. Las demás marcas de dirección van de verdad en nombres árabes, hebreos
/// y persas, y sin ellas se leerían mal.
#[must_use]
pub const fn fuerza_el_sentido(c: char) -> bool {
    matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
}

/// Las de antes y las que no ocupan nada: uniones, separaciones y marcas. Lo que se quita de un nombre.
#[must_use]
pub const fn no_ocupa(c: char) -> bool {
    cambia_el_sentido(c)
        || matches!(c, '\u{200b}'..='\u{200d}' | '\u{2060}'..='\u{206f}' | '\u{feff}' | '\u{fff9}'..='\u{fffb}')
}

/// Todas las que Unicode manda no dibujar (`Default_Ignorable_Code_Point`) y las que son un hueco. Incluye las variantes
/// de un emoji: es para comparar, no para quitarlas de lo que se enseña.
#[must_use]
pub const fn no_se_dibuja(c: char) -> bool {
    no_ocupa(c)
        || matches!(c,
            '\u{ad}' | '\u{34f}' | '\u{115f}'..='\u{1160}' | '\u{17b4}'..='\u{17b5}'
            | '\u{180b}'..='\u{180f}' | '\u{2800}' | '\u{3164}' | '\u{fe00}'..='\u{fe0f}'
            | '\u{ffa0}' | '\u{fff0}'..='\u{fff8}' | '\u{1bca0}'..='\u{1bca3}'
            | '\u{1d173}'..='\u{1d17a}' | '\u{e0000}'..='\u{e0fff}')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lo_que_se_escribe_de_verdad_se_queda() {
        for c in "Señal ñ ç 日本語 אבג عربي 😀 ·—«»…".chars() {
            assert!(!no_se_dibuja(c), "{c:?}");
        }
        // Dentro de una familia de emojis hay una unión, y detrás de un corazón, su variante.
        assert!(no_ocupa('\u{200d}') && !no_ocupa('\u{fe0f}'));
        // Una frase entera escondida en letras de etiqueta.
        assert!(('\u{e0020}'..='\u{e007e}').all(no_se_dibuja));
    }
}
