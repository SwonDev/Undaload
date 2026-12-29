//! La cuenta propia en una web de vídeos. La persona entra en una ventana con esa web y nada más; de ahí sale
//! solo la sesión de ese sitio. La ventana es este mismo programa arrancado con un argumento: la web no corre
//! nunca dentro de la app, no se escribe nada en el disco y al cerrarla no queda nada.

#[cfg(test)]
use undaload_encierro as _;

#[macro_use]
extern crate undaload_idioma;

mod sesion;
mod ventana;

pub use sesion::{Galleta, Sesion, las_de, servidor_de, va_cifrada};
pub use ventana::{atender, galletas_de};

use std::process::Command;

use serde::{Deserialize, Serialize};

/// Argumento con el que se arranca.
pub const ARGUMENTO: &str = "--entrar-con-la-cuenta";

/// Lo que se le pide a la ventana, por su entrada: en los argumentos lo vería cualquier programa.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Pedido {
    /// La página que pide la cuenta.
    pub url: String,
    /// Sin enseñar nada y recogiendo la sesión en cuanto carga. Es para las pruebas.
    #[serde(default)]
    pub a_ciegas: bool,
}

/// Lo que contesta al cerrarse.
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Respuesta {
    /// Ha entrado.
    Dentro(Sesion),
    /// Se ha cerrado sin terminar.
    Dejado,
    /// Dijo que ya había entrado y la web no ha dejado ninguna sesión.
    SinSesion,
}

/// La orden que abre la ventana. Hay que escribirle un [`Pedido`] en una línea, dejar abierta su entrada
/// mientras interese y leer una [`Respuesta`].
///
/// # Errors
/// Si no se sabe dónde está este programa.
pub fn orden() -> std::io::Result<Command> {
    let mut orden = Command::new(std::env::current_exe()?);
    orden
        .arg(ARGUMENTO)
        .env(undaload_idioma::VARIABLE, undaload_idioma::actual().id());
    Ok(orden)
}
