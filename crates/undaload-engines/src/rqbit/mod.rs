//! Motor BitTorrent embebido: librqbit 9.1.0 en la variante de BoltTorrent (`vendor/librqbit`), con
//! torrents v1, v2 e híbridos, conexiones cifradas cuando la otra parte las admite y semillas web.
//!
//! Un torrent se conoce por su infohash v1; uno solo v2, por el suyo recortado a 40 cifras, que es
//! como lo llaman los demás programas.
//!
//! La sesión vive en el proceso (DHT, listeners y
//! persistencia configurables vía [`SessionOptions`]). `AddTorrent::from_url` admite magnets
//! (`magnet:` o infohash desnudo) y URLs http(s); los archivos `.torrent` se leen y se añaden con
//! `from_bytes`. La verificación por hash usa `Magnet::parse` + `Session::get`, y la eliminación
//! es `Session::delete` (librqbit no expone `remove`): con `delete_files = false` se conservan
//! los archivos descargados.
//!
//! Estados: `pause()` fija la pausa tanto en `Initializing` como en `Live`; `unpause()` resetea la
//! pausa de inmediato (`g.paused = start_paused`) y relanza el check asíncrono.

use crate::fallos::OFalla as _;
use std::collections::{HashMap, HashSet};
use std::io::SeekFrom;
use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr};
use std::num::NonZeroU32;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use librqbit::api::TorrentIdOrHash;
use librqbit::dualstack::BindDevice;
use librqbit::file_info::PieceOrder;
use librqbit::limits::LimitsConfig;
use librqbit::{
    AddTorrent, AddTorrentOptions, AddTorrentResponse, ByteBuf, DhtSessionConfig, EncryptionMode,
    ListenerMode, ListenerOptions, Magnet, ManagedTorrent, NameRules, OwnFiles, PeerRulesConfig,
    PeerStatsFilter, Session, SessionOptions, SessionPersistenceConfig, TorrentMetaV1Info,
    TorrentStats, TorrentStatsState,
};
use tokio::io::{AsyncReadExt, AsyncSeekExt, AsyncWriteExt};
use tokio_util::sync::CancellationToken;

use crate::Result;
use crate::abridor::Marcha;
use crate::bencode;
use crate::compartir::{self, Compartido, OpcionesCompartir};
use crate::detalle::{self, Archivo, Aviso, Detalle, EstadoRastreador, Par, Tramo};
use crate::emision::Fuente;
use crate::engine::{EngineKind, EstadoDescarga, Transferencia};
use crate::restos::{DEJADO, por_copiar};
use crate::webseeds::{SemillasWeb, misma_semilla};

mod archivos;
mod control;
mod gente;
mod renombrar;
mod ritmos;
mod sesion;
mod un_archivo;
mod vuelta;

#[cfg(test)]
pub(crate) mod mil;
#[cfg(test)]
mod pruebas;

pub use archivos::hash_o_id;
pub(crate) use archivos::{Contenido, es_su_carpeta, leer_torrent_seguro, subcarpeta_unica};
pub use renombrar::{Cambio, Renombres, nombre_limpio, renombrar_nodo};
#[cfg(test)]
pub(crate) use sesion::PUERTO_QUE_NO_ARRANCA;
pub(crate) use sesion::anfitrion;
#[cfg(test)]
pub(crate) use vuelta::SinApuntes;
pub(crate) use vuelta::{AMedias, Vuelve};
pub use vuelta::{Apuntes, Quedan, Vuelta};

use archivos::*;
use sesion::*;

/// Al desarrollar y en las pruebas, también en las optimizadas, no se escucha ni se busca fuera de este Mac.
pub(crate) fn solo_en_este_mac() -> bool {
    undaload_sistema::desarrollo::solo_en_este_mac_si(cfg!(any(test, debug_assertions)))
}

/// Tamaño máximo aceptado para un archivo `.torrent` leído del disco (16 MiB).
pub const MAX_TAMANO_TORRENT: u64 = 16 * 1024 * 1024;

/// Opciones de red para la sesión BitTorrent embebida (librqbit).
///
/// # Nombres de servidor con `interfaz`
///
/// Con interfaz elegida ningún nombre sale por fuera: los de los rastreadores se preguntan a un DNS
/// público con un socket atado a la interfaz, igual que los anuncios por HTTP y UDP, y la DHT arranca con
/// direcciones resueltas por DoH dentro de ella. Si la interfaz no está, fallan: no hay otra salida. Lo
/// comprueba `scripts/banco/fugas.sh`. No se añaden rastreadores públicos.
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(not(test), derive(Default))]
pub struct OpcionesRed {
    /// Puerto de escucha TCP (`0` = automático).
    pub puerto: u16,
    /// Conexiones de entrada y salida por torrent (`None` = el límite automático del motor).
    pub conexiones_por_torrent: Option<usize>,
    /// Conexiones de entrada y salida entre todos los torrents (`None` = automático).
    pub conexiones_totales: Option<usize>,
    /// Usar I2P.
    pub i2p: bool,
    /// En qué puerto de este Mac atiende el router de I2P. Lo pone quien abre la sesión; sin él no se usa.
    pub puente: Option<u16>,
    /// Habilitar redirección de puertos UPnP de librqbit.
    pub upnp: bool,
    /// Interfaz de red a la que atar la sesión (por ejemplo una VPN).
    /// Si se indica y no existe, la sesión NO arranca.
    pub interfaz: Option<String>,
    /// Hablar con torrents de este mismo Mac, que es lo que hacen las pruebas. La app nunca lo pide: con los
    /// de su red solo habla si los encuentra en ella.
    pub pares_de_este_mac: bool,
    /// Lo que piden los rastreadores privados a quien los usa: que a la gente se la conozca solo por ellos.
    /// Sin DHT, sin que unos se hablen de otros, sin buscar en la red de casa y siempre cifrado.
    pub solo_rastreadores: bool,
    /// No buscar ni anunciarse en la red de casa. Lo que se comparte con cualquiera por una VPN no tiene por
    /// qué contarse a los vecinos.
    pub sin_casa: bool,
    /// Solo preguntar: ningún puerto abierto a la red, y el cortafuegos de macOS no tiene nada que preguntar. Así no se
    /// comparte ni entra nadie, de modo que vale hasta que hay un torrent.
    pub sin_escuchar: bool,
}

/// Las pruebas de este crate juntan varios motores en este Mac.
#[cfg(test)]
impl Default for OpcionesRed {
    fn default() -> Self {
        Self {
            puerto: 0,
            conexiones_por_torrent: None,
            conexiones_totales: None,
            i2p: false,
            puente: None,
            upnp: false,
            interfaz: None,
            pares_de_este_mac: true,
            solo_rastreadores: false,
            sin_casa: false,
            sin_escuchar: false,
        }
    }
}

/// En vez de una interfaz: falta que la persona diga si descarga por una VPN. Mientras tanto no sale
/// nada. No puede ser el nombre de una, que no lleva espacios.
pub const RED_POR_ELEGIR: &str = "Por elegir";

/// Pide a macOS poder abrir más archivos y conexiones: a una app le deja 256. Una vez, al arrancar. Si no lo
/// concede, los torrents se arreglan con los que haya: abren los suyos según los necesitan.
pub fn ampliar_archivos() {
    if let Err(e) = librqbit::try_increase_nofile_limit() {
        undaload_sistema::diario::anotar("motor", format!("{e:#}"));
    }
}

/// Límites de velocidad propios de un torrent, en bytes por segundo (`None` = sin límite).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LimitesTorrent {
    pub bajada: Option<NonZeroU32>,
    pub subida: Option<NonZeroU32>,
}

/// Qué cambia al volver a dar de alta un torrent; lo que no se indica se conserva.
#[derive(Default)]
struct Cambios {
    /// Carpeta donde están ahora los datos.
    carpeta: Option<PathBuf>,
    /// Si queda en pausa.
    pausado: Option<bool>,
    /// Olvida lo que ya se sabía del disco y vuelve a comprobar cada pieza.
    comprobar_todo: bool,
    /// Los nombres de dentro, todos.
    renombres: Option<Renombres>,
}

/// Lo que se espera a que alguien envíe las huellas de las piezas de un torrent v2 que no las trae.
const ESPERA_HUELLAS: Duration = Duration::from_secs(30);

/// Tamaño del búfer de lectura adelantada de `FileStream` en librqbit (32 MiB).
const VENTANA_STREAM_CABECERA: u64 = 32 * 1024 * 1024;
/// Tamaño de cola priorizado al final de un archivo de vídeo grande (4 MiB: índices/moov/cues).
const VENTANA_STREAM_COLA: u64 = 4 * 1024 * 1024;

/// Lecturas y escrituras de disco a la vez. De serie son ocho, y ver algo mientras se envía a la tele
/// puede ocupar siete: lo que baja se quedaría sin sitio donde guardarse.
const LECTURAS: usize = 16;

/// Estado de prioridad temporal de un archivo dentro de un torrent.
#[derive(Clone, Debug)]
struct PrioridadArchivoEstado {
    indices: Vec<usize>,
    previa: Option<Vec<usize>>,
    /// `true` si `librqbit` aún estaba inicializando cuando se pidió y falta aplicar
    /// `update_only_files`.
    pendiente: bool,
}

/// Flujos activos que priorizan cabecera (y cola) de un archivo (`FileStream` no es público en
/// la raíz de `librqbit`, así que se conserva como valor `Any` hasta soltarlo).
type PrioridadesStream =
    Arc<Mutex<HashMap<(String, usize), Vec<Box<dyn std::any::Any + Send + Sync>>>>>;
/// Mapa `infohash -> estado de prioridad temporal`.
type PrioridadesArchivo = Arc<Mutex<HashMap<String, PrioridadArchivoEstado>>>;

/// Motor BitTorrent embebido sobre una `Session` de librqbit.
#[derive(Clone)]
pub struct RqbitEngine {
    session: Arc<Session>,
    carpeta_base: PathBuf,
    prioridades: PrioridadesStream,
    prioridades_archivo: PrioridadesArchivo,
    /// Carpeta de la sesión persistente, donde librqbit guarda qué piezas están completas.
    sesion: Option<PathBuf>,
    /// Nombres puestos por la persona.
    nombres: Arc<Mutex<HashMap<String, String>>>,
    /// Los de dentro, para volver a ponerlos si se da de alta sin la sesión.
    renombres: Arc<Mutex<HashMap<String, Renombres>>>,
    /// Rastreadores públicos que se añaden a lo que no sea privado; vacía, ninguno.
    publicos: Arc<Mutex<Vec<String>>>,
    /// Cuáles de los públicos se han añadido a cada torrent en este arranque.
    anadidos: Arc<Mutex<HashMap<String, Vec<String>>>>,
    /// Volver a dar de alta quita el torrent un instante: de uno en uno.
    readmision: Arc<tokio::sync::Mutex<()>>,
    /// A cuánto va cada persona de los torrents que se están mirando.
    ritmos: Arc<Mutex<ritmos::Ritmos>>,
    /// La interfaz elegida tal como estaba al arrancar: los sockets quedan atados a su dirección.
    adaptador: Option<Adaptador>,
}

/// Candado que sobrevive a un hilo que entró en pánico: estos mapas quedan siempre coherentes.
fn candado<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Las que una prueba da por caídas.
#[cfg(test)]
pub(crate) static CAIDAS: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// ¿Está conectada la VPN de ese nombre?
pub(crate) fn conectada(interfaz: &str) -> bool {
    Adaptador::actual(interfaz).is_ok()
}

/// Una interfaz de red en un momento dado.
#[derive(Clone, Debug)]
pub(super) struct Adaptador {
    /// Nombre del sistema (`utun4`).
    sistema: String,
    indice: NonZeroU32,
    ipv4: Option<Ipv4Addr>,
    ipv6: Option<Ipv6Addr>,
}

impl Adaptador {
    fn actual(nombre: &str) -> Result<Self> {
        let interfaz = BindDevice::new_from_name(nombre).map_err(|e| {
            undaload_sistema::diario::anotar("motor", format_args!("{e:#}"));
            format!(
                "la VPN elegida ({nombre}) no está conectada, y los torrents no salen por otro sitio"
            )
        })?;
        Ok(Self {
            sistema: interfaz.system_name().to_owned(),
            indice: interfaz.index(),
            ipv4: interfaz.ipv4(),
            ipv6: interfaz.ipv6(),
        })
    }

    /// Si los sockets atados a `self` valen todavía. Las direcciones IPv6 cambian solas cada día:
    /// solo cuentan si no hay otra.
    fn sigue_en(&self, ahora: &Self) -> bool {
        self.indice == ahora.indice
            && self.ipv4 == ahora.ipv4
            && (self.ipv4.is_some() || self.ipv6 == ahora.ipv6)
    }
}

impl RqbitEngine {
    /// Sesión efímera en `carpeta` escuchando conexiones entrantes en puerto automático.
    /// No guarda la tabla DHT: la de fábrica es un único fichero y puerto por usuario, y dos
    /// procesos que lo compartan no arrancan.
    #[cfg(test)]
    pub async fn nueva(carpeta: impl Into<PathBuf>) -> Result<Self> {
        Self::nueva_con_red(carpeta, OpcionesRed::default()).await
    }

    /// Sesión efímera en `carpeta` con opciones de red explícitas (puerto, UPnP e interfaz VPN).
    #[cfg(test)]
    pub async fn nueva_con_red(carpeta: impl Into<PathBuf>, red: OpcionesRed) -> Result<Self> {
        Self::nueva_con_red_y_bloqueo(carpeta, red, None).await
    }

    /// Sesión efímera con opciones de red y `blocklist_url` opcional (`file://…`).
    #[cfg(test)]
    pub async fn nueva_con_red_y_bloqueo(
        carpeta: impl Into<PathBuf>,
        red: OpcionesRed,
        blocklist_url: Option<String>,
    ) -> Result<Self> {
        let carpeta = carpeta.into();
        let (session, adaptador) =
            crear_sesion_con_red(&carpeta, None, &red, blocklist_url, None, None).await?;
        Ok(Self::desde_sesion(session, carpeta, adaptador))
    }

    /// Sesión que recuerda sus torrents en `sesion`: al reabrir la app siguen donde estaban.
    #[cfg(test)]
    pub async fn persistente(
        descargas: impl Into<PathBuf>,
        sesion: impl Into<PathBuf>,
    ) -> Result<Self> {
        Self::persistente_con_red_y_bloqueo(descargas, sesion, OpcionesRed::default(), None).await
    }

    /// Sesión persistente con opciones de red y `blocklist_url` opcional (`file://…`).
    #[cfg(test)]
    pub async fn persistente_con_red_y_bloqueo(
        descargas: impl Into<PathBuf>,
        sesion: impl Into<PathBuf>,
        red: OpcionesRed,
        blocklist_url: Option<String>,
    ) -> Result<Self> {
        let corte = CancellationToken::new();
        Self::persistente_hasta(descargas, sesion, red, blocklist_url, corte, None).await
    }

    /// Sesión persistente que deja de hablar con la red en cuanto se cancela `corte`, aunque aún se
    /// esté abriendo. `propios` dice qué solo se lee y qué no se baja otra vez sin pedirlo.
    pub async fn persistente_hasta(
        descargas: impl Into<PathBuf>,
        sesion: impl Into<PathBuf>,
        red: OpcionesRed,
        blocklist_url: Option<String>,
        corte: CancellationToken,
        propios: Option<OwnFiles>,
    ) -> Result<Self> {
        let descargas = descargas.into();
        let sesion = sesion.into();
        tomar_sesion(&sesion).await?;
        let (session, adaptador) = crear_sesion_con_red(
            &descargas,
            Some(sesion.clone()),
            &red,
            blocklist_url,
            Some(corte),
            propios,
        )
        .await?;
        let mut motor = Self::desde_sesion(session, descargas, adaptador);
        motor.sesion = Some(sesion);
        Ok(motor)
    }

    /// Para la sesión y espera a que quede guardado lo que hay. Otro Undaload puede abrirla ya.
    pub(crate) async fn cerrar(&self) {
        self.session.stop().await;
        if let Some(sesion) = &self.sesion {
            soltar_sesion(sesion);
        }
    }

    /// Sesión con opciones explícitas (p. ej. `listen: None, dht: None` para pruebas).
    #[cfg(test)]
    pub async fn nueva_con_opciones(
        carpeta: impl Into<PathBuf>,
        opciones: SessionOptions,
    ) -> Result<Self> {
        let carpeta = carpeta.into();
        let interfaz = opciones.bind_device_name.clone();
        let sesion = match &opciones.persistence {
            Some(SessionPersistenceConfig::Json { folder }) => folder.clone(),
            _ => None,
        };
        let session = Session::new_with_opts(carpeta.clone(), opciones)
            .await
            .map_err(|e| {
                formatear_error_sesion(interfaz.as_deref(), motivo_de_sesion(&format!("{e:#}")))
            })?;
        let mut motor = Self::desde_sesion(session, carpeta, None);
        motor.sesion = sesion;
        Ok(motor)
    }

    /// Deja de hablar con la red ahora mismo, sin esperar a que lo bajado acabe de guardarse: eso lo hace
    /// después [`Session::stop`]. Dentro del motor asíncrono.
    pub(crate) fn cortar(&self) {
        // Pararse es lo primero que hace, antes de esperar a nada: basta con empezarlo.
        let parar = std::pin::pin!(self.session.stop());
        let _ = parar.poll(&mut std::task::Context::from_waker(std::task::Waker::noop()));
    }

    pub(super) fn desde_sesion(
        session: Arc<Session>,
        carpeta_base: PathBuf,
        adaptador: Option<Adaptador>,
    ) -> Self {
        Self {
            adaptador,
            session,
            carpeta_base,
            prioridades: Arc::new(Mutex::new(HashMap::new())),
            prioridades_archivo: Arc::new(Mutex::new(HashMap::new())),
            sesion: None,
            nombres: Arc::default(),
            renombres: Arc::default(),
            publicos: Arc::default(),
            anadidos: Arc::default(),
            readmision: Arc::default(),
            ritmos: Arc::default(),
        }
    }

    /// Sesión subyacente (add/remove/estado fino desde el gestor).
    #[must_use]
    pub fn session(&self) -> &Arc<Session> {
        &self.session
    }

    /// Puerto TCP real en el que escucha la sesión, si tiene listener activo.
    #[must_use]
    pub fn puerto_escucha(&self) -> Option<u16> {
        self.session.listen_addr().map(|addr| addr.port())
    }

    /// ¿Se ha conectado alguien de Internet a este Mac, y no al revés? Demuestra que el puerto llega.
    #[must_use]
    pub fn entra_gente(&self) -> bool {
        self.session.with_torrents(|todos| {
            todos.filter_map(|(_, t)| t.live()).any(|vivo| {
                let gente = vivo
                    .per_peer_stats_snapshot(PeerStatsFilter::default())
                    .peers;
                gente.iter().any(|(direccion, p)| {
                    // Por uTP no lo demuestra: puede ser la respuesta a una llamada nuestra.
                    p.counters.incoming_tcp_connections > 0
                        && direccion
                            .parse::<std::net::SocketAddr>()
                            // Por IPv6 se llega sin pasar por la regla del router.
                            .is_ok_and(|d| {
                                let ip = d.ip().to_canonical();
                                ip.is_ipv4() && !undaload_sources::net::ip_es_local(ip)
                            })
                })
            })
        })
    }

    /// ¿Está ahora esa interfaz? Se pregunta cada segundo: que no esté no es un fallo que apuntar.
    #[must_use]
    pub fn interfaz_esta(nombre: &str) -> bool {
        #[cfg(test)]
        if candado(&CAIDAS).iter().any(|c| c == nombre) {
            return false;
        }
        BindDevice::new_from_name(nombre).is_ok_and(|i| i.ipv4().is_some() || i.ipv6().is_some())
    }

    /// Si la VPN ha vuelto con otra dirección: la sesión sigue atada a la de antes y ya no llega a
    /// nadie. Mientras no haya vuelto no hay nada que hacer.
    #[must_use]
    pub fn interfaz_renovada(&self) -> bool {
        self.adaptador.as_ref().is_some_and(|antes| {
            Adaptador::actual(&antes.sistema).is_ok_and(|ahora| !antes.sigue_en(&ahora))
        })
    }

    /// Cambia la lista de direcciones con las que no se habla y corta a quien entre en ella.
    pub fn bloquear(&self, lista: Arc<librqbit::IpRanges>) {
        self.session.set_blocklist(lista);
    }

    /// Ajusta en caliente los límites globales de bajada y subida (bytes/s; `None` = sin límite).
    pub fn limites(&self, bajada: Option<NonZeroU32>, subida: Option<NonZeroU32>) {
        // Cada `set` estrena un cubo de fichas lleno: repetir el mismo tope, como hace cada listado,
        // dejaría pasar una ráfaga de un segundo cada vez y bajaría al doble o al triple.
        let tope = &self.session.ratelimits;
        if tope.get_download_bps() != bajada {
            tope.set_download_bps(bajada);
        }
        if tope.get_upload_bps() != subida {
            tope.set_upload_bps(subida);
        }
    }

    /// ¿Hay alguien viendo algo de ese torrent?
    pub(crate) fn se_esta_viendo(&self, infohash: &str) -> bool {
        self.torrent(infohash).is_ok_and(|t| t.has_streams())
    }

    /// Los límites de velocidad de ese torrent.
    pub(crate) fn limites_de(&self, infohash: &str) -> LimitesTorrent {
        self.torrent(infohash).map_or_else(
            |_| LimitesTorrent::default(),
            |t| {
                let puestos = t.ratelimits();
                LimitesTorrent {
                    bajada: puestos.download_bps,
                    subida: puestos.upload_bps,
                }
            },
        )
    }

    /// Alta de un magnet; devuelve el infohash hex canónico.
    #[cfg(test)]
    pub async fn agregar_magnet(&self, link: &str) -> Result<String> {
        self.agregar_magnet_en(link, None, false).await
    }

    /// La misma sesión, guardando desde ahora en otra carpeta lo que no pida ninguna.
    pub(crate) fn con_carpeta_base(self, carpeta: &Path) -> Self {
        Self {
            carpeta_base: carpeta.to_path_buf(),
            ..self
        }
    }

    /// Carpeta base de descargas de esta sesión.
    #[must_use]
    pub fn carpeta_base(&self) -> &Path {
        &self.carpeta_base
    }

    /// Alta de un magnet en una carpeta de destino opcional.
    ///
    /// Solo activa `overwrite` cuando `es_nuestro` es `true` (p. ej. al reanudar algo ya
    /// registrado en el store). Si no es nuestro y ya existe un archivo con el mismo nombre,
    /// descarga en una subcarpeta con nombre único para no pisar datos de la persona.
    #[cfg(test)]
    pub async fn agregar_magnet_en(
        &self,
        link: &str,
        destino: Option<&Path>,
        es_nuestro: bool,
    ) -> Result<String> {
        self.agregar_magnet_con_pausa(link, destino, es_nuestro, false)
            .await
    }

    /// Igual que [`agregar_magnet_en`](Self::agregar_magnet_en), permitiendo crear el torrent ya
    /// pausado (para cola de descargas activas).
    pub async fn agregar_magnet_con_pausa(
        &self,
        link: &str,
        destino: Option<&Path>,
        es_nuestro: bool,
        pausado: bool,
    ) -> Result<String> {
        crate::veto::admitir_enlace(link, None)?;
        if let Some(presente) = self.ya_presente(link) {
            return Ok(presente);
        }
        // Antes hay que saber qué trae: de eso dependen su carpeta, sus nombres y si es privado, que decide si
        // puede llevar rastreadores públicos. Y uno híbrido se conoce por el infohash v1, que un magnet v2 no dice.
        let (bytes, pares) = self.metadatos(link).await?;
        self.agregar_bytes_con_pausa(bytes, destino, es_nuestro, Some(pares), pausado)
            .await
    }

    /// Infohash con el que ya está en la sesión el torrent de `link`, también si es el v2 de uno
    /// híbrido.
    pub(super) fn ya_presente(&self, link: &str) -> Option<String> {
        let TorrentIdOrHash::Hash(buscado) = hash_o_id(link).ok()? else {
            return None;
        };
        self.session.with_torrents(|torrents| {
            torrents
                .map(|(_, t)| t)
                .find(|t| t.info_hash() == buscado || t.alt_info_hash() == Some(buscado))
                .map(|t| t.info_hash().as_string())
        })
    }

    /// Alta de un archivo `.torrent` (bytes leídos del disco); devuelve el infohash.
    #[cfg(test)]
    pub async fn agregar_archivo(&self, ruta: &Path) -> Result<String> {
        self.agregar_archivo_en(ruta, None, false).await
    }

    /// Alta de un archivo `.torrent` (máx. 16 MiB) con destino opcional y protección contra
    /// sobrescritura cuando no pertenece al store.
    #[cfg(test)]
    pub async fn agregar_archivo_en(
        &self,
        ruta: &Path,
        destino: Option<&Path>,
        es_nuestro: bool,
    ) -> Result<String> {
        let bytes = leer_torrent_seguro(ruta).await?;
        self.agregar_bytes_en(bytes, destino, es_nuestro, None)
            .await
    }

    /// Alta directa de los bytes de un `.torrent`, útil también con `initial_peers`.
    #[cfg(test)]
    pub async fn agregar_bytes_en(
        &self,
        bytes: Vec<u8>,
        destino: Option<&Path>,
        es_nuestro: bool,
        pares_iniciales: Option<Vec<SocketAddr>>,
    ) -> Result<String> {
        self.agregar_bytes_con_pausa(bytes, destino, es_nuestro, pares_iniciales, false)
            .await
    }

    /// Igual que [`agregar_bytes_en`](Self::agregar_bytes_en), permitiendo crear el torrent ya
    /// pausado (para cola de descargas activas).
    pub async fn agregar_bytes_con_pausa(
        &self,
        bytes: Vec<u8>,
        destino: Option<&Path>,
        es_nuestro: bool,
        pares_iniciales: Option<Vec<SocketAddr>>,
        pausado: bool,
    ) -> Result<String> {
        self.agregar_bytes_eligiendo(bytes, destino, es_nuestro, pares_iniciales, pausado, None)
            .await
    }

    /// Como [`Self::agregar_bytes_con_pausa`], con los archivos elegidos desde el principio: así no se
    /// llega a bajar nada de lo descartado.
    pub async fn agregar_bytes_eligiendo(
        &self,
        bytes: Vec<u8>,
        destino: Option<&Path>,
        es_nuestro: bool,
        pares_iniciales: Option<Vec<SocketAddr>>,
        pausado: bool,
        elegidos: Option<Vec<usize>>,
    ) -> Result<String> {
        let meta = librqbit::torrent_from_bytes(&bytes).map_err(|e| {
            format!(
                "el archivo .torrent no es válido: {}",
                crate::fallos::causa(&e)
            )
        })?;
        let infohash = meta.info_hash.as_string();
        if let Ok(id) = hash_o_id(&infohash)
            && self.session.get(id).is_some()
        {
            return Ok(infohash);
        }

        let base = self.preparar_destino(destino)?;
        let info = &meta.info.data;
        // De uno suyo del que solo queda el `.torrent` no consta dónde estaba: quizá en la carpeta de su obra.
        let suya = destino
            .is_none()
            .then(|| la_de_su_obra(info, &base))
            .flatten()
            .filter(|_| es_nuestro);
        let destino = destino.or(suya.as_deref());
        let puesto = self.nombre_puesto(&infohash);
        let suya = if es_nuestro {
            Procedencia::Nuestro(puesto.as_deref())
        } else {
            Procedencia::Nuevo
        };
        let renombres = self.renombres_recordados(&infohash);
        let reglas = if es_nuestro {
            reglas_en_disco(info, &base, destino, suya, &renombres)
        } else {
            NameRules::default()
        };
        let contenido = Contenido::leer_con(info, reglas, &renombres)?;
        let elegida = destino.map(|d| carpeta_propia(d, &contenido, suya));
        let de_obra = contenido
            .nombre
            .as_deref()
            .filter(|_| !es_nuestro && contenido.renombrable())
            .and_then(renombrar::carpeta_de_obra);
        let nueva = if let Some(obra) = de_obra {
            Some(subcarpeta_unica(&base, &obra)?)
        } else if !es_nuestro && contenido.alguno_en(&contenido.carpeta_en(&base)) {
            let nombre = contenido
                .nombre
                .unwrap_or_else(|| format!("descarga-{}", &infohash[..8]));
            Some(subcarpeta_unica(&base, &nombre)?)
        } else {
            None
        };
        let carpeta_salida = nueva.as_ref().or(elegida.as_ref());

        let opciones = AddTorrentOptions {
            paused: pausado,
            overwrite: es_nuestro,
            output_folder: carpeta_salida.map(|p| p.to_string_lossy().into_owned()),
            initial_peers: pares_iniciales,
            only_files: elegidos,
            name_rules: reglas,
            ..AddTorrentOptions::default()
        };
        let alta = self.dar_de_alta(&infohash, bytes, opciones).await;
        if alta.is_err()
            && let Some(nueva) = &nueva
        {
            // Solo se va si sigue vacía.
            let _ = std::fs::remove_dir(nueva);
        }
        alta
    }

    /// Los metadatos de un magnet, pedidos a quienes lo comparten, sin darlo de alta.
    pub async fn metadatos(&self, link: &str) -> Result<(Vec<u8>, Vec<SocketAddr>)> {
        self.metadatos_contando(link, None)
            .await?
            .ok_or_else(|| "nadie comparte este torrent".into())
    }

    /// Lo mismo, apuntando cómo va en `progreso`. Nada si se ha quedado sin nadie a quien preguntar, que es cosa de volver
    /// a probar.
    pub(crate) async fn metadatos_contando(
        &self,
        link: &str,
        progreso: Option<Arc<librqbit::MagnetProgress>>,
    ) -> Result<Option<(Vec<u8>, Vec<SocketAddr>)>> {
        /// Lo que contesta la biblioteca cuando se le acaban los rastreadores y la DHT: al cerrarse la sesión, o si no hay
        /// ninguno.
        const SIN_NADIE: [&str; 2] = ["input address stream exhausted", "no peer discovery source"];
        crate::veto::admitir_enlace(link, None)?;
        let opciones = AddTorrentOptions {
            list_only: true,
            magnet_progress: progreso,
            ..AddTorrentOptions::default()
        };
        let respuesta = tokio::select! {
            biased;
            // La red ha cambiado: ni una llamada más por la de antes.
            () = self.session.cancellation_token().cancelled() => return Ok(None),
            r = self.session.add_torrent(AddTorrent::from_url(link), Some(opciones)) => r,
        };
        if let Err(e) = &respuesta {
            let dicho = format!("{e:#}");
            if SIN_NADIE.iter().any(|f| dicho.contains(f)) {
                return Ok(None);
            }
        }
        match respuesta.o_falla("No se pudo añadir el torrent")? {
            AddTorrentResponse::ListOnly(lista) => {
                Ok(Some((lista.torrent_bytes.to_vec(), lista.seen_peers)))
            }
            _ => Err("ese torrent ya está en la lista".into()),
        }
    }

    /// Alta de un torrent de varios archivos en una carpeta llamada `nombre`, o como `nombre` si ya
    /// hay otra. Dentro no cambia nada: a los demás se les comparte lo mismo.
    ///
    /// # Errors
    /// Si es de un solo archivo: el motor lo busca siempre por el nombre que trae.
    pub async fn agregar_renombrado(
        &self,
        bytes: Vec<u8>,
        destino: Option<&Path>,
        nombre: &str,
        pares_iniciales: Option<Vec<SocketAddr>>,
        pausado: bool,
        elegidos: Option<Vec<usize>>,
    ) -> Result<String> {
        let meta = librqbit::torrent_from_bytes(&bytes).map_err(|e| {
            format!(
                "el archivo .torrent no es válido: {}",
                crate::fallos::causa(&e)
            )
        })?;
        if !Contenido::leer(&meta.info.data, NameRules::default())?.renombrable() {
            return Err("a un torrent de un solo archivo no se le puede cambiar el nombre".into());
        }
        let infohash = meta.info_hash.as_string();
        if self.session.get(hash_o_id(&infohash)?).is_some() {
            return Ok(infohash);
        }
        let carpeta = subcarpeta_unica(&self.preparar_destino(destino)?, nombre)?;
        let opciones = AddTorrentOptions {
            paused: pausado,
            output_folder: Some(carpeta.to_string_lossy().into_owned()),
            initial_peers: pares_iniciales,
            only_files: elegidos,
            ..AddTorrentOptions::default()
        };
        let alta = self.dar_de_alta(&infohash, bytes, opciones).await;
        match &alta {
            Ok(_) => {
                // Si ya había una carpeta así, esta lleva otro número: el nombre es el del disco.
                let puesto = carpeta
                    .file_name()
                    .map_or(nombre.into(), |n| n.to_string_lossy());
                self.recordar_nombre(&infohash, &puesto);
            }
            // Solo se va si sigue vacía.
            Err(_) => {
                let _ = std::fs::remove_dir(&carpeta);
            }
        }
        alta
    }

    async fn dar_de_alta(
        &self,
        infohash: &str,
        bytes: Vec<u8>,
        opciones: AddTorrentOptions,
    ) -> Result<String> {
        // Por aquí entra todo lo que se baja, y ya se sabe qué trae de verdad.
        let meta = librqbit::torrent_from_bytes(&bytes).map_err(|e| {
            format!(
                "el archivo .torrent no es válido: {}",
                crate::fallos::causa(&e)
            )
        })?;
        crate::veto::admitir_torrent(&Contenido::leer(&meta.info.data, NameRules::default())?)?;
        let bytes = self.con_publicos(bytes, infohash);
        let mut opciones = opciones;
        if opciones.renames.is_empty() {
            opciones.renames = self.renombres_recordados(infohash);
        }
        // A un v2 le pueden faltar las huellas de sus piezas, que solo tiene quien lo comparta.
        let rsp = tokio::time::timeout(
            ESPERA_HUELLAS,
            self.session
                .add_torrent(AddTorrent::from_bytes(bytes), Some(opciones)),
        )
        .await
        .map_err(|_| "a su .torrent le faltan las huellas de las piezas y nadie las comparte")??;
        infohash_de(rsp)
    }

    /// Crea un `.torrent` de un archivo o carpeta, lo guarda en `sesion_dir` y lo deja sembrando
    /// en el sitio sin mover ni modificar los originales.
    pub async fn compartir(
        &self,
        ruta: &Path,
        sesion_dir: &Path,
        opciones: OpcionesCompartir,
    ) -> Result<Compartido> {
        let ruta_propia = ruta.to_path_buf();
        let generado = tokio::task::spawn_blocking(move || {
            crate::veto::admitir_del_disco(&ruta_propia)?;
            compartir::construir_torrent(&ruta_propia, &opciones)
        })
        .await
        .map_err(|e| format!("fallo al generar el .torrent: {}", crate::fallos::causa(&e)))??;

        tokio::fs::create_dir_all(sesion_dir).await.map_err(|e| {
            format!(
                "no se pudo crear la carpeta de sesión {}: {}",
                sesion_dir.display(),
                crate::fallos::causa(&e)
            )
        })?;
        let ruta_torrent =
            guardar_torrent_seguro(sesion_dir, &generado.infohash, &generado.bytes).await?;

        let output_folder = generado
            .output_folder
            .to_str()
            .ok_or("la carpeta a compartir no es UTF-8 válido")?
            .to_owned();
        let opts = AddTorrentOptions {
            paused: false,
            overwrite: true,
            // Son sus originales.
            seed_only: true,
            // Y nadie más los tiene todavía: a cada uno se le da una pieza distinta para que se las pasen, y
            // sale una copia de aquí en vez de varias. El motor lo deja cuando ya hay otra.
            super_seeding: true,
            output_folder: Some(output_folder),
            ..AddTorrentOptions::default()
        };
        let rsp = self
            .session
            .add_torrent(AddTorrent::from_bytes(generado.bytes), Some(opts))
            .await
            .o_falla("No se pudo crear el torrent")?;
        let _ = infohash_de(rsp)?;

        Ok(Compartido {
            infohash: generado.infohash,
            nombre: generado.nombre,
            magnet: generado.magnet,
            torrent: ruta_torrent,
            tamano: generado.tamano,
            en_ed2k: false,
            ed2k: None,
            aviso_ed2k: None,
        })
    }
}
