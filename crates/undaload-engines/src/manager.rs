//! Gestor de motores: altas, pausas y bajas de cualquier descarga, la vista conjunta que pinta la
//! interfaz y lo que se vigila y repara solo.
//!
//! La app se basta sola: torrents con librqbit dentro del proceso, eD2k con su propio `amuled`,
//! descargas directas y vídeos. Las operaciones por identificador van al motor que consta en el
//! [`Store`] para esa descarga. La sesión de librqbit se construye la primera vez que hace falta y se
//! guarda, porque arrancarla abre escuchas y la DHT.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, PoisonError};
use std::time::{Duration, Instant};

use crate::Result;
use crate::amule::{AmlueapiClient, DeEd2k};
use crate::amuled::Amuled;
use crate::componentes::GestorComponentes;
use crate::control::ControlVelocidad;
use crate::directa::{AlmacenClavesMega, Directas};
use crate::emision::Emisor;
use crate::engine::{EngineKind, EstadoDescarga};
use crate::puertos::{Apuntes, Mapeo};
use crate::rqbit::{OpcionesRed, RqbitEngine};
use crate::salud::CausaFallo;
use crate::store::Store;
use crate::video::Videos;
use tokio_util::sync::CancellationToken;

mod a_fondo;
mod a_medias;
mod altas;
mod amule;
mod apartados;
mod biblioteca;
mod blocklist;
pub(crate) mod carpeta;
pub mod carpetas;
mod categorias;
mod cierre;
mod cola;
mod compartir;
mod con_nombre;
pub(crate) mod copia;
mod de_emule;
mod detalle;
mod direccion;
mod ed2k;
mod en_disco;
mod encontrada;
mod enteras;
mod espera;
mod estado_ed2k;
mod estreno;
mod falta;
mod frenos;
mod gente;
mod invisible;
mod limites;
mod llegada;
mod llegando;
mod mudandose;
#[cfg(test)]
mod nada_se_pierde;
mod ordenes;
mod otro_puerto;
mod panorama;
mod por_torrent;
mod por_turnos;
mod propias;
#[cfg(test)]
pub(crate) mod pruebas;
mod recibos;
mod recuento;
mod red;
mod renombrar;
mod reparacion;
mod reponer;
mod router;
mod senalar;
mod servidores;
mod sesion;
mod sin_compartir;
mod sin_motor;
mod sitio;
mod tanda;
mod turnos;
mod varias;
#[cfg(test)]
mod verdad;
mod vetadas;
mod vigilancia;

pub use a_fondo::{LETRAS_DE_NOTA, RedElegida, Reparto, TorrentSuelto};
pub use altas::AltaDeLista;
pub use amule::{Guia, InformeIdAlta, Paso};
pub use apartados::{Apartado, DeDonde};
pub use biblioteca::{Cambio as CambioDeSitio, Dueno, Hecho as HechoEnBiblioteca, Papelera};
pub use blocklist::{EstadoBloqueo, OrigenBloqueo};
pub use carpeta::Traslado;
pub use con_nombre::TorrentMirado;
pub use copia::{Examinado, Recogida, TorrentGuardado, VistaGuardada, examinar_guardado};
pub use de_emule::DeEmule;
pub use detalle::Viendose;
pub use direccion::{Causa, Mudanza, Reserva};
pub use ed2k::{Por as PorDondeEd2k, RED_FILTRADA};
pub use en_disco::EnDisco;
pub use encontrada::Parecido;
pub use estado_ed2k::{CausaEd2k, EstadoEd2k, PuertosEd2k};
pub use estreno::Estrena;
pub use frenos::{Freno, Frenos};
pub(crate) use llegada::poner;
pub use llegada::{CARPETA_ED2K, mover_si_libre};
pub use panorama::Panorama;
pub use por_torrent::{Importacion, NombresTorrent};
pub use recuento::{PorContar, Recuento};
pub use reponer::Repuesta;
pub use router::Abiertos;
pub use senalar::Senalada;
pub use tanda::Quitar;
pub use turnos::ALaVez;
pub use varias::Pegas;

/// Estado interno de la cola de descargas activas.
#[derive(Default)]
struct ColaEstado {
    maximo: Option<u32>,
    /// Lo que se eligió, de lo que sale `maximo`.
    a_la_vez: ALaVez,
    /// Se acaba de pedir que bajen menos a la vez: las que sobran vuelven a la cola.
    recortar: bool,
    /// Las que esperan, de cualquier motor (índice 0 = siguiente en arrancar).
    orden: Vec<String>,
    /// El orden que consta en la base.
    guardado: Vec<String>,
    /// Es una hora a la que la persona no quiere que se baje nada.
    cerrado: bool,
    /// Las que ha puesto en marcha a mano fuera de hora: esas siguen.
    fuera_de_hora: HashSet<String>,
    /// Momento en que una descarga activa quedó sin pares ni velocidad.
    sin_pares_desde: HashMap<String, Instant>,
    /// Cuánto se mueve cada una de las activas que tienen a quién ceder el sitio.
    marchas: HashMap<String, cola::Marcha>,
    /// Los que han cedido su sitio por lentos, y cuándo.
    lentos: HashMap<String, Instant>,
    /// De ellos, los que aún esperan a volver.
    cedieron: HashSet<String>,
    /// Descargas activas atascadas en metadatos o en el último trozo.
    atascados: HashMap<String, CausaFallo>,
    /// En cola, pero su motor no las ha nombrado en la última vuelta: aún está arrancando o se ha caído.
    sin_confirmar: HashSet<String>,
}

impl ColaEstado {
    /// Lo que esperaba turno al cerrar la app, en el orden en que estaba. Lo que esperaba dentro de las
    /// descargas de webs o de los vídeos no consta aquí: lo retoman ellos.
    fn guardada(store: &Store) -> Self {
        let guardado = store.turnos().unwrap_or_default();
        let puesto: HashMap<&str, usize> = guardado
            .iter()
            .enumerate()
            .map(|(i, id)| (id.as_str(), i))
            .collect();
        let mut orden: Vec<String> = store
            .listar()
            .unwrap_or_default()
            .into_iter()
            .filter(|d| {
                d.estado == EstadoDescarga::EnCola
                    && (matches!(d.motor, EngineKind::Rqbit | EngineKind::Amule)
                        || puesto.contains_key(d.infohash.as_str()))
            })
            .map(|d| d.infohash)
            .collect();
        orden.sort_by_key(|id| puesto.get(id.as_str()).copied().unwrap_or(usize::MAX));
        Self {
            sin_confirmar: orden.iter().cloned().collect(),
            guardado,
            orden,
            ..Self::default()
        }
    }
}

/// Control de espera creciente para relanzar `amuled` tras una caída.
#[derive(Default)]
struct BackoffAmuled {
    intentos: u32,
    proximo_intento: Option<Instant>,
    /// Desde cuándo no contesta, y cuántas veces se le ha preguntado.
    callado: Option<(Instant, u32)>,
}

/// Lo que se le deja callar a `amuled` antes de darlo por colgado: con el Mac muy cargado tarda.
const SILENCIO_MAXIMO: Duration = Duration::from_secs(60);
/// Y las veces seguidas que tiene que no contestar.
const PREGUNTAS_SIN_RESPUESTA: u32 = 3;

impl BackoffAmuled {
    /// Apunta si ha contestado. Dice si hay que darlo por colgado.
    fn apuntar(&mut self, contesta: bool, ahora: Instant) -> bool {
        if contesta {
            self.callado = None;
            return false;
        }
        let (desde, veces) = self.callado.get_or_insert((ahora, 0));
        *veces += 1;
        *veces >= PREGUNTAS_SIN_RESPUESTA && ahora.duration_since(*desde) >= SILENCIO_MAXIMO
    }
}

/// Estado compartido del gestor (permite vigilar carpetas en segundo plano con `&self`).
struct InternoManager {
    store: Store,
    rqbit_carpeta: carpeta::General,
    rqbit_sesion: Option<PathBuf>,
    rqbit_red: std::sync::Mutex<OpcionesRed>,
    /// Por dónde sale lo demás, si no es por la misma: el proxy de la persona.
    por_app: std::sync::Mutex<Option<String>>,
    bloqueo: std::sync::Mutex<blocklist::Bloqueo>,
    /// La lista se lee y se cambia de una en una.
    bloqueo_turno: tokio::sync::Mutex<()>,
    control_vel: std::sync::Mutex<ControlVelocidad>,
    limite_ratio_val: std::sync::Mutex<Option<f64>>,
    limite_tiempo_val: std::sync::Mutex<Option<Duration>>,
    rastreadores_publicos: std::sync::Mutex<bool>,
    /// Último intento de bajar la lista pública: sin red no se insiste a cada vuelta.
    publicos_intento: std::sync::Mutex<Option<Instant>>,
    /// Los magnets de los que aún no se sabe qué traen.
    busquedas: std::sync::Mutex<Vec<std::sync::Weak<crate::busca::Busqueda>>>,
    /// Rastreadores que no han contestado hace poco, y cuándo.
    callados: std::sync::Mutex<HashMap<String, Instant>>,
    /// Cuánta gente tenía cada torrent la última vez que se preguntó.
    contados: std::sync::Mutex<HashMap<String, recuento::Recuento>>,
    /// Lo que no puede seguir por la conexión de siempre al encender la búsqueda privada.
    cierre: undaload_sources::cierre::Cierre,
    pausados_por_ratio: tokio::sync::Mutex<HashSet<String>>,
    /// Los torrents terminados que esperan su turno para compartirse.
    por_turnos: std::sync::Mutex<por_turnos::PorTurnos>,
    /// Torrents y eD2k que paró la app porque su disco se llenó: siguen solos, también tras reabrirla.
    sin_sitio: std::sync::Mutex<HashSet<String>>,
    medir_sitio: sitio::Medidor,
    cola: std::sync::Mutex<ColaEstado>,
    rqbit_cache: tokio::sync::RwLock<Option<RqbitEngine>>,
    rqbit_init: tokio::sync::Mutex<()>,
    /// Corta todo lo que se haya abierto por la red elegida ahora; al elegir otra se cambia.
    corte_de_red: std::sync::Mutex<CancellationToken>,
    invisible: invisible::Invisible,
    amule_propio_carpeta: Option<PathBuf>,
    amule_propio: tokio::sync::Mutex<Option<Amuled>>,
    amule_cliente: tokio::sync::Mutex<Option<AmlueapiClient>>,
    amule_mapeo: tokio::sync::Mutex<Option<Mapeo>>,
    /// Lo que se ha pedido al router, por si la app muere sin cerrarlo.
    apuntes_router: Apuntes,
    amule_backoff: std::sync::Mutex<BackoffAmuled>,
    /// La red ha cambiado desde que se comprobó la ID alta: lo que diga aMule puede ser de antes.
    ed2k_dudoso: std::sync::atomic::AtomicBool,
    /// Los torrents se han pasado solos de un puerto a otro, y aún no se ha guardado.
    puerto_mudado: std::sync::Mutex<Option<(u16, u16)>>,
    /// Está apartado porque el aMule del que se trajo la identidad está abierto. Al cerrarse, vuelve.
    ed2k_espera: std::sync::atomic::AtomicBool,
    /// Pedir la ID alta reinicia aMule y cambia de servidor: de una en una.
    ed2k_turno: tokio::sync::Mutex<()>,
    ed2k_vigia: std::sync::Mutex<ed2k::Vigia>,
    /// Con qué puertos escucha, qué ID tiene y si está en Kad.
    estado_ed2k: estado_ed2k::Canal,
    /// Con qué se pregunta por Tor a los servidores eD2k.
    ed2k_tor: std::sync::OnceLock<crate::por_tor::Tor>,
    ed2k_antesala: crate::ed2k::por_tor::Antesala,
    /// Los servidores que se han buscado por Tor, si no había ninguno guardado.
    ed2k_de_hoy: tokio::sync::Mutex<Vec<std::net::SocketAddrV4>>,
    casa: direccion::Casa,
    espera: std::sync::Mutex<espera::Espera>,
    estreno: estreno::Estreno,
    servidores: servidores::Abiertos,
    /// Crear la categoría de una carpeta puede reiniciar aMule: de una en una.
    ed2k_carpetas: tokio::sync::Mutex<()>,
    /// Se está pasando a la carpeta de eD2k lo que había en la general.
    recogiendo: std::sync::atomic::AtomicBool,
    /// Lo que aMule dice de cada una y no cabe en una transferencia.
    de_ed2k: std::sync::Mutex<HashMap<String, DeEd2k>>,
    /// Se repara de una en una: la revisión de cada minuto y la de volver a la red pueden coincidir.
    reparacion: tokio::sync::Mutex<()>,
    /// Los cambios de nombres y de carpeta van de uno en uno, y con la sesión abierta.
    cambio: tokio::sync::Mutex<()>,
    /// Lo que se hace con los archivos de la Biblioteca, de uno en uno.
    obra: tokio::sync::Mutex<()>,
    /// La app se cierra: no se arranca nada más.
    cerrando: std::sync::atomic::AtomicBool,
    /// Cuándo falló el último intento de rehacer la base.
    rescate_fallido: std::sync::Mutex<Option<std::time::Instant>>,
    /// Cómo quedó la base rehecha en esta sesión, hasta que se cuente.
    rescatada: std::sync::Mutex<Option<crate::store::Apertura>>,
    directas_carpeta: std::sync::Mutex<Option<PathBuf>>,
    directas: std::sync::Mutex<Option<Directas>>,
    videos: std::sync::Mutex<Option<Videos>>,
    cuarentenados: tokio::sync::Mutex<HashSet<String>>,
    /// Las que ya han pasado por el filtro.
    admitidas: std::sync::Mutex<vetadas::Admitidas>,
    /// Los apartados que están volviendo a su sitio ahora mismo: que su archivo no esté no es que se tirara.
    volviendo: std::sync::Mutex<HashSet<i64>>,
    /// Las altas de eD2k, de una en una con las que se acaban al arrancar aMule: si no, se pedirían dos veces.
    altas_ed2k: tokio::sync::Mutex<()>,
    /// Lo de la persona que no coincidía con lo que compartió, y cómo estaba al mirarlo.
    suyos_mirados: std::sync::Mutex<HashMap<String, u64>>,
    /// Las de eD2k terminadas cuyo archivo no estaba a la vista.
    busquedas_ed2k: std::sync::Mutex<en_disco::Busquedas>,
    faltas: std::sync::Mutex<falta::Faltas>,
    /// Las de eD2k terminadas que aMule no está compartiendo.
    sin_compartir: std::sync::Mutex<sin_compartir::SinCompartir>,
    /// Con quién se bajaba cada torrent.
    gente: std::sync::Mutex<gente::Gente>,
    huellas: std::sync::Mutex<()>,
    /// Las que esperan a que se busque su archivo, sin ocupar un hilo cada una.
    cola_de_huellas: tokio::sync::Mutex<()>,
    componentes: std::sync::Mutex<Option<GestorComponentes>>,
    /// Las carpetas que se comparten.
    carpetas: carpetas::Carpetas,
    /// Cuántas cosas se están llevando ahora de un sitio a otro.
    mudandose: std::sync::atomic::AtomicUsize,
    emisor: Emisor,
    a_fondo: a_fondo::AFondo,
    marcados: a_medias::Marcados,
    carpeta_vigilada: std::sync::Mutex<Option<PathBuf>>,
    tarea_vigilada: std::sync::Mutex<Option<tokio::task::JoinHandle<()>>>,
    /// A quién se avisa de lo que pasa sin que lo haya pedido la interfaz.
    al_haber_algo_nuevo: std::sync::OnceLock<Box<dyn Fn() + Send + Sync>>,
    /// Que bajar a tope no deje sin línea a los demás.
    linea: crate::linea::Linea,
    /// Lo ya añadido desde una carpeta que no ha dejado apuntar la marca.
    sin_marca: std::sync::Mutex<HashSet<PathBuf>>,
    /// Qué se ha intentado con lo que hay en la carpeta vigilada.
    recogidos: std::sync::Mutex<vigilancia::Recogidos>,
    /// Dónde lanzar tareas cuando llama la interfaz, que no está dentro del motor asíncrono.
    ejecutor: std::sync::OnceLock<tokio::runtime::Handle>,
}

/// Sin haber podido abrir los datos no hay carpeta donde dejar nada, sea del motor que sea.
pub(crate) const SIN_CARPETAS: &str =
    "ahora no se puede descargar nada: los datos de Undaload no están abiertos";

/// Gestor de motores de descarga con persistencia SQLite.
#[derive(Clone)]
pub struct EngineManager {
    inner: Arc<InternoManager>,
    /// Lo que se añada con este queda en pausa.
    en_pausa: bool,
    /// Lo que se mire o se añada con este puede ir sin cifrar.
    en_claro: bool,
    /// Lo que se mire o se añada con este va por Tor, aunque no esté puesta la búsqueda privada: ver [`crate::por_tor`].
    por_tor: bool,
    /// La persona ha dicho que esto vaya por su conexión, aunque lo esté.
    por_la_normal: bool,
}

impl EngineManager {
    /// Si el motor puede usar DHT con la red y los límites actuales.
    #[must_use]
    pub fn dht_activada(&self) -> bool {
        let red = self
            .inner
            .rqbit_red
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        !red.solo_rastreadores
            && (!crate::rqbit::solo_en_este_mac()
                || red.interfaz.is_some()
                || std::env::var_os("UNDALOAD_CON_DHT").is_some())
    }

    /// Gestor sin ningún motor; se configuran con los `con_*`.
    pub fn nueva(store: Store) -> Self {
        let cola = std::sync::Mutex::new(ColaEstado::guardada(&store));
        let por_turnos = std::sync::Mutex::new(por_turnos::PorTurnos::guardados(&store));
        let sin_sitio = std::sync::Mutex::new(store.los_que_esperan_sitio().unwrap_or_default());
        Self {
            en_pausa: false,
            en_claro: false,
            por_tor: false,
            por_la_normal: false,
            inner: Arc::new(InternoManager {
                store,
                rqbit_carpeta: carpeta::General::default(),
                rqbit_sesion: None,
                rqbit_red: std::sync::Mutex::new(OpcionesRed::default()),
                por_app: std::sync::Mutex::default(),
                bloqueo: std::sync::Mutex::new(blocklist::Bloqueo::default()),
                bloqueo_turno: tokio::sync::Mutex::new(()),
                control_vel: std::sync::Mutex::new(ControlVelocidad::default()),
                linea: crate::linea::Linea::default(),
                limite_ratio_val: std::sync::Mutex::new(None),
                limite_tiempo_val: std::sync::Mutex::new(None),
                rastreadores_publicos: std::sync::Mutex::new(false),
                publicos_intento: std::sync::Mutex::new(None),
                busquedas: std::sync::Mutex::default(),
                callados: std::sync::Mutex::default(),
                contados: std::sync::Mutex::default(),
                cierre: undaload_sources::cierre::Cierre::default(),
                pausados_por_ratio: tokio::sync::Mutex::new(HashSet::new()),
                por_turnos,
                sin_sitio,
                medir_sitio: crate::salud::espacio_libre_bytes,
                cola,
                rqbit_cache: tokio::sync::RwLock::new(None),
                rqbit_init: tokio::sync::Mutex::new(()),
                corte_de_red: std::sync::Mutex::default(),
                invisible: invisible::Invisible::default(),
                amule_propio_carpeta: None,
                amule_propio: tokio::sync::Mutex::new(None),
                amule_cliente: tokio::sync::Mutex::new(None),
                amule_mapeo: tokio::sync::Mutex::new(None),
                apuntes_router: Apuntes::default(),
                amule_backoff: std::sync::Mutex::new(BackoffAmuled::default()),
                ed2k_dudoso: std::sync::atomic::AtomicBool::new(false),
                puerto_mudado: std::sync::Mutex::default(),
                ed2k_espera: std::sync::atomic::AtomicBool::new(false),
                ed2k_turno: tokio::sync::Mutex::new(()),
                ed2k_vigia: std::sync::Mutex::default(),
                estado_ed2k: estado_ed2k::Canal::default(),
                ed2k_tor: std::sync::OnceLock::new(),
                ed2k_antesala: crate::ed2k::por_tor::Antesala::default(),
                ed2k_de_hoy: tokio::sync::Mutex::default(),
                casa: direccion::Casa::default(),
                espera: std::sync::Mutex::default(),
                estreno: estreno::Estreno::default(),
                servidores: servidores::Abiertos::default(),
                ed2k_carpetas: tokio::sync::Mutex::new(()),
                recogiendo: std::sync::atomic::AtomicBool::new(false),
                de_ed2k: std::sync::Mutex::default(),
                reparacion: tokio::sync::Mutex::new(()),
                cambio: tokio::sync::Mutex::new(()),
                obra: tokio::sync::Mutex::new(()),
                cerrando: std::sync::atomic::AtomicBool::new(false),
                rescate_fallido: std::sync::Mutex::default(),
                rescatada: std::sync::Mutex::default(),
                directas_carpeta: std::sync::Mutex::new(None),
                directas: std::sync::Mutex::new(None),
                videos: std::sync::Mutex::new(None),
                cuarentenados: tokio::sync::Mutex::new(HashSet::new()),
                admitidas: std::sync::Mutex::default(),
                volviendo: std::sync::Mutex::default(),
                altas_ed2k: tokio::sync::Mutex::default(),
                suyos_mirados: std::sync::Mutex::default(),
                busquedas_ed2k: std::sync::Mutex::default(),
                faltas: std::sync::Mutex::default(),
                sin_compartir: std::sync::Mutex::default(),
                gente: std::sync::Mutex::default(),
                huellas: std::sync::Mutex::new(()),
                cola_de_huellas: tokio::sync::Mutex::new(()),
                componentes: std::sync::Mutex::new(None),
                carpetas: carpetas::Carpetas::default(),
                mudandose: std::sync::atomic::AtomicUsize::new(0),
                emisor: Emisor::default(),
                a_fondo: a_fondo::AFondo::default(),
                marcados: a_medias::Marcados::default(),
                carpeta_vigilada: std::sync::Mutex::new(None),
                tarea_vigilada: std::sync::Mutex::new(None),
                al_haber_algo_nuevo: std::sync::OnceLock::new(),
                sin_marca: std::sync::Mutex::default(),
                recogidos: std::sync::Mutex::default(),
                ejecutor: std::sync::OnceLock::new(),
            }),
        }
    }

    /// El mismo gestor, con el que lo que se añade queda en pausa hasta que se siga.
    #[must_use]
    pub fn en_pausa(&self, si: bool) -> Self {
        Self {
            en_pausa: si,
            ..self.clone()
        }
    }

    /// El mismo gestor, con el que lo que se mira y se añade de una web puede ir sin cifrar: la persona lo ha
    /// aceptado para eso.
    #[must_use]
    pub fn en_claro(&self, si: bool) -> Self {
        Self {
            en_claro: si,
            ..self.clone()
        }
    }

    /// El mismo gestor, con el que lo que se mira y se añade de una web va por Tor.
    #[must_use]
    pub fn por_tor(&self, si: bool) -> Self {
        Self {
            por_tor: si,
            ..self.clone()
        }
    }

    /// Lo que se cierra al encender la búsqueda privada. Quien la enciende lo cierra, y mientras esté cerrado toda web y
    /// todo vídeo que se pida nace por Tor, venga de donde venga. Lo que ya estaba sigue por donde nació.
    #[must_use]
    pub fn cierre(&self) -> undaload_sources::cierre::Cierre {
        self.inner.cierre.clone()
    }

    /// El mismo gestor, con el que lo que se mira y se añade de una web va por la conexión de la persona aunque esté puesta
    /// la búsqueda privada: lo ha dicho ella.
    #[must_use]
    pub fn por_la_normal(&self, si: bool) -> Self {
        Self {
            por_la_normal: si,
            ..self.clone()
        }
    }

    /// ¿Va por Tor lo que se pida con este?
    #[must_use]
    pub fn va_por_tor(&self) -> bool {
        !self.por_la_normal && (self.por_tor || self.inner.cierre.cerrada())
    }

    /// La persona prefiere que esa siga por su conexión. Lo bajado se queda.
    ///
    /// # Errors
    /// Si no se puede guardar.
    pub fn bajar_por_la_normal(&self, id: &str) -> Result<()> {
        if let Some(directas) = self.directas_instancia() {
            directas.pasar_a_la_normal(id)?;
        }
        if let Some(videos) = self.videos_instancia() {
            videos.pasar_a_la_normal(id)?;
        }
        Ok(())
    }

    /// ¿Nació esa descarga por Tor?
    #[must_use]
    pub fn nacio_por_tor(&self, id: &str) -> bool {
        self.directas_instancia()
            .is_some_and(|d| d.nacio_por_tor(id))
            || self.videos_instancia().is_some_and(|v| v.nacio_por_tor(id))
    }

    /// Las que nacieron así y no han acabado.
    #[must_use]
    pub fn las_que_van_por_tor(&self) -> HashSet<String> {
        let webs = self.directas_instancia().into_iter();
        let videos = self.videos_instancia().into_iter();
        webs.flat_map(|d| d.las_que_van_por_tor())
            .chain(videos.flat_map(|v| v.las_que_van_por_tor()))
            .collect()
    }

    /// Con qué se sale por Tor, para lo que nace en el navegador con él puesto. Mientras nadie lo encienda no hace nada.
    pub fn con_tor(&self, mut tor: crate::por_tor::Tor) {
        use crate::por_tor::Ahora;
        if let Some(directas) = self.directas_instancia() {
            directas.con_tor(tor.clone());
        }
        if let Some(videos) = self.videos_instancia() {
            videos.con_tor(tor.clone());
        }
        // Se pone una vez, al abrir.
        let _ = self.inner.ed2k_tor.set(tor.clone());
        let Some(ejecutor) = self.ejecutor() else {
            return;
        };
        let suyo = Arc::downgrade(&self.inner);
        ejecutor.spawn(async move {
            let (mut antes, mut por_la_normal) = (tor.ahora(), false);
            while tor.cambia().await.is_some() {
                let ahora = tor.ahora();
                if ahora == antes {
                    continue;
                }
                let vuelve = por_la_normal && ahora == Ahora::PorTor;
                por_la_normal = ahora == Ahora::Normal || por_la_normal && ahora != Ahora::PorTor;
                antes = ahora;
                let Some(inner) = suyo.upgrade() else {
                    return;
                };
                let suyas = inner.directas.lock();
                let suyas = suyas.unwrap_or_else(PoisonError::into_inner).clone();
                if let Some(directas) = suyas {
                    directas.tor_va(ahora, vuelve);
                }
                let suyos = inner.videos.lock();
                let suyos = suyos.unwrap_or_else(PoisonError::into_inner).clone();
                if let Some(videos) = suyos {
                    videos.tor_va(ahora, vuelve);
                }
            }
        });
    }

    /// Dónde lanzar las tareas que pide la interfaz desde su propio hilo.
    #[must_use]
    pub fn con_ejecutor(self, ejecutor: tokio::runtime::Handle) -> Self {
        // Solo cuenta el primero: es el de la app y dura lo que ella.
        let _ = self.inner.ejecutor.set(ejecutor);
        self
    }

    fn ejecutor(&self) -> Option<tokio::runtime::Handle> {
        tokio::runtime::Handle::try_current()
            .ok()
            .or_else(|| self.inner.ejecutor.get().cloned())
    }

    fn editar_interno(&mut self, f: impl FnOnce(&mut InternoManager)) {
        if let Some(m) = Arc::get_mut(&mut self.inner) {
            f(m);
        }
    }

    /// Configura librqbit con la carpeta visible de descargas y, aparte, la de su sesión: las
    /// descargas a medias sobreviven al cierre de la app.
    #[must_use]
    pub fn con_rqbit_persistente(mut self, descargas: &Path, sesion: &Path) -> Self {
        self.editar_interno(|m| {
            m.rqbit_carpeta = Some(descargas.to_path_buf()).into();
            m.rqbit_sesion = Some(sesion.to_path_buf());
        });
        self
    }

    /// Configura las opciones de red de la sesión embebida (puerto, UPnP e interfaz VPN).
    ///
    /// También ata las descargas directas HTTPS a `interfaz` mediante `IP_BOUND_IF`/`IPV6_BOUND_IF`
    /// en macOS (`reqwest::ClientBuilder::interface`).
    #[must_use]
    pub fn con_opciones_red(self, opciones: OpcionesRed) -> Self {
        self.inner.apuntes_router.vetar(opciones.interfaz.is_some());
        *self
            .inner
            .rqbit_red
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = opciones;
        self.atar_lo_que_no_es_torrent();
        self
    }

    /// Lo que no son torrents sale por aquí, y no por la interfaz de [`Self::con_opciones_red`]: el proxy de la persona.
    #[must_use]
    pub fn con_salida_propia(self, por: Option<String>) -> Self {
        *self
            .inner
            .por_app
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = por.filter(|p| !p.trim().is_empty());
        self.atar_lo_que_no_es_torrent();
        self
    }

    pub(super) fn atar_lo_que_no_es_torrent(&self) {
        let por = self.salida_de_la_app();
        if let Some(dir) = self.directas_instancia() {
            dir.con_interfaz(por.clone());
        }
        if let Some(videos) = self.videos_instancia() {
            videos.con_interfaz(por);
        }
    }

    /// Configura el gestor de descargas directas HTTPS (`Directas`) persistido en `carpeta`.
    #[must_use]
    pub fn con_directas(self, carpeta: &Path) -> Self {
        self.con_directas_motor(carpeta, Directas::nueva(carpeta))
    }

    /// Configura descargas directas con las claves de MEGA en el almacén secreto de la app.
    #[must_use]
    pub fn con_directas_y_almacen_mega(
        self,
        carpeta: &Path,
        almacen: Arc<dyn AlmacenClavesMega>,
    ) -> Self {
        self.con_directas_motor(carpeta, Directas::nueva_con_almacen_mega(carpeta, almacen))
    }

    fn con_directas_motor(self, carpeta: &Path, directas: Directas) -> Self {
        directas.con_interfaz(self.salida_de_la_app());
        directas.con_linea(self.inner.linea.clone());
        *self
            .inner
            .directas_carpeta
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Some(carpeta.to_path_buf());
        *self
            .inner
            .directas
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Some(directas);
        self.repartir_en_los_nuevos();
        self.a_la_vez_en_los_suyos();
        self.recoger_si_es_tarde();
        self
    }

    /// Restaura las claves de MEGA antes de reanudar las descargas pendientes.
    pub fn restaurar_claves_mega(&self) {
        if let Some(directas) = self.directas_instancia() {
            directas.restaurar_claves_mega();
        }
    }

    /// Configura el gestor de vídeos ([`Videos`]) con su estado en `carpeta`. Los programas que
    /// necesita los instala `componentes` al pedir el primer vídeo.
    #[must_use]
    pub fn con_videos(self, carpeta: &Path, componentes: GestorComponentes) -> Self {
        let videos = Videos::nuevo(carpeta, componentes, self.salida_de_la_app());
        videos.con_linea(self.inner.linea.clone());
        *self
            .inner
            .videos
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Some(videos);
        self.repartir_en_los_nuevos();
        self.a_la_vez_en_los_suyos();
        self.recoger_si_es_tarde();
        self
    }

    /// Gestor de vídeos, si está configurado: para leer fichas y listas y saber en qué fase va cada
    /// descarga. Añadir, pausar, retomar y quitar se hace desde aquí, que además lo registra.
    #[must_use]
    pub fn videos(&self) -> Option<Videos> {
        self.videos_instancia()
    }

    pub(crate) fn directas_instancia(&self) -> Option<Directas> {
        let directas = self
            .inner
            .directas
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()?;
        Some(directas.en_claro(self.en_claro).por_tor(self.va_por_tor()))
    }

    fn videos_instancia(&self) -> Option<Videos> {
        let videos = self
            .inner
            .videos
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()?;
        Some(videos.por_tor(self.va_por_tor()))
    }

    fn videos_configurados(&self) -> Result<Videos> {
        self.videos_instancia().ok_or_else(|| SIN_CARPETAS.into())
    }

    /// Por dónde sale lo que no son torrents. Nada es por cualquier sitio.
    #[must_use]
    pub fn salida_de_la_app(&self) -> Option<String> {
        let suya = self
            .inner
            .por_app
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        suya.or_else(|| self.interfaz_vpn())
    }

    /// La única interfaz por la que salen los torrents, si la persona ha elegido una; o
    /// [`RED_POR_ELEGIR`](crate::rqbit::RED_POR_ELEGIR).
    #[must_use]
    pub fn interfaz_vpn(&self) -> Option<String> {
        self.inner
            .rqbit_red
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .interfaz
            .clone()
    }

    /// Conecta el gestor único de componentes para incluirlos en [`salud`](Self::salud) y
    /// [`reparar`](Self::reparar).
    #[must_use]
    pub fn con_componentes(self, gestor: GestorComponentes) -> Self {
        *self
            .inner
            .componentes
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Some(gestor);
        self
    }

    /// Almacén de persistencia (descargas, veredictos y estadísticas).
    #[must_use]
    pub fn store(&self) -> &Store {
        &self.inner.store
    }
}
