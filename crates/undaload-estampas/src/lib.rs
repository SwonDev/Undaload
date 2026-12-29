//! Las miniaturas de Undaload: de un título a una escena, y de una escena a un mapa que dice cuántos puntos
//! van en cada sitio. El acabado (la malla, las tintas, el agua) lo pone el sombreador de la app.
//!
//! - [`entender`]: qué dice el título, con un léxico propio en castellano y en inglés.
//! - [`Escena`]: quién sale, dónde, a qué hora, con qué tiempo y qué pasa.
//! - [`Mapa`]: la escena dibujada, lista para el sombreador.
//!
//! La misma obra da siempre la misma escena, y sus temporadas, variaciones de ella.

#[cfg(test)]
use undaload_encierro as _;

pub mod acabado;
mod adultos;
mod azar;
mod encuadre;
mod entender;
mod escena;
mod fondo;
mod foto;
mod mapa;
mod mirar;
#[cfg(any(test, feature = "lamina"))]
pub mod parecido;
mod significado;
mod sujetos;
mod trazo;

pub use azar::semilla;
pub use entender::{
    Certeza, Clase, Entendido, Obra, ano, de_palabras_pegadas, entender, familia, sin_entrega,
};
pub use escena::{Escena, Gesto, Hora, Lugar, Tiempo, Tinta, VERSION};
pub use foto::{Mirada, Zona};
pub use mapa::{Detalle, Mapa};
pub use mirar::{mirar, que_se_ve};
pub use significado::{Significado, elegir, significados};
pub use sujetos::todos as sujetos;
