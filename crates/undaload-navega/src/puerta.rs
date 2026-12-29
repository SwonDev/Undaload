//! Cuándo una página no deja seguir sin la persona, y cuándo no deja seguir a nadie. Es lo mismo para el navegador que se
//! ve y para el que lee sin enseñarse. Aquí solo se reconoce: pasarla es cosa de ella.

use serde::{Deserialize, Serialize};

/// Lo que solo puede pasar la persona.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Puerta {
    /// Pide entrar: una clave o un código.
    Entrar,
    /// Comprueba que hay una persona delante, y ocupa la página.
    Comprobar,
}

/// Con más letras que estas, un campo de clave es el de la cabecera de una página que ya se puede leer.
pub const DE_ENTRAR: usize = 1_500;
/// Con más letras que estas, lo que se dice de una comprobación está dentro de un artículo.
const DE_COMPROBAR: usize = 600;

/// Lo que ponen las que comprueban si hay una persona.
const COMPRUEBAN: [&str; 13] = [
    "you are human",
    "you're human",
    "not a robot",
    "eres humano",
    "eres una persona",
    "no eres un robot",
    "no soy un robot",
    "verificación de seguridad",
    "just a moment",
    "un momento…",
    "unusual traffic",
    "tráfico inusual",
    "enable javascript",
];
/// Lo mismo, cuando lo dice el título: ahí cuenta por largo que sea lo de debajo.
const SE_TITULAN: [&str; 4] = [
    "just a moment",
    "un momento…",
    "attention required",
    "verificación de seguridad",
];
/// Las que han dicho que no. Ahí no hay nada que pasar.
const CIERRAN: [&str; 3] = ["access denied", "acceso denegado", "acceso no disponible"];

/// ¿Hay algo en esta página que solo puede pasar la persona? `con_clave` es que hay un campo de clave o de código a la
/// vista.
#[must_use]
pub fn puerta(titulo: &str, texto: &str, con_clave: bool) -> Option<Puerta> {
    let letras = texto.trim().chars().take(DE_ENTRAR).count();
    if con_clave && letras < DE_ENTRAR {
        return Some(Puerta::Entrar);
    }
    dice(titulo, texto, &SE_TITULAN, &COMPRUEBAN).then_some(Puerta::Comprobar)
}

/// ¿Ha dicho que no deja pasar?
#[must_use]
pub fn cerrada(titulo: &str, texto: &str) -> bool {
    dice(titulo, texto, &CIERRAN, &CIERRAN)
}

fn dice(titulo: &str, texto: &str, de_titulo: &[&str], de_texto: &[&str]) -> bool {
    let titulo = titulo.trim().to_lowercase();
    if de_titulo.iter().any(|c| titulo.starts_with(c)) {
        return true;
    }
    let texto = texto.trim();
    texto.chars().take(DE_COMPROBAR).count() < DE_COMPROBAR && {
        let llano = texto.to_lowercase();
        de_texto.iter().any(|c| llano.contains(c))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn una_puerta_no_es_un_no_ni_un_articulo_que_habla_de_ella() {
        let largo = "Un artículo sobre cómo una web comprueba que no eres un robot. ".repeat(40);
        for (titulo, texto, con_clave, puerta_, cerrada_) in [
            (
                "Entrar",
                "Usuario Contraseña",
                true,
                Some(Puerta::Entrar),
                false,
            ),
            (
                "Just a moment...",
                "",
                false,
                Some(Puerta::Comprobar),
                false,
            ),
            (
                "web.example",
                "Confirma que no eres un robot",
                false,
                Some(Puerta::Comprobar),
                false,
            ),
            // Dice las dos cosas: con la clave delante, lo que hace falta es entrar.
            (
                "Cuenta",
                "Contraseña. No soy un robot",
                true,
                Some(Puerta::Entrar),
                false,
            ),
            ("Access Denied", largo.as_str(), false, None, true),
            ("Robots", largo.as_str(), false, None, false),
            // Con el campo de clave en la cabecera.
            ("Robots", largo.as_str(), true, None, false),
            ("Museo", "Abre de martes a domingo", false, None, false),
        ] {
            assert_eq!(puerta(titulo, texto, con_clave), puerta_, "{titulo}");
            assert_eq!(cerrada(titulo, texto), cerrada_, "{titulo}");
        }
    }
}
