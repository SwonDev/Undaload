//! Una conexión por Tor que se da cuenta de que no le contestan.
//!
//! Si el camino se corta con ella ya abierta, nadie lo dice: lo que se pidió se queda esperando hasta que se cansa quien
//! lo pidió, y eso puede ser un minuto. Aquí se mira si después de pedir algo no llega nada, ni por esta ni por ninguna
//! otra, y entonces se comprueba si es cosa de Tor. Si lo es, se corta ya, que por ahí no va a llegar.

use std::io;
use std::pin::Pin;
use std::sync::{Arc, Weak};
use std::task::{Context, Poll};
use std::time::Duration;

use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::time::{Instant, Sleep, sleep};

use super::vigia::{Cliente, Conexion};
use super::{RedPrivada, RedPrivadaInner, abrir};

/// Lo que puede callar un servidor sin que extrañe.
const CALLA: Duration = Duration::from_secs(10);
/// Hay webs que tardan en contestar a propósito: por ellas no se está comprobando todo el rato.
const YA_COMPROBADO: Duration = Duration::from_secs(60);
/// Cada cuánto se mira si ya se sabe algo.
const MIRAR: Duration = Duration::from_secs(1);

pub(super) struct Atenta {
    dentro: Conexion,
    red: Weak<RedPrivadaInner>,
    /// Por cuál se abrió. Si ya no es el de ahora, por esta no llega nada más.
    cliente: Arc<dyn Cliente>,
    /// Hay algo pedido, y cuándo toca mirar.
    espera: Option<Pin<Box<Sleep>>>,
}

impl Atenta {
    pub fn nueva(dentro: Conexion, red: &RedPrivada, cliente: Arc<dyn Cliente>) -> Self {
        Self {
            dentro,
            red: Arc::downgrade(&red.inner),
            cliente,
            espera: None,
        }
    }

    /// Lleva un rato callada. Dice si ya no vale.
    fn calla(&self) -> bool {
        let Some(inner) = self.red.upgrade() else {
            return true;
        };
        let red = RedPrivada { inner };
        if !red.sigue_siendo(&self.cliente) {
            return true;
        }
        let hace = |cuando: Option<Instant>, cuanto| cuando.is_none_or(|c| c.elapsed() >= cuanto);
        if hace(*abrir(&red.inner.oido), CALLA)
            && hace(*abrir(&red.inner.comprobado), YA_COMPROBADO)
        {
            red.dudar(&self.cliente);
        }
        false
    }
}

impl AsyncRead for Atenta {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        a: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        if let Poll::Ready(fin) = Pin::new(&mut self.dentro).poll_read(cx, a) {
            self.espera = None;
            if let Some(red) = self.red.upgrade() {
                *abrir(&red.oido) = Some(Instant::now());
            }
            return Poll::Ready(fin);
        }
        while let Some(espera) = &mut self.espera {
            if espera.as_mut().poll(cx).is_pending() {
                break;
            }
            if self.calla() {
                self.espera = None;
                return Poll::Ready(Err(io::ErrorKind::ConnectionReset.into()));
            }
            self.espera = Some(Box::pin(sleep(MIRAR)));
        }
        Poll::Pending
    }
}

impl AsyncWrite for Atenta {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        que: &[u8],
    ) -> Poll<io::Result<usize>> {
        let fin = Pin::new(&mut self.dentro).poll_write(cx, que);
        if self.espera.is_none() && matches!(fin, Poll::Ready(Ok(_))) {
            self.espera = Some(Box::pin(sleep(CALLA)));
            // Quien lee puede llevar rato dormido: que vuelva a mirar, y se entere de cuándo le toca.
            cx.waker().wake_by_ref();
        }
        fin
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.dentro).poll_flush(cx)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.dentro).poll_shutdown(cx)
    }
}
