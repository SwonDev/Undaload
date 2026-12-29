//! Qué versión de cada programa ajeno usa la app, y cómo se cambia sin quedarse sin él.
//!
//! - [`Pieza`]: cada programa, con la web de la que puede salir y quién lo firma. Va escrito aquí: la lista
//!   no puede cambiarlo.
//! - [`Lista`]: las versiones ya probadas, firmadas con una clave nuestra que no es la de la app.
//! - [`Estante`]: cuál hay puesta, cuál había antes y cuáles no valen. El cambio y la vuelta atrás se pueden
//!   cortar en cualquier punto: al abrir la app se acaban o se deshacen.
//! - [`en_uso`]: si algún programa tiene abierto algo de una pieza.
//!
//! Bajar, comprobar y probar cada una es de quien la usa: `undaload-engines` y `undaload-brain`.

#![forbid(unsafe_code)]

#[cfg(test)]
use undaload_encierro as _;

mod estado;
mod estante;
mod lista;
mod pieza;
mod uso;

pub use estado::{EstadoPieza, Hecho, Situacion};
pub use estante::{Estante, Puesta};
pub use lista::{Aviso, Entrega, Ficha, Lista, Parte, Rechazo, mensaje};
pub use pieza::{Pieza, es_mayor, numeros};
pub use uso::en_uso;

/// Las claves con las que se firma la lista, tal como van en la app.
pub const CLAVES: &str = include_str!("claves.txt");
/// Nombre de la lista en su publicación, y la etiqueta de esa publicación.
pub const ARCHIVO: &str = "piezas.txt";
/// Etiqueta de la publicación que lleva la lista. No es una versión de la app.
pub const ETIQUETA: &str = "piezas";
/// Lo más que puede ocupar una lista.
pub const MAXIMO: usize = 1024 * 1024;

/// Segundos desde 1970.
#[must_use]
pub fn ahora() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}
