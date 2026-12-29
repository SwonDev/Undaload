//! Lee un vídeo de otro sitio, de un servidor de casa o de una web, como si fuera un archivo: por donde se le pida y sin bajarlo entero.
//!
//! Mientras se está en pausa nadie lee, y los servidores cortan a quien no lee. Por eso un corte no es un fallo: se
//! vuelve a pedir desde donde se iba. Solo se rinde cuando insiste sin que llegue nada.

use std::io::{Error, SeekFrom};
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll, ready};
use std::time::Duration;

use reqwest::Response;
use tokio::io::{AsyncRead, AsyncSeek, ReadBuf};
use tokio_util::bytes::{Buf as _, Bytes};

use super::{Cliente, Fallo};

/// Lo que tarda en saberse por dónde se puede leer.
pub(crate) type Abriendo<'a> =
    Pin<Box<dyn Future<Output = Result<(Response, u64), Fallo>> + Send + 'a>>;

/// Algo que se puede pedir desde cualquier byte.
pub(crate) trait PorRangos: Send + Sync {
    /// Lo que hay desde ese byte, y cuánto mide entero. Puede no traer todo lo que queda: al acabarse se pide más.
    fn desde(&self, aqui: u64) -> Abriendo<'_>;

    /// Lo que ya se tiene desde ese byte, sin pedirlo.
    fn guardado(&self, _aqui: u64) -> Option<Bytes> {
        None
    }

    /// Ha llegado eso, que empieza en ese byte: por si se quiere guardar.
    fn guardar(&self, _aqui: u64, _trozo: &Bytes) {}

    /// Lo que puede callar a medias antes de darlo por cortado.
    fn paciencia(&self) -> Duration {
        SIN_DATOS
    }
}

/// Sin recibir nada en este rato, se da por cortado.
const SIN_DATOS: Duration = Duration::from_secs(20);
/// Lo que se espera antes de cada nuevo intento.
const INTENTOS: [Duration; 4] = [
    Duration::from_millis(200),
    Duration::from_secs(1),
    Duration::from_secs(3),
    Duration::from_secs(6),
];

/// Algo que se puede leer de un servidor.
#[derive(Clone)]
pub(crate) struct EnServidor {
    pub(crate) cliente: Arc<Cliente>,
    pub(crate) camino: String,
}

impl PorRangos for EnServidor {
    fn desde(&self, aqui: u64) -> Abriendo<'_> {
        Box::pin(self.cliente.abrir_desde(&self.camino, aqui))
    }
}

type Paso = Pin<Box<dyn Future<Output = std::io::Result<(Option<Response>, Bytes)>> + Send>>;

pub(crate) struct LectorLejano {
    de: Arc<dyn PorRangos>,
    total: u64,
    aqui: u64,
    abierta: Option<Response>,
    paso: Option<Paso>,
    hay: Bytes,
}

impl EnServidor {
    /// Lo abre por el principio y dice cuánto mide.
    pub(crate) async fn abrir(&self) -> Result<(LectorLejano, u64), Fallo> {
        let (abierta, total) = self.cliente.abrir_desde(&self.camino, 0).await?;
        let lector = LectorLejano::nuevo(Arc::new(self.clone()), total, Some(abierta));
        Ok((lector, total))
    }
}

impl LectorLejano {
    /// Por el principio. Con `abierta`, lo que ya se ha pedido desde ahí.
    pub(crate) fn nuevo(de: Arc<dyn PorRangos>, total: u64, abierta: Option<Response>) -> Self {
        Self {
            de,
            total,
            aqui: 0,
            abierta,
            paso: None,
            hay: Bytes::new(),
        }
    }
}

/// El trozo que va en `aqui`. Sigue con lo que hubiera abierto y, si se ha cortado, lo vuelve a pedir.
async fn siguiente(
    de: Arc<dyn PorRangos>,
    mut abierta: Option<Response>,
    aqui: u64,
    total: u64,
) -> std::io::Result<(Option<Response>, Bytes)> {
    let mut intentos = INTENTOS.iter();
    if abierta.is_none()
        && let Some(trozo) = de.guardado(aqui)
    {
        return Ok((None, trozo));
    }
    loop {
        if let Some(mut r) = abierta.take()
            && let Ok(Ok(Some(trozo))) = tokio::time::timeout(de.paciencia(), r.chunk()).await
            && !trozo.is_empty()
        {
            de.guardar(aqui, &trozo);
            return Ok((Some(r), trozo));
        }
        match de.desde(aqui).await {
            // Si ahora mide otra cosa, lo han cambiado: lo que siguiera ya no encajaría con lo leído.
            Ok((_, otro)) if otro != total => {
                return Err(Error::other("El vídeo ha cambiado en el servidor"));
            }
            Ok((r, _)) => abierta = Some(r),
            Err(Fallo::NoContesta) => {}
            Err(e) => return Err(Error::other(e.to_string())),
        }
        let Some(espera) = intentos.next() else {
            return Err(Error::other(Fallo::NoContesta.to_string()));
        };
        if abierta.is_none() {
            tokio::time::sleep(*espera).await;
        }
    }
}

impl AsyncRead for LectorLejano {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<std::io::Result<()>> {
        let yo = self.get_mut();
        if yo.hay.is_empty() {
            if yo.aqui >= yo.total {
                return Poll::Ready(Ok(()));
            }
            let paso = yo.paso.get_or_insert_with(|| {
                Box::pin(siguiente(
                    yo.de.clone(),
                    yo.abierta.take(),
                    yo.aqui,
                    yo.total,
                ))
            });
            let fin = ready!(paso.as_mut().poll(cx));
            yo.paso = None;
            let (abierta, trozo) = fin?;
            yo.abierta = abierta;
            // Más de lo que dijo que medía no se lee.
            let cabe = usize::try_from(yo.total - yo.aqui).unwrap_or(usize::MAX);
            yo.hay = trozo;
            yo.hay.truncate(cabe);
        }
        let n = yo.hay.len().min(buf.remaining());
        buf.put_slice(&yo.hay[..n]);
        yo.hay.advance(n);
        yo.aqui += n as u64;
        Poll::Ready(Ok(()))
    }
}

impl AsyncSeek for LectorLejano {
    fn start_seek(self: Pin<&mut Self>, a: SeekFrom) -> std::io::Result<()> {
        let yo = self.get_mut();
        let destino = match a {
            SeekFrom::Start(n) => Some(n),
            SeekFrom::End(n) => yo.total.checked_add_signed(n),
            SeekFrom::Current(n) => yo.aqui.checked_add_signed(n),
        };
        let destino = destino.ok_or_else(|| Error::other("Ese sitio no existe"))?;
        if destino != yo.aqui {
            yo.aqui = destino;
            (yo.abierta, yo.paso) = (None, None);
            yo.hay.clear();
        }
        Ok(())
    }

    fn poll_complete(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<std::io::Result<u64>> {
        Poll::Ready(Ok(self.aqui))
    }
}
