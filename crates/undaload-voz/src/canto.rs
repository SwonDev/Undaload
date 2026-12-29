//! De sílabas a sonido.

mod banco;
mod entona;
mod mezcla;

pub use banco::{Ajuste, Banco, BancoRoto};
pub use entona::{Animo, Caracter};

pub(crate) use entona::{Nota, entonar};
pub(crate) use mezcla::encadenar;
