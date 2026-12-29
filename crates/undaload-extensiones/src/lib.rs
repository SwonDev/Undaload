//! Las extensiones que la persona hace, pide o recibe.
//!
//! - [`Ficha`] y [`Extension`]: el archivo, que es una ficha de seis líneas y una función. Nada suyo es de fiar hasta que
//!   la persona acepta lo que dice [`Ficha::frase`], y lo aceptado va atado a su [`Extension::huella`].
//! - [`trato`]: lo que recibe y lo que puede devolver. La extensión no pinta ni actúa: devuelve piezas y órdenes, y aquí
//!   se comprueba una a una.
//! - [`ensayo`]: se prueba con datos de mentira antes de enseñársela a nadie.
//! - [`Encerrada`]: su proceso, sin archivos, sin red y con un tope de memoria y de tiempo.
//!
//! **O lee lo de la persona, o habla con un servidor.** Una ficha que pida las dos cosas no se lee: así ninguna puede sacar
//! nada del Mac, se lea o no el aviso.

#[cfg(test)]
use undaload_encierro as _;

pub mod ensayo;
mod ficha;
mod proceso;
pub mod trato;

pub use ficha::{Clase, EXTENSION, Extension, Ficha, Hace, Lee, NoVale, TOPE};
pub use proceso::{Encerrada, Fallo, Programa};
