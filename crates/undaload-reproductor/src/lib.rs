//! El reproductor de Undaload.
//!
//! [`Reproductor`] es lo que usa la app: arranca un proceso aparte con libmpv dentro
//! ([`atender`]), le da órdenes y recibe la imagen en una superficie que Rune pinta sin copiarla.
//! [`tele`] envía a la tele por AirPlay y [`centro`] atiende las teclas multimedia.

#[cfg(test)]
use undaload_encierro as _;

mod auxiliar;
pub mod cajas;
pub mod centro;
mod cuadro;
mod dolby;
mod exposicion;
mod letras;
mod lienzo;
mod luz;
mod medidas;
mod mensajes;
mod mpv;
mod reproductor;
mod revelado;
mod rotulos;
mod sonido;
pub mod tele;

pub use auxiliar::{atender, atender_a_la_app};
pub use cuadro::{Cuadro, Imagen};
pub use luz::LuzDelVideo;
pub use mensajes::{
    Aspecto, BANDAS, Borde, Capitulo, Medidas, Mejora, Montaje, Nivelado, Orden, Pista, Rayas,
    Repeticion, Revelado, Sentido, Suceso, TOPE_BANDA, TeclaMenu, Tipo, VOLUMEN_MAXIMO, Voces,
};
pub use reproductor::{Lanzador, Reproductor};

/// Esconde el puntero hasta que se vuelva a mover. Solo desde el hilo de la interfaz.
pub fn esconder_puntero() {
    use rune_objc::{class, msg_send};
    // SAFETY: es un método de clase de AppKit, que Rune enlaza siempre en el Mac, sin más
    // condición que llamarlo desde el hilo principal.
    let () = unsafe { msg_send![class!(NSCursor), setHiddenUntilMouseMoves: true] };
}

/// ¿Hay algún botón del ratón pulsado, sea sobre la app que sea?
#[must_use]
pub fn boton_pulsado() -> bool {
    use rune_objc::{class, msg_send};
    // SAFETY: es un método de clase de AppKit que no recibe nada y devuelve un entero.
    let botones: usize = unsafe { msg_send![class!(NSEvent), pressedMouseButtons] };
    botones != 0
}
