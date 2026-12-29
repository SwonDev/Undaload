//! Compartir una carpeta sin que salga nada que no deba.
//!
//! - [`filtro`] decide qué no sale nunca; [`catalogo`] recorre la carpeta con él y dice cómo se llama fuera
//!   cada cosa; [`raiz`] abre lo de dentro sin seguir ningún enlace; [`lugar`] quita de las fotos dónde se
//!   hicieron, y [`lector`] junta las dos cosas. De ahí sale tanto lo que se da en privado como lo que se da
//!   a cualquiera, que [`torrente`] convierte en torrents. [`paquete`] junta varios en un ZIP.
//! - [`invitacion`] es el enlace; [`protocolo`], lo que se dicen; [`anfitrion`], quien da, y [`visita`],
//!   quien recibe. Hablan por cualquier flujo de bytes: el paso por Tor es [`cebolla`].
//!
//! Los dos lados desconfían: quien da comprueba la invitación en cada petición y no acepta rutas, solo
//! números de su catálogo; quien recibe mide y limpia todo lo que le llega antes de escribir.

#[cfg(test)]
use undaload_encierro as _;

pub mod anfitrion;
pub mod catalogo;
#[cfg(feature = "tor")]
pub mod cebolla;
pub mod filtro;
pub mod invitacion;
pub mod lector;
pub mod lugar;
pub mod paquete;
pub mod protocolo;
#[cfg(test)]
mod pruebas;
pub mod raiz;
pub mod ritmo;
pub mod torrente;
pub mod visita;
