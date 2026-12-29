//! Las conexiones TCP abiertas por la app, tal como las cuenta macOS.

use std::os::fd::{AsRawFd as _, FromRawFd as _, OwnedFd, RawFd};

use libc::{c_int, c_void, socklen_t};
use socket2::SockRef;

use undaload_sources::net::ip_es_local;

use super::{Cual, Mirada};

/// `TCPS_ESTABLISHED`, de `<netinet/tcp_fsm.h>`.
const ESTABLECIDA: u8 = 4;
/// `TCPCI_OPT_TIMESTAMPS`, de `<netinet/tcp.h>`.
const CON_MARCAS: u32 = 1;

/// Una conexión de la app con otro equipo.
pub(super) struct Abierta {
    pub(super) descriptor: RawFd,
    /// Sus paquetes llevan la hora. Sin eso macOS no sabe el retardo de lo que recibe.
    pub(super) con_marcas: bool,
    pub(super) mirada: Mirada,
}

impl Abierta {
    /// Fija lo que puede tener de camino. Si entre tanto se ha cerrado y su número es ya de otra, no hace nada.
    pub(super) fn poner_ventana(&self, bytes: u32) {
        // SAFETY: duplicar un descriptor que ya no existe solo falla.
        let suyo = unsafe { libc::fcntl(self.descriptor, libc::F_DUPFD_CLOEXEC, 0) };
        if suyo < 0 {
            return;
        }
        // SAFETY: lo acaba de dar `fcntl` y no lo tiene nadie más. Mientras viva, el número no cambia de dueño.
        let suyo = unsafe { OwnedFd::from_raw_fd(suyo) };
        if cual(suyo.as_raw_fd()) == Some(self.mirada.cual) {
            // Si no se puede, sigue como estaba.
            let _ = SockRef::from(&suyo).set_recv_buffer_size(bytes as usize);
        }
    }
}

/// Si pasa por la línea: lo que va y viene de los aparatos de casa no la ocupa.
fn pasa_por_la_linea(ip: std::net::IpAddr) -> bool {
    // La máquina virtual con la que mide `scripts/banco/lejos.py`.
    #[cfg(test)]
    if std::env::var("UNDALOAD_BANCO_SERVIDOR").is_ok_and(|s| s == ip.to_string()) {
        return true;
    }
    !ip_es_local(ip)
}

/// Las que hay ahora por la línea y dicen cómo está.
pub(super) fn abiertas() -> Vec<Abierta> {
    descriptores()
        .into_iter()
        .filter_map(leer)
        .filter(|a| a.con_marcas && pasa_por_la_linea(a.mirada.cual.1.ip()))
        .collect()
}

fn leer(descriptor: RawFd) -> Option<Abierta> {
    let datos = datos(descriptor)?;
    if datos.estado() != ESTABLECIDA {
        return None;
    }
    Some(Abierta {
        descriptor,
        con_marcas: datos.opciones() & CON_MARCAS != 0,
        mirada: Mirada {
            cual: cual(descriptor)?,
            retardo: datos.retardo(),
            al_enviar: datos.al_enviar(),
            recibido: datos.recibido(),
            sin_leer: sin_leer(descriptor),
        },
    })
}

#[cfg(test)]
pub(super) fn de_prueba(una: &std::net::TcpStream) -> Option<Abierta> {
    descriptores()
        .into_iter()
        .find(|d| *d == una.as_raw_fd())
        .and_then(leer)
}

/// Los descriptores de la app que son conexiones o parecidos.
fn descriptores() -> Vec<RawFd> {
    let uno = size_of::<libc::proc_fdinfo>();
    let pedir = |lista: *mut c_void, cabe: usize| {
        // SAFETY: `lista` es nula, y entonces solo dice cuánto haría falta, o tiene sitio para `cabe` bytes.
        unsafe {
            libc::proc_pidinfo(
                libc::getpid(),
                libc::PROC_PIDLISTFDS,
                0,
                lista,
                c_int::try_from(cabe).unwrap_or(c_int::MAX),
            )
        }
    };
    let cabe = usize::try_from(pedir(std::ptr::null_mut(), 0)).unwrap_or(0) / uno;
    let mut lista: Vec<libc::proc_fdinfo> = Vec::with_capacity(cabe);
    let escrito = pedir(lista.as_mut_ptr().cast(), cabe * uno);
    let hay = usize::try_from(escrito).unwrap_or(0) / uno;
    // SAFETY: el sistema ha escrito `hay` fichas enteras, que caben.
    unsafe { lista.set_len(hay.min(cabe)) };
    lista
        .iter()
        .filter(|f| f.proc_fdtype == libc::PROX_FDTYPE_SOCKET as u32)
        .map(|f| f.proc_fd)
        .collect()
}

/// Lo que dice macOS de una conexión TCP. La ficha de `libc` no vale: cuenta cada bit de TFO como un número.
struct Datos([u32; 28]);

impl Datos {
    /// `tcpi_state`, `tcpi_options`, `tcpi_rttcur`, `tcpi_srtt` y `tcpi_rxbytes` de `struct tcp_connection_info`, en
    /// `<netinet/tcp.h>`, contando de cuatro en cuatro bytes.
    fn estado(&self) -> u8 {
        self.0[0].to_ne_bytes()[0]
    }

    fn opciones(&self) -> u32 {
        self.0[1]
    }

    fn retardo(&self) -> u32 {
        self.0[10]
    }

    fn al_enviar(&self) -> u32 {
        self.0[11]
    }

    fn recibido(&self) -> u64 {
        u64::from(self.0[22]) | u64::from(self.0[23]) << 32
    }
}

/// Nada si no es una conexión TCP.
fn datos(descriptor: RawFd) -> Option<Datos> {
    let mut datos = Datos([0; 28]);
    let mut largo = size_of_val(&datos.0) as socklen_t;
    // SAFETY: con un descriptor que no es una conexión, o que ya no está, falla; y no escribe más de `largo` bytes.
    let fin = unsafe {
        libc::getsockopt(
            descriptor,
            libc::IPPROTO_TCP,
            libc::TCP_CONNECTION_INFO,
            datos.0.as_mut_ptr().cast(),
            &raw mut largo,
        )
    };
    (fin == 0 && largo as usize == size_of_val(&datos.0)).then_some(datos)
}

/// Los bytes que ya han llegado y nadie ha leído.
fn sin_leer(descriptor: RawFd) -> usize {
    let mut bytes: c_int = 0;
    let mut largo = size_of_val(&bytes) as socklen_t;
    // SAFETY: escribe un número, que es lo que mide `bytes`; si el descriptor ya no está, falla.
    let fin = unsafe {
        libc::getsockopt(
            descriptor,
            libc::SOL_SOCKET,
            libc::SO_NREAD,
            (&raw mut bytes).cast(),
            &raw mut largo,
        )
    };
    usize::try_from(bytes)
        .ok()
        .filter(|_| fin == 0)
        .unwrap_or(0)
}

fn cual(descriptor: RawFd) -> Option<Cual> {
    // SAFETY: solo se le pregunta por sus direcciones; si el descriptor ya no está, falla.
    let suyo = unsafe { std::os::fd::BorrowedFd::borrow_raw(descriptor) };
    let suyo = SockRef::from(&suyo);
    let canonica = |d: socket2::SockAddr| {
        let d = d.as_socket()?;
        Some(std::net::SocketAddr::new(d.ip().to_canonical(), d.port()))
    };
    Some((
        canonica(suyo.local_addr().ok()?)?,
        canonica(suyo.peer_addr().ok()?)?,
    ))
}
