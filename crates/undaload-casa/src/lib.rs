//! Mandar y recibir entre los aparatos de casa, y manejar la app desde el móvil.
//!
//! - [`vecindad`] es lo que ve la app: quién hay en casa, qué piden y qué va y viene. Habla el protocolo de
//!   LocalSend (2.2), así que vale con quien ya tenga su app en cualquier sistema.
//! - [`pagina`] es la página para el móvil y para quien no tiene nada instalado.
//! - [`teles`] deja que las teles entren a la Biblioteca desde su mando.
//!
//! Se escucha solo en las redes de casa, en la dirección de este Mac en cada una y mientras está encendido.
//! Todo va cifrado, menos lo de las teles, que no saben, y a cada aparato se le conoce por la huella de su certificado y no por su nombre ni por su
//! dirección, que cualquiera puede copiar. Lo que llega es tan de fiar como lo de Internet.

#[cfg(test)]
use undaload_encierro as _;

mod anuncio;
#[cfg(test)]
mod ataques;
mod cliente;
mod envio;
mod escucha;
pub mod fallo;
pub mod identidad;
pub mod iguales;
mod mensajes;
mod nombres;
pub mod pagina;
mod pareja;
mod portero;
mod recepcion;
mod seguir;
mod servidor;
pub mod teles;
mod tls;
pub mod vecindad;

/// Archivos en un solo envío.
pub const MAX_ARCHIVOS: usize = 20_000;

pub use fallo::Fallo;
pub use identidad::{Huella, Identidad};
pub use nombres::limpio;
pub use pareja::INTENTOS;
pub use undaload_engines::tele::Red;
