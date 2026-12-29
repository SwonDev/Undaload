//! Un Internet de mentira en `127.0.0.1`, con un router delante de cada uno. No toca la red: cada dirección
//! «de fuera» es un puerto UDP de este proceso. Quien quiere hablar con otro escribe a la suya de fuera, y
//! aquí se hace lo que harían los dos routers: apuntar a quién ha escrito cada uno y dejar entrar solo lo
//! que viene de alguien a quien ya se escribió, cambiando la dirección por la de fuera.

use std::collections::{HashMap, HashSet};
use std::net::{Ipv4Addr, SocketAddr};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use tokio::net::UdpSocket;

/// Lo que hace el router de cada uno con lo que llega sin haberlo pedido.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Router {
    /// Tiene el puerto abierto.
    Abierto,
    /// Solo deja entrar a quien ya se escribió, por dirección y puerto: lo más corriente en una casa.
    Cerrado,
    /// Como `Cerrado`, y además se traga las llamadas que salen hacia quien no tiene el puerto abierto.
    CerradoYSinLlamar,
}

struct Casa {
    dentro: SocketAddr,
    router: Router,
    fuera: Arc<UdpSocket>,
    escribio_a: HashSet<SocketAddr>,
}

#[derive(Default)]
pub(crate) struct Internet {
    casas: Mutex<HashMap<SocketAddr, Casa>>,
    /// Lo que han parado los routers.
    parados: AtomicUsize,
    tareas: Mutex<Vec<tokio::task::JoinHandle<()>>>,
}

impl Internet {
    /// Una dirección de fuera, sin nadie detrás todavía.
    pub(crate) async fn direccion() -> UdpSocket {
        UdpSocket::bind((Ipv4Addr::LOCALHOST, 0))
            .await
            .expect("puerto de fuera")
    }

    /// Pone un router delante de quien escucha en `dentro`, y dice qué dirección se le ve desde fuera.
    pub(crate) async fn casa(self: &Arc<Self>, dentro: SocketAddr, router: Router) -> SocketAddr {
        self.casa_en(Self::direccion().await, dentro, router)
    }

    pub(crate) fn casa_en(
        self: &Arc<Self>,
        fuera: UdpSocket,
        dentro: SocketAddr,
        router: Router,
    ) -> SocketAddr {
        let fuera = Arc::new(fuera);
        let direccion = fuera.local_addr().expect("dirección de fuera");
        self.casas.lock().expect("casas").insert(
            direccion,
            Casa {
                dentro,
                router,
                fuera: fuera.clone(),
                escribio_a: HashSet::new(),
            },
        );
        let red = Arc::downgrade(self);
        let tarea = tokio::spawn(async move {
            let mut datos = vec![0; 2048];
            while let Ok((n, quien)) = fuera.recv_from(&mut datos).await {
                let Some(red) = red.upgrade() else { return };
                if let Some((por, a)) = red.pasa(quien, direccion, &datos[..n]) {
                    let _ = por.send_to(&datos[..n], a).await;
                }
            }
        });
        self.tareas.lock().expect("tareas").push(tarea);
        direccion
    }

    pub(crate) fn parados(&self) -> usize {
        self.parados.load(Ordering::Relaxed)
    }

    /// Por dónde sigue y hasta dónde llega lo que `quien` manda a `destino`, si llega.
    fn pasa(
        &self,
        quien: SocketAddr,
        destino: SocketAddr,
        datos: &[u8],
    ) -> Option<(Arc<UdpSocket>, SocketAddr)> {
        let mut casas = self.casas.lock().expect("casas");
        let abierto = casas.get(&destino)?.router == Router::Abierto;
        let (suya, casa) = casas.iter_mut().find(|(_, c)| c.dentro == quien)?;
        let suya = *suya;
        // Una llamada de uTP: tipo 4, versión 1.
        let llama = datos.first() == Some(&0x41);
        casa.escribio_a.insert(destino);
        let por = casa.fuera.clone();
        let tragada = llama && !abierto && casa.router == Router::CerradoYSinLlamar;
        let otra = casas.get(&destino)?;
        if tragada || !abierto && !otra.escribio_a.contains(&suya) {
            self.parados.fetch_add(1, Ordering::Relaxed);
            return None;
        }
        Some((por, otra.dentro))
    }
}

impl Drop for Internet {
    fn drop(&mut self) {
        for tarea in self.tareas.lock().expect("tareas").drain(..) {
            tarea.abort();
        }
    }
}
