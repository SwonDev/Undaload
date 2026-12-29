//! Una conexión por donde ha elegido la persona, y por ningún otro sitio.

use std::io;
use std::net::SocketAddr;
use std::num::NonZeroU32;

use socket2::{Domain, Protocol, Socket, Type};
use tokio::net::{TcpSocket, TcpStream};

/// Conecta con `a` por `por`, que es una interfaz o un proxy ([`super::proxy`]), o por donde diga el sistema si no hay
/// nada elegido.
///
/// # Errors
/// Si no contesta, o no está: entonces no se prueba por otro sitio.
pub async fn conectar_por(a: SocketAddr, por: Option<&str>) -> io::Result<TcpStream> {
    match por {
        Some(por) if super::proxy::lo_es(por) => super::proxy::conectar(a, por).await,
        _ => por_interfaz(a, por).await,
    }
}

pub(super) async fn por_interfaz(a: SocketAddr, interfaz: Option<&str>) -> io::Result<TcpStream> {
    let Some(interfaz) = interfaz else {
        return TcpStream::connect(a).await;
    };
    let nombre = std::ffi::CString::new(interfaz)?;
    // SAFETY: es una cadena terminada en cero que vive durante la llamada.
    let indice = NonZeroU32::new(unsafe { libc::if_nametoindex(nombre.as_ptr()) })
        .ok_or(io::ErrorKind::NetworkUnreachable)?;
    let s = Socket::new(Domain::for_address(a), Type::STREAM, Some(Protocol::TCP))?;
    if a.is_ipv4() {
        s.bind_device_by_index_v4(Some(indice))?;
    } else {
        s.bind_device_by_index_v6(Some(indice))?;
    }
    s.set_nonblocking(true)?;
    TcpSocket::from_std_stream(s.into()).connect(a).await
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Un servidor de este Mac contesta por `lo0`: la conexión va por la que se le dice o no va.
    #[tokio::test]
    async fn se_conecta_por_la_interfaz_o_no_se_conecta() {
        let escucha = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("puerto");
        let a = escucha.local_addr().expect("dirección");
        assert!(conectar_por(a, None).await.is_ok());
        assert!(conectar_por(a, Some("lo0")).await.is_ok());
        assert!(conectar_por(a, Some("utun-que-no-existe")).await.is_err());
    }
}
