//! El taller: donde se abre lo que viene de fuera para enseñarlo.
//!
//! La app nunca decodifica una página, una foto ni un PDF. Se los pasa ya abiertos a un proceso aparte
//! ([`atender`]), encerrado, sin red, sin las carpetas de la persona y sin poder escribir. De vuelta llegan
//! píxeles en memoria compartida ([`Lamina`]), texto y datos, siempre con límites. Si un archivo lo tumba, lo
//! cuelga o lo hincha, se cierra, se arranca otro y solo falla lo de ese archivo.
//!
//! Cómo se usa y cómo se le añade un formato: `LEEME.md`.

#[cfg(test)]
use undaload_encierro as _;

mod canal;
mod lamina;
mod lector;
mod mensajes;
mod oficio;
mod ojos;
pub mod parrafos;
mod previa;
mod remiendo;
mod taller;

pub use lamina::Lamina;
pub use lector::{Leido, ParaLeer, como_pagina, leer_texto, leer_texto_con, preparado, seguido};
pub use mensajes::{
    CampoPdf, Clase, ClaseCampo, ComoMarca, DatosMalla, DatosPdf, Detalle, EnlacePdf, Entrada,
    Envoltura, Fallo, FichaComic, Formato, Guardar, Indice, IrPdf, MarcaPdf, Medida, Mirada,
    Muestra, PaginaPdf, Pintar, PuntoPdf, Rellenos, Renglon, Retoque, Sentido, Toma,
};
pub use oficio::{atender, le_toca};
pub use ojos::{en_otro_proceso, hay_otro_proceso, mirar, que_se_ve};
pub use previa::vista_previa;
pub use remiendo::{Remiendo, remendar};
pub use taller::{Cancelador, Documento, Espera, Lanzador, Limites, Taller, Urgencia, VECINOS};
pub use undaload_lectura as lectura;
pub use undaload_lectura::ParteLarga;
pub use undaload_lectura::escribir::Envase;
pub use undaload_lectura::malla::Mirada3d;
pub use undaload_melodia as melodia;
