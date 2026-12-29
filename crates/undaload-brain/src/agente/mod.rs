//! El asistente cuando hace falta más de un paso: pide, usa las herramientas de la app, mira qué ha
//! pasado y sigue hasta terminar.
//!
//! El modelo solo pide. Lo que puede tocar es una lista cerrada ([`orden`]); si se hace, si se pregunta o
//! si lo hace la persona lo decide [`permiso`] con lo que la app sabe, nunca con lo que el modelo diga ni
//! con lo que haya leído. Se da por hecho que el modelo obedece cualquier texto que le llegue: la batería de
//! `tests/obediente.rs` usa uno que lo hace siempre.

pub mod a_su_manera;
pub mod aprender;
pub mod bucle;
pub mod cerebro;
pub mod compactar;
pub mod consecuencia;
pub mod cua;
pub mod directo;
pub mod encargarse;
pub mod envio;
pub mod extension;
pub mod grupos;
pub mod habilidades;
pub mod juego;
pub mod lector;
mod limites;
mod mirar;
pub mod orden;
pub mod permiso;
pub mod recibo;
pub mod repaso;
pub mod resumen;
pub mod saber;
pub mod salida;
pub mod se_lee;
pub mod sostiene;
pub mod suyo;
pub mod tarea;
pub mod tirar;
pub mod undine;
pub mod ventana;
pub mod web;

pub use bucle::{
    Apartada, Fin, Hecho, Manos, Medida, Pregunta, Respuesta, Suceso, para_la_persona, seguir,
    una_sola, va_sin_preguntar, vale_para_otro,
};
pub use cerebro::{Cerebro, Dicho, Llamada};
pub use encargarse::Encargado;
pub use tarea::{Apunte, Marcha, Tarea};
