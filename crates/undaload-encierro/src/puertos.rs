//! Por qué puertos se podría llamar a este proceso. Es por lo que pregunta el cortafuegos de macOS.

use std::mem::ManuallyDrop;
use std::net::{SocketAddr, UdpSocket};
use std::os::fd::FromRawFd as _;

use super::es_de_paquetes;

/// Más de los que abre ninguna prueba.
const DESCRIPTORES: i32 = 10_240;

/// Los que esperan conexiones y los que cogen paquetes de cualquiera, como los contaría `lsof`. El que está conectado con
/// alguien no cuenta: macOS tira lo que le manden los demás.
#[must_use]
pub fn abiertos() -> Vec<SocketAddr> {
    (0..DESCRIPTORES).filter_map(abierto).collect()
}

fn abierto(s: i32) -> Option<SocketAddr> {
    let de_paquetes = es_de_paquetes(s);
    if !de_paquetes && !espera_conexiones(s) {
        return None;
    }
    // SAFETY: es un socket, que lo ha dicho macOS, y solo se le pregunta: `ManuallyDrop` no lo cierra. Si entretanto lo
    // cierra su dueño, las preguntas fallan.
    let suyo = ManuallyDrop::new(unsafe { UdpSocket::from_raw_fd(s) });
    let puerto = suyo.local_addr().ok().filter(|a| a.port() != 0)?;
    (!de_paquetes || suyo.peer_addr().is_err()).then_some(puerto)
}

/// En qué puerto está.
pub(super) fn el_de(s: i32) -> Option<u16> {
    // SAFETY: como en [`abierto`].
    let suyo = ManuallyDrop::new(unsafe { UdpSocket::from_raw_fd(s) });
    suyo.local_addr().ok().map(|a| a.port())
}

/// macOS no contesta a `SO_ACCEPTCONN`: se le pregunta en qué estado está.
fn espera_conexiones(s: i32) -> bool {
    /// `TCPS_LISTEN`, de `netinet/tcp_fsm.h`.
    const ESCUCHA: u8 = 1;
    // SAFETY: solo lleva números: con ceros vale.
    let mut como: libc::tcp_connection_info = unsafe { std::mem::zeroed() };
    let mut largo = size_of_val(&como) as libc::socklen_t;
    // SAFETY: `como` tiene los bytes que dice `largo`.
    let fin = unsafe {
        libc::getsockopt(
            s,
            libc::IPPROTO_TCP,
            libc::TCP_CONNECTION_INFO,
            (&raw mut como).cast(),
            &mut largo,
        )
    };
    fin == 0 && como.tcpi_state == ESCUCHA
}
