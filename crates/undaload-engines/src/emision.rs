//! Servidor HTTP con el que el reproductor lee una descarga, aunque aún esté bajando.
//!
//! Escucha solo en este Mac. Cada archivo tiene su propia dirección, imposible de adivinar, y vive
//! lo que su [`Emision`]: al soltarla la dirección deja de existir y las conexiones abiertas se
//! cortan, para que un reproductor cerrado no siga pidiendo trozos. Para enviar a la tele se abre
//! otra escucha en la red de casa ([`EnCasa`]) que dura lo que el envío, solo da ese archivo con sus
//! subtítulos y solo se los da a esa tele.

use std::collections::HashMap;
use std::io::{Cursor, SeekFrom};
use std::net::{IpAddr, Ipv4Addr};
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use librqbit::Session;
use librqbit::api::TorrentIdOrHash;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncSeek, AsyncSeekExt, AsyncWrite, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{OnceCell, Semaphore, watch};

use crate::Result;
use crate::compartir::codificar_url;
use crate::servidores::EnServidor;
use crate::video::{Lejano, ListaLejana, ParteDeLista};

/// Conexiones a la vez de cada escucha: un reproductor usa dos o tres.
const CONEXIONES: usize = 32;
/// Un torrent presta a la vez pocas lecturas, y son las mismas que usa para guardar lo que baja: si
/// se agotan, la descarga se para. Los archivos pequeños, que son los subtítulos y pueden ser
/// muchos, hacen cola aquí.
const PEQUENOS_A_LA_VEZ: usize = 2;
const PEQUENO: u64 = 8 * 1024 * 1024;
const PLAZO_CABECERAS: Duration = Duration::from_secs(15);
const MAX_CABECERAS: usize = 64 * 1024;
/// Cada cuánto se mira si hay más de lo que se está escribiendo.
const ESPERA_MAS: Duration = Duration::from_millis(150);
const LISTA_HLS: &str = "application/vnd.apple.mpegurl";

trait Lector: AsyncRead + AsyncSeek + Send {}
impl<T: AsyncRead + AsyncSeek + Send> Lector for T {}

#[derive(Clone)]
enum Donde {
    /// Algo corto que ya se tiene entero: una muestra, unos subtítulos.
    Memoria(Arc<[u8]>),
    /// Dentro de un torrent: lo que falte se pide antes que lo demás.
    Torrent {
        session: Arc<Session>,
        id: TorrentIdOrHash,
        indice: usize,
        tamano: u64,
        /// Dónde está en disco; vale cuando ya ha bajado entero.
        ruta: PathBuf,
    },
    /// Lo que ya ha bajado de un torrent, sin pedir lo que falta.
    Bajado(Bajado),
    /// Lo que va dejando en el disco otro motor. A quien llega a algo que falta se le hace esperar, y se pide
    /// antes.
    Llegando(Llegando),
    /// Un archivo entero en disco.
    Disco(PathBuf),
    /// Los trozos de una conversión, que siguen llegando. Se piden por su nombre.
    Trozos(PathBuf),
    /// Un solo archivo que aún se está escribiendo. No se sabe cuánto medirá: quien lo pide lo va
    /// recibiendo desde el principio.
    Creciendo {
        ruta: PathBuf,
        /// Ya está entero.
        acabado: tokio::sync::watch::Receiver<Option<bool>>,
    },
    /// El original de un servidor de casa. Se le pide por trozos según se va viendo.
    Servidor(EnServidor),
    /// Un archivo de una web, que se le pide por donde se va viendo.
    Web(Lejano),
    /// Una lista de trozos de una web. Se piden por su nombre.
    Lista(ListaLejana),
}

/// Un archivo a medio bajar que se lee del disco. Pedírselo al torrent le haría adelantar trozos que
/// nadie está viendo.
#[derive(Clone)]
struct Bajado {
    ruta: PathBuf,
    tamano: u64,
    /// Hasta qué byte se puede leer sin saltos desde uno.
    hasta: Arc<dyn Fn(u64) -> u64 + Send + Sync>,
    /// Alguien ha llegado a un trozo que falta.
    falta: Arc<AtomicBool>,
}

/// Un archivo que otro motor está bajando.
#[derive(Clone)]
pub(crate) struct Llegando {
    /// Dónde está ahora: al terminar, el motor lo cambia de sitio.
    pub(crate) ruta: Arc<dyn Fn() -> PathBuf + Send + Sync>,
    pub(crate) tamano: u64,
    /// Hasta qué byte se puede leer sin saltos desde uno.
    pub(crate) hasta: Arc<dyn Fn(u64) -> u64 + Send + Sync>,
    /// Alguien está parado en ese byte: que se baje antes.
    pub(crate) quiere: Arc<dyn Fn(u64) + Send + Sync>,
}

/// Un archivo que se puede servir.
#[derive(Clone)]
pub(crate) struct Fuente {
    donde: Donde,
    nombre: String,
}

impl Fuente {
    pub(crate) fn memoria(bytes: Arc<[u8]>, nombre: String) -> Self {
        Self {
            donde: Donde::Memoria(bytes),
            nombre,
        }
    }

    pub(crate) fn torrent(
        session: Arc<Session>,
        id: TorrentIdOrHash,
        indice: usize,
        tamano: u64,
        ruta: PathBuf,
        nombre: String,
    ) -> Self {
        Self {
            donde: Donde::Torrent {
                session,
                id,
                indice,
                tamano,
                ruta,
            },
            nombre,
        }
    }

    /// Un archivo ya terminado. Se resuelve ahora: si luego lo cambian por un enlace, no se sigue.
    ///
    /// # Errors
    /// Si no es un archivo normal.
    pub(crate) fn disco(ruta: &Path) -> Result<Self> {
        if !std::fs::symlink_metadata(ruta)?.is_file() {
            return Err("no es un archivo que se pueda ver".into());
        }
        let nombre = ruta
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .ok_or("archivo sin nombre")?;
        Ok(Self {
            donde: Donde::Disco(ruta.canonicalize()?),
            nombre,
        })
    }

    /// Lo que está bajando otro motor, con el `nombre` que tendrá.
    pub(crate) fn llegando(suya: Llegando, nombre: String) -> Self {
        Self {
            donde: Donde::Llegando(suya),
            nombre,
        }
    }

    /// La lista y los trozos que va dejando un conversor en `carpeta`.
    pub(crate) fn trozos(carpeta: &Path, lista: &str) -> Result<Self> {
        Ok(Self {
            donde: Donde::Trozos(carpeta.canonicalize()?),
            nombre: lista.to_owned(),
        })
    }

    /// Lo que un conversor va escribiendo en `ruta`; `acabado` dice cuándo ha terminado.
    pub(crate) fn creciendo(
        ruta: &Path,
        acabado: tokio::sync::watch::Receiver<Option<bool>>,
    ) -> Result<Self> {
        let nombre = ruta.file_name().ok_or("archivo sin nombre")?;
        Ok(Self {
            nombre: nombre.to_string_lossy().into_owned(),
            donde: Donde::Creciendo {
                ruta: ruta.canonicalize()?,
                acabado,
            },
        })
    }

    /// Un vídeo de un servidor de casa, con el `nombre` que tendría en un disco.
    pub(crate) fn servidor(suyo: EnServidor, nombre: String) -> Self {
        Self {
            donde: Donde::Servidor(suyo),
            nombre,
        }
    }

    /// Lo que se ve de una web por donde se quiere, sin haberlo traído.
    pub(crate) fn de_una_web(suya: &crate::video::Servida) -> Self {
        use crate::video::Servida;
        match suya {
            Servida::Archivo(suyo, como) => Self {
                donde: Donde::Web(suyo.clone()),
                nombre: format!("publicacion.{como}"),
            },
            Servida::Lista(suya) => Self {
                donde: Donde::Lista(suya.clone()),
                nombre: crate::video::LISTA_EN_LINEA.to_owned(),
            },
        }
    }

    /// Nombre del archivo.
    pub(crate) fn nombre(&self) -> &str {
        &self.nombre
    }

    /// Cuánto mide, si ya se sabe.
    pub(crate) async fn mide(&self) -> Result<Option<u64>> {
        match &self.donde {
            Donde::Torrent { tamano, .. }
            | Donde::Bajado(Bajado { tamano, .. })
            | Donde::Llegando(Llegando { tamano, .. }) => Ok(Some(*tamano)),
            Donde::Memoria(bytes) => Ok(Some(bytes.len() as u64)),
            Donde::Web(suyo) => Ok(Some(suyo.mide())),
            Donde::Disco(_) | Donde::Servidor(_) => Ok(Some(self.abrir("").await?.1)),
            Donde::Trozos(_) | Donde::Lista(_) | Donde::Creciendo { .. } => Ok(None),
        }
    }

    /// Está entero en el disco: se puede leer de punta a punta sin esperar a nadie.
    pub(crate) fn entera(&self) -> bool {
        match &self.donde {
            Donde::Torrent {
                session,
                id,
                indice,
                tamano,
                ..
            } => session
                .get(*id)
                .is_some_and(|h| h.stats().file_progress.get(*indice) == Some(tamano)),
            Donde::Memoria(_) | Donde::Disco(_) => true,
            Donde::Llegando(l) => (l.hasta)(0) >= l.tamano,
            Donde::Bajado(_)
            | Donde::Trozos(_)
            | Donde::Creciendo { .. }
            | Donde::Servidor(_)
            | Donde::Web(_)
            | Donde::Lista(_) => false,
        }
    }

    /// Está en un servidor de casa.
    pub(crate) fn es_de_servidor(&self) -> bool {
        matches!(self.donde, Donde::Servidor(_))
    }

    /// Es una lista de trozos, que puede seguir creciendo.
    pub(crate) fn es_de_trozos(&self) -> bool {
        matches!(self.donde, Donde::Trozos(_) | Donde::Lista(_))
    }

    /// El contenido entero, si no pasa de `tope`.
    pub(crate) async fn leer(&self, tope: u64) -> Result<Vec<u8>> {
        let (mut flujo, total) = self.abrir("").await?;
        if total > tope {
            return Err("es demasiado grande".into());
        }
        let mut datos = Vec::new();
        flujo.read_to_end(&mut datos).await?;
        Ok(datos)
    }

    /// Lo mismo, para mirar por encima: solo lo que ya hay, y sin pedir nada. A una web, poco.
    fn de_muestra(&self) -> Self {
        let otra = match &self.donde {
            Donde::Llegando(l) => Some(Donde::Bajado(Bajado {
                ruta: (l.ruta)(),
                tamano: l.tamano,
                hasta: l.hasta.clone(),
                falta: Arc::default(),
            })),
            Donde::Web(suyo) => Some(Donde::Web(suyo.de_muestra())),
            Donde::Lista(suya) => Some(Donde::Lista(suya.de_muestra())),
            _ => None,
        };
        if let Some(donde) = otra {
            return Self {
                donde,
                nombre: self.nombre.clone(),
            };
        }
        let Donde::Torrent {
            session,
            id,
            indice,
            tamano,
            ruta,
        } = &self.donde
        else {
            return self.clone();
        };
        let (session, id, indice, total) = (session.clone(), *id, *indice, *tamano);
        let hasta = move |desde| {
            let hay = || {
                let handle = session.get(id)?;
                let (piezas, _) = handle.have_pieces().ok()?;
                let (inicio, mide) = handle
                    .with_metadata(|meta| {
                        let archivo = meta.file_infos.get(indice)?;
                        let mide = u64::from(meta.lengths().default_piece_length()).max(1);
                        Some((archivo.offset_in_torrent, mide))
                    })
                    .ok()??;
                Some(hasta_donde_hay(&piezas, mide, inicio, desde))
            };
            hay().unwrap_or(desde).min(total)
        };
        Self {
            donde: Donde::Bajado(Bajado {
                ruta: ruta.clone(),
                tamano: *tamano,
                hasta: Arc::new(hasta),
                falta: Arc::default(),
            }),
            nombre: self.nombre.clone(),
        }
    }

    /// Está entero en el disco del Mac.
    async fn a_mano(&self) -> bool {
        let ruta = match &self.donde {
            Donde::Disco(ruta) | Donde::Torrent { ruta, .. } if self.entera() => ruta.clone(),
            _ => return false,
        };
        tokio::task::spawn_blocking(move || crate::volumenes::es_de_dentro(&ruta))
            .await
            .unwrap_or(false)
    }

    /// Es parte de un torrent y tan pequeño que baja en cuanto se pide.
    pub(crate) fn pequena(&self) -> bool {
        matches!(self.donde, Donde::Torrent { tamano, .. } if tamano <= PEQUENO)
    }

    /// Lo que hay detrás de `pedido`, la última parte de la dirección. Solo cuenta en los trozos.
    async fn abrir(&self, pedido: &str) -> Result<(Pin<Box<dyn Lector>>, u64)> {
        match &self.donde {
            Donde::Memoria(bytes) => Ok((Box::pin(Cursor::new(bytes.clone())), bytes.len() as u64)),
            Donde::Trozos(carpeta) => {
                // Son nombres que ha puesto la app: letras, cifras, puntos y guiones bajos. Así no se sale de la
                // carpeta.
                let suyo = |c: char| c.is_ascii_alphanumeric() || matches!(c, '.' | '_');
                if pedido.is_empty() || pedido.starts_with('.') || !pedido.chars().all(suyo) {
                    return Err("Esa parte no existe".into());
                }
                let archivo = tokio::fs::File::open(carpeta.join(pedido)).await?;
                let total = archivo.metadata().await?.len();
                Ok((Box::pin(archivo), total))
            }
            Donde::Torrent {
                session,
                id,
                indice,
                tamano,
                ruta,
            } => {
                let handle = session.get(*id).ok_or("el torrent ya no está")?;
                // Entero se lee del disco: no le quita una lectura al motor, y si alguien ha
                // retocado unos subtítulos se ve lo que hay.
                let entero = handle.stats().file_progress.get(*indice) == Some(tamano);
                if entero
                    && std::fs::symlink_metadata(ruta).is_ok_and(|m| m.is_file())
                    && let Ok(archivo) = tokio::fs::File::open(ruta).await
                {
                    let total = archivo.metadata().await?.len();
                    return Ok((Box::pin(archivo), total));
                }
                let flujo = handle.stream(*indice).await?;
                let total = flujo.len();
                Ok((Box::pin(flujo), total))
            }
            Donde::Llegando(l) => {
                let archivo = tokio::fs::File::open((l.ruta)()).await?;
                Ok((Box::pin(archivo), l.tamano))
            }
            Donde::Bajado(b) => {
                let archivo = tokio::fs::File::open(&b.ruta).await?;
                Ok((Box::pin(archivo), b.tamano))
            }
            Donde::Servidor(suyo) => {
                let (flujo, total) = suyo.abrir().await?;
                Ok((Box::pin(flujo), total))
            }
            Donde::Web(suyo) => Ok((Box::pin(suyo.abrir()), suyo.mide())),
            Donde::Lista(suya) => Ok(match suya.abrir(pedido).await? {
                ParteDeLista::Entero(bytes) => {
                    let total = bytes.len() as u64;
                    (Box::pin(Cursor::new(bytes)), total)
                }
                ParteDeLista::Llegando(flujo, total) => (Box::pin(flujo), total),
            }),
            Donde::Disco(ruta) | Donde::Creciendo { ruta, .. } => {
                let archivo = tokio::fs::File::open(ruta).await?;
                let total = archivo.metadata().await?.len();
                Ok((Box::pin(archivo), total))
            }
        }
    }
}

/// Hasta qué byte de un archivo se tienen las piezas seguidas desde `desde`. El archivo empieza en el
/// byte `inicio` del torrent, y cada pieza mide `mide`.
fn hasta_donde_hay(piezas: &[u8], mide: u64, inicio: u64, desde: u64) -> u64 {
    let esta = |n: u64| {
        usize::try_from(n / 8)
            .ok()
            .and_then(|i| piezas.get(i))
            .is_some_and(|b| b & (0x80 >> (n % 8)) != 0)
    };
    let primera = (inicio + desde) / mide;
    let mut pieza = primera;
    while esta(pieza) {
        pieza += 1;
    }
    if pieza == primera {
        desde
    } else {
        (pieza * mide).saturating_sub(inicio)
    }
}

/// Lo que hay detrás de una dirección. `corte` se cierra al soltar la emisión.
#[derive(Clone)]
struct Ruta {
    fuente: Fuente,
    corte: watch::Receiver<()>,
    /// Tipo de contenido, si no es el que se deduce del nombre.
    mime: Option<String>,
}

type Rutas = Arc<Mutex<HashMap<String, Ruta>>>;

struct Escucha {
    puerto: u16,
    rutas: Rutas,
    tarea: tokio::task::JoinHandle<()>,
}

impl Drop for Escucha {
    fn drop(&mut self) {
        self.tarea.abort();
    }
}

/// Reparte direcciones. Empieza a escuchar con la primera.
#[derive(Clone, Default)]
pub(crate) struct Emisor(Arc<OnceCell<Escucha>>);

impl Emisor {
    pub(crate) async fn emitir(
        &self,
        fuente: Fuente,
        al_soltar: impl FnOnce() + Send + Sync + 'static,
    ) -> Result<Emision> {
        let escucha = self
            .0
            .get_or_try_init(|| escuchar(Ipv4Addr::LOCALHOST, None))
            .await?;
        // Solo le importa a un Mac de poca memoria: en los demás no se mira nada.
        let cerca = crate::despierto::con_poca_memoria() && fuente.a_mano().await;
        let (corte, aviso) = watch::channel(());
        let ruta = Ruta {
            fuente,
            corte: aviso,
            mime: None,
        };
        let token = publicar(&escucha.rutas, ruta.clone())?;
        Ok(Emision {
            cerca,
            url: direccion(
                Ipv4Addr::LOCALHOST,
                escucha.puerto,
                &token,
                &ruta.fuente.nombre,
            ),
            puerto: escucha.puerto,
            rutas: escucha.rutas.clone(),
            token,
            ruta,
            _corte: corte,
            al_soltar: Some(Box::new(al_soltar)),
            _emisor: self.clone(),
        })
    }
}

/// Un archivo que se está sirviendo a este Mac. Al soltarla se deja de servir.
pub struct Emision {
    url: String,
    puerto: u16,
    rutas: Rutas,
    token: String,
    ruta: Ruta,
    _corte: watch::Sender<()>,
    al_soltar: Option<Box<dyn FnOnce() + Send + Sync>>,
    cerca: bool,
    /// La escucha dura al menos lo que su última emisión.
    _emisor: Emisor,
}

impl std::fmt::Debug for Emision {
    /// Sin la dirección: quien la tenga puede leer el archivo.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Emision")
            .field("nombre", &self.ruta.fuente.nombre)
            .finish_non_exhaustive()
    }
}

impl Emision {
    /// Dirección en este Mac.
    #[must_use]
    pub fn url(&self) -> &str {
        &self.url
    }

    /// Puerto en el que se sirve.
    #[must_use]
    pub fn puerto(&self) -> u16 {
        self.puerto
    }

    /// Otra dirección del mismo archivo para mirar por encima sin estorbar a quien lo está viendo: de lo
    /// que está bajando solo da lo que ya hay.
    ///
    /// # Errors
    /// Si no se puede hacer su clave.
    pub fn muestra(&self) -> Result<Self> {
        let (corte, aviso) = watch::channel(());
        let ruta = Ruta {
            fuente: self.ruta.fuente.de_muestra(),
            corte: aviso,
            mime: None,
        };
        let token = publicar(&self.rutas, ruta.clone())?;
        Ok(Self {
            url: direccion(
                Ipv4Addr::LOCALHOST,
                self.puerto,
                &token,
                &ruta.fuente.nombre,
            ),
            puerto: self.puerto,
            rutas: self.rutas.clone(),
            token,
            ruta,
            _corte: corte,
            al_soltar: None,
            cerca: self.cerca,
            _emisor: self._emisor.clone(),
        })
    }

    /// Al reproductor le basta con leer poco por delante: este Mac tiene poca memoria, y el archivo está entero en su
    /// disco. Lo que está bajando, lo de la red y lo de un disco enchufado puede tardar en llegar, y se guarda más.
    #[must_use]
    pub fn con_leer_poco_basta(&self) -> bool {
        self.cerca
    }

    /// ¿Se ha pedido algo que aún no ha bajado desde la última vez que se preguntó? Solo en una
    /// [`muestra`](Self::muestra).
    #[must_use]
    pub fn ha_faltado(&self) -> bool {
        match &self.ruta.fuente.donde {
            Donde::Bajado(b) => b.falta.swap(false, Ordering::AcqRel),
            Donde::Web(suyo) => suyo.ha_faltado(),
            Donde::Lista(suya) => suya.ha_faltado(),
            _ => false,
        }
    }

    /// Lo que hace falta para enviarlo a la tele.
    #[must_use]
    pub fn origen(&self) -> Origen {
        Origen {
            url: self.url.clone(),
            puerto: self.puerto,
            fuente: self.ruta.fuente.clone(),
        }
    }
}

/// De dónde sale lo que se envía a la tele.
#[derive(Clone)]
pub struct Origen {
    /// Dirección en este Mac; vale mientras viva su [`Emision`].
    pub(crate) url: String,
    pub(crate) puerto: u16,
    pub(crate) fuente: Fuente,
}

impl Origen {
    /// Dónde está en disco. De un torrent puede estar aún a medias.
    #[must_use]
    pub fn ruta(&self) -> Option<PathBuf> {
        match &self.fuente.donde {
            Donde::Torrent { ruta, .. }
            | Donde::Bajado(Bajado { ruta, .. })
            | Donde::Disco(ruta) => Some(ruta.clone()),
            Donde::Llegando(l) => Some((l.ruta)()),
            Donde::Memoria(_)
            | Donde::Trozos(_)
            | Donde::Creciendo { .. }
            | Donde::Servidor(_)
            | Donde::Web(_)
            | Donde::Lista(_) => None,
        }
    }
}

impl std::fmt::Debug for Origen {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Origen").finish_non_exhaustive()
    }
}

/// Quién puede pedir lo que se abre a la red de casa.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Quien {
    /// La tele que se elija en la lista de macOS, que no dice cuál es: la primera que llegue con la
    /// dirección buena.
    #[default]
    LaQueElija,
    /// Solo esta, y por esta dirección del Mac.
    Esta {
        /// Dirección de la tele.
        tele: Ipv4Addr,
        /// Dirección de este Mac en su red.
        desde: Ipv4Addr,
    },
}

/// Decide a quién se atiende en la red de casa.
#[derive(Debug)]
struct Portero {
    quien: Quien,
    yo: IpAddr,
    /// Se está eligiendo: vale la última que llegue.
    eligiendo: AtomicBool,
    elegida: Mutex<Option<IpAddr>>,
    /// La tele ha llegado hasta aquí alguna vez.
    ha_venido: AtomicBool,
}

impl Portero {
    fn nuevo(quien: Quien, yo: Ipv4Addr) -> Self {
        Self {
            quien,
            yo: yo.into(),
            eligiendo: AtomicBool::new(true),
            elegida: Mutex::new(None),
            ha_venido: AtomicBool::new(false),
        }
    }

    /// ¿Se le escucha? Antes de leer nada de lo que diga.
    fn escucha(&self, ip: IpAddr) -> bool {
        match self.quien {
            Quien::Esta { tele, .. } => ip == IpAddr::from(tele),
            // Desde Internet no se llega aquí, pero si el router lo permitiera tampoco se atiende.
            Quien::LaQueElija => crate::puertos::es_privada(ip),
        }
    }

    /// Trae la dirección buena: ¿es la tele?
    fn atiende(&self, ip: IpAddr) -> bool {
        // Con las de Apple, este Mac también lo pide mientras se elige.
        if matches!(self.quien, Quien::Esta { .. }) || ip == self.yo {
            self.ha_venido.store(true, Ordering::Release);
            return true;
        }
        let mut elegida = self.elegida.lock().unwrap_or_else(PoisonError::into_inner);
        if self.eligiendo.load(Ordering::Acquire) {
            *elegida = Some(ip);
        }
        *elegida.get_or_insert(ip) == ip
    }
}

impl Fuente {
    /// Lo sirve a una tele de la red de casa hasta que se suelte. `mime`: el tipo con el que lo conoce ella.
    ///
    /// # Errors
    /// Si este Mac no está en una red de casa o no se puede escuchar en ella.
    pub(crate) async fn en_casa(&self, quien: Quien, mime: Option<String>) -> Result<EnCasa> {
        let ip = match quien {
            Quien::Esta { desde, .. } => desde,
            Quien::LaQueElija => {
                let redes = crate::tele::redes().await;
                let red = redes.first();
                red.ok_or("este Mac no está conectado a una red de casa")?
                    .ip
            }
        };
        let portero = Arc::new(Portero::nuevo(quien, ip));
        let escucha = escuchar(ip, Some(portero.clone())).await?;
        let (corte, aviso) = watch::channel(());
        let mut casa = EnCasa {
            url: String::new(),
            ip,
            escucha,
            portero,
            aviso,
            _corte: corte,
        };
        casa.url = casa.tambien(self.clone(), mime)?;
        Ok(casa)
    }
}

impl Emision {
    /// Ya se está viendo: lo que se pidió antes que lo demás para empezar deja de hacer falta, y
    /// seguir pidiéndolo quitaría sitio a lo que se ve ahora.
    pub fn empezada(&mut self) {
        if let Some(hacer) = self.al_soltar.take() {
            hacer();
        }
    }
}

impl Drop for Emision {
    fn drop(&mut self) {
        self.rutas
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(&self.token);
        self.empezada();
    }
}

/// Un archivo abierto a la red de casa mientras dura el envío a la tele.
pub struct EnCasa {
    url: String,
    ip: Ipv4Addr,
    escucha: Escucha,
    portero: Arc<Portero>,
    aviso: watch::Receiver<()>,
    _corte: watch::Sender<()>,
}

impl std::fmt::Debug for EnCasa {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EnCasa").finish_non_exhaustive()
    }
}

impl EnCasa {
    /// Dirección para los aparatos de la red.
    #[must_use]
    pub fn url(&self) -> &str {
        &self.url
    }

    /// Da también otro archivo a la misma tele, con su propia dirección: los subtítulos.
    pub(crate) fn tambien(&self, fuente: Fuente, mime: Option<String>) -> Result<String> {
        // El título de lo que se ve no tiene por qué ir por la red: basta con lo que es.
        let nombre = if fuente.es_de_trozos() {
            fuente.nombre.clone()
        } else {
            let extension = Path::new(&fuente.nombre).extension();
            let extension = extension.and_then(|e| e.to_str()).unwrap_or("bin");
            format!("a.{}", extension.to_ascii_lowercase())
        };
        let ruta = Ruta {
            fuente,
            corte: self.aviso.clone(),
            mime,
        };
        let token = publicar(&self.escucha.rutas, ruta)?;
        Ok(direccion(self.ip, self.escucha.puerto, &token, &nombre))
    }

    /// La tele lo ha pedido alguna vez.
    pub(crate) fn pedido(&self) -> bool {
        self.portero.ha_venido.load(Ordering::Acquire)
    }

    /// La persona está eligiendo tele, o ya no: entonces se queda la que lo está pidiendo.
    pub(crate) fn eligiendo(&self, si: bool) {
        self.portero.eligiendo.store(si, Ordering::Release);
    }
}

fn direccion(ip: Ipv4Addr, puerto: u16, token: &str, nombre: &str) -> String {
    format!("http://{ip}:{puerto}/{token}/{}", codificar_url(nombre))
}

/// Lo que se puede hacer con un archivo, como lo piden los aparatos del estándar: si se puede saltar y si
/// está convertido.
pub(crate) fn rasgos(entero: bool) -> String {
    let (saltar, convertido) = if entero { ("01", 0) } else { ("00", 1) };
    format!(
        "DLNA.ORG_OP={saltar};DLNA.ORG_CI={convertido};DLNA.ORG_FLAGS=01700000000000000000000000000000"
    )
}

/// ¿Es una lista de trozos?
pub(crate) fn es_lista(mime: &str) -> bool {
    mime.to_ascii_lowercase().contains("mpegurl")
}

fn publicar(rutas: &Rutas, ruta: Ruta) -> Result<String> {
    let token = token_aleatorio()?;
    rutas
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .insert(token.clone(), ruta);
    Ok(token)
}

async fn escuchar(ip: Ipv4Addr, portero: Option<Arc<Portero>>) -> Result<Escucha> {
    let listener = TcpListener::bind((ip, 0)).await.map_err(|e| {
        format!(
            "no se pudo iniciar el servidor de reproducción: {}",
            crate::fallos::causa(&e)
        )
    })?;
    let puerto = listener.local_addr()?.port();
    let rutas = Rutas::default();
    let suyas = rutas.clone();
    let tarea = tokio::spawn(async move {
        let sitio = Arc::new(Semaphore::new(CONEXIONES));
        let pequenos = Arc::new(Semaphore::new(PEQUENOS_A_LA_VEZ));
        loop {
            let Ok(turno) = sitio.clone().acquire_owned().await else {
                return;
            };
            let Ok((socket, desde)) = listener.accept().await else {
                // Evita saturar la CPU en bucle cerrado ante EMFILE u otros errores transitorios.
                tokio::time::sleep(Duration::from_millis(100)).await;
                continue;
            };
            let desde = desde.ip();
            if portero.as_ref().is_some_and(|p| !p.escucha(desde)) {
                continue;
            }
            let (rutas, pequenos, portero) = (suyas.clone(), pequenos.clone(), portero.clone());
            tokio::spawn(async move {
                let casa = portero.as_deref().map(|p| (p, desde));
                let _ = atender(socket, rutas, &pequenos, casa).await;
                drop(turno);
            });
        }
    });
    Ok(Escucha {
        puerto,
        rutas,
        tarea,
    })
}

async fn atender(
    mut socket: TcpStream,
    rutas: Rutas,
    pequenos: &Semaphore,
    casa: Option<(&Portero, IpAddr)>,
) -> std::io::Result<()> {
    let cabeceras = match tokio::time::timeout(PLAZO_CABECERAS, leer_cabeceras(&mut socket)).await {
        Ok(Ok(Some(c))) => c,
        _ => return Ok(()),
    };
    let mut partes = cabeceras.split("\r\n").next().unwrap_or("").split(' ');
    let (Some(metodo), Some(camino)) = (partes.next(), partes.next()) else {
        return responder(&mut socket, "400 Bad Request", "petición inválida").await;
    };
    // Las de Google preguntan antes si pueden pedir desde un segundo.
    if metodo == "OPTIONS" && casa.is_some() {
        let puede = format!("HTTP/1.1 204 No Content\r\n{DE_CASA}Connection: close\r\n\r\n");
        socket.write_all(puede.as_bytes()).await?;
        return socket.flush().await;
    }
    if metodo != "GET" && metodo != "HEAD" {
        return responder(&mut socket, "405 Method Not Allowed", "método no permitido").await;
    }
    let mut trozos = camino.trim_start_matches('/').splitn(2, '/');
    let (token, pedido) = (trozos.next(), trozos.next().unwrap_or(""));
    let ruta = rutas
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .get(token.unwrap_or_default())
        .cloned();
    let ruta = ruta.filter(|_| casa.is_none_or(|(portero, ip)| portero.atiende(ip)));
    let Some(Ruta {
        fuente,
        mut corte,
        mime,
    }) = ruta
    else {
        return responder(&mut socket, "404 Not Found", "aquí no hay nada").await;
    };
    let rango = cabeceras.split("\r\n").skip(1).find_map(|linea| {
        let (clave, valor) = linea.split_once(':')?;
        clave
            .trim()
            .eq_ignore_ascii_case("range")
            .then(|| valor.trim())
    });
    let (mut lee, mut escribe) = socket.split();
    let servido = async {
        let _turno = if fuente.pequena() {
            pequenos.acquire().await.ok()
        } else {
            None
        };
        let que = Peticion {
            pedido,
            rango,
            solo_cabeceras: metodo == "HEAD",
            de_casa: casa.is_some(),
            troceada: cabeceras
                .split("\r\n")
                .next()
                .is_some_and(|l| l.ends_with("HTTP/1.1")),
            mime,
        };
        servir(&mut escribe, &fuente, que).await
    };
    tokio::select! {
        fin = servido => fin,
        // La emisión se ha soltado.
        _ = corte.changed() => Ok(()),
        // Quien lo pedía se ha ido: esperar por él un trozo que falta retrasaría los que sí se ven.
        () = hasta_que_se_vaya(&mut lee) => Ok(()),
    }
}

async fn hasta_que_se_vaya(lee: &mut (impl AsyncRead + Unpin)) {
    let mut nada = [0_u8; 256];
    while lee.read(&mut nada).await.is_ok_and(|n| n > 0) {}
}

/// Una tele es una página de otro sitio: sin esto no puede leer ni los trozos ni los subtítulos. La
/// dirección es imposible de adivinar, así que ninguna otra página los alcanza.
const DE_CASA: &str = "Access-Control-Allow-Origin: *\r\nAccess-Control-Allow-Methods: GET, HEAD\r\n\
     Access-Control-Allow-Headers: Range, Content-Type\r\n\
     Access-Control-Expose-Headers: Content-Length, Content-Range, Accept-Ranges\r\n";

/// Lo que se pide de un archivo.
struct Peticion<'a> {
    pedido: &'a str,
    rango: Option<&'a str>,
    solo_cabeceras: bool,
    /// Viene de la red de casa.
    de_casa: bool,
    /// Entiende una respuesta sin tamaño, por trozos.
    troceada: bool,
    mime: Option<String>,
}

async fn servir(
    socket: &mut (impl AsyncWrite + Unpin),
    fuente: &Fuente,
    Peticion {
        pedido,
        rango,
        solo_cabeceras,
        de_casa,
        troceada,
        mime,
    }: Peticion<'_>,
) -> std::io::Result<()> {
    let (mut flujo, total) = match fuente.abrir(pedido).await {
        Ok(abierto) => abierto,
        Err(e) => {
            let motivo = format!("no se pudo abrir: {}", crate::fallos::causa(&e));
            return responder(socket, "404 Not Found", &motivo).await;
        }
    };
    let deducido = tipo_mime(if fuente.es_de_trozos() {
        pedido
    } else {
        &fuente.nombre
    });
    let mime = mime
        .as_deref()
        .filter(|_| !fuente.es_de_trozos() || deducido == LISTA_HLS)
        .unwrap_or(deducido);
    let entero = !matches!(fuente.donde, Donde::Creciendo { .. });
    let extra = if de_casa {
        format!(
            "{DE_CASA}transferMode.dlna.org: Streaming\r\ncontentFeatures.dlna.org: {}\r\n",
            rasgos(entero)
        )
    } else {
        String::new()
    };
    if let Donde::Creciendo { acabado, .. } = &fuente.donde {
        let como = if troceada {
            "Transfer-Encoding: chunked\r\n"
        } else {
            ""
        };
        let respuesta = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: {mime}\r\nAccept-Ranges: none\r\n{como}{extra}Connection: close\r\n\r\n"
        );
        socket.write_all(respuesta.as_bytes()).await?;
        if !solo_cabeceras {
            seguir_creciendo(socket, &mut flujo, acabado.clone(), troceada).await?;
        }
        return socket.flush().await;
    }
    let (inicio, fin, parcial) = match rango {
        Some(valor) => match parsear_rango(valor, total) {
            Some((inicio, fin)) => (inicio, fin, true),
            None => {
                let respuesta = format!(
                    "HTTP/1.1 416 Range Not Satisfiable\r\nContent-Range: bytes */{total}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                );
                socket.write_all(respuesta.as_bytes()).await?;
                return socket.flush().await;
            }
        },
        None => (0, total, false),
    };
    let longitud = fin.saturating_sub(inicio);
    let (estado, trozo) = if parcial {
        (
            "206 Partial Content",
            format!(
                "Content-Range: bytes {inicio}-{}/{total}\r\n",
                fin.saturating_sub(1)
            ),
        )
    } else {
        ("200 OK", String::new())
    };
    let respuesta = format!(
        "HTTP/1.1 {estado}\r\nContent-Type: {mime}\r\nAccept-Ranges: bytes\r\n{trozo}{extra}Content-Length: {longitud}\r\nConnection: close\r\n\r\n"
    );
    socket.write_all(respuesta.as_bytes()).await?;
    if solo_cabeceras || longitud == 0 {
        return socket.flush().await;
    }
    if inicio > 0 {
        flujo.seek(SeekFrom::Start(inicio)).await?;
    }
    let mut restante = longitud;
    let mut buf = vec![0_u8; 64 * 1024];
    while restante > 0 {
        let mut seguido = restante;
        if let Donde::Llegando(l) = &fuente.donde {
            let aqui = fin - restante;
            seguido = seguido.min((l.hasta)(aqui).saturating_sub(aqui));
            if seguido == 0 {
                (l.quiere)(aqui);
                tokio::time::sleep(ESPERA_MAS).await;
                continue;
            }
        }
        if let Donde::Bajado(b) = &fuente.donde {
            let aqui = fin - restante;
            seguido = seguido.min((b.hasta)(aqui).saturating_sub(aqui));
            if seguido == 0 {
                b.falta.store(true, Ordering::Release);
                // Cortar haría que lo volviera a pedir una y otra vez: se queda quieto hasta que se vaya.
                return std::future::pending().await;
            }
        }
        let pedir = usize::try_from(seguido).map_or(buf.len(), |r| r.min(buf.len()));
        let leidos = flujo.read(&mut buf[..pedir]).await?;
        if leidos == 0 {
            break;
        }
        socket.write_all(&buf[..leidos]).await?;
        restante -= leidos as u64;
    }
    socket.flush().await
}

/// Manda lo que hay y espera a que haya más, hasta que se acabe de escribir.
async fn seguir_creciendo(
    socket: &mut (impl AsyncWrite + Unpin),
    flujo: &mut Pin<Box<dyn Lector>>,
    mut acabado: watch::Receiver<Option<bool>>,
    troceada: bool,
) -> std::io::Result<()> {
    let mut buf = vec![0_u8; 64 * 1024];
    loop {
        // Antes de leer: lo último pudo escribirse entre la lectura y la pregunta.
        let ya = acabado.borrow().is_some();
        let leidos = flujo.read(&mut buf).await?;
        if leidos == 0 {
            if ya {
                break;
            }
            // Si el conversor desaparece sin decir nada, también se ha acabado.
            if let Ok(Err(_)) = tokio::time::timeout(ESPERA_MAS, acabado.changed()).await {
                break;
            }
            continue;
        }
        if troceada {
            socket
                .write_all(format!("{leidos:x}\r\n").as_bytes())
                .await?;
        }
        socket.write_all(&buf[..leidos]).await?;
        if troceada {
            socket.write_all(b"\r\n").await?;
        }
    }
    if troceada {
        socket.write_all(b"0\r\n\r\n").await?;
    }
    Ok(())
}

async fn leer_cabeceras(socket: &mut TcpStream) -> std::io::Result<Option<String>> {
    let mut buf = Vec::with_capacity(1024);
    let mut trozo = [0_u8; 1024];
    loop {
        let n = socket.read(&mut trozo).await?;
        if n == 0 {
            return Ok(None);
        }
        buf.extend_from_slice(&trozo[..n]);
        if let Some(fin) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            return Ok(Some(String::from_utf8_lossy(&buf[..fin]).into_owned()));
        }
        if buf.len() > MAX_CABECERAS {
            return Ok(None);
        }
    }
}

async fn responder(
    socket: &mut (impl AsyncWrite + Unpin),
    estado: &str,
    cuerpo: &str,
) -> std::io::Result<()> {
    let respuesta = format!(
        "HTTP/1.1 {estado}\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{cuerpo}",
        cuerpo.len()
    );
    socket.write_all(respuesta.as_bytes()).await?;
    socket.flush().await
}

/// Parsea `Range: bytes=...` y devuelve `(inicio_inclusivo, fin_exclusivo)`.
#[must_use]
pub fn parsear_rango(valor: &str, total: u64) -> Option<(u64, u64)> {
    if total == 0 {
        return None;
    }
    let spec = valor.strip_prefix("bytes=")?.trim();
    if spec.contains(',') {
        return None;
    }
    let (ini_txt, fin_txt) = spec.split_once('-')?;
    if ini_txt.is_empty() {
        let sufijo = fin_txt.trim().parse::<u64>().ok()?;
        if sufijo == 0 {
            return None;
        }
        let inicio = total.saturating_sub(sufijo);
        return Some((inicio, total));
    }
    let inicio = ini_txt.trim().parse::<u64>().ok()?;
    if inicio >= total {
        return None;
    }
    let fin = if fin_txt.trim().is_empty() {
        total
    } else {
        let fin_inc = fin_txt.trim().parse::<u64>().ok()?;
        if fin_inc < inicio {
            return None;
        }
        fin_inc.saturating_add(1).min(total)
    };
    Some((inicio, fin))
}

/// Tipo de contenido por la extensión del nombre.
#[must_use]
pub fn tipo_mime(nombre: &str) -> &'static str {
    let ext = Path::new(nombre)
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase);
    match ext.as_deref() {
        Some("mp4" | "m4v" | "m4s") => "video/mp4",
        Some("m3u8") => LISTA_HLS,
        Some("vtt") => "text/vtt; charset=utf-8",
        Some("srt") => "text/srt; charset=utf-8",
        Some("mkv") => "video/x-matroska",
        // La lista de una publicación trae trozos de estos, y las teles los llaman así.
        Some("ts" | "m2ts" | "mpg" | "mpeg") => "video/mpeg",
        Some("webm") => "video/webm",
        Some("mov") => "video/quicktime",
        Some("avi") => "video/x-msvideo",
        Some("mp3") => "audio/mpeg",
        Some("flac") => "audio/flac",
        Some("m4a" | "m4b" | "alac") => "audio/mp4",
        Some("aac") => "audio/aac",
        Some("aiff" | "aif" | "aifc") => "audio/aiff",
        Some("ogg" | "oga" | "opus") => "audio/ogg",
        Some("wav") => "audio/wav",
        Some("pdf") => "application/pdf",
        Some("txt") => "text/plain; charset=utf-8",
        Some("3gp" | "3g2") => "video/3gpp",
        Some("asf" | "wmv") => "video/x-ms-asf",
        Some("vob") => "video/mpeg",
        Some("mts" | "m2t" | "tp" | "trp") => "video/mp2t",
        Some("mxf") => "application/mxf",
        Some("ac3") => "audio/ac3",
        Some("eac3" | "ec3") => "audio/eac3",
        Some("mp1" | "mp2" | "mpa") => "audio/mpeg",
        _ => "application/octet-stream",
    }
}

pub(crate) fn token_aleatorio() -> Result<String> {
    use std::io::Read;
    let mut bytes = [0_u8; 16];
    std::fs::File::open("/dev/urandom")
        .and_then(|mut f| f.read_exact(&mut bytes))
        .map_err(|e| {
            format!(
                "no se pudo preparar la reproducción: {}",
                crate::fallos::causa(&e)
            )
        })?;
    Ok(crate::hash::hexadecimal(&bytes))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parsear_rango_http_valida_casos() {
        assert_eq!(parsear_rango("bytes=0-9", 100), Some((0, 10)));
        assert_eq!(parsear_rango("bytes=50-", 100), Some((50, 100)));
        assert_eq!(parsear_rango("bytes=-10", 100), Some((90, 100)));
        assert_eq!(parsear_rango("bytes=100-110", 100), None);
        assert_eq!(parsear_rango("bytes=20-10", 100), None);
        assert_eq!(parsear_rango("bytes=0-5", 0), None);
    }

    fn archivo(nombre: &str, datos: &[u8]) -> (PathBuf, Fuente) {
        let carpeta = std::env::temp_dir().join(format!(
            "undaload-emision-{}-{}",
            std::process::id(),
            token_aleatorio().expect("azar")
        ));
        std::fs::create_dir_all(&carpeta).expect("carpeta");
        let ruta = carpeta.join(nombre);
        std::fs::write(&ruta, datos).expect("archivo");
        let fuente = Fuente::disco(&ruta).expect("fuente");
        (carpeta, fuente)
    }

    #[tokio::test]
    async fn a_mano_solo_lo_entero_del_disco_del_mac() {
        let (carpeta, fuente) = archivo("entera.mkv", b"datos");
        let dentro = crate::volumenes::es_de_dentro(&carpeta);
        assert_eq!(fuente.a_mano().await, dentro);
        std::fs::remove_dir_all(&carpeta).expect("limpia");
        assert!(!fuente.a_mano().await, "ya no está");
        let corta = Fuente::memoria(Arc::from(&b"abc"[..]), "muestra.mp4".into());
        assert!(!corta.a_mano().await, "no está en ningún disco");
    }

    #[tokio::test]
    async fn una_muestra_en_memoria_responde_a_rangos_y_cae_al_soltarla() {
        let emisor = Emisor::default();
        let fuente = Fuente::memoria(Arc::from(&b"abcdefghij"[..]), "muestra.mp4".into());
        let emision = emisor.emitir(fuente, || {}).await.expect("emite");
        assert!(
            emision.origen().ruta().is_none(),
            "no hay archivo que pueda quedar en disco"
        );
        let url = emision.url().to_owned();
        let respuesta = reqwest::Client::new()
            .get(&url)
            .header("Range", "bytes=2-4")
            .send()
            .await
            .expect("pide el trozo");
        assert_eq!(respuesta.status().as_u16(), 206);
        assert_eq!(respuesta.bytes().await.expect("bytes").as_ref(), b"cde");
        drop(emision);
        assert_eq!(
            reqwest::get(url)
                .await
                .expect("no deja rastro")
                .status()
                .as_u16(),
            404
        );
    }

    #[tokio::test]
    async fn al_soltarla_la_direccion_deja_de_existir_y_se_corta_lo_abierto() {
        // Más grande que los búferes de red: la primera petición se queda a medias.
        let datos = vec![7_u8; 24 * 1024 * 1024];
        let (carpeta, fuente) = archivo("película ñ.mkv", &datos);
        let emisor = Emisor::default();
        let soltada = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let aviso = soltada.clone();
        let emision = emisor
            .emitir(fuente.clone(), move || {
                aviso.store(true, std::sync::atomic::Ordering::SeqCst);
            })
            .await
            .expect("emite");
        let otra = emisor.emitir(fuente, || {}).await.expect("otra");
        let url = emision.url().to_owned();
        let trozo = reqwest::Client::new()
            .get(&url)
            .header("Range", "bytes=5-14")
            .send()
            .await
            .expect("trozo");
        assert_eq!(trozo.status().as_u16(), 206);
        assert_eq!(trozo.bytes().await.expect("cuerpo").len(), 10);

        let mut lenta = TcpStream::connect(("127.0.0.1", emision.puerto()))
            .await
            .expect("conecta");
        let camino = url
            .split_once(&emision.puerto().to_string())
            .expect("puerto")
            .1;
        lenta
            .write_all(format!("GET {camino} HTTP/1.1\r\n\r\n").as_bytes())
            .await
            .expect("pide");
        lenta.read_exact(&mut [0; 1024]).await.expect("empieza");
        drop(emision);
        assert!(soltada.load(std::sync::atomic::Ordering::SeqCst));
        let mut resto = Vec::new();
        let leido = tokio::time::timeout(Duration::from_secs(5), lenta.read_to_end(&mut resto))
            .await
            .expect("se corta sola");
        assert!(leido.is_err() || resto.len() < datos.len() / 2);
        let despues = reqwest::get(&url).await.expect("responde");
        assert_eq!(despues.status().as_u16(), 404);
        // La de al lado sigue viva.
        let viva = reqwest::get(otra.url()).await.expect("responde");
        assert_eq!(viva.status().as_u16(), 200);
        let _ = std::fs::remove_dir_all(carpeta);
    }

    /// CVE-2025-46564 y CVE-2025-46561: ni sin la dirección buena ni saliéndose de su carpeta se lee otra cosa.
    #[tokio::test]
    async fn de_los_trozos_no_se_sale_a_otro_archivo() {
        let base =
            std::env::temp_dir().join(format!("undaload-emision-fuera-{}", std::process::id()));
        let suya = base.join("trozos");
        std::fs::create_dir_all(&suya).expect("carpeta");
        std::fs::write(suya.join("trozo_1.ts"), "bien").expect("trozo");
        std::fs::write(base.join("secreto"), "secreto").expect("secreto");
        let fuente = Fuente::trozos(&suya, "lista.m3u8").expect("está");
        let e = Emisor::default()
            .emitir(fuente, || {})
            .await
            .expect("emite");
        let raiz = e
            .url()
            .strip_suffix("lista.m3u8")
            .expect("acaba en la lista")
            .to_owned();
        let pedir = async |camino: &str| {
            let mut s = tokio::net::TcpStream::connect(("127.0.0.1", e.puerto()))
                .await
                .expect("escucha");
            let pide = format!("GET {camino} HTTP/1.1\r\nHost: otra.example\r\n\r\n");
            s.write_all(pide.as_bytes()).await.expect("pide");
            let mut dicho = String::new();
            s.read_to_string(&mut dicho).await.expect("contesta");
            dicho
        };
        let aqui = &raiz[raiz.find("/").map_or(0, |_| {
            "http://127.0.0.1:".len() + e.puerto().to_string().len()
        })..];
        assert!(pedir(&format!("{aqui}trozo_1.ts")).await.ends_with("bien"));
        for fuera in [
            "../secreto",
            "..%2fsecreto",
            "%2e%2e/secreto",
            "..",
            "/etc/passwd",
            ".oculto",
            "trozo_1.ts/../../secreto",
            "",
        ] {
            let dicho = pedir(&format!("{aqui}{fuera}")).await;
            assert!(!dicho.starts_with("HTTP/1.1 200"), "{fuera}: {dicho}");
            assert!(!dicho.contains("\r\n\r\nsecreto"), "{fuera}: {dicho}");
        }
        for sin_clave in ["/", "/trozo_1.ts", "//trozo_1.ts", "/0/trozo_1.ts"] {
            assert!(
                pedir(sin_clave).await.starts_with("HTTP/1.1 404"),
                "{sin_clave}"
            );
        }
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn se_sabe_hasta_donde_hay_piezas_seguidas() {
        // Piezas de 10 bytes: están la 0, la 1 y la 3. El archivo empieza en el byte 5.
        let hasta = |desde| hasta_donde_hay(&[0b1101_0000], 10, 5, desde);
        assert_eq!(hasta(0), 15);
        assert_eq!(hasta(14), 15);
        assert_eq!(hasta(15), 15, "la 2 falta");
        assert_eq!(hasta(26), 35);
        assert_eq!(hasta(80), 80, "más allá no hay nada");
    }

    #[tokio::test]
    async fn la_muestra_da_lo_que_hay_y_dice_si_se_pide_lo_que_falta() {
        let datos: Vec<u8> = (0..200_000_u32).map(|n| n as u8).collect();
        let (carpeta, _) = archivo("a.mp4", &datos);
        let fuente = Fuente {
            donde: Donde::Bajado(Bajado {
                ruta: carpeta.join("a.mp4"),
                tamano: 200_000,
                hasta: Arc::new(|desde| if desde < 100_000 { 100_000 } else { desde }),
                falta: Arc::default(),
            }),
            nombre: "a.mp4".into(),
        };
        let emision = Emisor::default()
            .emitir(fuente, || {})
            .await
            .expect("emite");
        let pedir = |rango: &'static str| {
            let r = reqwest::Client::new()
                .get(emision.url())
                .header("Range", rango);
            let r = r.timeout(Duration::from_millis(300));
            async move { r.send().await?.bytes().await }
        };
        let hay = pedir("bytes=90000-99999").await.expect("lo que hay");
        assert_eq!(hay[..], datos[90_000..100_000]);
        assert!(!emision.ha_faltado());
        assert!(
            pedir("bytes=99000-100999").await.is_err(),
            "no inventa nada"
        );
        assert!(emision.ha_faltado());
        assert!(!emision.ha_faltado(), "se cuenta una vez");
        let _ = std::fs::remove_dir_all(carpeta);
    }

    #[tokio::test]
    async fn a_la_red_de_casa_solo_se_abre_durante_el_envio() {
        let (carpeta, fuente) = archivo("a.mp4", b"hola");
        let emision = Emisor::default()
            .emitir(fuente, || {})
            .await
            .expect("emite");
        let casa = emision.origen().fuente;
        let casa = casa.en_casa(Quien::default(), None).await.expect("abre");
        assert_ne!(casa.url(), emision.url(), "cada una lleva su propia clave");
        let cuerpo = reqwest::get(casa.url()).await.expect("responde");
        assert_eq!(cuerpo.headers()["content-type"], "video/mp4");
        assert_eq!(cuerpo.text().await.expect("texto"), "hola");
        // La clave de casa no vale en la escucha de este Mac.
        let ajena = format!(
            "http://127.0.0.1:{}/{}",
            emision.puerto(),
            casa.url().rsplit('/').nth(1).expect("clave")
        );
        assert_eq!(reqwest::get(ajena).await.expect("responde").status(), 404);
        let url = casa.url().to_owned();
        drop(casa);
        tokio::time::sleep(Duration::from_millis(50)).await;
        assert!(reqwest::get(url).await.is_err(), "ya no escucha nadie");
        assert!(reqwest::get(emision.url()).await.is_ok());
        let _ = std::fs::remove_dir_all(carpeta);
    }

    #[test]
    fn un_enlace_simbolico_no_se_sirve() {
        let (carpeta, _) = archivo("a.mp4", b"hola");
        let enlace = carpeta.join("b.mp4");
        std::os::unix::fs::symlink("/etc/hosts", &enlace).expect("enlace");
        assert!(Fuente::disco(&enlace).is_err());
        assert!(Fuente::disco(&carpeta).is_err());
        let _ = std::fs::remove_dir_all(carpeta);
    }

    #[test]
    fn solo_se_atiende_a_la_tele() {
        let ip = |n: u8| IpAddr::from([192, 168, 1, n]);
        let desde = Ipv4Addr::new(192, 168, 1, 4);
        let quien = Quien::Esta {
            tele: Ipv4Addr::new(192, 168, 1, 7),
            desde,
        };
        let p = Portero::nuevo(quien, desde);
        assert!(p.escucha(ip(7)) && p.atiende(ip(7)));
        assert!(!p.escucha(ip(8)) && !p.escucha(ip(4)));
        assert!(!p.escucha([8, 8, 8, 8].into()));
        // Con la lista de macOS no se sabe cuál es hasta que pide.
        let p = Portero::nuevo(Quien::LaQueElija, desde);
        assert!(p.escucha(ip(8)) && !p.escucha([8, 8, 8, 8].into()));
        assert!(
            p.atiende(ip(8)) && p.atiende(ip(7)),
            "aún se está eligiendo"
        );
        p.eligiendo.store(false, Ordering::Release);
        assert!(p.atiende(ip(7)) && p.atiende(ip(4)));
        assert!(!p.atiende(ip(8)), "ya hay una");
        p.eligiendo.store(true, Ordering::Release);
        assert!(p.atiende(ip(8)));
    }

    #[tokio::test]
    async fn quien_no_es_la_tele_no_consigue_ni_que_le_escuchen() {
        let (carpeta, fuente) = archivo("Película privada.mp4", b"hola");
        let quien = Quien::Esta {
            tele: Ipv4Addr::new(192, 168, 1, 7),
            desde: Ipv4Addr::LOCALHOST,
        };
        let casa = fuente.en_casa(quien, None).await.expect("abre");
        assert!(
            !casa.url().contains("privada"),
            "el título no va por la red"
        );
        assert!(reqwest::get(casa.url()).await.is_err());
        let _ = std::fs::remove_dir_all(carpeta);
    }

    #[tokio::test]
    async fn una_tele_puede_leer_los_subtitulos_y_saltar() {
        let (carpeta, fuente) = archivo("a.mkv", b"0123456789");
        let casa = fuente
            .en_casa(Quien::default(), Some("video/x-mkv".into()))
            .await
            .expect("abre");
        let (otra, textos) = archivo("s.srt", b"1\n");
        let textos = casa.tambien(textos, None).expect("también");
        let c = reqwest::Client::new();
        let puede = c
            .request(reqwest::Method::OPTIONS, casa.url())
            .send()
            .await
            .expect("contesta");
        assert_eq!(puede.status(), 204);
        assert_eq!(puede.headers()["access-control-allow-origin"], "*");
        let r = c.head(casa.url()).send().await.expect("contesta");
        assert_eq!(r.headers()["content-type"], "video/x-mkv");
        assert_eq!(r.headers()["content-length"], "10");
        let rasgos = r.headers()["contentfeatures.dlna.org"].to_str();
        assert!(rasgos.expect("texto").starts_with("DLNA.ORG_OP=01;"));
        let r = reqwest::get(textos).await.expect("contesta");
        assert_eq!(r.headers()["content-type"], "text/srt; charset=utf-8");
        assert_eq!(r.text().await.expect("texto"), "1\n");
        for c in [carpeta, otra] {
            let _ = std::fs::remove_dir_all(c);
        }
    }

    #[tokio::test]
    async fn lo_que_se_esta_escribiendo_llega_entero() {
        let (carpeta, _) = archivo("a.ts", b"uno");
        let ruta = carpeta.join("a.ts");
        let (fin, acabado) = watch::channel(None);
        let fuente = Fuente::creciendo(&ruta, acabado).expect("fuente");
        let casa = fuente.en_casa(Quien::default(), None).await.expect("abre");
        let pide = tokio::spawn(reqwest::get(casa.url().to_owned()));
        tokio::time::sleep(Duration::from_millis(60)).await;
        let mut mas = std::fs::OpenOptions::new()
            .append(true)
            .open(&ruta)
            .expect("abre");
        std::io::Write::write_all(&mut mas, b" dos").expect("escribe");
        let r = pide.await.expect("hilo").expect("contesta");
        assert_eq!(r.headers()["accept-ranges"], "none");
        assert_eq!(r.content_length(), None);
        std::io::Write::write_all(&mut mas, b" tres").expect("escribe");
        fin.send_replace(Some(true));
        assert_eq!(r.text().await.expect("texto"), "uno dos tres");
        let _ = std::fs::remove_dir_all(carpeta);
    }
}
