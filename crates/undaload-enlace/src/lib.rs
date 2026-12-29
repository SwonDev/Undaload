//! Mandar un archivo a quien no tiene Undaload.
//!
//! La persona pasa un enlace. Quien lo abre en su navegador ve qué es y lo guarda, y los datos van de este Mac a ese
//! navegador, cifrados, sin pasar por ningún servidor. Si se corta, sigue por donde iba.
//!
//! - [`llave`] es el secreto del enlace: va detrás de la `#`, que el navegador no manda a nadie, y de él salen la sala
//!   donde se encuentran y la clave de lo que se dicen.
//! - [`repetidor`] habla con los repetidores públicos de Nostr. Solo ven quién se conecta, cuándo y un mensaje cifrado.
//! - [`punta`] es la conexión directa (WebRTC) y [`reparto`] lo que se dice por ella.
//!
//! Este crate no abre ninguna conexión por su cuenta: por dónde se sale lo da la app con [`Camino`].

#[cfg(test)]
use undaload_encierro as _;

pub mod llave;
pub mod nostr;
mod punta;
mod reparto;
mod repetidor;
mod stun;

use std::io;
use std::net::SocketAddr;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

use tokio::io::{AsyncRead, AsyncWrite};
use tokio::net::UdpSocket;
use tokio::sync::{mpsc, watch};
use tokio_util::sync::CancellationToken;

pub use llave::Llave;

/// Lo que vale un enlace.
pub const DURA: Duration = Duration::from_secs(24 * 3600);
/// Por cuántos repetidores se avisan. Con que quede uno, basta.
const REPETIDORES: usize = 3;
/// Lo que se espera a que contesten al crear el enlace.
const PLAZO_REPETIDORES: Duration = Duration::from_secs(8);

/// Lo que se manda.
pub trait Cosa: Send + Sync + 'static {
    /// Cómo se llama el archivo que guardará el otro.
    fn nombre(&self) -> String;
    fn tamano(&self) -> u64;
    /// `largo` bytes desde `desde`. Bloquea.
    ///
    /// # Errors
    /// Si ya no es lo que se eligió, o no se puede leer.
    fn leer(&self, desde: u64, largo: usize) -> io::Result<Vec<u8>>;
}

/// Una conexión cifrada con un servidor.
pub trait Hilo: AsyncRead + AsyncWrite + Send + Unpin {}
impl<T: AsyncRead + AsyncWrite + Send + Unpin> Hilo for T {}

type Futuro<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// Por dónde se sale: la conexión de siempre, la VPN elegida o, en las pruebas, este mismo Mac.
pub trait Camino: Send + Sync + 'static {
    /// Una conexión por TLS con ese servidor.
    fn cifrada<'a>(&'a self, servidor: &'a str) -> Futuro<'a, io::Result<Box<dyn Hilo>>>;
    /// Un enchufe por cada dirección de este Mac por la que se puede llegar al otro.
    fn enchufes(&self) -> Futuro<'_, io::Result<Vec<UdpSocket>>>;
    /// Quién dice la dirección que se ve desde fuera. Vacío, si no se pregunta.
    fn stun(&self) -> Futuro<'_, Vec<SocketAddr>>;
}

/// Cómo va un envío.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Marcha {
    /// Nadie lo ha abierto todavía.
    Esperando,
    /// Lo ha abierto: ve qué es y no ha dicho que lo guarde.
    Mirando,
    Bajando {
        van: u64,
        total: u64,
    },
    /// Se ha ido a medias. Si vuelve a abrirlo, sigue.
    Cortado {
        van: u64,
        total: u64,
    },
    /// Lo tiene entero.
    Entregado,
    /// Ya no vale.
    Caducado,
    /// Lo ha quitado la persona.
    Quitado,
    /// Lo que se mandaba ha cambiado o ya no está.
    YaNoEsta,
}

impl Marcha {
    /// Ya no va a pasar nada más.
    #[must_use]
    pub fn acabada(&self) -> bool {
        matches!(
            self,
            Self::Entregado | Self::Caducado | Self::Quitado | Self::YaNoEsta
        )
    }
}

/// Por qué no hay enlace.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fallo {
    /// No contesta ningún repetidor: sin ellos no se encontrarían.
    SinRepetidores,
    /// No se puede leer lo que se quiere mandar.
    NoSeLee,
}

/// Un enlace que se puede dar.
#[derive(Debug)]
pub struct Enlace {
    pub direccion: String,
    pub marcha: watch::Receiver<Marcha>,
    corte: CancellationToken,
}

impl Enlace {
    /// Con qué quitarlo desde otro sitio.
    #[must_use]
    pub fn para_quitar(&self) -> CancellationToken {
        self.corte.clone()
    }

    /// Deja de valer, también para quien lo esté bajando.
    pub fn quitar(&self) {
        self.corte.cancel();
    }
}

impl Drop for Enlace {
    fn drop(&mut self) {
        self.corte.cancel();
    }
}

/// Prepara un enlace en `pagina` para `cosa`. Vale hasta que alguien lo baje entero, pase [`DURA`] o se quite, y
/// mientras la app esté abierta.
///
/// # Errors
/// Si no se puede leer o no hay con qué encontrarse. Entonces no se ha creado nada.
pub async fn crear(
    cosa: Arc<dyn Cosa>,
    camino: Arc<dyn Camino>,
    repetidores: &[String],
    pagina: &str,
) -> Result<Enlace, Fallo> {
    let que = cosa.clone();
    let largo = usize::try_from(cosa.tamano().min(1)).unwrap_or(0);
    let se_lee = tokio::task::spawn_blocking(move || que.leer(0, largo)).await;
    if !matches!(se_lee, Ok(Ok(_))) {
        return Err(Fallo::NoSeLee);
    }
    let llave = Arc::new(Llave::nueva());
    let (corte, oyen) = (CancellationToken::new(), CancellationToken::new());
    let (pide, piden) = mpsc::channel(16);
    let sala = repetidor::Sala::abrir(&camino, repetidores, &llave, pide, &oyen);
    let sala = tokio::time::timeout(PLAZO_REPETIDORES, sala.lista(REPETIDORES));
    let Ok(Some(sala)) = sala.await else {
        oyen.cancel();
        return Err(Fallo::SinRepetidores);
    };
    let direccion = llave.enlace(pagina, &sala.buenos());
    let (dice, marcha) = watch::channel(Marcha::Esperando);
    let reparto = reparto::Reparto {
        cosa,
        camino,
        sala,
        dice,
        corte: corte.clone(),
        oyen,
    };
    tokio::spawn(reparto.atender(piden));
    Ok(Enlace {
        direccion,
        marcha,
        corte,
    })
}
