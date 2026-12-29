//! El navegador de Undaload. Es este mismo programa arrancado con [`ARGUMENTO`]: ninguna web corre dentro de
//! la app. Pinta las páginas el WebKit de macOS, que se pone al día con el sistema.
//!
//! No sale a Internet por su cuenta: todo pasa por un intermediario que abre la app en este Mac y que va por
//! donde ella diga ([`dicho::Camino`]). Sin él no hay página.
//!
//! Aquí está lo que no se ve: el motor, el filtro, lo que se saca de una página y el recado con la app. La
//! ventana está en `undaload-ui`.

#[cfg(test)]
use undaload_encierro as _;

#[macro_use]
extern crate undaload_idioma;

pub mod criba;
pub mod dicho;
pub mod direccion;
pub mod documento;
pub mod filtro;
pub mod motor;
pub mod pagina;
pub mod puerta;
pub mod reglas;
pub mod router;

use std::process::Command;

/// Argumento con el que se arranca.
pub const ARGUMENTO: &str = "--navegar";

/// ¿Le toca a este proceso ser el navegador?
#[must_use]
pub fn le_toca() -> bool {
    std::env::args_os().nth(1).is_some_and(|a| a == ARGUMENTO)
}

/// La orden que lo abre. Lo primero que se le escribe es un [`dicho::Orden::Empezar`]; al cerrar su entrada se
/// va.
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
