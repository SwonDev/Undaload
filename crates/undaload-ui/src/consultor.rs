//! Consulta de las fuentes: cada una se pide por separado y sus resultados se muestran en cuanto
//! llegan. Aquí viven las rutas y los formatos de las fuentes propias de la app, el orden de los
//! resultados y la resolución del enlace de descarga.

mod de_github;
pub mod escrito;
pub(crate) mod indices;
mod por_dentro;
mod versiones;
#[cfg(test)]
mod vigilancia;

use indices::Crudo;
use std::borrow::Cow;
use std::cell::RefCell;
use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use undaload_brain::assistant::SearchPlan;
use undaload_engines::amule::ResultadoEd2k;
use undaload_engines::directa::Origen;
use undaload_engines::ed2k::{Aviso, Tipo};
use undaload_engines::fallos::Diciendo as _;
use undaload_engines::formatos::{self, Familia};
use undaload_engines::salida::Salida;
use undaload_sources::abierto::{self, Proyecto, Version};
use undaload_sources::adaptadores::{self, abiertas, polyhaven, sistemas};
use undaload_sources::android;
use undaload_sources::category::Category;
use undaload_sources::cierre::Cierre;
use undaload_sources::cuentas::{Cuentas, Sitio};
use undaload_sources::dedupe;
use undaload_sources::errata::{self, Correccion};
use undaload_sources::frases;
use undaload_sources::hash::InfoHash;
use undaload_sources::hit::SearchHit;
use undaload_sources::homebrew;
use undaload_sources::huggingface;
use undaload_sources::idioma::{self, Idioma};
use undaload_sources::juego::{Juego, Permiso};
use undaload_sources::magnet::parse_magnet;
pub use undaload_sources::net::client::Obtenido;
use undaload_sources::net::{PorTurno, TransportError, Turnos, con_la_pregunta};
use undaload_sources::obra;
use undaload_sources::programa;
use undaload_sources::propio::EnSuPagina;
use undaload_sources::rank::{self, Cobertura};
use undaload_sources::red_privada::{ConAviso, EstadoTor, RedPrivada, Relevo, Via};
use undaload_sources::source::SourceKind;
use undaload_sources::texto::{bien_leido, desescapar};
use undaload_sources::torznab::{self, TorznabConfig};
use undaload_sources::variantes;
use undaload_sources::veto::{self, Donde};

use crate::aqui::{self, Criterio};
use crate::atado::Atado;
use crate::embudo::{Libro, Llegada, Lote, Paso, Siguiente};
use crate::gusto::Gusto;
use crate::hasta_lo_privado::HastaLoPrivado;
use crate::state::{Archivo, Orden, Resultado, clave_ed2k};

/// El catálogo de un repositorio de Android y cuándo se bajó.
type Catalogo = Option<(SystemTime, Arc<Vec<android::Aplicacion>>)>;
type CatalogoCasks = Option<(SystemTime, Arc<Vec<undaload_sources::homebrew_casks::Cask>>)>;
type CajonCrudo = Arc<tokio::sync::Mutex<Option<(SystemTime, Arc<Vec<u8>>)>>>;
/// Uno para cada catálogo: mientras baja uno se busca en los demás.
type CatalogosCrudos = Arc<std::sync::Mutex<HashMap<&'static str, CajonCrudo>>>;

/// Lo viejo que puede ser un catálogo para buscar en él mientras llega el del día: así la primera búsqueda de cada día no
/// espera a que bajen veinte megas.
const DE_MIENTRAS: Duration = Duration::from_secs(60 * 24 * 60 * 60);
/// Lo que puede tardar una fuente sin tener que explicar por qué.
const SE_NOTA: Duration = Duration::from_millis(400);
/// Lo que dura el catálogo de un repositorio de Android antes de volver a pedirlo.
const VIDA_DEL_INDICE: Duration = Duration::from_secs(24 * 60 * 60);
/// Gutenberg renueva el suyo los domingos.
const VIDA_DEL_CATALOGO_DE_GUTENBERG: Duration = Duration::from_secs(7 * 24 * 60 * 60);
/// Si no ha podido llegar, cuánto se tarda en pedirlo otra vez.
const OTRO_INTENTO_DE_CATALOGO: Duration = Duration::from_secs(10 * 60);
/// Lo que se le da a la descarga de un índice, que pesa decenas de megas.
const PLAZO_INDICE: Duration = Duration::from_secs(300);
/// Tope de espera de una búsqueda completa en una fuente, incluidos sus reintentos y páginas.
const PLAZO_BUSQUEDA_FUENTE: Duration = Duration::from_secs(30);
/// Lo mismo por Tor, donde todo tarda más.
const PLAZO_BUSQUEDA_FUENTE_TOR: Duration = Duration::from_secs(75);
/// Lo que se espera a saber si lo escrito lleva una errata.
const PLAZO_ERRATA: Duration = Duration::from_secs(15);

/// Lo que se espera a Wikidata por el otro nombre de una película: no retrasa la búsqueda más.
const PLAZO_NOMBRES: Duration = Duration::from_secs(4);

/// Fuentes que la app sabe consultar, en el orden en que se enseñan.
pub const FUENTES: [SourceKind; 53] = [
    SourceKind::InternetArchive,
    SourceKind::AcademicTorrents,
    SourceKind::LinuxTracker,
    SourceKind::Gutenberg,
    SourceKind::FreeProgrammingBooks,
    SourceKind::FreeTechBooks,
    SourceKind::OpenStax,
    SourceKind::OpenLibrary,
    SourceKind::LibriVox,
    SourceKind::WikimediaCommons,
    SourceKind::Openface,
    SourceKind::GitHub,
    SourceKind::GitLab,
    SourceKind::PeerTube,
    SourceKind::Wikisource,
    SourceKind::Zenodo,
    SourceKind::DatosGob,
    SourceKind::OpenAlex,
    SourceKind::Nasa,
    SourceKind::HuggingFace,
    SourceKind::Homebrew,
    SourceKind::HomebrewCasks,
    SourceKind::Sistemas,
    SourceKind::Kiwix,
    SourceKind::Civitai,
    SourceKind::WorldBank,
    SourceKind::PepperCarrot,
    SourceKind::HomebrewHub,
    SourceKind::MsxDev,
    SourceKind::Mame,
    SourceKind::Aventuras,
    SourceKind::ItchIo,
    SourceKind::OpenGameArt,
    SourceKind::LoopLoop,
    SourceKind::Tiendas,
    SourceKind::AmbientCg,
    SourceKind::PolyHaven,
    SourceKind::Smithsonian,
    SourceKind::Fdroid,
    SourceKind::IzzyOnDroid,
    SourceKind::Modrinth,
    SourceKind::OpenAire,
    SourceKind::Mutopia,
    SourceKind::Gallica,
    SourceKind::EuropePmc,
    SourceKind::Met,
    SourceKind::Kenney,
    SourceKind::Imslp,
    SourceKind::MitOcw,
    SourceKind::Incompetech,
    SourceKind::GoogleFonts,
    SourceKind::Openclipart,
    SourceKind::Geofabrik,
];

textos! { /// Fuentes conocidas que hoy no se pueden consultar, con el motivo.
pub const NO_DISPONIBLES: [(SourceKind, &str); 1] = [(SourceKind::FossTorrents, t!("Su web no contesta")),
]; }

const H265: &[&str] = &["x265", "h265", "h.265", "hevc"];
const H264: &[&str] = &["x264", "h264", "h.264", "avc"];

/// Cómo llaman los títulos a lo mismo.
const NOMBRES_DE_FORMATO: [&[&str]; 3] = [H265, H264, &["web-dl", "webdl", "web dl"]];

/// Los formatos que se excluyen entre sí: quien dice uno de una clase no es de los otros.
const CLASES_DE_FORMATO: [&[&[&str]]; 2] = [
    &[H265, H264, &["xvid", "divx"], &["av1"]],
    &[
        &["bluray", "blu-ray", "bdrip", "brrip", "remux"],
        &["web-dl", "webdl", "web dl", "webrip"],
        &["hdtv"],
        &["dvdrip", "dvd5", "dvd9"],
    ],
];

/// Las líneas de resolución que dice un título.
fn resolucion_dicha(titulo: &str) -> Option<u32> {
    if titulo.contains("4k") || titulo.contains("uhd") {
        return Some(2160);
    }
    [2160, 1440, 1080, 720, 576, 480]
        .into_iter()
        .find(|lineas| titulo.contains(&format!("{lineas}p")))
}

/// Condiciones que se piden al asistente y no caben en el texto de búsqueda.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Filtros {
    /// Idioma pedido (`es`, `en`…).
    pub idioma: Option<String>,
    /// Líneas de resolución pedidas.
    pub resolucion: Option<u32>,
    /// Tamaño máximo en bytes.
    pub max_bytes: Option<u64>,
    /// Origen y códec pedidos («bluray», «x265»).
    pub formato: Vec<String>,
    /// Cuánta gente tiene que compartirlo.
    pub min_gente: Option<u64>,
    /// En qué acaba su nombre («epub»).
    pub extension: Option<String>,
    /// Cuánto dura, en segundos, como poco y como mucho.
    pub min_segundos: Option<u64>,
    pub max_segundos: Option<u64>,
    /// Publicado después de esta hora UNIX.
    pub desde: Option<i64>,
    /// Enseñar también lo que no dice cumplirlas.
    pub relajados: bool,
    /// De qué clase se ha escrito que se quiere: «audiolibro», «partitura». Ordena, y no quita nada.
    pub clase: Option<escrito::Escrita>,
}

impl Filtros {
    /// Condiciones del plan del asistente.
    pub fn de_plan(plan: &SearchPlan) -> Self {
        Self {
            idioma: plan.language.clone(),
            resolucion: plan.quality.as_ref().and_then(|q| q.resolution),
            max_bytes: plan
                .max_size_gb
                .filter(|gb| gb.is_finite() && *gb > 0.0)
                .map(|gb| (gb * 1e9) as u64),
            formato: plan
                .quality
                .iter()
                .flat_map(|q| [q.source.clone(), q.codec.clone()])
                .flatten()
                .collect(),
            ..Self::default()
        }
    }

    /// Pone las que falten de las que se han dicho.
    pub fn completar(&mut self, dichas: &Self) {
        self.idioma = self.idioma.take().or_else(|| dichas.idioma.clone());
        self.resolucion = self.resolucion.or(dichas.resolucion);
        self.max_bytes = self.max_bytes.or(dichas.max_bytes);
        self.extension = self.extension.take().or_else(|| dichas.extension.clone());
    }

    /// ¿Dice este resultado que cumple todo lo pedido? Lo que no lo dice, no cumple.
    pub fn cumple(&self, r: &Resultado) -> bool {
        // El idioma, la resolución y el tamaño son de películas, no de un proyecto.
        if r.proyecto.is_some() || self.no_piden_nada() {
            return true;
        }
        let titulo = r.hit.title.to_lowercase();
        let idioma = self.idioma.as_deref().is_none_or(|i| {
            en_idioma(&titulo, i)
                || lo_declara(r, i)
                || i == "es" && r.hit.idioma.incluye_espanol()
                || i == "zh" && libro_en_chino(r)
        });
        let resolucion = self.resolucion.is_none_or(|lineas| {
            titulo.contains(&format!("{lineas}p"))
                || lineas == 2160 && (titulo.contains("4k") || titulo.contains("uhd"))
        });
        let tamano = self
            .max_bytes
            .is_none_or(|max| r.hit.size.is_some_and(|bytes| bytes <= max));
        let formato = self.formato.iter().all(|pedido| {
            match NOMBRES_DE_FORMATO
                .iter()
                .find(|n| n.contains(&pedido.as_str()))
            {
                Some(nombres) => nombres.iter().any(|n| titulo.contains(n)),
                None => titulo.contains(pedido),
            }
        });
        idioma && resolucion && tamano && formato && self.lo_escrito(r) == Some(true)
    }

    /// Si cumple lo que solo se pide escribiéndolo: gente, extensión, duración y fecha. Nada si no lo dice todo
    /// y lo que dice cumple.
    fn lo_escrito(&self, r: &Resultado) -> Option<bool> {
        let hit = &r.hit;
        // Lo que se baja de una web no depende de que alguien lo comparta.
        let de_una_web = hit.descarga_directa.is_some() || hit.source.es_plataforma();
        let gente = self.min_gente.map(|min| {
            if de_una_web {
                Some(true)
            } else {
                hit.seeders.map(|n| n >= min)
            }
        });
        let extension = self.extension.as_deref().map(|pedida| {
            let titulo = hit.title.to_lowercase();
            let nombrada = titulo
                .split(|c: char| !c.is_alphanumeric())
                .any(|palabra| palabra == pedida);
            if nombrada {
                return Some(true);
            }
            acaba_en(r).map(|e| e == pedida)
        });
        let dura = hit.video.as_ref().and_then(|v| v.segundos).map(u64::from);
        let min = self.min_segundos.map(|min| dura.map(|d| d >= min));
        let max = self.max_segundos.map(|max| dura.map(|d| d <= max));
        let fecha = self
            .desde
            .map(|desde| hit.added.map(|cuando| cuando >= desde));
        let pedidas = [gente, extension, min, max, fecha];
        if pedidas.iter().flatten().any(|c| *c == Some(false)) {
            return Some(false);
        }
        (!pedidas.iter().flatten().any(Option::is_none)).then_some(true)
    }

    fn no_piden_nada(&self) -> bool {
        self.idioma.is_none()
            && self.resolucion.is_none()
            && self.max_bytes.is_none()
            && self.formato.is_empty()
            && self.min_gente.is_none()
            && self.extension.is_none()
            && self.min_segundos.is_none()
            && self.max_segundos.is_none()
            && self.desde.is_none()
    }

    /// ¿Dice que es otra cosa: otro idioma, otra resolución, otro formato, más tamaño? Callarse no es
    /// incumplir.
    pub fn incumple(&self, r: &Resultado) -> bool {
        if r.proyecto.is_some() || self.cumple(r) {
            return false;
        }
        let titulo = r.hit.title.to_lowercase();
        let idioma = self.idioma.as_deref().is_some_and(|i| {
            let el_suyo = en_idioma(&titulo, i)
                || lo_declara(r, i)
                || r.hit.idioma == Idioma::Multi
                || i == "es" && r.hit.idioma.incluye_espanol()
                || i == "en" && r.hit.idioma == Idioma::Ingles;
            !el_suyo && r.hit.idioma != Idioma::NoDice
        });
        let resolucion = self
            .resolucion
            .is_some_and(|pedida| resolucion_dicha(&titulo).is_some_and(|suya| suya != pedida));
        let tamano = self
            .max_bytes
            .is_some_and(|max| r.hit.size.is_some_and(|bytes| bytes > max));
        let formato = self.formato.iter().any(|pedido| {
            CLASES_DE_FORMATO.iter().any(|clase| {
                let es = |nombres: &[&str]| nombres.iter().any(|n| titulo.contains(n));
                clase.iter().any(|n| n.contains(&pedido.as_str()))
                    && !clase.iter().any(|n| n.contains(&pedido.as_str()) && es(n))
                    && clase.iter().any(|n| es(n))
            })
        });
        idioma || resolucion || tamano || formato || self.lo_escrito(r) == Some(false)
    }

    /// Resumen legible («en español · 1080p · hasta 8 GB»), vacío si no hay condiciones.
    pub fn resumen(&self) -> String {
        let mut partes = Vec::new();
        if let Some(idioma) = &self.idioma {
            partes.push(en_que_idioma(idioma));
        }
        if let Some(lineas) = self.resolucion {
            partes.push(format!("{lineas}p"));
        }
        partes.extend(self.formato.iter().cloned());
        if let Some(bytes) = self.max_bytes {
            partes.push(tf!("hasta {}", crate::formato::tamano(bytes)));
        }
        partes.extend(
            self.extension
                .as_ref()
                .map(|suya| tf!("en formato {}", suya.to_uppercase())),
        );
        if let Some(gente) = self.min_gente {
            partes.push(tf!("{gente} personas o más"));
        }
        if let Some(s) = self.min_segundos {
            partes.push(tf!("{} o más", crate::formato::duracion(s)));
        }
        if let Some(s) = self.max_segundos {
            partes.push(tf!("{} como mucho", crate::formato::duracion(s)));
        }
        if self.desde.is_some() {
            partes.push("reciente".to_owned());
        }
        partes.join(" · ")
    }
}

/// En qué acaba el archivo que se baja, si se sabe.
fn acaba_en(r: &Resultado) -> Option<String> {
    let acaba = |nombre: &str| {
        let nombre = nombre.split(['?', '#']).next().unwrap_or(nombre);
        let ext = Path::new(nombre).extension()?.to_str()?.to_lowercase();
        // «Vol. 2» no acaba en nada.
        (ext.len() <= 11
            && ext.starts_with(|c: char| c.is_ascii_alphanumeric())
            && !ext.contains(' '))
        .then_some(ext)
    };
    // Gutenberg da el EPUB en «…/2000.epub3.images»: detrás del formato dice si lleva los dibujos.
    let de_gutenberg = |url: &str| {
        let archivo = url.split(['?', '#']).next()?.rsplit('/').next()?;
        let mut partes = archivo.split('.').skip(1);
        (r.hit.source == SourceKind::Gutenberg && partes.any(|p| matches!(p, "epub" | "epub3")))
            .then(|| "epub".to_owned())
    };
    let suya = r.hit.descarga_directa.as_deref();
    let suya = suya.and_then(|url| de_gutenberg(url).or_else(|| acaba(url)));
    suya.or_else(|| acaba(&r.hit.title).filter(|e| escrito::es_extension(e)))
}

/// El formato de lo que se baja: en qué acaba o, si no, el que nombra su título.
pub fn formato_de(r: &Resultado) -> Option<String> {
    let suyo = acaba_en(r).filter(|e| escrito::es_extension(e));
    suyo.or_else(|| {
        let titulo = r.hit.title.to_lowercase();
        let nombrado = titulo
            .split(|c: char| !c.is_alphanumeric())
            .find(|palabra| escrito::es_extension(palabra));
        nombrado.map(str::to_owned)
    })
}

/// «En español», para un código de idioma.
pub fn en_que_idioma(idioma: &str) -> String {
    match idioma {
        "es" => t!("en español").to_owned(),
        "en" => t!("en inglés").to_owned(),
        "fr" => t!("en francés").to_owned(),
        "it" => t!("en italiano").to_owned(),
        "de" => t!("en alemán").to_owned(),
        "pt" => t!("en portugués").to_owned(),
        "ja" => t!("en japonés").to_owned(),
        "ru" => t!("en ruso").to_owned(),
        "zh" => t!("en chino").to_owned(),
        "ar" => t!("en árabe").to_owned(),
        otro => tf!("idioma {otro}"),
    }
}

/// Categoría de las fuentes que corresponde a la del asistente; `None` busca en todo.
pub fn categoria_de(categoria: undaload_brain::assistant::Category) -> Option<Category> {
    use undaload_brain::assistant::Category as C;
    match categoria {
        C::Games => Some(Category::Games),
        C::Movies => Some(Category::Movies),
        C::Tv => Some(Category::Tv),
        C::Music => Some(Category::Music),
        C::Anime => Some(Category::Anime),
        C::Adult => Some(Category::Adult),
        C::AiModels => Some(Category::Modelos),
        C::Books => Some(Category::Libros),
        C::Software => Some(Category::Programas),
        C::Other => None,
    }
}

/// Lo que hay con la búsqueda privada encendida y sin Tor: nada sale por la conexión de siempre.
struct SinTor;

#[async_trait::async_trait]
impl undaload_sources::net::HttpTransport for SinTor {
    async fn get(
        &self,
        _: undaload_sources::net::Request,
    ) -> Result<undaload_sources::net::Response, TransportError> {
        Err(TransportError::SinSalida(t!(
            "La búsqueda privada no está disponible"
        )))
    }
}

/// Envoltorio de transporte para respetar pausas de `robots.txt` entre clientes por búsqueda.
struct RitmoEntrePeticiones {
    transporte: Arc<dyn undaload_sources::net::HttpTransport>,
    ultimo: Arc<tokio::sync::Mutex<Option<std::time::Instant>>>,
    intervalo: Duration,
}

struct MarcaTiempo<'a>(&'a mut Option<std::time::Instant>);

impl Drop for MarcaTiempo<'_> {
    fn drop(&mut self) {
        *self.0 = Some(std::time::Instant::now());
    }
}

impl RitmoEntrePeticiones {
    fn nuevo(
        transporte: Arc<dyn undaload_sources::net::HttpTransport>,
        ultimo: Arc<tokio::sync::Mutex<Option<std::time::Instant>>>,
        intervalo: Duration,
    ) -> Self {
        Self {
            transporte,
            ultimo,
            intervalo,
        }
    }

    async fn con_ritmo<T: Send>(&self, tarea: impl std::future::Future<Output = T> + Send) -> T {
        let mut ultimo = self.ultimo.lock().await;
        if let Some(antes) = *ultimo {
            tokio::time::sleep(self.intervalo.saturating_sub(antes.elapsed())).await;
        }
        let marca = MarcaTiempo(&mut ultimo);
        let resultado = tarea.await;
        drop(marca);
        resultado
    }
}

#[async_trait::async_trait]
impl undaload_sources::net::HttpTransport for RitmoEntrePeticiones {
    async fn get(
        &self,
        pregunta: undaload_sources::net::Request,
    ) -> Result<undaload_sources::net::Response, undaload_sources::net::TransportError> {
        self.con_ritmo(self.transporte.get(pregunta)).await
    }

    async fn get_no_redirect(
        &self,
        pregunta: undaload_sources::net::Request,
    ) -> Result<undaload_sources::net::Response, undaload_sources::net::TransportError> {
        self.con_ritmo(self.transporte.get_no_redirect(pregunta))
            .await
    }

    async fn resolver_y_verificar_publico(
        &self,
        host: &str,
        puerto: u16,
    ) -> Result<Option<std::net::SocketAddr>, undaload_sources::net::TransportError> {
        self.transporte
            .resolver_y_verificar_publico(host, puerto)
            .await
    }

    async fn lleva_a_un_bloqueo(&self, host: &str) -> bool {
        self.transporte.lleva_a_un_bloqueo(host).await
    }

    fn pin(&self, host: &str, ip: &str) {
        self.transporte.pin(host, ip);
    }
}

/// Ver [`InfraRed::por_su_conexion`].
pub(crate) struct PorSuConexion {
    suyas: Arc<std::sync::Mutex<HashSet<SourceKind>>>,
    kind: SourceKind,
}

impl Drop for PorSuConexion {
    fn drop(&mut self) {
        let suyas = self.suyas.lock();
        suyas
            .unwrap_or_else(PoisonError::into_inner)
            .remove(&self.kind);
    }
}

/// Capa de red compartida entre las fuentes.
pub struct InfraRed {
    /// A quién se le pregunta de una en una.
    fichas: Arc<Turnos>,
    cache: Arc<undaload_sources::net::Cache>,
    singleflight: Arc<undaload_sources::net::Singleflight>,
    /// Lo que deja hacer cada web de la persona, y cuándo se leyó.
    normas: crate::webs::NormasLeidas,
    /// Cómo va cada fuente que ha añadido, y con qué se entra en ella.
    vivas: crate::webs::Vivas,
    snapshots: Arc<undaload_sources::net::SnapshotStore>,
    salud: Arc<undaload_sources::health::HealthBoard>,
    /// A las que se les está preguntando por la conexión de la persona aunque esté puesta la búsqueda privada: lo ha pedido
    /// ella, de cada una.
    por_su_conexion: Arc<std::sync::Mutex<HashSet<SourceKind>>>,
    tor: Option<RedPrivada>,
    titulos: idioma::CacheTitulos,
    /// El catálogo de cada repositorio de Android, ya comprobado, y cuándo se bajó.
    android: [Arc<tokio::sync::Mutex<Catalogo>>; android::REPOSITORIOS.len()],
    /// Cuáles se están bajando sin tener uno anterior en el que buscar mientras.
    android_bajando: [Arc<AtomicBool>; android::REPOSITORIOS.len()],
    /// Catálogo global de Casks validado y guardado, para buscar sin una petición por término.
    casks: Arc<tokio::sync::Mutex<CatalogoCasks>>,
    /// Dónde se guardan los índices de Android de un día para otro.
    indices: Option<PathBuf>,
    /// Las versiones de GitHub y GitLab que ya se han preguntado.
    versiones: Arc<versiones::Versiones>,
    /// Carpeta de catálogos generales que se refrescan como máximo una vez al día.
    catalogos: Option<PathBuf>,
    /// Bytes crudos de esos índices durante esta sesión.
    catalogos_memoria: CatalogosCrudos,
    /// Mientras se trae el catálogo de Gutenberg, quien lo pida espera. Dentro, solo si no hay dónde guardarlo.
    gutenberg: Arc<tokio::sync::Mutex<Option<Arc<String>>>>,
    /// Las consultas van por Tor o no van.
    privada: Arc<AtomicBool>,
    /// Avisa al dejar de ir por Tor.
    /// Encenderla la persona y apagar Tor la app no pasan a la vez: lo pedido en privado no puede quedarse sin él.
    al_cambiar: Arc<std::sync::Mutex<()>>,
    ya_no_privada: Arc<tokio::sync::Notify>,
    /// Lo ha pedido la persona.
    la_pidio: Arc<AtomicBool>,
    /// Lo que cierra a lo demás al encenderla la persona.
    cierre: Cierre,
    /// Las cuentas que ha conectado la persona, las mismas que usan los motores.
    cuentas: Cuentas,
    /// Una pregunta a la vez y sin prisa a los sitios que se consultan con ellas.
    turno: Arc<tokio::sync::Mutex<Option<std::time::Instant>>>,
    /// `robots.txt` de OpenGameArt pide diez segundos entre consultas, incluso entre búsquedas.
    turno_opengameart: Arc<tokio::sync::Mutex<Option<std::time::Instant>>>,
    /// Por dónde se sale: con una VPN elegida, también se busca por ella y solo por ella.
    salida: Salida,
    /// En las que la persona no quiere buscar.
    apagadas: std::sync::RwLock<HashSet<SourceKind>>,
    /// Qué se hace si Tor no puede con la búsqueda privada puesta. Lo que decide vale para todos.
    relevo: Relevo,
    /// Las webs que corta el operador, para quien busca en Internet, lee una o la abre. Las fuentes no lo usan.
    cortadas: std::sync::OnceLock<crate::corte::Cortadas>,
    /// Quien mira si puede, mientras esté encendida.
    relevando: std::sync::Mutex<Option<tokio::task::AbortHandle>>,
    #[cfg(test)]
    ensayo: Option<Ensayo>,
    /// En una prueba, quien contesta por todas las fuentes.
    #[cfg(test)]
    de_mentira: Option<Arc<dyn undaload_sources::net::HttpTransport>>,
}

/// Una fuente de mentira: dónde está, y qué contesta por el camino normal.
#[cfg(test)]
struct Ensayo {
    base: String,
    normal: Arc<dyn undaload_sources::net::HttpTransport>,
}

impl InfraRed {
    /// Capa con los valores de fábrica.
    pub fn nueva() -> Self {
        Self {
            fichas: if cfg!(test) {
                Arc::default()
            } else {
                Turnos::compartidos()
            },
            cache: Arc::new(undaload_sources::net::Cache::new()),
            singleflight: Arc::new(undaload_sources::net::Singleflight::new()),
            normas: Default::default(),
            vivas: Default::default(),
            snapshots: Arc::new(undaload_sources::net::SnapshotStore::new()),
            salud: Arc::new(undaload_sources::health::HealthBoard::new()),
            por_su_conexion: Arc::default(),
            tor: None,
            titulos: idioma::CacheTitulos::new(),
            android: Default::default(),
            android_bajando: Default::default(),
            versiones: Arc::default(),
            casks: Default::default(),
            indices: None,
            catalogos: None,
            catalogos_memoria: Arc::default(),
            gutenberg: Arc::default(),
            privada: Arc::default(),
            al_cambiar: Arc::default(),
            ya_no_privada: Arc::default(),
            la_pidio: Arc::default(),
            cierre: Cierre::default(),
            cuentas: Cuentas::default(),
            turno: Arc::default(),
            turno_opengameart: Arc::default(),
            salida: Salida::default(),
            apagadas: std::sync::RwLock::default(),
            relevo: Relevo::default(),
            cortadas: std::sync::OnceLock::new(),
            relevando: std::sync::Mutex::default(),
            #[cfg(test)]
            ensayo: None,
            #[cfg(test)]
            de_mentira: None,
        }
    }

    /// Busca por la red que haya elegido la persona, y por ninguna otra. También Tor entra por ella.
    #[must_use]
    pub(crate) fn con_salida(mut self, salida: Salida) -> Self {
        let de_tor = salida.clone();
        // De Internet hace la prueba, y de Tor no hace nadie: enciende y no entra.
        #[cfg(test)]
        let de_tor = if crate::recorridos::dentro() {
            static NINGUNA: std::sync::LazyLock<Salida> = std::sync::LazyLock::new(Salida::cerrada);
            NINGUNA.clone()
        } else {
            de_tor
        };
        self.tor = self.tor.map(|tor| tor.por(de_tor.mirar()));
        self.salida = salida;
        self
    }

    /// Lo que se les pregunte a las fuentes lo contesta `red`, y no sale nada.
    #[cfg(test)]
    pub(crate) fn con_red_de_mentira(
        mut self,
        red: Arc<dyn undaload_sources::net::HttpTransport>,
    ) -> Self {
        self.de_mentira = Some(red);
        self.con_salida(Salida::cerrada())
    }

    /// Para una web de la persona: como a cualquier fuente, pero sin que su mala racha cuente para las demás.
    pub(crate) fn cliente_de_web(&self, servidor: String) -> undaload_sources::net::SourceClient {
        self.cliente_con(
            SourceKind::Propio,
            vec![servidor],
            Arc::new(undaload_sources::health::HealthBoard::new()),
            undaload_sources::net::PacerConfig::default(),
        )
        .with_max_response_bytes(undaload_sources::propio::TOPE)
    }

    /// Lo mismo, para una web que corta el operador: por Tor, sin galletas ni claves. Nada, si ya no se puede ir por ahí.
    pub(crate) fn cliente_rodeando(
        &self,
        servidor: String,
        rodeo: &crate::corte::Rodeo,
        plazo: Duration,
    ) -> Option<undaload_sources::net::SourceClient> {
        let mut suya = self.configuracion(
            SourceKind::Propio,
            vec![servidor],
            Arc::new(undaload_sources::health::HealthBoard::new()),
            undaload_sources::net::PacerConfig::default(),
        );
        suya.transport = rodeo.transporte("lector", plazo)?;
        let cliente = undaload_sources::net::SourceClient::new(suya);
        Some(cliente.with_max_response_bytes(undaload_sources::propio::TOPE))
    }

    /// Para un servidor de la red de la persona, o de su Mac. Ni Tor ni la VPN llegan ahí.
    pub(crate) fn cliente_de_casa(&self, origen: String) -> undaload_sources::net::SourceClient {
        let bases = vec![origen];
        let mut suya = self.configuracion(
            SourceKind::Propio,
            bases,
            Arc::new(undaload_sources::health::HealthBoard::new()),
            undaload_sources::net::PacerConfig {
                interval: Duration::from_millis(50),
                concurrency: 2,
            },
        );
        suya.transport = self.transporte(SourceKind::Propio, true);
        // En un recorrido, de servidor de casa hace uno de verdad de este Mac.
        #[cfg(test)]
        if crate::recorridos::dentro() {
            let plazo = Duration::from_secs(20);
            suya.transport = Arc::new(undaload_sources::net::ReqwestTransport::new(plazo, None));
        }
        undaload_sources::net::SourceClient::new(suya)
            .with_max_response_bytes(undaload_sources::propio::TOPE)
    }

    pub(crate) fn normas(&self) -> &crate::webs::NormasLeidas {
        &self.normas
    }

    pub(crate) fn vivas(&self) -> &crate::webs::Vivas {
        &self.vivas
    }

    /// ¿Van las consultas por Tor?
    pub(crate) fn va_en_privado(&self) -> bool {
        self.privada.load(Ordering::Acquire)
    }

    /// Esa web pide más calma que las demás.
    pub(crate) async fn con_calma(&self, url: &str, pausa: Duration) {
        self.fichas.posponer(url, pausa).await;
    }

    /// Para hablar con algo de fuera de casa sin Tor, y solo mientras la búsqueda privada esté apagada. `tope`, lo más que
    /// se lee.
    pub(crate) fn directa(&self, plazo: Duration, tope: Option<usize>) -> HastaLoPrivado {
        let mut red = Atado::nuevo(&self.salida, plazo);
        if let Some(tope) = tope {
            red = red.con_tope(tope);
        }
        self.hasta_lo_privado(Arc::new(red))
    }

    fn hasta_lo_privado(
        &self,
        red: Arc<dyn undaload_sources::net::HttpTransport>,
    ) -> HastaLoPrivado {
        HastaLoPrivado::nuevo(red, self.cierre.clone())
    }

    /// Con lo que cierra también lo de los motores.
    #[must_use]
    pub(crate) fn con_cierre(mut self, cierre: Cierre) -> Self {
        self.cierre = cierre;
        self
    }

    /// Con las cuentas de la persona.
    #[must_use]
    pub fn con_cuentas(mut self, cuentas: Cuentas) -> Self {
        self.cuentas = cuentas;
        self
    }

    /// Esas cuentas.
    pub(crate) fn cuentas(&self) -> Cuentas {
        self.cuentas.clone()
    }

    /// Lo que se espera a una fuente, según por dónde se le pregunte.
    fn plazo_de_una_fuente(&self) -> Duration {
        if self.privada.load(Ordering::Acquire) {
            PLAZO_BUSQUEDA_FUENTE_TOR
        } else {
            PLAZO_BUSQUEDA_FUENTE
        }
    }

    /// Guarda en `carpeta` los índices de fuentes, para no bajarlos en cada búsqueda.
    #[must_use]
    pub fn con_indices(mut self, carpeta: PathBuf) -> Self {
        self.catalogos = carpeta.parent().map(|padre| padre.join("catalogos"));
        if let Some(catalogos) = &self.catalogos {
            let archivo = catalogos.join("versiones-de-github.json");
            self.versiones = Arc::new(versiones::Versiones::en(archivo));
        }
        self.indices = Some(carpeta);
        self
    }

    pub(crate) fn versiones(&self) -> &versiones::Versiones {
        &self.versiones
    }

    /// Índice completo guardado en disco y memoria, con una comprobación diaria por catálogo.
    pub(crate) async fn catalogo_crudo(
        &self,
        cual: &'static Crudo,
    ) -> Result<Arc<Vec<u8>>, String> {
        let kind = cual.kind;
        let cajon = {
            let mut todos = self
                .catalogos_memoria
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            todos.entry(cual.clave).or_default().clone()
        };
        let mut memoria = cajon.lock().await;
        if let Some((comprobado, cuerpo)) = memoria.as_ref()
            && comprobado
                .elapsed()
                .is_ok_and(|pasado| pasado < VIDA_DEL_INDICE)
        {
            return Ok(cuerpo.clone());
        }
        let cuerpo_path = self.archivo_crudo(cual);
        let intento_path = cuerpo_path
            .as_ref()
            .map(|p| p.with_file_name("ultima-comprobacion"));
        let vale_de_mientras = cuerpo_path.as_deref().is_some_and(sirve_de_mientras);
        let path_local = cuerpo_path.clone();
        let local = tokio::task::spawn_blocking(move || {
            let cuerpo = std::fs::read(path_local?).ok()?;
            (!cuerpo.is_empty() && std::str::from_utf8(&cuerpo).is_ok()).then(|| Arc::new(cuerpo))
        })
        .await
        .ok()
        .flatten();
        if mirado_hace_poco(&[&intento_path, &cuerpo_path], local.is_some()) {
            if let Some(cuerpo) = local {
                *memoria = Some((SystemTime::now(), cuerpo.clone()));
                return Ok(cuerpo);
            }
            return Err(if cuerpo_path.is_some_and(|p| p.exists()) {
                tf!("La lista de {} que hay en este Mac no vale", kind.label())
            } else {
                CAIDA.to_owned()
            });
        }
        if let Some(path) = intento_path.as_ref()
            && let Err(e) = undaload_engines::guardado::guardar(path, b"refresco intentado")
        {
            // Con el disco lleno se busca igual: hoy basta con lo que queda en memoria.
            undaload_sistema::diario::anotar("fuentes", e);
        }
        let bajar = bajar_crudo(
            kind,
            self.cliente_crudo(cual),
            cual.ruta.to_owned(),
            cuerpo_path,
        );
        // El de ayer sirve ya; el de hoy, desde la búsqueda siguiente.
        if let Some(local) = local.clone().filter(|_| vale_de_mientras) {
            *memoria = Some((SystemTime::now(), local.clone()));
            let cajon = cajon.clone();
            tokio::spawn(async move {
                match bajar.await {
                    Ok(cuerpo) => *cajon.lock().await = Some((SystemTime::now(), cuerpo)),
                    Err(motivo) => undaload_sistema::diario::anotar("fuentes", motivo),
                }
            });
            return Ok(local);
        }
        // Uno viejo es mejor que ninguno.
        let cuerpo = bajar.await.or_else(|motivo| local.ok_or(motivo))?;
        *memoria = Some((SystemTime::now(), cuerpo.clone()));
        Ok(cuerpo)
    }

    /// Suelta lo que se guardó para buscar y ya no hace falta: las respuestas caducadas y los catálogos que están en el
    /// disco, que se vuelven a leer en un momento. Lo que vale para no volver a bajar lo mismo se queda, apretado.
    pub(crate) fn soltar_lo_de_buscar(&self) {
        self.cache.soltar_lo_caducado(std::time::Instant::now());
        self.fichas.soltar_lo_caducado();
        self.snapshots.apretar();
        if self.catalogos.is_some() {
            self.catalogos_memoria
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .clear();
        }
    }

    fn archivo_crudo(&self, cual: &Crudo) -> Option<PathBuf> {
        let catalogos = self.catalogos.as_ref()?;
        Some(catalogos.join(cual.clave).join("catalogo"))
    }

    fn cliente_crudo(&self, cual: &Crudo) -> undaload_sources::net::SourceClient {
        undaload_sources::net::SourceClient::new(
            undaload_sources::net::client::SourceClientConfig {
                ..self.configuracion(
                    cual.kind,
                    vec![cual.base.to_owned()],
                    self.salud.clone(),
                    undaload_sources::net::PacerConfig::default(),
                )
            },
        )
        .with_max_response_bytes(cual.tope)
        .sin_guardar()
    }

    /// Uno de los que tardan en bajar: se le espera lo que haga falta.
    fn cliente_de_indice(
        &self,
        kind: SourceKind,
        bases: Vec<String>,
        tope: usize,
    ) -> undaload_sources::net::SourceClient {
        undaload_sources::net::SourceClient::new(
            undaload_sources::net::client::SourceClientConfig {
                transport: self.transporte_con_plazo(kind, false, PLAZO_INDICE),
                ..self.configuracion(
                    kind,
                    bases,
                    self.salud.clone(),
                    undaload_sources::net::PacerConfig::default(),
                )
            },
        )
        .with_max_response_bytes(tope)
        // Va al disco. En la memoria se quedaban, hasta tres veces, los veinte megas de Homebrew.
        .sin_guardar()
    }

    fn cliente_de_los_casks(&self) -> undaload_sources::net::SourceClient {
        self.cliente_de_indice(
            SourceKind::HomebrewCasks,
            vec!["https://formulae.brew.sh".to_owned()],
            32 * 1024 * 1024,
        )
    }

    fn cliente_de_android(
        &self,
        repositorio: &android::Repositorio,
    ) -> undaload_sources::net::SourceClient {
        self.cliente_de_indice(
            repositorio.fuente,
            vec![repositorio.base.to_owned()],
            android::TOPE_INDICE,
        )
    }

    fn cliente_de_gutenberg(&self) -> undaload_sources::net::SourceClient {
        self.cliente_de_indice(SourceKind::Gutenberg, Vec::new(), 32 * 1024 * 1024)
    }

    /// Trae el catálogo de Homebrew si hace falta, sin prisa: cortarlo a medias lo dejaría un día sin él.
    pub(crate) async fn tener_los_casks(self: &Arc<Self>) {
        let suya = self.clone();
        // En su tarea: aunque a quien lo pide se le acabe el tiempo, acaba de llegar.
        let _ = tokio::spawn(async move { suya.catalogo_casks().await.map(drop) }).await;
    }

    /// Lo que hay en el catálogo de Homebrew, si ya se tiene, con lo que diga `vale` de cada uno.
    pub(crate) fn casks_de<T>(&self, vale: impl Fn(&Proyecto) -> Option<T>) -> Vec<(T, Proyecto)> {
        let Ok(memoria) = self.casks.try_lock() else {
            return Vec::new();
        };
        let todos = memoria.iter().flat_map(|(_, c)| c.iter());
        todos
            .filter_map(|c| Some((vale(&c.proyecto)?, c.proyecto.clone())))
            .collect()
    }

    /// El programa que se quiso escribir, según el catálogo que ya está en el Mac.
    fn programa_que_se_quiso(
        &self,
        texto: &str,
        categoria: Option<Category>,
        cual: impl Fn(&str, Vec<&str>) -> Option<Correccion>,
    ) -> Option<Correccion> {
        if !matches!(categoria, None | Some(Category::Programas)) {
            return None;
        }
        // Sin el catálogo a mano aún se conocen los sistemas.
        let memoria = self.casks.try_lock().ok();
        let casks = memoria.as_ref().and_then(|m| m.as_ref());
        let casks = casks.into_iter().flat_map(|(_, casks)| casks.iter());
        let mut nombres: Vec<&str> = casks.map(|c| c.proyecto.nombre.as_str()).collect();
        // Uno a uno: si se juntan de golpe, el catálogo tendría que durar tanto como la lista de los sistemas.
        for n in programa::sistemas() {
            nombres.push(n);
        }
        cual(texto, nombres)
    }

    /// Los del catálogo de Homebrew que solo se publican para Intel.
    pub(crate) fn casks_con_rosetta(&self) -> HashSet<String> {
        let Ok(memoria) = self.casks.try_lock() else {
            return HashSet::new();
        };
        let todos = memoria.iter().flat_map(|(_, c)| c.iter());
        todos
            .filter(|c| c.pide_rosetta)
            .map(|c| c.proyecto.id.clone())
            .collect()
    }

    /// ¿Es uno de esos?
    pub(crate) fn solo_para_intel(&self, id: &str) -> bool {
        self.del_cask(id, |c| c.pide_rosetta) == Some(true)
    }

    /// Algo de lo que dice Homebrew de un programa, si ya se ha leído su catálogo.
    pub(crate) fn del_cask<T>(
        &self,
        id: &str,
        que: impl FnOnce(&undaload_sources::homebrew_casks::Cask) -> T,
    ) -> Option<T> {
        let memoria = self.casks.try_lock().ok()?;
        let mut todos = memoria.iter().flat_map(|(_, c)| c.iter());
        todos.find(|c| c.proyecto.id == id).map(que)
    }

    /// El catálogo de Homebrew, sin pedirlo: para las escenas y las pruebas.
    pub(crate) fn con_casks(&self, casks: Vec<undaload_sources::homebrew_casks::Cask>) {
        let ahora = std::time::SystemTime::now();
        *self.casks.try_lock().expect("libre") = Some((ahora, Arc::new(casks)));
    }

    fn archivo_de_los_casks(&self) -> Option<PathBuf> {
        let indices = self.indices.as_ref()?;
        Some(indices.join("homebrew-casks/catalogo.json"))
    }

    /// Lee el catálogo completo de Casks desde caché local o lo refresca una vez por día.
    async fn catalogo_casks(
        &self,
    ) -> Result<Arc<Vec<undaload_sources::homebrew_casks::Cask>>, String> {
        let mut memoria = self.casks.lock().await;
        if let Some((comprobado, catalogo)) = memoria.as_ref()
            && comprobado
                .elapsed()
                .is_ok_and(|pasado| pasado < VIDA_DEL_INDICE)
        {
            return Ok(catalogo.clone());
        }
        let catalogo_path = self.archivo_de_los_casks();
        let intento_path = catalogo_path
            .as_ref()
            .map(|p| p.with_file_name("ultima-comprobacion"));
        let path_local = catalogo_path.clone();
        let read_disk = move || {
            let path = path_local.as_ref()?;
            let body = match std::fs::read(path) {
                Ok(body) => body,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => return None,
                Err(e) => {
                    undaload_sistema::diario::anotar("fuentes", e);
                    return None;
                }
            };
            let texto = std::str::from_utf8(&body)
                .diciendo(
                    "fuentes",
                    t!("La lista de Homebrew Casks que hay en este Mac no se entiende"),
                )
                .ok()?;
            let parsed = undaload_sources::homebrew_casks::parse_catalogo(texto)
                .diciendo(
                    "fuentes",
                    t!("La lista de Homebrew Casks que hay en este Mac no se entiende"),
                )
                .ok()?;
            Some(Arc::new(parsed))
        };
        let local = tokio::task::spawn_blocking(read_disk).await.ok().flatten();
        if mirado_hace_poco(&[&intento_path, &catalogo_path], local.is_some()) {
            if let Some(catalogo) = local {
                *memoria = Some((std::time::SystemTime::now(), catalogo.clone()));
                return Ok(catalogo);
            }
            return Err(t!("Aún no está la lista de Homebrew Casks").to_owned());
        }
        if let Some(path) = intento_path.as_ref()
            && let Err(e) = undaload_engines::guardado::guardar(path, b"consulta intentada")
        {
            undaload_sistema::diario::anotar("fuentes", e);
        }
        let cliente = self.cliente_de_los_casks();
        let vale_de_mientras = catalogo_path.as_deref().is_some_and(sirve_de_mientras);
        let bajar = bajar_casks(cliente, catalogo_path);
        if let Some(local) = local.clone().filter(|_| vale_de_mientras) {
            *memoria = Some((SystemTime::now(), local.clone()));
            let cajon = self.casks.clone();
            tokio::spawn(async move {
                if let Ok(catalogo) = bajar.await {
                    *cajon.lock().await = Some((SystemTime::now(), catalogo));
                }
            });
            return Ok(local);
        }
        // Uno viejo es mejor que ninguno.
        let catalogo = bajar.await.or_else(|motivo| local.ok_or(motivo))?;
        *memoria = Some((SystemTime::now(), catalogo.clone()));
        Ok(catalogo)
    }

    /// Con red privada disponible; Tor guarda su estado en `carpeta` y no arranca hasta pedirlo.
    pub fn con_red_privada(carpeta: &Path) -> Self {
        Self {
            tor: Some(RedPrivada::nueva(carpeta)),
            ..Self::nueva()
        }
    }

    /// En qué fuentes de la app no se busca, lo pida quien lo pida: la persona, Undine o una serie que se sigue.
    pub(crate) fn no_buscar_en(&self, ids: &std::collections::BTreeSet<String>) {
        let suyas = FUENTES.into_iter().filter(|k| ids.contains(k.id()));
        let mut apagadas = self
            .apagadas
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        *apagadas = suyas.collect();
    }

    fn apagada(&self, kind: SourceKind) -> bool {
        let apagadas = self.apagadas.read();
        apagadas
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .contains(&kind)
    }

    /// Lo que se sabe de las webs que corta el operador.
    pub(crate) fn cortadas(&self) -> &crate::corte::Cortadas {
        self.cortadas.get_or_init(|| {
            crate::corte::Cortadas::nuevas(
                self.salida.clone(),
                self.tor.clone(),
                self.privada.clone(),
                self.al_cambiar.clone(),
            )
        })
    }

    /// A partir de ahora las consultas van, o dejan de ir, por Tor.
    pub fn privada(&self, privada: bool) {
        self.privada.store(privada, Ordering::Release);
        // Una clave dice quién pregunta: por Tor no serviría de nada.
        self.cuentas.callar(privada);
        if privada {
            // Lo que se abra de una búsqueda de antes ya se mira en privado.
            self.versiones.guardar_en_disco(false);
        }
        if !privada {
            self.ya_no_privada.notify_waiters();
            if let Some(tor) = &self.tor {
                tor.apagar();
            }
        }
    }

    /// Espera a que las consultas no vayan por Tor. Mientras, no trabaja.
    pub(crate) async fn sin_privada(&self) {
        loop {
            let mut aviso = std::pin::pin!(self.ya_no_privada.notified());
            // Apuntado antes de mirar: si cambia entre medias, también se entera.
            aviso.as_mut().enable();
            if !self.privada.load(Ordering::Acquire) {
                return;
            }
            aviso.await;
        }
    }

    /// La búsqueda privada, que enciende y apaga la persona: por Tor o nada, pase lo que pase.
    pub(crate) fn la_pide(&self, privada: bool) {
        let _solo_uno = self
            .al_cambiar
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let empieza = !self.la_pidio.swap(privada, Ordering::AcqRel) && privada;
        if privada {
            // Lo primero: hay consultas en marcha, y más esperando su turno.
            self.cierre.cerrar(true);
        } else {
            self.sin_relevar();
        }
        self.privada(privada);
        if !privada {
            self.cierre.cerrar(false);
        }
        if empieza {
            // Lo que se pregunte en privado no lo contesta lo que se preguntó fuera.
            self.cache.olvidar();
            self.fichas.olvidar();
            self.snapshots.olvidar_lo_preguntado();
        }
    }

    pub(crate) fn relevo(&self) -> &Relevo {
        &self.relevo
    }

    fn sin_relevar(&self) {
        let mut relevando = self
            .relevando
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if let Some(antes) = relevando.take() {
            antes.abort();
        }
        self.relevo.olvidar();
    }

    /// Desde ahora se mira si Tor puede, y se decide por [`Relevo`] qué se hace si no. `contar` se llama en cada cambio. Va
    /// dentro del motor asíncrono, y deja de mirar al apagar la búsqueda privada.
    pub(crate) fn relevar(&self, contar: impl Fn(Via) + Send + Sync + 'static) {
        self.relevar_como(|tor, relevo| tor.relevar(relevo, contar));
    }

    /// Lo mismo, con los ratos de una prueba.
    #[cfg(test)]
    fn relevar_con(&self, rato: Duration, contar: impl Fn(Via) + Send + Sync + 'static) {
        self.relevar_como(|tor, relevo| tor.relevar_con(relevo, rato, contar));
    }

    fn relevar_como<F>(&self, como: impl FnOnce(&RedPrivada, &Relevo) -> F)
    where
        F: Future<Output = ()> + Send + 'static,
    {
        self.sin_relevar();
        if let Some(tor) = &self.tor {
            let mira = tokio::spawn(como(tor, &self.relevo)).abort_handle();
            let mut relevando = self
                .relevando
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            *relevando = Some(mira);
        }
    }

    /// Con qué sale lo que se baja desde el navegador con la búsqueda privada puesta.
    pub(crate) fn para_bajar_por_tor(&self) -> Option<undaload_engines::por_tor::Tor> {
        Some(undaload_engines::por_tor::Tor::nuevo(
            self.por_tor()?,
            self.tor.as_ref()?.mirar(),
            self.relevo.mirar(),
            self.salida.clone(),
        ))
    }

    /// Conecta con Tor.
    pub async fn encender_privada(
        &self,
        avisar: impl Fn(EstadoTor) + Send + Sync + 'static,
    ) -> Result<(), String> {
        self.tor
            .as_ref()
            .ok_or(t!("La búsqueda privada no está disponible"))?
            .encender(avisar)
            .await?;
        Ok(())
    }

    fn va_por_su_conexion(&self, kind: SourceKind) -> bool {
        let suyas = self.por_su_conexion.lock();
        suyas
            .unwrap_or_else(PoisonError::into_inner)
            .contains(&kind)
    }

    /// Mientras dure lo que devuelve, a esa fuente se le pregunta por la conexión de la persona. Lo ha pedido ella.
    pub(crate) fn por_su_conexion(&self, kind: SourceKind) -> PorSuConexion {
        let suyas = self.por_su_conexion.clone();
        suyas
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(kind);
        self.olvidar_el_no(kind);
        PorSuConexion { suyas, kind }
    }

    /// Lo de esa fuente va desde ahora por otra salida de Tor.
    pub(crate) fn otra_salida(&self, kind: SourceKind) {
        if let Some(tor) = &self.tor {
            tor.otra_salida(kind.id());
        }
        self.olvidar_el_no(kind);
    }

    /// Un «no» se recuerda un rato, para no insistir. Por otro camino hay que volver a preguntar.
    fn olvidar_el_no(&self, kind: SourceKind) {
        self.salud.record_success(kind);
        self.fichas.olvidar();
    }

    /// ¿Se le pregunta por Tor porque la persona tiene puesta la búsqueda privada?
    pub(crate) fn se_le_pregunta_por_tor(&self, kind: SourceKind) -> bool {
        self.la_pidio.load(Ordering::Acquire)
            && self.relevo.via() == undaload_sources::red_privada::Via::Tor
            && !self.va_por_su_conexion(kind)
    }

    /// Caminos nuevos para todo lo que se pida por Tor desde ahora.
    pub(crate) fn identidad_nueva(&self) {
        if let Some(tor) = &self.tor {
            tor.identidad_nueva();
        }
    }

    /// El Mac ha despertado o está en otra red: Tor vuelve a entrar. Dice si está encendido.
    pub(crate) fn otra_red(&self) -> bool {
        self.tor.as_ref().is_some_and(RedPrivada::volver_a_entrar)
    }

    /// El camino de siempre, sin Tor y pase lo que pase: para cuando Tor no puede y ya se ha avisado.
    fn normal(&self, plazo: Duration) -> Arc<dyn undaload_sources::net::HttpTransport> {
        #[cfg(test)]
        if let Some(ensayo) = &self.ensayo {
            return ensayo.normal.clone();
        }
        Arc::new(Atado::nuevo(&self.salida, plazo))
    }

    /// Por Tor, si es la búsqueda privada; si no puede, por la normal cuando ya se ha avisado.
    fn por_tor_o_con_aviso(
        &self,
        por_tor: impl FnOnce(&RedPrivada) -> undaload_sources::TorTransport,
        plazo: Duration,
    ) -> Option<Arc<dyn undaload_sources::net::HttpTransport>> {
        #[cfg(test)]
        if let Some(de_mentira) = crate::recorridos::internet::por_tor() {
            return Some(de_mentira);
        }
        let tor = self.tor.as_ref()?;
        Some(Arc::new(ConAviso::nueva(
            tor.clone(),
            self.relevo.clone(),
            Arc::new(por_tor(tor)),
            self.normal(plazo),
        )))
    }

    /// Cómo sale el navegador por Tor. Nada si no lo hay.
    pub(crate) fn por_tor(&self) -> Option<undaload_engines::camino::PorTor> {
        let tor = self.tor.clone()?;
        Some(Arc::new(move |quien, servidor, puerto, plazo| {
            let tor = tor.clone();
            Box::pin(async move {
                let conexion = tor
                    .conectar(&quien, &servidor, puerto, plazo)
                    .await
                    .map_err(|_| std::io::ErrorKind::HostUnreachable)?;
                let conexion: Box<dyn undaload_engines::camino::Flujo> = Box::new(conexion);
                Ok(conexion)
            })
        }))
    }

    fn transporte(
        &self,
        kind: SourceKind,
        en_casa: bool,
    ) -> Arc<dyn undaload_sources::net::HttpTransport> {
        self.transporte_con_plazo(kind, en_casa, Duration::from_secs(20))
    }

    fn transporte_con_plazo(
        &self,
        kind: SourceKind,
        en_casa: bool,
        plazo: Duration,
    ) -> Arc<dyn undaload_sources::net::HttpTransport> {
        // Lo que la persona ha dicho que vaya por su conexión no se corta con lo demás.
        let suya = self.va_por_su_conexion(kind);
        let por_tor = !en_casa && !suya && self.privada.load(Ordering::Acquire);
        let red: Arc<dyn undaload_sources::net::HttpTransport> = if en_casa {
            // El indexador y los canales de la persona sí pueden estar en su casa: ahí ni Tor ni la VPN llegan, ni hacen
            // falta.
            Arc::new(undaload_sources::net::ReqwestTransport::new(plazo, None))
        } else if por_tor {
            let suya = self.por_tor_o_con_aviso(|tor| tor.transporte(kind), plazo);
            suya.unwrap_or_else(|| Arc::new(SinTor))
        } else if kind == SourceKind::Torznab {
            Arc::new(Atado::a_un_servidor_propio(&self.salida, plazo))
        } else {
            self.normal(plazo)
        };
        #[cfg(test)]
        let red = self.de_mentira.clone().unwrap_or(red);
        if en_casa || por_tor || suya {
            red
        } else {
            Arc::new(self.hasta_lo_privado(red))
        }
    }

    /// Por dónde pedir las listas de servidores eD2k en una búsqueda privada: por Tor, y aparte de lo demás.
    pub(crate) fn para_ed2k(&self) -> Arc<dyn undaload_sources::net::HttpTransport> {
        self.transporte(SourceKind::Ed2k, false)
    }

    /// Por dónde preguntar a las fichas públicas de autores y artistas: solo direcciones públicas, y
    /// con la búsqueda privada, por Tor o nada.
    pub(crate) fn transporte_de_fichas(
        &self,
        kind: SourceKind,
    ) -> Option<Arc<dyn undaload_sources::net::HttpTransport>> {
        if self.privada.load(Ordering::Acquire) && self.tor.is_none() {
            return None;
        }
        let en_claro = self.en_claro();
        Some(self.en_su_turno(self.transporte(kind, false), en_claro))
    }

    /// ¿Se sale ahora por la conexión de siempre? Se mira antes de hacer el transporte: si cambia entre medias, no sale.
    fn en_claro(&self) -> bool {
        !self.privada.load(Ordering::Acquire)
    }

    /// De una en una a cada servidor. Lo que va `en_claro` deja también su sitio en la cola al encender la búsqueda
    /// privada: si no, lo que se pregunta después por Tor esperaría detrás de lo que ya no va a salir.
    fn en_su_turno(
        &self,
        red: Arc<dyn undaload_sources::net::HttpTransport>,
        en_claro: bool,
    ) -> Arc<dyn undaload_sources::net::HttpTransport> {
        let red = Arc::new(PorTurno::nuevo(red, self.fichas.clone()));
        if en_claro {
            Arc::new(self.hasta_lo_privado(red))
        } else {
            red
        }
    }

    /// Pide algo de una ficha por la misma red que su fuente. Con `parcial`, solo el principio; si `a_trozos`, tiene que
    /// darlo: un archivo entero no se trae para mirar un momento.
    async fn de_la_ficha(&self, kind: SourceKind, url: &str, pide: Pide) -> Option<Vec<u8>> {
        let mut config = self.configuracion(
            kind,
            Vec::new(),
            self.salud.clone(),
            undaload_sources::net::PacerConfig::default(),
        );
        config.transport = self.transporte_de_fichas(kind)?;
        let cliente =
            undaload_sources::net::SourceClient::new(config).with_max_response_bytes(pide.tope);
        let respuesta = async {
            if pide.parcial {
                let fin = pide.tope.saturating_sub(1) as u64;
                cliente.obtener_publico_con_rango(url, 0, fin).await
            } else {
                cliente.obtener_publico(url).await
            }
        };
        let respuesta = tokio::time::timeout(pide.plazo, respuesta)
            .await
            .ok()?
            .ok()?;
        let vale = respuesta.status == 206 || respuesta.status == 200 && !pide.a_trozos;
        (vale && !respuesta.body.is_empty() && respuesta.body.len() <= pide.tope)
            .then_some(respuesta.body)
    }

    /// El principio de un audio o de un vídeo de una ficha. Solo de los servidores de su fuente.
    pub(crate) async fn trozo_de_ficha(
        &self,
        kind: SourceKind,
        pagina: Option<&str>,
        url: &str,
        tope: usize,
    ) -> Option<Vec<u8>> {
        if !medio_admitido(kind, pagina, url) {
            return None;
        }
        let pide = Pide {
            tope,
            parcial: true,
            a_trozos: true,
            plazo: PLAZO_DE_UN_TROZO,
        };
        self.de_la_ficha(kind, url, pide).await
    }

    /// Por dónde preguntar a Wikidata: con la búsqueda privada, por Tor o nada.
    fn transporte_de_nombres(&self) -> Option<Arc<dyn undaload_sources::net::HttpTransport>> {
        let en_claro = self.en_claro();
        let red: Arc<dyn undaload_sources::net::HttpTransport> =
            if self.privada.load(Ordering::Acquire) {
                let suya = self.por_tor_o_con_aviso(
                    |tor| tor.transporte_aislado("wikidata", PLAZO_NOMBRES),
                    PLAZO_NOMBRES,
                );
                suya?
            } else {
                Arc::new(self.directa(PLAZO_NOMBRES, None))
            };
        #[cfg(test)]
        let red = self.de_mentira.clone().unwrap_or(red);
        Some(self.en_su_turno(red, en_claro))
    }

    /// Lo que piden esperar los que dan las fichas, si alguno lo ha pedido.
    pub(crate) fn calma_de_las_fichas(&self) -> Duration {
        let casas = [
            "https://www.wikidata.org/w/api.php",
            "https://api.tvmaze.com/",
        ];
        let faltan = casas.iter().map(|url| self.fichas.falta(url));
        faltan.max().unwrap_or_default()
    }

    /// Por dónde preguntar qué es una obra: con la búsqueda privada, por Tor o nada.
    pub(crate) fn transporte_de_obras(
        &self,
    ) -> Option<Arc<dyn undaload_sources::net::HttpTransport>> {
        const PLAZO: Duration = Duration::from_secs(8);
        let en_claro = self.en_claro();
        let red: Arc<dyn undaload_sources::net::HttpTransport> =
            if self.privada.load(Ordering::Acquire) {
                let suya = self.por_tor_o_con_aviso(
                    |tor| tor.transporte_aislado("fichas", Duration::from_secs(30)),
                    PLAZO,
                );
                suya?
            } else {
                Arc::new(self.directa(PLAZO, None))
            };
        #[cfg(test)]
        let red = self.de_mentira.clone().unwrap_or(red);
        Some(self.en_su_turno(red, en_claro))
    }

    pub(crate) fn cliente(&self, kind: SourceKind) -> Option<undaload_sources::net::SourceClient> {
        let bases = bases(kind)?.iter().map(|b| (*b).to_owned()).collect();
        #[cfg(test)]
        let bases = self.ensayo.as_ref().map_or(bases, |e| vec![e.base.clone()]);
        let mut cliente = self.cliente_en(kind, bases);
        if kind == SourceKind::HomebrewCasks {
            cliente = cliente.with_max_response_bytes(32 * 1024 * 1024);
        }
        Some(cliente)
    }

    fn cliente_en(
        &self,
        kind: SourceKind,
        bases: Vec<String>,
    ) -> undaload_sources::net::SourceClient {
        let ritmo = match kind {
            SourceKind::EuropePmc => undaload_sources::net::PacerConfig {
                interval: Duration::from_secs(10),
                concurrency: 1,
            },
            SourceKind::OpenGameArt => undaload_sources::net::PacerConfig {
                interval: Duration::from_secs(10),
                concurrency: 1,
            },
            SourceKind::Gallica => undaload_sources::net::PacerConfig {
                interval: Duration::from_secs(6),
                concurrency: 1,
            },
            // Cada búsqueda son nueve preguntas, y ellos admiten ochenta por segundo.
            SourceKind::Met => undaload_sources::net::PacerConfig {
                interval: Duration::from_millis(150),
                concurrency: 2,
            },
            // Lo que pide en su `robots.txt`.
            SourceKind::Imslp => undaload_sources::net::PacerConfig {
                interval: Duration::from_secs(2),
                concurrency: 1,
            },
            SourceKind::MsxDev => undaload_sources::net::PacerConfig {
                interval: Duration::from_secs(5),
                concurrency: 1,
            },
            SourceKind::HomebrewHub => undaload_sources::net::PacerConfig {
                interval: Duration::from_secs(3),
                concurrency: 1,
            },
            _ => undaload_sources::net::PacerConfig::default(),
        };
        self.cliente_con(kind, bases, self.salud.clone(), ritmo)
    }

    /// Cada distribución es otro servidor: su salud es suya, para que uno caído no pause a los
    /// demás, y sus pocos índices (uno al día) se piden casi a la vez.
    fn cliente_de_distribucion(
        &self,
        distribucion: &sistemas::Distribucion,
    ) -> undaload_sources::net::SourceClient {
        self.cliente_con(
            SourceKind::Sistemas,
            vec![distribucion.base.to_owned()],
            Arc::new(undaload_sources::health::HealthBoard::new()),
            undaload_sources::net::PacerConfig {
                interval: Duration::from_millis(200),
                concurrency: 4,
            },
        )
    }

    /// Una tienda es otro servidor: su salud es suya, para que una caída no calle a la otra.
    pub(crate) fn cliente_de_tienda(&self, base: &str) -> undaload_sources::net::SourceClient {
        self.cliente_con(
            SourceKind::Tiendas,
            vec![base.to_owned()],
            Arc::new(undaload_sources::health::HealthBoard::new()),
            undaload_sources::net::PacerConfig::default(),
        )
    }

    /// Una respuesta y la cabecera que dice por dónde se sigue.
    pub(crate) async fn con_enlace(
        &self,
        kind: SourceKind,
        ruta: &str,
    ) -> Result<(String, Option<String>), String> {
        let cliente = self
            .cliente(kind)
            .ok_or(t!("Esta fuente no se puede consultar"))?;
        match cliente.get(ruta).await {
            Ok(r) if r.ok() => {
                let enlace = r.header("link").map(str::to_owned);
                Ok((r.body_text(), enlace))
            }
            otra => leer(otra).map(|cuerpo| (cuerpo, None)),
        }
    }

    /// Por dónde se le enseña su cuenta a un sitio. Con la búsqueda privada solo se usa alguna, y
    /// va como todo: por Tor y, si falla, por la normal cuando ya se ha avisado, o se espera si ella lo ha elegido.
    pub(crate) fn para_una_cuenta(
        &self,
        sitio: Sitio,
        plazo: Duration,
        tope: Option<usize>,
    ) -> Arc<dyn undaload_sources::net::HttpTransport> {
        /// Tor tarda en abrir camino, y más la primera vez.
        const POR_TOR: Duration = Duration::from_secs(40);
        if self.privada.load(Ordering::Acquire) {
            let suya = self
                .por_tor_o_con_aviso(|tor| tor.transporte_aislado(sitio.id(), POR_TOR), POR_TOR);

            return suya.unwrap_or_else(|| Arc::new(SinTor));
        }
        match tope {
            Some(_) => Arc::new(self.directa(plazo, tope)),
            None => Arc::new(self.hasta_lo_privado(self.normal(plazo))),
        }
    }

    /// Pregunta a un sitio con la cuenta de la persona, que es como sus condiciones dejan que lo use otro
    /// programa. Va con la clave en su cabecera, sin seguir redirecciones, de una en una y como mucho una
    /// por segundo. No pasa por la caché común, para que nada de una cuenta acabe en otra.
    pub(crate) async fn con_cuenta(&self, sitio: Sitio, ruta: &str) -> Result<String, String> {
        const RITMO: Duration = Duration::from_secs(1);
        /// Lo más que se espera si pide un rato; si pide más, se dice.
        const RATO: u64 = 20;
        let url = format!("{}{ruta}", sitio.origen());
        let clave = self.cuentas.clave_de(sitio).ok_or_else(|| {
            if self.cuentas.calladas() && !sitio.tambien_en_privado() {
                tf!(
                    "Con la búsqueda privada no se pregunta a {}",
                    sitio.nombre()
                )
            } else {
                tf!("{} pide entrar con tu cuenta", sitio.nombre())
            }
        })?;
        let en_claro = self.en_claro();
        let red = self.para_una_cuenta(sitio, Duration::from_secs(20), None);
        let red = self.en_su_turno(red, en_claro);
        let mut turno = self.turno.lock().await;
        for vuelta in 0..2 {
            if let Some(antes) = *turno {
                tokio::time::sleep(RITMO.saturating_sub(antes.elapsed())).await;
            }
            *turno = Some(std::time::Instant::now());
            let mut peticion = undaload_sources::net::Request::get(
                &url,
                vec![(
                    "Authorization".to_owned(),
                    format!("Bearer {}", clave.en_claro()),
                )],
            );
            peticion.reintentar_en_cliente = true;
            let r = red
                .get_no_redirect(peticion)
                .await
                .diciendo("cuentas", SIN_CONEXION)?;
            if undaload_sources::net::challenge::detect_challenge(&r)
                || (r.status == 503
                    && undaload_sources::net::policy::aborts_on_503(
                        r.header("server").unwrap_or(""),
                    ))
            {
                return Err(COMPROBACION.to_owned());
            }
            match r.status {
                200 => return Ok(r.body_text()),
                401 => {
                    return Err(tf!(
                        "Tu clave de {} ya no vale: conéctala otra vez en Ajustes",
                        sitio.nombre()
                    ));
                }
                403 | 451 => {
                    return Err(tf!("Tu cuenta de {} no deja ver esto", sitio.nombre()));
                }
                429 | 500..=599 => {
                    let pide = r
                        .header("retry-after")
                        .and_then(undaload_sources::net::policy::retry_after_delay)
                        .or_else(|| (r.status == 429).then_some(Duration::from_secs(5)));
                    if let Some(pide) = pide {
                        let segundos = pide
                            .as_secs()
                            .saturating_add(u64::from(pide.subsec_nanos() > 0));
                        if vuelta > 0 || pide > Duration::from_secs(RATO) {
                            return Err(tf!("{SATURADA}; vuelve en {segundos} s"));
                        }
                        tokio::time::sleep(pide).await;
                    } else {
                        return Err(CAIDA.to_owned());
                    }
                }
                otro => return Err(tf!("La fuente respondió con un error {otro}")),
            }
        }
        Err(SATURADA.to_owned())
    }

    /// Un archivo pequeño de fuera: solo de direcciones públicas, sin pasar de `tope` bytes y, con la búsqueda
    /// privada, por Tor. No cuenta para la salud de la fuente.
    pub(crate) async fn traer(&self, url: &str, tope: usize) -> Option<Vec<u8>> {
        let cliente = self
            .cliente_con(
                SourceKind::Tiendas,
                Vec::new(),
                Arc::new(undaload_sources::health::HealthBoard::new()),
                undaload_sources::net::PacerConfig::default(),
            )
            .with_max_response_bytes(tope);
        let respuesta = cliente.obtener_publico(url).await.ok()?;
        (respuesta.status == 200 && !respuesta.body.is_empty()).then_some(respuesta.body)
    }

    /// ¿Se sabe solo al abrir la ficha si hay imágenes suyas?
    pub(crate) fn puede_traer_imagenes(r: &Resultado) -> bool {
        r.hit.source == SourceKind::Nasa && r.hit.category == Category::Recursos
    }

    /// ¿Tiene su fuente algo más que enseñar de cada obra?
    pub(crate) fn hay_vistazo(resultado: &Resultado) -> bool {
        matches!(
            resultado.hit.source,
            SourceKind::Gutenberg
                | SourceKind::Wikisource
                | SourceKind::InternetArchive
                | SourceKind::LibriVox
                | SourceKind::PeerTube
                | SourceKind::Zenodo
                | SourceKind::GitHub
                | SourceKind::GitLab
                | SourceKind::HuggingFace
                | SourceKind::Nasa
                | SourceKind::Modrinth
                | SourceKind::OpenLibrary
                | SourceKind::EuropePmc
                | SourceKind::Met
                | SourceKind::PolyHaven
                | SourceKind::WikimediaCommons
        ) || Self::es_de_cine(resultado)
    }

    /// Una película o una serie que comparte la gente: su fuente solo da el nombre, y de qué va lo dicen las fichas públicas.
    /// Lo que publica una plataforma de vídeo ya lo cuenta ella.
    pub(crate) fn es_de_cine(resultado: &Resultado) -> bool {
        let hit = &resultado.hit;
        matches!(
            hit.category,
            Category::Movies | Category::Tv | Category::Anime
        ) && hit.video.is_none()
            && (hit.infohash.is_some() || hit.magnet.is_some() || hit.source == SourceKind::Ed2k)
    }

    /// Lo que se enseña de una obra antes de bajarla.
    pub(crate) async fn cargar_vistazo(
        &self,
        resultado: &Resultado,
    ) -> Option<crate::vista::vistazo::Contenido> {
        let kind = resultado.hit.source;
        let mut contenido = crate::vista::vistazo::Contenido::default();
        match kind {
            SourceKind::Gutenberg => return self.dentro_de_un_libro(resultado).await,
            SourceKind::Wikisource => {
                let pagina = resultado.hit.title.trim();
                if pagina.is_empty() || pagina.len() > 200 {
                    return None;
                }
                let q = undaload_sources::magnet::encode_component(pagina);
                // La de su idioma: es de donde ha salido.
                let web = resultado.hit.source_url.as_deref()?;
                let (web, _) = web.split_once("/wiki/")?;
                let url = format!(
                    "{web}/w/api.php?action=query&prop=extracts&explaintext=1&exchars=12000&format=json&titles={q}"
                );
                let bytes = self
                    .de_la_ficha(kind, &url, Pide::un_texto(128 * 1024, false))
                    .await?;
                let json: serde_json::Value = serde_json::from_slice(&bytes).ok()?;
                contenido.texto = json["query"]["pages"]
                    .as_object()?
                    .values()
                    .find_map(|p| p["extract"].as_str())
                    .map(|texto| recortar_muestra(texto, 8_000));
            }
            SourceKind::PeerTube
            | SourceKind::Zenodo
            | SourceKind::Modrinth
            | SourceKind::OpenLibrary
            | SourceKind::EuropePmc
            | SourceKind::Met
            | SourceKind::PolyHaven
            | SourceKind::WikimediaCommons => return self.dentro_de_las_demas(resultado).await,
            SourceKind::InternetArchive | SourceKind::LibriVox => {
                let id = id_de_registro(
                    resultado.hit.source_url.as_deref()?,
                    "https://archive.org/details/",
                )?;
                return self.dentro_de_archive(kind, id).await;
            }
            SourceKind::Nasa => return self.dentro_de_la_nasa(resultado).await,
            SourceKind::GitHub | SourceKind::GitLab | SourceKind::HuggingFace => {
                return self
                    .dentro_de_un_proyecto(resultado.proyecto.as_ref()?)
                    .await;
            }
            _ if Self::es_de_cine(resultado) => return self.dentro_de_una_obra(resultado).await,
            _ => return None,
        }
        Some(contenido)
    }

    /// Busca en el catálogo de Gutenberg, que está en el Mac: solo sale de él a buscarlo entero, una vez por semana. Igual
    /// que con los de Android, traerlo va en su propia tarea y no se pierde si la búsqueda deja de esperar.
    async fn en_gutenberg(&self, ruta: &str) -> Result<String, String> {
        let kind = SourceKind::Gutenberg;
        let carpeta = self.catalogos.as_ref().map(|c| c.join(kind.id()));
        let cliente = self.cliente_de_gutenberg();
        let traer = traer_gutenberg(self.gutenberg.clone(), cliente, carpeta);
        let catalogo = tokio::spawn(con_la_pregunta(traer))
            .await
            .map_err(|e| undaload_engines::fallos::frase(&e))??;
        let ruta = ruta.to_owned();
        tokio::task::spawn_blocking(move || adaptadores::gutenberg::buscar(&catalogo, &ruta))
            .await
            .map_err(|e| undaload_engines::fallos::frase(&e))
    }

    /// Los proyectos de GitHub que ya están en los catálogos de Android que se tienen a mano. No se espera a que baje uno.
    async fn ya_en_un_catalogo(&self) -> HashSet<String> {
        const A_MANO: Duration = Duration::from_secs(2);
        let mut hay = HashSet::new();
        for repositorio in &android::REPOSITORIOS {
            if self.baja_su_indice(repositorio.fuente) {
                continue;
            }
            if let Ok(Ok(apps)) = tokio::time::timeout(A_MANO, self.aplicaciones(repositorio)).await
            {
                hay.extend(android::en_github(&apps));
            }
        }
        hay
    }

    /// ¿Se está descargando el índice de esa fuente por primera vez? Hasta que llegue no se puede buscar en ella.
    pub(crate) fn baja_su_indice(&self, kind: SourceKind) -> bool {
        android::REPOSITORIOS
            .iter()
            .zip(&self.android_bajando)
            .any(|(r, bajando)| r.fuente == kind && bajando.load(Ordering::Relaxed))
    }

    /// Tiene a mano lo de Android en cuanto se elige su categoría: cuando la persona acabe de escribir, ya estará.
    pub(crate) async fn tener_lo_de_android(self: Arc<Self>) {
        let mut tareas = tokio::task::JoinSet::new();
        for repositorio in &android::REPOSITORIOS {
            let suya = self.clone();
            tareas.spawn(async move { suya.aplicaciones(repositorio).await });
        }
        while let Some(fin) = tareas.join_next().await {
            // Si no se puede, ya lo dirá la búsqueda.
            if let Ok(Err(motivo)) = fin {
                undaload_sistema::diario::anotar("fuentes", motivo);
            }
        }
    }

    /// Las aplicaciones de un repositorio. La carga va en su propia tarea: si la búsqueda deja de
    /// esperar, sigue, y la siguiente se la encuentra hecha.
    async fn aplicaciones(
        &self,
        repositorio: &'static android::Repositorio,
    ) -> Result<Arc<Vec<android::Aplicacion>>, String> {
        let cual = android::REPOSITORIOS
            .iter()
            .position(|r| r.fuente == repositorio.fuente)
            .ok_or(t!("No se conoce ese repositorio"))?;
        let cliente = self.cliente_de_android(repositorio);
        let carpeta = self.carpeta_de_android(repositorio);
        let (cajon, bajando) = (
            self.android[cual].clone(),
            self.android_bajando[cual].clone(),
        );
        let traer = cargar_indice(cajon, bajando, cliente, carpeta, repositorio);
        tokio::spawn(con_la_pregunta(traer))
            .await
            .map_err(|e| undaload_engines::fallos::frase(&e))?
    }

    fn carpeta_de_android(&self, repositorio: &android::Repositorio) -> Option<PathBuf> {
        let indices = self.indices.as_ref()?;
        Some(indices.join(repositorio.fuente.id()))
    }

    fn cliente_con(
        &self,
        kind: SourceKind,
        bases: Vec<String>,
        salud: Arc<undaload_sources::health::HealthBoard>,
        ritmo: undaload_sources::net::PacerConfig,
    ) -> undaload_sources::net::SourceClient {
        undaload_sources::net::SourceClient::new(self.configuracion(kind, bases, salud, ritmo))
    }

    fn configuracion(
        &self,
        kind: SourceKind,
        bases: Vec<String>,
        salud: Arc<undaload_sources::health::HealthBoard>,
        ritmo: undaload_sources::net::PacerConfig,
    ) -> undaload_sources::net::client::SourceClientConfig {
        let en_casa = kind == SourceKind::Torznab && bases.iter().all(|b| en_casa(b));
        let en_claro = !en_casa && self.en_claro();
        let transport = self.transporte(kind, en_casa);
        let transport = if kind == SourceKind::OpenGameArt {
            Arc::new(RitmoEntrePeticiones::nuevo(
                transport,
                self.turno_opengameart.clone(),
                Duration::from_secs(10),
            )) as Arc<dyn undaload_sources::net::HttpTransport>
        } else {
            transport
        };
        undaload_sources::net::client::SourceClientConfig {
            kind,
            transport: self.en_su_turno(transport, en_claro),
            chain: bases,
            ua: undaload_sources::agente(),
            policy: undaload_sources::net::RetryPolicy::api(),
            pacer: ritmo,
            cache: self.cache.clone(),
            singleflight: self.singleflight.clone(),
            health: salud,
            doh: undaload_sources::net::DohResolver::new(),
            snapshots: self.snapshots.clone(),
            jitter_seed: 0x5a_6f_6e_65,
        }
    }

    /// Cliente para el indexador de la persona, que suele estar en este mismo Mac.
    fn cliente_indexador(
        &self,
        config: &TorznabConfig,
    ) -> Result<undaload_sources::net::SourceClient, String> {
        let base = config.endpoint();
        let (esquema, resto) = base
            .split_once("://")
            .filter(|(e, _)| matches!(*e, "http" | "https"))
            .ok_or(t!("La dirección tiene que empezar por http:// o https://"))?;
        let servidor = resto.split('/').next().unwrap_or_default();
        if servidor.is_empty() {
            return Err(t!("La dirección no está completa").to_owned());
        }
        Ok(self.cliente_en(SourceKind::Torznab, vec![format!("{esquema}://{servidor}")]))
    }
}

/// Lo que se está dispuesto a traer de una ficha.
#[derive(Clone, Copy)]
struct Pide {
    tope: usize,
    parcial: bool,
    a_trozos: bool,
    plazo: Duration,
}

impl Pide {
    fn un_texto(tope: usize, parcial: bool) -> Self {
        Self {
            tope,
            parcial,
            a_trozos: false,
            plazo: Duration::from_secs(8),
        }
    }
}

/// Son unos megas, y por Tor van despacio.
const PLAZO_DE_UN_TROZO: Duration = Duration::from_secs(40);

/// ¿Está en los servidores de su fuente? Lo que diga una ficha no lleva a otra parte.
pub(crate) fn medio_admitido(kind: SourceKind, pagina: Option<&str>, url: &str) -> bool {
    let leida = |url: &str| {
        reqwest::Url::parse(url)
            .ok()
            .filter(|u| u.scheme() == "https" && u.port().is_none())
    };
    let Some(url) = leida(url) else {
        return false;
    };
    let Some(host) = url.host_str() else {
        return false;
    };
    let de = |suyo: &str| {
        host.strip_suffix(suyo)
            .is_some_and(|antes| antes.is_empty() || antes.ends_with('.'))
    };
    match kind {
        SourceKind::WikimediaCommons => host == "upload.wikimedia.org",
        SourceKind::InternetArchive | SourceKind::LibriVox => de("archive.org"),
        SourceKind::Nasa => host == "images-assets.nasa.gov",
        // Cada instancia es de alguien: solo vale la que publica el vídeo.
        SourceKind::PeerTube => pagina
            .and_then(leida)
            .is_some_and(|pagina| pagina.host_str() == Some(host)),
        _ => false,
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ClaseMuestra {
    Audio,
    Video,
}

fn extension_de_archive(nombre: &str) -> Option<ClaseMuestra> {
    let extension = nombre
        .rsplit('/')
        .next()?
        .rsplit('.')
        .next()?
        .to_ascii_lowercase();
    match extension.as_str() {
        "mp3" | "ogg" | "flac" | "m4a" | "wav" => Some(ClaseMuestra::Audio),
        "mp4" | "webm" | "ogv" | "m4v" | "mov" => Some(ClaseMuestra::Video),
        _ => None,
    }
}

fn url_de_archive(id: &str, nombre: &str) -> Option<String> {
    nombre_sano(nombre).then(|| {
        let id = undaload_sources::magnet::encode_component(id);
        let ruta = nombre
            .split('/')
            .map(undaload_sources::magnet::encode_component)
            .collect::<Vec<_>>()
            .join("/");
        format!("https://archive.org/download/{id}/{ruta}")
    })
}

/// Lo primero que se oye o se ve de una obra de Internet Archive.
fn muestra_de_archive(
    id: &str,
    archivos: &[serde_json::Value],
    clase: ClaseMuestra,
) -> Option<String> {
    archivos
        .iter()
        .filter_map(|a| a["name"].as_str())
        .filter(|n| nombre_sano(n) && extension_de_archive(n) == Some(clase))
        .find_map(|n| url_de_archive(id, n))
}

/// La portada de un libro de Gutenberg: su dirección sale de su número.
pub(crate) fn portada_de_gutenberg(r: &Resultado) -> Option<String> {
    let suyo = r.hit.source == SourceKind::Gutenberg;
    let id = id_de_gutenberg(r.hit.source_url.as_deref().filter(|_| suyo)?)?;
    Some(undaload_sources::por_dentro::gutenberg::portada(id))
}

fn id_de_gutenberg(url: &str) -> Option<u64> {
    let (_, resto) = url.split_once("https://www.gutenberg.org/ebooks/")?;
    let digitos: String = resto.chars().take_while(char::is_ascii_digit).collect();
    digitos.parse().ok()
}

fn id_de_registro<'a>(url: &'a str, prefijo: &str) -> Option<&'a str> {
    let id = url.strip_prefix(prefijo)?.split(['/', '?', '#']).next()?;
    (!id.is_empty()
        && id.len() <= 120
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b)))
    .then_some(id)
}

fn nombre_sano(nombre: &str) -> bool {
    !nombre.is_empty()
        && nombre.len() <= 240
        && !nombre.starts_with('/')
        && !nombre.contains("..")
        && nombre
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b" /-_.()+[]@,".contains(&b))
}

fn recortar_muestra(texto: &str, maximo: usize) -> String {
    texto
        .chars()
        .filter(|c| !c.is_control() || matches!(*c, '\n' | '\t'))
        .take(maximo)
        .collect::<String>()
        .trim()
        .to_owned()
}

fn url_readme(proyecto: &undaload_sources::abierto::Proyecto) -> Option<(String, String)> {
    let rama = proyecto.rama.trim();
    if rama.is_empty()
        || rama.len() > 200
        || rama.contains("..")
        || rama
            .bytes()
            .any(|b| b.is_ascii_control() || matches!(b, b'?' | b'#' | b'\\'))
    {
        return None;
    }
    let codificar_rama = || {
        rama.split('/')
            .map(undaload_sources::magnet::encode_component)
            .collect::<Vec<_>>()
            .join("/")
    };
    match proyecto.forja {
        SourceKind::GitHub => {
            let id = repo_sano(&proyecto.id)?;
            let base = format!(
                "https://raw.githubusercontent.com/{id}/{}/",
                codificar_rama()
            );
            Some((format!("{base}README.md"), base))
        }
        SourceKind::GitLab => {
            let ruta = proyecto.web.strip_prefix("https://gitlab.com/")?;
            let ruta = repo_sano(ruta)?;
            let base = format!("https://gitlab.com/{ruta}/-/raw/{}/", codificar_rama());
            Some((format!("{base}README.md"), base))
        }
        SourceKind::HuggingFace => {
            let id = repo_sano(&proyecto.id)?;
            let rama = codificar_rama();
            let base = format!("https://huggingface.co/{id}/resolve/{rama}/");
            Some((format!("{base}README.md"), base))
        }
        _ => None,
    }
}

fn repo_sano(id: &str) -> Option<&str> {
    (!id.is_empty()
        && id.len() <= 240
        && id.split('/').count() >= 2
        && id.split('/').all(|parte| {
            !parte.is_empty()
                && parte != "."
                && parte != ".."
                && parte
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
        }))
    .then_some(id)
}

/// Las imágenes de un LÉEME, en su orden, si están en su propio repositorio. Las pone el autor con `![texto](dirección)` o
/// con `<img src="dirección">`, que es como se les da tamaño.
fn imagenes_del_readme(marcado: &str, base: &str) -> Vec<String> {
    let mut imagenes: Vec<String> = Vec::new();
    for linea in marcado.lines().take(500) {
        for enlace in enlaces_de_imagen(linea) {
            // Los dibujos con líneas son escudos y logotipos, no capturas.
            let ruta = enlace.split(['?', '#']).next().unwrap_or_default();
            if ruta.is_empty() || ruta.starts_with("data:") || ruta.ends_with(".svg") {
                continue;
            }
            let Some(url) = imagen_de_readme(enlace, base) else {
                continue;
            };
            if url.starts_with(base)
                && url.len() <= 1_500
                && undaload_sources::caratulas::admitida(&url)
                && !imagenes.contains(&url)
            {
                imagenes.push(url);
            }
            if imagenes.len() == 12 {
                return imagenes;
            }
        }
    }
    imagenes
}

/// Las direcciones de las imágenes que hay en un renglón.
fn enlaces_de_imagen(linea: &str) -> Vec<&str> {
    let mut hay: Vec<(usize, &str)> = Vec::new();
    let mut desde = 0;
    while let Some(inicio) = linea[desde..].find("](") {
        let marca = desde + inicio;
        // `![texto](dirección)`: sin la admiración es un enlace.
        let es_imagen = linea[desde..marca]
            .rfind('[')
            .is_some_and(|abre| linea[..desde + abre].ends_with('!'));
        desde = marca + 2;
        if !es_imagen {
            continue;
        }
        let Some(fin) = linea[desde..].find(')') else {
            break;
        };
        let enlace = linea[desde..desde + fin].split_whitespace().next();
        hay.push((marca, enlace.unwrap_or_default().trim_matches(['<', '>'])));
        desde += fin + 1;
    }
    let mut desde = 0;
    while let Some(inicio) = linea[desde..].find("<img ") {
        desde += inicio + 5;
        let etiqueta = linea[desde..].split('>').next().unwrap_or_default();
        let suya = [" src=\"", " src='"].into_iter().find_map(|marca| {
            // El espacio de delante puede ser el que va tras `<img`.
            let resto = etiqueta
                .strip_prefix(&marca[1..])
                .or_else(|| etiqueta.split_once(marca).map(|(_, r)| r))?;
            resto.split(['"', '\'']).next()
        });
        hay.extend(suya.map(|enlace| (desde, enlace.trim())));
    }
    hay.sort_by_key(|(donde, _)| *donde);
    hay.into_iter().map(|(_, enlace)| enlace).collect()
}

fn imagen_de_readme(enlace: &str, base: &str) -> Option<String> {
    if enlace.starts_with("https://") {
        let origen = reqwest::Url::parse(base).ok()?;
        let url = reqwest::Url::parse(enlace).ok()?;
        return (url.scheme() == "https"
            && url.origin() == origen.origin()
            && url.path().starts_with(origen.path())
            && url.username().is_empty()
            && url.password().is_none())
        .then(|| url.to_string());
    }
    if enlace.is_empty()
        || enlace.contains(['?', '#', '\\'])
        || enlace.bytes().any(|b| b.is_ascii_control())
    {
        return None;
    }
    let mut ruta = Vec::new();
    for parte in enlace.trim_start_matches('/').split('/') {
        match parte {
            "" => return None,
            "." => {}
            ".." => {
                ruta.pop()?;
            }
            parte => ruta.push(undaload_sources::magnet::encode_component(parte)),
        }
    }
    (!ruta.is_empty()).then(|| format!("{base}{}", ruta.join("/")))
}

/// ¿Se puede buscar en ese catálogo guardado mientras llega el del día?
fn sirve_de_mientras(ruta: &Path) -> bool {
    std::fs::metadata(ruta)
        .and_then(|m| m.modified())
        .is_ok_and(|cuando| cuando.elapsed().is_ok_and(|d| d < DE_MIENTRAS))
}

/// ¿Se ha preguntado ya por ese catálogo? Lo dicen su marca y él mismo. Teniéndolo, una vez al día basta; si no llegó, se
/// vuelve a intentar enseguida.
fn mirado_hace_poco(rastros: &[&Option<PathBuf>], se_tiene: bool) -> bool {
    let vale = if se_tiene {
        VIDA_DEL_INDICE
    } else {
        OTRO_INTENTO_DE_CATALOGO
    };
    rastros.iter().copied().flatten().any(|rastro| {
        std::fs::metadata(rastro)
            .and_then(|m| m.modified())
            .is_ok_and(|cuando| cuando.elapsed().is_ok_and(|d| d < vale))
    })
}

/// Guarda un catálogo recién llegado. Si no se puede, hoy vale el de la memoria, y se quita la marca de que ya se ha mirado:
/// con ella y sin catálogo, al volver a abrir la app no se pediría hasta mañana.
fn guardar_catalogo(donde: &Path, cuerpo: &[u8]) {
    if let Err(e) = undaload_engines::guardado::guardar(donde, cuerpo) {
        undaload_sistema::diario::anotar("fuentes", e);
        let _ = std::fs::remove_file(donde.with_file_name("ultima-comprobacion"));
    }
}

/// Trae un índice y lo guarda en `donde`.
async fn bajar_crudo(
    kind: SourceKind,
    cliente: undaload_sources::net::SourceClient,
    ruta: String,
    donde: Option<PathBuf>,
) -> Result<Arc<Vec<u8>>, String> {
    let respuesta = cliente
        .get(&ruta)
        .await
        .map_err(|error| format!("{}: {}", kind.label(), error.message()))?;
    if !respuesta.ok() {
        return Err(tf!(
            "{} respondió con un error {}",
            kind.label(),
            respuesta.status
        ));
    }
    let cuerpo = respuesta.body;
    if cuerpo.is_empty() {
        return Err(tf!("{} ha dado una lista vacía", kind.label()));
    }
    std::str::from_utf8(&cuerpo).diciendo(
        "fuentes",
        &tf!("No se puede leer la lista de {}", kind.label()),
    )?;
    if let Some(donde) = donde {
        guardar_catalogo(&donde, &cuerpo);
    }
    Ok(Arc::new(cuerpo))
}

/// Trae el catálogo de Homebrew y lo guarda en `donde`.
async fn bajar_casks(
    cliente: undaload_sources::net::SourceClient,
    donde: Option<PathBuf>,
) -> Result<Arc<Vec<undaload_sources::homebrew_casks::Cask>>, String> {
    let no_se_puede = || t!("Homebrew Casks no se puede consultar ahora").to_owned();
    let cuerpo = match cliente.get("/api/cask.json").await {
        Ok(r) if r.ok() => r.body,
        Ok(r) => {
            undaload_sistema::diario::anotar(
                "fuentes",
                format_args!("Homebrew Casks respondió con HTTP {}", r.status),
            );
            return Err(no_se_puede());
        }
        Err(e) => {
            undaload_sistema::diario::anotar("fuentes", e.message());
            return Err(no_se_puede());
        }
    };
    tokio::task::spawn_blocking(move || {
        let texto = std::str::from_utf8(&cuerpo)
            .diciendo("fuentes", t!("No se puede leer la lista de Homebrew Casks"))?;
        let catalogo = undaload_sources::homebrew_casks::parse_catalogo(texto)
            .diciendo("fuentes", t!("Homebrew Casks: su respuesta no se entiende"))?;
        if let Some(donde) = donde {
            guardar_catalogo(&donde, &cuerpo);
        }
        Ok::<_, String>(Arc::new(catalogo))
    })
    .await
    .diciendo("fuentes", t!("No se entiende la lista de Homebrew Casks"))?
}

/// El catálogo de Gutenberg, preparado: el guardado o, si no hay ninguno, el que se baja. Si el guardado no es de esta
/// semana, el nuevo llega por detrás. En memoria solo se queda si no hay dónde guardarlo: son dieciséis megas.
async fn traer_gutenberg(
    cajon: Arc<tokio::sync::Mutex<Option<Arc<String>>>>,
    cliente: undaload_sources::net::SourceClient,
    carpeta: Option<PathBuf>,
) -> Result<Arc<String>, String> {
    // Con el cerrojo cogido: dos búsquedas a la vez no lo bajan dos veces.
    let mut cajon = cajon.lock().await;
    if let Some(suyo) = cajon.as_ref() {
        return Ok(suyo.clone());
    }
    let hace = |ruta: &Path| {
        let cuando = std::fs::metadata(ruta).and_then(|m| m.modified()).ok()?;
        cuando.elapsed().ok()
    };
    let (guardado, intento) = (
        carpeta.as_ref().map(|c| c.join("catalogo")),
        carpeta.as_ref().map(|c| c.join("ultimo-intento")),
    );
    let ruta = guardado.clone();
    let (local, al_dia) = tokio::task::spawn_blocking(move || {
        let ruta = ruta?;
        let suyo = std::fs::read_to_string(&ruta)
            .ok()
            .filter(|t| !t.is_empty())?;
        // El de una versión anterior no dice de qué va cada libro: sirve mientras llega el nuevo.
        let al_dia = hace(&ruta).is_some_and(|d| d < VIDA_DEL_CATALOGO_DE_GUTENBERG)
            && adaptadores::gutenberg::lleva_materias(&suyo);
        Some((Arc::new(suyo), al_dia))
    })
    .await
    .ok()
    .flatten()
    .map_or((None, false), |(suyo, al_dia)| (Some(suyo), al_dia));
    let recien = intento
        .as_deref()
        .and_then(hace)
        .is_some_and(|d| d < OTRO_INTENTO_DE_CATALOGO);
    if al_dia || recien {
        return local.ok_or_else(|| CAIDA.to_owned());
    }
    if let Some(intento) = &intento {
        // Sin apuntarlo se pediría en cada búsqueda. Con el disco lleno sigue valiendo el que hubiera.
        let apuntado = undaload_engines::guardado::guardar(intento, b"pedido")
            .diciendo("fuentes", t!("No se pudo guardar el catálogo de Gutenberg"));
        if let Err(motivo) = apuntado {
            return local.ok_or(motivo);
        }
    }
    let Some(guardado) = guardado else {
        let catalogo = Arc::new(bajar_gutenberg(&cliente).await?);
        *cajon = Some(catalogo.clone());
        return Ok(catalogo);
    };
    let bajar = renovar_gutenberg(cliente, guardado);
    // El de la otra semana sirve ya; el de esta, desde la búsqueda siguiente.
    if let Some(local) = local {
        tokio::spawn(async move {
            if let Err(motivo) = bajar.await {
                undaload_sistema::diario::anotar("fuentes", motivo);
            }
        });
        return Ok(local);
    }
    bajar.await
}

/// Baja el catálogo de Gutenberg y lo guarda.
async fn renovar_gutenberg(
    cliente: undaload_sources::net::SourceClient,
    guardado: PathBuf,
) -> Result<Arc<String>, String> {
    let catalogo = Arc::new(bajar_gutenberg(&cliente).await?);
    let (suyo, intento) = (catalogo.clone(), guardado.with_file_name("ultimo-intento"));
    let escrito = tokio::task::spawn_blocking(move || {
        undaload_engines::guardado::guardar(&guardado, suyo.as_bytes())
    });
    if let Ok(Err(e)) = escrito.await {
        // Esta vez sirve igual; la próxima se vuelve a bajar.
        undaload_sistema::diario::anotar("fuentes", e);
    }
    // Ya está: el siguiente mira la fecha del catálogo y no la del intento.
    let _ = std::fs::remove_file(intento);
    Ok(catalogo)
}

async fn bajar_gutenberg(cliente: &undaload_sources::net::SourceClient) -> Result<String, String> {
    use adaptadores::gutenberg::{CATALOGO, TOPE_DEL_CATALOGO, preparar};
    let comprimido = match cliente.obtener_publico(CATALOGO).await {
        Ok(r) if r.status == 200 => r.body,
        Ok(r) => return Err(tf!("La fuente respondió con un error {}", r.status)),
        Err(e) => return Err(motivo(&e)),
    };
    // Descomprimir y leer veinte megas no se hace en el hilo de la red.
    tokio::task::spawn_blocking(move || {
        use std::io::Read as _;
        let mut csv = String::new();
        flate2::read::MultiGzDecoder::new(comprimido.as_slice())
            .take(TOPE_DEL_CATALOGO as u64)
            .read_to_string(&mut csv)
            .diciendo("fuentes", NO_SE_ENTIENDE)?;
        preparar(&csv).diciendo("fuentes", NO_SE_ENTIENDE)
    })
    .await
    .map_err(|e| undaload_engines::fallos::frase(&e))?
}

/// Deja en `cajon` las aplicaciones de un repositorio: las que ya hay si son de hoy, las del índice
/// guardado o las del que se baja. Si el guardado es de hace unos días, vale mientras llega el de hoy. Del disco o de la
/// red, nada se lee sin pasar la firma y la huella.
async fn cargar_indice(
    cajon: Arc<tokio::sync::Mutex<Catalogo>>,
    bajando: Arc<AtomicBool>,
    cliente: undaload_sources::net::SourceClient,
    carpeta: Option<PathBuf>,
    repositorio: &'static android::Repositorio,
) -> Result<Arc<Vec<android::Aplicacion>>, String> {
    let reciente = |cuando: SystemTime| {
        cuando
            .elapsed()
            .is_ok_and(|pasado| pasado < VIDA_DEL_INDICE)
    };
    // Con el cerrojo cogido: dos búsquedas a la vez no bajan el índice dos veces.
    let mut catalogo = cajon.lock().await;
    if let Some((cuando, apps)) = catalogo.as_ref()
        && reciente(*cuando)
    {
        return Ok(apps.clone());
    }
    let carpeta_guardada = carpeta.clone();
    if let Some(carpeta) = carpeta {
        let guardado = tokio::task::spawn_blocking(move || {
            let cuando = std::fs::metadata(carpeta.join("index.json"))
                .and_then(|m| m.modified())
                .ok()
                .filter(|c| c.elapsed().is_ok_and(|d| d < DE_MIENTRAS))?;
            let entrada = std::fs::read(carpeta.join("entry.jar")).ok()?;
            let cuerpo = std::fs::read(carpeta.join("index.json")).ok()?;
            let indice = android::indice(&entrada, repositorio, ahora()).ok()?;
            let apps = android::aplicaciones(&cuerpo, &indice, repositorio).ok()?;
            Some((cuando, Arc::new(apps)))
        })
        .await
        .ok()
        .flatten();
        if let Some((cuando, apps)) = guardado {
            if reciente(cuando) {
                *catalogo = Some((cuando, apps.clone()));
                return Ok(apps);
            }
            *catalogo = Some((SystemTime::now(), apps.clone()));
            let cajon = cajon.clone();
            tokio::spawn(async move {
                match bajar_indice(cliente, carpeta_guardada, repositorio).await {
                    Ok(apps) => *cajon.lock().await = Some((SystemTime::now(), apps)),
                    Err(motivo) => undaload_sistema::diario::anotar("fuentes", motivo),
                }
            });
            return Ok(apps);
        }
    }
    bajando.store(true, Ordering::Relaxed);
    let apps = bajar_indice(cliente, carpeta_guardada, repositorio).await;
    bajando.store(false, Ordering::Relaxed);
    let apps = apps?;
    *catalogo = Some((SystemTime::now(), apps.clone()));
    Ok(apps)
}

/// Baja el índice de un repositorio, lo comprueba y lo guarda.
async fn bajar_indice(
    cliente: undaload_sources::net::SourceClient,
    carpeta: Option<PathBuf>,
    repositorio: &'static android::Repositorio,
) -> Result<Arc<Vec<android::Aplicacion>>, String> {
    let pedir_bytes = async |ruta: &str| {
        let url = format!("{}{}{ruta}", repositorio.base, repositorio.ruta);
        match cliente.obtener_publico(&url).await {
            Ok(r) if r.status == 200 => Ok(r.body),
            Ok(r) => Err(tf!("La fuente respondió {}", r.status)),
            Err(e) => Err(e.message()),
        }
    };
    let entrada = pedir_bytes("/entry.jar").await?;
    let indice = android::indice(&entrada, repositorio, ahora())?;
    // Solo el de F-Droid son veinte megas: si no ha cambiado, vale el guardado. Que es el mismo lo dice su huella.
    let guardado = carpeta.as_ref().map(|c| c.join("index.json"));
    let de_siempre = indice.sha256.clone();
    let el_mismo = tokio::task::spawn_blocking(move || {
        let cuerpo = std::fs::read(guardado?).ok()?;
        android::es_ese(&cuerpo, &de_siempre).then_some(cuerpo)
    });
    let cuerpo = match el_mismo.await.ok().flatten() {
        Some(cuerpo) => cuerpo,
        None => pedir_bytes(&indice.name).await?,
    };
    // Comprobar, leer y guardar decenas de megas no se hace en el hilo de la red.
    let apps = tokio::task::spawn_blocking(move || {
        let apps = android::aplicaciones(&cuerpo, &indice, repositorio)?;
        if let Some(carpeta) = carpeta {
            // Si no se puede, solo se volverá a bajar.
            let _ = undaload_engines::guardado::guardar(&carpeta.join("entry.jar"), &entrada)
                .and_then(|()| {
                    undaload_engines::guardado::guardar(&carpeta.join("index.json"), &cuerpo)
                });
        }
        Ok::<_, String>(apps)
    })
    .await
    .map_err(|e| undaload_engines::fallos::frase(&e))??;
    Ok(Arc::new(apps))
}

/// ¿Está esta dirección en el propio Mac o en la red de casa?
pub fn en_casa(base: &str) -> bool {
    // La lee la misma biblioteca que luego conecta: en `http://otro.example#@192.168.1.5` el servidor es el otro.
    let entera = if base.contains("://") {
        reqwest::Url::parse(base)
    } else {
        reqwest::Url::parse(&format!("http://{base}"))
    };
    let host = entera.ok().and_then(|u| u.host_str().map(str::to_owned));
    let host = host.as_deref().unwrap_or_default();
    let host = host.trim_start_matches('[').trim_end_matches(']');
    match host.parse::<std::net::IpAddr>() {
        Ok(std::net::IpAddr::V4(ip)) => ip.is_loopback() || ip.is_private() || ip.is_link_local(),
        Ok(std::net::IpAddr::V6(ip)) => {
            ip.is_loopback() || ip.is_unique_local() || ip.is_unicast_link_local()
        }
        Err(_) => {
            let host = host.to_ascii_lowercase();
            host == "localhost" || host.ends_with(".local")
        }
    }
}

/// Direcciones de una fuente, por orden de preferencia.
fn bases(kind: SourceKind) -> Option<&'static [&'static str]> {
    match kind {
        SourceKind::Openface => Some(&["https://openface.co"]),
        _ => adaptadores::bases(kind),
    }
}

/// Los buscadores que dicen cubrirlo todo.
fn es_general(kind: SourceKind) -> bool {
    let _ = kind;
    false
}

/// Fuentes que tienen algo que decir sobre una categoría.
pub fn fuentes_para(categoria: Option<Category>) -> Vec<SourceKind> {
    // El material para crear y lo de Android solo salen de las fuentes que lo tienen: un índice de
    // torrents no distingue ni una textura ni una aplicación de móvil.
    let cerrada = matches!(categoria, Some(Category::Recursos | Category::Android));
    FUENTES
        .into_iter()
        .filter(|kind| match kind {
            _ if cerrada => adaptadores::cubre(*kind, categoria) && !es_general(*kind),
            SourceKind::Openface => {
                matches!(categoria, None | Some(Category::Modelos))
            }

            _ => adaptadores::cubre(*kind, categoria),
        })
        .collect()
}

/// Las que trae la app y se consultan al buscar en todo.
#[must_use]
pub fn encendidas_de_serie(s: &crate::state::State) -> usize {
    fuentes_para(None)
        .into_iter()
        .filter(|k| {
            *k != SourceKind::Propio
                && !crate::fuentes_de_serie::apagada(s, *k)
                && !(*k == SourceKind::Civitai
                    && crate::cuentas::nombre(s, undaload_sources::cuentas::Sitio::Civitai)
                        .is_none())
        })
        .count()
}

/// Confianza de la fuente en la puntuación: catálogos con autor frente a índices abiertos.
fn confianza(kind: SourceKind) -> f64 {
    match kind {
        SourceKind::Openface => 1.0,

        SourceKind::InternetArchive
        | SourceKind::AcademicTorrents
        | SourceKind::Wikisource
        | SourceKind::FossTorrents
        | SourceKind::Nasa
        | SourceKind::Sistemas
        | SourceKind::Kiwix
        | SourceKind::WorldBank
        | SourceKind::PepperCarrot
        | SourceKind::AmbientCg
        | SourceKind::PolyHaven
        | SourceKind::Smithsonian
        | SourceKind::Fdroid
        | SourceKind::IzzyOnDroid
        | SourceKind::OpenAire
        | SourceKind::Mutopia => 0.9,

        SourceKind::HomebrewCasks
        | SourceKind::HomebrewHub
        | SourceKind::MsxDev
        | SourceKind::Mame
        | SourceKind::Aventuras
        | SourceKind::Gallica
        | SourceKind::EuropePmc
        | SourceKind::Met
        | SourceKind::Imslp
        | SourceKind::MitOcw
        | SourceKind::Incompetech
        | SourceKind::GoogleFonts
        | SourceKind::Openclipart
        | SourceKind::Geofabrik => 0.9,
        _ => 0.8,
    }
}

/// Rutas de consulta de una fuente.
fn rutas(kind: SourceKind, texto: &str, categoria: Option<Category>) -> Vec<String> {
    let q = undaload_sources::magnet::encode_component(texto);
    match kind {
        SourceKind::Openface => vec![format!("/api/v1/repos?q={q}&limit=50")],
        SourceKind::GitHub | SourceKind::GitLab => vec![abierto::ruta_busqueda(kind, texto)],
        SourceKind::HuggingFace => vec![huggingface::ruta_busqueda(texto)],
        SourceKind::Homebrew => homebrew::rutas_busqueda(texto),
        _ => adaptadores::rutas(kind, texto, categoria),
    }
}

fn parsear(
    kind: SourceKind,
    cuerpo: &str,
    texto: &str,
    categoria: Option<Category>,
) -> Result<Vec<Resultado>, String> {
    if categoria == Some(Category::Games)
        && let Some(leidos) = adaptadores::parsear_juegos(kind, cuerpo, texto)
    {
        return Ok(leidos?.into_iter().map(de_juego).collect());
    }
    match kind {
        SourceKind::Openface => parse_openface(cuerpo),
        forja if abierto::es_forja(forja) => Ok(abierto::parse_busqueda(forja, cuerpo)?
            .into_iter()
            .map(de_proyecto)
            .collect()),
        _ => {
            let mut leidos = adaptadores::parsear(kind, cuerpo, texto)?;
            // Lo de adultos de Civitai solo cabe donde se ha preguntado por ello.
            leidos
                .retain(|h| !h.procedencia.adulta || adaptadores::civitai_entero(texto, categoria));
            Ok(leidos.into_iter().map(de_hit).collect())
        }
    }
}

/// Un juego con lo que se sabe de él.
pub(crate) fn de_juego((hit, juego): (SearchHit, Juego)) -> Resultado {
    Resultado {
        juego: Some(juego),
        ..de_hit(hit)
    }
}

pub(crate) fn de_hit(hit: SearchHit) -> Resultado {
    Resultado {
        hit,
        score: 0.0,
        proyecto: None,
        juego: None,
        archivos: vec![],
        ficha: obra::Ficha::default(),
        otros_nombres: vec![],
        aviso: None,
        gente: crate::recuento::Cuenta::default(),
    }
}

/// Un proyecto como resultado de búsqueda.
pub fn de_proyecto(p: Proyecto) -> Resultado {
    Resultado {
        hit: undaload_sources::hit::SearchHit {
            title: format!("{}/{}", p.autor, p.nombre),
            source: p.forja,
            category: if p.forja == SourceKind::HuggingFace {
                Category::Modelos
            } else {
                Category::Programas
            },
            category_code: None,
            infohash: None,
            magnet: None,
            torrent_url: None,
            descarga_directa: None,
            idioma: Idioma::NoDice,
            trackers: vec![],
            size: None,
            seeders: None,
            leechers: None,
            file_count: None,
            grabs: None,
            added: p.actualizado,
            imdb_id: None,
            sha256s: vec![],
            quality: None,
            source_url: Some(p.web.clone()),
            private: false,
            trusted: None,
            tambien_en: vec![],
            video: None,
            procedencia: Default::default(),
        },
        score: 0.0,
        archivos: vec![],
        ficha: obra::Ficha::default(),
        otros_nombres: vec![],
        aviso: None,
        gente: crate::recuento::Cuenta::default(),
        juego: None,
        proyecto: Some(p),
    }
}

/// Última versión publicada de un proyecto; `None` si solo publica el código.
pub async fn version(p: &Proyecto, infra: &InfraRed) -> Result<Option<Version>, String> {
    if p.forja == SourceKind::HomebrewCasks {
        let catalogo = infra.catalogo_casks().await?;
        return Ok(undaload_sources::homebrew_casks::version(&catalogo, &p.id));
    }
    let cliente = infra
        .cliente(p.forja)
        .ok_or(t!("Esta fuente no se puede consultar"))?;
    let version = preguntar_version(&cliente, p).await?;
    if se_guarda(p) {
        infra.versiones.apuntar(&p.id, version.clone(), ahora());
    }
    Ok(version)
}

/// La de una ficha que se abre: si ya se preguntó hoy, esa.
pub async fn version_de_hoy(p: &Proyecto, infra: &InfraRed) -> Result<Option<Version>, String> {
    if !se_guarda(p) {
        return version(p, infra).await;
    }
    let cliente = infra
        .cliente(p.forja)
        .ok_or(t!("Esta fuente no se puede consultar"))?;
    version_con(&cliente, p, infra).await
}

/// De los del catálogo se pregunta siempre: sus autores los retiran, y hay que saberlo.
fn se_guarda(p: &Proyecto) -> bool {
    matches!(p.forja, SourceKind::GitHub | SourceKind::GitLab) && !de_catalogo(p)
}

/// Lo que publica, si ya se preguntó hoy. No pregunta nada a nadie.
pub(crate) fn version_recordada(p: &Proyecto, infra: &InfraRed) -> Option<Option<Version>> {
    let sabida = infra.versiones.de(&p.id, ahora()).filter(|s| s.vale);
    sabida.filter(|_| se_guarda(p)).map(|s| s.version)
}

/// Lo que publica uno por el que nadie ha preguntado. Va por donde van las fichas, también en privado, y solo si después
/// quedan preguntas de sobra para lo que pida la persona: buscar, abrir fichas y descargar.
pub(crate) async fn version_si_sobra(p: &Proyecto, infra: &InfraRed) -> Option<Option<Version>> {
    /// De las 55 por hora que se le hacen como mucho a cada una. GitLab cuenta también las búsquedas.
    const PARA_LA_PERSONA: usize = 30;
    let base = bases(p.forja)?.first()?;
    let direccion = format!("{base}{}", abierto::ruta_version(p));
    if infra
        .fichas
        .sobran(&direccion)
        .is_some_and(|quedan| quedan <= PARA_LA_PERSONA)
    {
        return None;
    }
    version_de_hoy(p, infra).await.ok()
}

/// La que ya se sabe de hoy o, si no, la que se pregunta con el cliente de quien busca. Si GitHub no contesta, la de estos
/// días.
pub(crate) async fn version_con(
    cliente: &undaload_sources::net::SourceClient,
    p: &Proyecto,
    infra: &InfraRed,
) -> Result<Option<Version>, String> {
    if !se_guarda(p) {
        return preguntar_version(cliente, p).await;
    }
    let sabida = infra.versiones.de(&p.id, ahora());
    if let Some(suya) = sabida.as_ref().filter(|s| s.vale) {
        return Ok(suya.version.clone());
    }
    match (preguntar_version(cliente, p).await, sabida) {
        (Ok(version), _) => {
            infra.versiones.apuntar(&p.id, version.clone(), ahora());
            Ok(version)
        }
        (Err(_), Some(vieja)) => Ok(vieja.version),
        (Err(motivo), None) => Err(motivo),
    }
}

async fn preguntar_version(
    cliente: &undaload_sources::net::SourceClient,
    p: &Proyecto,
) -> Result<Option<Version>, String> {
    use undaload_sources::net::client::SourceError;
    match cliente.get(&abierto::ruta_version(p)).await {
        Ok(r) if r.ok() => {
            abierto::parse_version(p, &r.body_text()).diciendo("fuentes", NO_SE_ENTIENDE)
        }
        // De uno del catálogo se pregunta por la lista de versiones, que existe aunque esté vacía: si no
        // está es que ya no está el proyecto.
        Ok(r) if de_catalogo(p) && matches!(r.status, 404 | 410 | 451) => {
            Err(retirado(r.status).to_owned())
        }
        Err(SourceError::Http {
            status: s @ (404 | 410 | 451),
        }) if de_catalogo(p) => Err(retirado(s).to_owned()),
        // GitHub contesta así cuando no hay ninguna versión publicada.
        Ok(r) if r.status == 404 => Ok(None),
        Err(SourceError::Http { status: 404 }) => Ok(None),
        Ok(r) => Err(tf!("La fuente respondió con un error {}", r.status)),
        // GitHub no pide comprobaciones: contesta así al que ha gastado sus preguntas de la hora.
        Err(e) if de_catalogo(p) && motivo(&e) == COMPROBACION => Err(SATURADA.to_owned()),
        Err(e) => Err(motivo(&e)),
    }
}

fn de_catalogo(p: &Proyecto) -> bool {
    let _ = p;
    false
}

/// Lo que se dice de un proyecto del catálogo que ha desaparecido desde que se comprobó.
pub(crate) const RETIRADO: &str = "Sus autores lo han retirado: ya no está donde lo publicaban";
pub(crate) const RETIRADO_POR_AVISO: &str = "GitHub lo ha retirado por un aviso legal";

fn retirado(estado: u16) -> &'static str {
    if estado == 451 {
        RETIRADO_POR_AVISO
    } else {
        RETIRADO
    }
}

/// Pregunta a un indexador quién es, antes de guardarlo.
pub async fn comprobar_indexador(
    config: &TorznabConfig,
    infra: &InfraRed,
) -> Result<String, String> {
    let cliente = infra.cliente_indexador(config)?;
    torznab::comprobar(&cliente, config)
        .await
        .map(|c| c.nombre)
        .map_err(|e| sin_prefijo(&e))
}

/// Lee un canal RSS o Atom: cómo se llama y qué trae. Los errores no repiten la dirección, que puede
/// llevar una clave.
pub async fn canal(url: &str, infra: &InfraRed) -> Result<(String, Vec<Resultado>), String> {
    let url = url.trim();
    let (esquema, resto) = url
        .split_once("://")
        .filter(|(e, _)| matches!(*e, "http" | "https"))
        .ok_or(t!("La dirección tiene que empezar por https://"))?;
    if esquema != "https" && !en_casa(url) {
        return Err(t!("Una dirección fuera de tu red tiene que empezar por https://").to_owned());
    }
    let corte = resto.find(['/', '?']).unwrap_or(resto.len());
    let (servidor, ruta) = resto.split_at(corte);
    if servidor.is_empty() || servidor.contains('@') {
        return Err(t!("La dirección no está completa").to_owned());
    }
    let ruta = if ruta.starts_with('/') {
        ruta.to_owned()
    } else {
        format!("/{ruta}")
    };
    let cliente = infra.cliente_en(SourceKind::Torznab, vec![format!("{esquema}://{servidor}")]);
    let cuerpo = pedir(&cliente, &ruta).await?;
    let hits = torznab::parse_feed(&cuerpo).diciendo(
        "canales",
        t!("Eso no es un canal de noticias (RSS ni Atom)"),
    )?;
    let nombre = titulo_del_canal(&cuerpo).unwrap_or_else(|| servidor.to_owned());
    let mut leidos: Vec<Resultado> = hits.into_iter().map(de_hit).collect();
    limpiar(&mut leidos);
    for r in &mut leidos {
        r.hit.ensure_magnet();
        poner_ficha(r);
    }
    Ok((nombre, leidos))
}

/// El título del canal es el primero, antes de cualquier elemento.
fn titulo_del_canal(cuerpo: &str) -> Option<String> {
    let cabeza = &cuerpo[..cuerpo
        .find("<item")
        .or_else(|| cuerpo.find("<entry"))
        .unwrap_or(cuerpo.len())];
    let desde = cabeza.find("<title")?;
    let dentro = &cabeza[desde + cabeza[desde..].find('>')? + 1..];
    let texto = dentro[..dentro.find("</title")?]
        .trim()
        .trim_start_matches("<![CDATA[")
        .trim_end_matches("]]>")
        .replace("&amp;", "&");
    let limpio: String = texto.chars().filter(|c| !c.is_control()).take(80).collect();
    (!limpio.trim().is_empty()).then(|| limpio.trim().to_owned())
}

/// Consulta los indexadores de la persona, todos a la vez.
pub async fn consultar_indexadores(
    indexadores: Vec<TorznabConfig>,
    texto: String,
    categoria: Option<Category>,
    infra: Arc<InfraRed>,
) -> Result<Lote, String> {
    consultar_cada_indexador(indexadores, texto, categoria, infra, |_, _| {}).await
}

/// Como [`consultar_indexadores`], contando según llega lo que dice cada uno: su identificador y cuántos
/// ha dado, o por qué no ha podido.
pub async fn consultar_cada_indexador(
    indexadores: Vec<TorznabConfig>,
    texto: String,
    categoria: Option<Category>,
    infra: Arc<InfraRed>,
    contar: impl Fn(String, Result<usize, String>),
) -> Result<Lote, String> {
    let mut tareas = tokio::task::JoinSet::new();
    let indexadores = indexadores
        .into_iter()
        .filter(|_| !rank::consulta_vetada(&texto, categoria));
    for config in indexadores {
        let (texto, infra) = (texto.clone(), infra.clone());
        tareas.spawn(async move {
            let id = config.id.clone();
            let fin = consultar_indexador(Box::new(config), 0, &texto, categoria, &infra).await;
            (id, fin)
        });
    }
    let (mut todo, mut fallo) = (Lote::default(), None);
    while let Some(fin) = tareas.join_next().await {
        let fin = match fin {
            Ok((id, fin)) => {
                let dicho = fin.as_ref().map(|lote| lote.resultados.len());
                contar(id, dicho.map_err(Clone::clone));
                fin
            }
            Err(e) => Err(undaload_engines::fallos::frase(&e)),
        };
        match fin {
            Ok(lote) => {
                todo.resultados.extend(lote.resultados);
                todo.siguientes.extend(lote.siguientes);
                todo.libro = todo.libro.con(&lote.libro);
            }
            Err(error) => fallo = Some(error),
        }
    }
    match fallo {
        Some(error) if todo.resultados.is_empty() => Err(error),
        _ => Ok(todo),
    }
}

/// Lo que da un indexador que aún no se ha añadido, entero: sobre eso se decide si se admite.
pub(crate) async fn probar_indexador(
    config: &TorznabConfig,
    texto: &str,
    infra: &InfraRed,
) -> Result<Vec<SearchHit>, String> {
    let cliente = infra.cliente_indexador(config)?;
    torznab::buscar_paginado(&cliente, config, texto, None, None, None)
        .await
        .map_err(|e| format!("{}: {}", config.nombre, sin_prefijo(&e)))
}

/// Un indexador, saltándose las `desde` primeras.
pub(crate) async fn consultar_indexador(
    config: Box<TorznabConfig>,
    desde: u32,
    texto: &str,
    categoria: Option<Category>,
    infra: &InfraRed,
) -> Result<Lote, String> {
    /// Con menos filas que estas, ningún indexador está dando una página a medias.
    const DE_UNA_PAGINA: usize = 50;
    let cliente = infra.cliente_indexador(&config)?;
    let salto = (desde > 0).then_some(desde);
    let mut hits = torznab::buscar_paginado(&cliente, &config, texto, categoria, None, salto)
        .await
        .map_err(|e| format!("{}: {}", config.nombre, sin_prefijo(&e)))?;
    // Con eso escrito no tiene nada: se le pregunta como a las demás fuentes, de lo que menos cambia a lo que más.
    let mut texto = Cow::Borrowed(texto);
    if hits.is_empty() && salto.is_none() {
        for otra in variantes::de(&texto, true, crate::rondas::se_junta(categoria)) {
            // Que falle esta no quita que haya contestado a lo escrito.
            let suya = torznab::buscar_paginado(&cliente, &config, &otra, categoria, None, None);
            hits = suya.await.unwrap_or_default();
            if !hits.is_empty() {
                texto = Cow::Owned(otra);
                break;
            }
        }
    }
    let texto = &*texto;
    let mut lote = Lote::default();
    lote.libro.de(SourceKind::Torznab).llegaron = hits.len();
    if hits.len() >= DE_UNA_PAGINA {
        lote.siguientes.push(Siguiente {
            kind: SourceKind::Torznab,
            texto: texto.to_owned(),
            categoria,
            paso: Paso::Indexador {
                config,
                desde: desde.saturating_add(u32::try_from(hits.len()).unwrap_or(u32::MAX)),
            },
        });
    }
    lote.resultados = hits.into_iter().map(de_hit).collect();
    Ok(lote.sin_lo_vetado(rank::donde_se_busca(texto, categoria)))
}

/// Lo que dio aMule, en la forma de las demás fuentes: lo que puede ser de la categoría y lo que por su
/// extensión es de otra.
pub fn de_ed2k(
    dados: Vec<ResultadoEd2k>,
    categoria: Option<Category>,
) -> (Vec<Resultado>, Vec<Resultado>) {
    let (suyos, otros): (Vec<_>, Vec<_>) = dados
        .into_iter()
        .partition(|r| categoria.is_none_or(|c| encaja(c, categoria_por_extension(&r.nombre))));
    let leer = |dados: Vec<ResultadoEd2k>| {
        dados
            .into_iter()
            .map(|r| {
                let propia = categoria_por_extension(&r.nombre);
                // Buscando en una categoría que el archivo no confirma ni desmiente, no se le pone.
                let propia = match categoria {
                    Some(c) if c != propia && encaja(c, propia) => Category::Otros,
                    _ => propia,
                };
                Resultado {
                    proyecto: None,
                    juego: None,
                    hit: SearchHit {
                        idioma: undaload_sources::idioma::detectar(&r.nombre),
                        title: r.nombre,
                        source: SourceKind::Ed2k,
                        category: propia,
                        category_code: None,
                        infohash: None,
                        torrent_url: None,
                        descarga_directa: None,
                        magnet: Some(r.enlace),
                        trackers: vec![],
                        size: Some(r.tamano),
                        seeders: r.fuentes,
                        leechers: None,
                        file_count: Some(1),
                        grabs: None,
                        added: None,
                        imdb_id: None,
                        sha256s: vec![],
                        quality: None,
                        source_url: None,
                        private: false,
                        trusted: None,
                        tambien_en: vec![],
                        video: None,
                        procedencia: Default::default(),
                    },
                    score: 0.0,
                    archivos: vec![],
                    ficha: obra::Ficha::default(),
                    otros_nombres: r.otros_nombres,
                    aviso: r.aviso,
                    gente: crate::recuento::Cuenta::default(),
                }
            })
            .collect()
    };
    (leer(suyos), leer(otros))
}

/// ¿Puede ser de la categoría `pedida` un archivo que por su extensión es de `propia`? eD2k no la dice,
/// así que solo se aparta lo que no puede ser: una canción no es una película, pero un vídeo puede ser
/// anime o para adultos, y un comprimido, casi cualquier cosa.
fn encaja(pedida: Category, propia: Category) -> bool {
    pedida == propia
        || match pedida {
            Category::Anime => matches!(propia, Category::Movies | Category::Tv | Category::Otros),
            Category::Adult => !matches!(propia, Category::Music | Category::Modelos),
            Category::Games => matches!(propia, Category::Programas | Category::Otros),
            Category::Libros | Category::Programas => propia == Category::Otros,
            // Por la extensión no se sabe si una imagen o un comprimido es material para crear.
            _ => false,
        }
}

/// eD2k no dice de qué es cada archivo: lo dice su extensión.
pub(crate) fn categoria_por_extension(nombre: &str) -> Category {
    let extension = nombre
        .rsplit_once('.')
        .map(|(_, e)| e.to_ascii_lowercase())
        .unwrap_or_default();
    match extension.as_str() {
        e if formatos::es(e, &[Familia::Video]) => {
            let serie = undaload_sources::hit::parse_quality(nombre);
            if serie.season.is_some() && serie.episode.is_some() {
                Category::Tv
            } else {
                Category::Movies
            }
        }
        e if formatos::es(e, &[Familia::Musica]) => Category::Music,
        "gguf" | "safetensors" => Category::Modelos,
        "epub" | "pdf" | "mobi" | "azw" | "azw3" | "fb2" | "djvu" | "zim" | "lit" | "cbr"
        | "cbz" => Category::Libros,
        "exe" | "msi" | "dmg" | "pkg" | "deb" | "rpm" | "appimage" => Category::Programas,
        "apk" | "xapk" => Category::Android,
        _ => Category::Otros,
    }
}

/// ¿Se queda este resultado al buscar en `pedida`? Lo que la fuente dice que es de otra cosa, fuera.
/// Lo que nadie ha dicho de qué es (una plataforma, un agregador sin categoría) se queda como
/// «Otros»: solo se aparta lo que se sabe que no es.
fn puede_ser(kind: SourceKind, pedida: Category, hit: &mut SearchHit) -> bool {
    if hit.category == pedida {
        return true;
    }
    let sin_decir = kind.es_plataforma() || es_general(kind);
    sin_decir && hit.category == Category::Otros
}

fn sin_prefijo(error: &str) -> String {
    error.trim_start_matches("torznab: ").to_owned()
}

/// Consulta una fuente y se queda con lo que es de la categoría.
pub async fn consultar(
    kind: SourceKind,
    texto: &str,
    categoria: Option<Category>,
    infra: &InfraRed,
) -> Result<Vec<Resultado>, String> {
    consultar_lote(kind, texto, categoria, infra)
        .await
        .map(|lote| lote.resultados)
}

/// Lo que se espera a una fuente. A las que se buscan en su índice, lo que tarde en bajar: cortarlas a medias diría que
/// han fallado.
pub(crate) fn plazo_para(kind: SourceKind, plazo: Duration) -> Duration {
    if android::repositorio(kind).is_some() {
        plazo.max(PLAZO_INDICE)
    } else {
        plazo
    }
}

/// Consulta una fuente: lo que da, lo que aparta y por dónde se sigue.
pub async fn consultar_lote(
    kind: SourceKind,
    texto: &str,
    categoria: Option<Category>,
    infra: &InfraRed,
) -> Result<Lote, String> {
    consultar_con_paciencia(kind, texto, categoria, infra, Duration::ZERO).await
}

/// Lo que tiene una fuente de un tema, que va dicho de una o de varias maneras, con la más suya delante: «cuentos infantiles»,
/// «children's stories». La que clasifica lo que tiene busca por su clasificación, en el idioma pedido y, si no hay nada, en
/// todos; a las demás se les pregunta con esas palabras.
pub(crate) async fn consultar_por_tema(
    kind: SourceKind,
    maneras: &[String],
    categoria: Option<Category>,
    idioma: Option<String>,
    infra: &InfraRed,
) -> Result<Lote, String> {
    if infra.apagada(kind) {
        return Ok(Lote::default());
    }
    let vetada = |m: &String| rank::consulta_vetada(m, categoria);
    let Some(primera) = maneras.first().filter(|_| !maneras.iter().any(vetada)) else {
        return Ok(Lote::default());
    };
    let consulta = adaptadores::lenguas::en_la_que_pide(idioma, async {
        let tandas = adaptadores::rutas_de_tema(kind, maneras, categoria);
        let mut lote = Lote::default();
        if tandas.is_empty() {
            /// En las que buscan por el título: con la suya y con otra.
            const CON_PALABRAS: usize = 2;
            for manera in maneras.iter().take(CON_PALABRAS) {
                lote = consultar_lote_sin_plazo(kind, manera, categoria, infra).await?;
                if !lote.resultados.is_empty() {
                    break;
                }
            }
        }
        for rutas in tandas {
            let rutas = rutas.into_iter().map(|ruta| (ruta.clone(), ruta, 1));
            lote = pedir_paginas(kind, primera, categoria, rutas.collect(), infra).await?;
            if !lote.resultados.is_empty() {
                break;
            }
        }
        Ok::<Lote, String>(lote)
    });
    let plazo = plazo_para(kind, infra.plazo_de_una_fuente());
    let lote = con_plazo_de_fuente(kind, infra, plazo, consulta).await?;
    Ok(lote.sin_lo_vetado(rank::donde_se_busca(primera, categoria)))
}

/// Lo mismo que [`consultar_lote`], esperándola al menos eso.
pub(crate) async fn consultar_con_paciencia(
    kind: SourceKind,
    texto: &str,
    categoria: Option<Category>,
    infra: &InfraRed,
    al_menos: Duration,
) -> Result<Lote, String> {
    con_plazo_de_fuente(
        kind,
        infra,
        plazo_para(kind, infra.plazo_de_una_fuente()).max(al_menos),
        consultar_lote_sin_plazo(kind, texto, categoria, infra),
    )
    .await
    .map(|lote| lote.sin_lo_vetado(rank::donde_se_busca(texto, categoria)))
}

async fn con_plazo_de_fuente<T>(
    kind: SourceKind,
    infra: &InfraRed,
    plazo: Duration,
    consulta: impl std::future::Future<Output = Result<T, String>>,
) -> Result<T, String> {
    match tokio::time::timeout(plazo, consulta).await {
        Ok(resultado) => resultado,
        Err(_) => {
            infra
                .salud
                .record_failure(kind, undaload_sources::health::SourceStatus::Timeout);
            Err(CAIDA.to_owned())
        }
    }
}

async fn consultar_lote_sin_plazo(
    kind: SourceKind,
    texto: &str,
    categoria: Option<Category>,
    infra: &InfraRed,
) -> Result<Lote, String> {
    if infra.apagada(kind) || rank::consulta_vetada(texto, categoria) {
        return Ok(Lote::default());
    }
    let texto = rank::consulta_para_fuentes(texto, categoria);
    if matches!(
        kind,
        SourceKind::FreeProgrammingBooks | SourceKind::OpenStax
    ) {
        let hits = consultar_catalogo_libros(kind, &texto, infra).await?;
        let resultados: Vec<Resultado> = hits.into_iter().map(de_hit).collect();
        let mut lote = Lote::default();
        lote.libro.de(kind).llegaron = resultados.len();
        lote.resultados = resultados;
        return Ok(lote);
    }
    if kind == SourceKind::HomebrewCasks {
        let catalogo = infra.catalogo_casks().await?;
        let mut encontrados = undaload_sources::homebrew_casks::buscar(&catalogo, &texto);
        if encontrados.is_empty() {
            for variante in variantes_en_ingles(&texto, categoria, infra).await {
                encontrados = undaload_sources::homebrew_casks::buscar(&catalogo, &variante);
                if !encontrados.is_empty() {
                    break;
                }
            }
        }
        let resultados = encontrados
            .into_iter()
            .map(|c| de_proyecto(c.proyecto.clone()))
            .collect::<Vec<_>>();
        let mut lote = Lote::default();
        lote.libro.de(kind).llegaron = resultados.len();
        lote.resultados = resultados;
        return Ok(lote);
    }
    if kind == SourceKind::Sistemas {
        let resultados = consultar_sistemas(&texto, categoria, infra).await?;
        let mut lote = Lote::default();
        lote.libro.de(kind).llegaron = resultados.len();
        lote.resultados = resultados;
        return Ok(lote);
    }
    if categoria == Some(Category::Games)
        && let Some(fin) = crate::juegos::consultar(kind, &texto, infra).await
    {
        let mut resultados = fin?;
        if resultados.is_empty() && pide_reintento_en_ingles(kind) && kind != SourceKind::MsxDev {
            for variante in variantes_en_ingles(&texto, categoria, infra).await {
                if let Some(reintentado) = crate::juegos::consultar(kind, &variante, infra).await {
                    resultados = reintentado?;
                    if !resultados.is_empty() {
                        break;
                    }
                }
            }
        }
        let mut lote = Lote::default();
        lote.libro.de(kind).llegaron = resultados.len();
        lote.resultados = resultados;
        return Ok(lote);
    }
    if kind == SourceKind::GitHub && categoria == Some(Category::Android) {
        return de_github::de_android(&texto, infra).await;
    }
    if let Some(repositorio) = android::repositorio(kind) {
        let mut pedir = std::pin::pin!(infra.aplicaciones(repositorio));
        let apps = match tokio::time::timeout(SE_NOTA, &mut pedir).await {
            Ok(apps) => apps?,
            Err(_) => {
                // Una parte vacía: hace que se vuelva a mirar qué falta, y que se diga que su índice está bajando.
                adelantar(Lote::default());
                pedir.await?
            }
        };
        let mut encontrados = android::buscar(&apps, &texto, repositorio);
        if encontrados.is_empty() && pide_reintento_en_ingles(kind) {
            for variante in variantes_en_ingles(&texto, categoria, infra).await {
                encontrados = android::buscar(&apps, &variante, repositorio);
                if !encontrados.is_empty() {
                    break;
                }
            }
        }
        let resultados: Vec<Resultado> = encontrados.into_iter().map(de_hit).collect();
        let mut lote = Lote::default();
        lote.libro.de(kind).llegaron = resultados.len();
        lote.resultados = resultados;
        return Ok(lote);
    }
    if kind == SourceKind::Met {
        let lote = consultar_met(&texto, infra).await?;
        if !lote.resultados.is_empty() {
            return Ok(lote);
        }
        for variante in variantes_en_ingles(&texto, categoria, infra).await {
            let reintentado = consultar_met(&variante, infra).await?;
            if !reintentado.resultados.is_empty() {
                return Ok(reintentado);
            }
        }
        return Ok(lote);
    }
    let primeras = rutas(kind, &texto, categoria)
        .into_iter()
        .map(|ruta| (ruta.clone(), ruta, 1));
    let primeras: Vec<_> = primeras.collect();
    let en_todos = primeras.iter().filter_map(|(ruta, ..)| {
        let libre = adaptadores::en_cualquier_idioma(kind, ruta)?;
        Some((libre.clone(), libre, 1))
    });
    let en_todos: Vec<_> = en_todos.collect();
    let mut lote = pedir_paginas(kind, &texto, categoria, primeras, infra).await?;
    if lote.resultados.is_empty() && adaptadores::sigue_en_todos(kind) && !en_todos.is_empty() {
        lote = pedir_paginas(kind, &texto, categoria, en_todos, infra).await?;
    }
    if !lote.resultados.is_empty() || !pide_reintento_en_ingles(kind) {
        return Ok(lote);
    }
    for variante in variantes_en_ingles(&texto, categoria, infra).await {
        let primeras = rutas(kind, &variante, categoria)
            .into_iter()
            .map(|ruta| (ruta.clone(), ruta, 1));
        let reintentado =
            pedir_paginas(kind, &variante, categoria, primeras.collect(), infra).await?;
        if !reintentado.resultados.is_empty() {
            return Ok(reintentado);
        }
    }
    Ok(lote)
}

async fn consultar_catalogo_libros(
    kind: SourceKind,
    texto: &str,
    infra: &InfraRed,
) -> Result<Vec<SearchHit>, String> {
    let cuerpo = match kind {
        SourceKind::FreeProgrammingBooks => {
            let libros = infra.catalogo_crudo(&indices::FPB_LIBROS).await?;
            let cursos_en = infra.catalogo_crudo(&indices::FPB_CURSOS_EN).await?;
            let cursos_es = infra.catalogo_crudo(&indices::FPB_CURSOS_ES).await?;
            // La de su idioma, si la hay. Sin ella salen los demás.
            let suya = [
                ("es", "<!-- fpb:libros-es -->", &indices::FPB_LIBROS_ES),
                ("zh", "<!-- fpb:libros-zh -->", &indices::FPB_LIBROS_ZH),
            ]
            .into_iter()
            .find(|(codigo, ..)| adaptadores::lenguas::se_busca_en(codigo));
            let suyos = match suya {
                Some((_, marca, lista)) => (infra.catalogo_crudo(lista).await)
                    .map(|cuerpo| format!("{marca}\n{}\n", String::from_utf8_lossy(&cuerpo)))
                    .unwrap_or_default(),
                None => String::new(),
            };
            let texto_de = |cuerpo: &[u8]| {
                std::str::from_utf8(cuerpo).map(str::to_owned).diciendo(
                    "fuentes",
                    t!("No se puede leer la lista de Free Programming Books"),
                )
            };
            format!(
                "{suyos}<!-- fpb:libros -->\n{}\n<!-- fpb:cursos-en -->\n{}\n<!-- fpb:cursos-es -->\n{}",
                texto_de(&libros)?,
                texto_de(&cursos_en)?,
                texto_de(&cursos_es)?,
            )
        }
        SourceKind::OpenStax => {
            let cuerpo = infra.catalogo_crudo(&indices::OPENSTAX).await?;
            std::str::from_utf8(&cuerpo)
                .map(str::to_owned)
                .diciendo("fuentes", t!("No se puede leer la lista de OpenStax"))?
        }
        _ => return Err(tf!("{} no tiene una lista de libros", kind.label())),
    };
    let texto = texto.to_owned();
    tokio::task::spawn_blocking(move || adaptadores::parsear(kind, &cuerpo, &texto))
        .await
        .diciendo(
            "fuentes",
            &tf!("No se entiende la lista de {}", kind.label()),
        )?
}

fn pide_reintento_en_ingles(kind: SourceKind) -> bool {
    matches!(
        kind,
        SourceKind::Nasa
            | SourceKind::AmbientCg
            | SourceKind::Mutopia
            | SourceKind::IzzyOnDroid
            | SourceKind::Homebrew
            | SourceKind::HomebrewCasks
            | SourceKind::HomebrewHub
            | SourceKind::MsxDev
            | SourceKind::Met
            | SourceKind::Geofabrik
            | SourceKind::Incompetech
            | SourceKind::Openclipart
            | SourceKind::Smithsonian
            | SourceKind::WorldBank
    )
}

/// Títulos alternativos de Wikidata y sustituciones locales pequeñas; nunca se usa un traductor web.
pub(crate) async fn variantes_en_ingles(
    texto: &str,
    _categoria: Option<Category>,
    infra: &InfraRed,
) -> Vec<String> {
    let mut variantes = Vec::new();
    let (nombres, _) = otros_nombres(texto, infra).await;
    for nombre in nombres {
        if nombre != texto && nombre.chars().any(|c| c.is_ascii_alphabetic()) {
            variantes.push(nombre);
        }
    }
    if let Some(traducido) = traducir_categorias(texto)
        && !variantes.contains(&traducido)
    {
        variantes.push(traducido);
    }
    variantes.truncate(2);
    variantes
}

const FRASES_EN_INGLES: [(&str, &str); 10] = [
    ("cambio climático", "climate change"),
    ("mapas sin conexión", "offline maps"),
    ("música clásica", "classical music"),
    ("editor de vídeo", "video editor"),
    ("editor de imágenes", "image editor"),
    ("editor de imagen", "image editor"),
    ("juego de estrategia", "strategy game"),
    ("lector de pdf", "pdf reader"),
    ("grabadora de audio", "audio recorder"),
    ("radio en español", "spanish radio"),
];

const CATEGORIAS_EN_INGLES: [(&str, &str); 73] = [
    ("madera", "wood"),
    ("serpiente", "snake"),
    ("piedra", "stone"),
    ("agua", "water"),
    ("cielo", "sky"),
    ("mar", "sea"),
    ("montaña", "mountains"),
    ("montañas", "mountains"),
    ("tierra", "earth"),
    ("mapa", "map"),
    ("antiguo", "old"),
    ("antigua", "old"),
    ("antiguos", "old"),
    ("antiguas", "old"),
    ("arte", "art"),
    ("mexicano", "mexican"),
    ("mexicana", "mexican"),
    ("pintura", "painting"),
    ("flor", "flower"),
    ("flores", "flowers"),
    ("pájaro", "bird"),
    ("pájaros", "birds"),
    ("textura", "texture"),
    ("texturas", "textures"),
    ("modelo", "model"),
    ("modelos", "models"),
    ("partitura", "score"),
    ("partituras", "scores"),
    ("tipografía", "font"),
    ("tipografías", "fonts"),
    ("vídeo", "video"),
    ("vídeos", "videos"),
    ("misión", "mission"),
    ("luna", "moon"),
    ("telescopio", "telescope"),
    ("satélite", "satellite"),
    ("exploración", "exploration"),
    ("marte", "mars"),
    ("cambio", "change"),
    ("climático", "climate"),
    ("libro", "book"),
    ("libros", "books"),
    ("conexión", "connection"),
    ("español", "spanish"),
    ("española", "spanish"),
    ("aventura", "adventure"),
    ("juego", "game"),
    ("juegos", "games"),
    ("puzle", "puzzle"),
    ("naves", "ships"),
    ("estrategia", "strategy"),
    ("ladrillo", "brick"),
    ("tela", "fabric"),
    ("canciones", "songs"),
    ("violín", "violin"),
    ("orquesta", "orchestra"),
    ("música", "music"),
    ("clásica", "classical"),
    ("botánica", "botany"),
    ("fotografía", "photography"),
    ("histórica", "historic"),
    ("fósil", "fossil"),
    ("escultura", "sculpture"),
    ("vehículo", "vehicle"),
    ("instrumento", "instrument"),
    ("musical", "musical"),
    ("mapas", "maps"),
    ("apolo", "apollo"),
    ("lector", "reader"),
    ("grabadora", "recorder"),
    ("imágenes", "images"),
    ("energía", "energy"),
    ("energia", "energy"),
];

fn traducir_categorias(texto: &str) -> Option<String> {
    let mut traducido = String::new();
    let mut palabra = String::new();
    let original = texto.to_lowercase();
    let mut plegado = original.clone();
    for (es, en) in FRASES_EN_INGLES {
        plegado = plegado.replace(es, en);
    }
    for ch in plegado.chars().chain(std::iter::once(' ')) {
        if ch.is_alphanumeric() {
            palabra.push(ch);
        } else {
            if !palabra.is_empty() {
                let english = CATEGORIAS_EN_INGLES
                    .iter()
                    .find(|(es, _)| *es == palabra)
                    .map_or(palabra.as_str(), |(_, en)| *en);
                traducido.push_str(english);
                palabra.clear();
            }
            traducido.push(ch);
        }
    }
    let traducido = traducido.trim().to_owned();
    (traducido != original.trim()).then_some(traducido)
}

#[cfg(test)]
mod pruebas_traduccion_local {
    use super::{SourceKind, adaptadores, traducir_categorias};

    #[test]
    fn sustituye_solo_palabras_de_la_tabla_local() {
        assert_eq!(
            traducir_categorias("madera de mapa antiguo"),
            Some("wood de map old".to_owned())
        );
        assert_eq!(
            traducir_categorias("marco de madera"),
            Some("marco de wood".to_owned())
        );
        assert_eq!(traducir_categorias("agua"), Some("water".to_owned()));
        assert_eq!(traducir_categorias("piedra"), Some("stone".to_owned()));
        assert_eq!(
            traducir_categorias("mapas sin conexión"),
            Some("offline maps".to_owned())
        );
        assert_eq!(
            traducir_categorias("cambio climático"),
            Some("climate change".to_owned())
        );
        assert_eq!(
            traducir_categorias("energía solar"),
            Some("energy solar".to_owned())
        );
        assert_eq!(
            traducir_categorias("editor de vídeo"),
            Some("video editor".to_owned())
        );
        assert_eq!(
            traducir_categorias("juego de estrategia"),
            Some("strategy game".to_owned())
        );
        assert_eq!(
            traducir_categorias("lector de PDF"),
            Some("pdf reader".to_owned())
        );
        assert_eq!(
            traducir_categorias("grabadora de audio"),
            Some("audio recorder".to_owned())
        );
        assert_eq!(
            traducir_categorias("radio en español"),
            Some("spanish radio".to_owned())
        );
    }

    #[test]
    fn banco_mundial_consulta_los_catalogos_espanol_e_ingles() {
        assert_eq!(
            adaptadores::rutas(SourceKind::WorldBank, "solar energy", None),
            [
                "/v2/es/indicator?format=json&source=2&per_page=2000",
                "/v2/en/indicator?format=json&source=2&per_page=2000",
            ]
        );
    }
}

#[cfg(test)]
mod pruebas_casks_locales {
    use super::*;

    #[tokio::test]
    async fn reusa_el_indice_reciente_sin_consultar_la_red() {
        let carpeta = std::env::temp_dir().join(format!(
            "undaload-casks-cache-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .expect("hora del sistema")
                .as_nanos()
        ));
        let indice = carpeta.join("homebrew-casks");
        std::fs::create_dir_all(&indice).expect("carpeta temporal");
        std::fs::write(
            indice.join("catalogo.json"),
            r#"[{"token":"editor","name":["Editor"],"desc":"Editor de vídeo","homepage":"https://editor.example/","url":"https://editor.example/Editor.zip","version":"2.0","sha256":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"}]"#,
        )
        .expect("índice local");
        std::fs::write(indice.join("ultima-comprobacion"), b"consulta reciente")
            .expect("marca local");

        let resultado = InfraRed::nueva()
            .con_indices(carpeta.clone())
            .catalogo_casks()
            .await
            .expect("índice guardado");

        assert_eq!(resultado.len(), 1);
        assert_eq!(resultado[0].proyecto.id, "editor");
        std::fs::remove_dir_all(carpeta).expect("limpieza temporal");
    }

    #[test]
    fn el_de_hace_un_mes_vale_mientras_llega_el_de_hoy_y_el_de_hace_tres_no() {
        let ruta =
            std::env::temp_dir().join(format!("undaload-de-mientras-{}", std::process::id()));
        let de_hace = |dias: u64| {
            std::fs::write(&ruta, b"[]").expect("se escribe");
            let cuando = SystemTime::now() - Duration::from_secs(dias * 24 * 60 * 60);
            let abierto = std::fs::File::options().write(true).open(&ruta);
            abierto
                .and_then(|a| a.set_modified(cuando))
                .expect("se le cambia la fecha");
            sirve_de_mientras(&ruta)
        };
        assert!(de_hace(2) && de_hace(30));
        assert!(!de_hace(90));
        std::fs::remove_file(&ruta).expect("se borra");
        assert!(!sirve_de_mientras(&ruta));
    }

    /// El primer intento puede fallar por un corte de red: no se puede quedar un día entero sin él.
    #[test]
    fn sin_catalogo_se_vuelve_a_pedir_a_los_diez_minutos_y_teniendolo_al_dia_siguiente() {
        let marca = std::env::temp_dir().join(format!("undaload-mirado-{}", std::process::id()));
        let hace = |minutos: u64, se_tiene: bool| {
            std::fs::write(&marca, b"x").expect("se escribe");
            let cuando = SystemTime::now() - Duration::from_secs(minutos * 60);
            let abierto = std::fs::File::options().write(true).open(&marca);
            abierto
                .and_then(|a| a.set_modified(cuando))
                .expect("se le cambia la fecha");
            mirado_hace_poco(&[&None, &Some(marca.clone())], se_tiene)
        };
        assert!(hace(5, false) && hace(5, true));
        assert!(!hace(11, false) && hace(11, true));
        assert!(!hace(25 * 60, true));
        std::fs::remove_file(&marca).expect("limpieza temporal");
    }

    /// Se enciende con una búsqueda a la vista, y se abre una de sus fichas.
    #[test]
    fn al_encender_la_privada_se_deja_de_apuntar_lo_que_se_mira() {
        let carpeta = std::env::temp_dir().join(format!("undaload-privada-{}", std::process::id()));
        let infra = InfraRed::nueva().con_indices(carpeta.join("indices"));
        let guardadas = carpeta.join("catalogos/versiones-de-github.json");
        infra.versiones.guardar_en_disco(true);
        infra.versiones.apuntar("ana/faro", None, 1_000);
        let antes = std::fs::read(&guardadas).expect("sin ella se guarda");
        infra.privada(true);
        infra.versiones.apuntar("eva/privada", None, 1_000);
        assert_eq!(std::fs::read(&guardadas).expect("sigue"), antes);
        std::fs::remove_dir_all(carpeta).expect("limpieza temporal");
    }

    /// Con las preguntas justas no se gasta ninguna en lo que nadie ha pedido, y lo que ya se sabe no cuesta.
    #[tokio::test]
    async fn sin_preguntas_de_sobra_no_se_mira_nada_por_adelantado() {
        let infra = InfraRed::nueva();
        for (forja, id) in [(SourceKind::GitHub, "ana/faro"), (SourceKind::GitLab, "77")] {
            let p = Proyecto {
                forja,
                id: id.into(),
                autor: "ana".into(),
                nombre: "faro".into(),
                descripcion: String::new(),
                estrellas: 1,
                licencia: None,
                lenguaje: None,
                actualizado: None,
                archivado: false,
                web: "https://example.org/ana/faro".into(),
                rama: "main".into(),
            };
            let direccion = format!(
                "{}{}",
                bases(forja).expect("se consulta")[0],
                abierto::ruta_version(&p)
            );
            assert_eq!(infra.fichas.sobran(&direccion), Some(55));
            infra
                .fichas
                .posponer(&direccion, Duration::from_secs(900))
                .await;
            assert_eq!(version_si_sobra(&p, &infra).await, None);
            assert_eq!(version_recordada(&p, &infra), None);
            infra.versiones.apuntar(id, None, ahora());
            assert_eq!(version_recordada(&p, &infra), Some(None));
        }
    }

    /// Con la marca puesta y sin catálogo, al volver a abrir no se pediría hasta mañana.
    #[test]
    fn el_catalogo_que_no_se_puede_guardar_no_cuenta_como_mirado() {
        let carpeta =
            std::env::temp_dir().join(format!("undaload-sin-sitio-{}", std::process::id()));
        let (donde, marca) = (
            carpeta.join("catalogo"),
            carpeta.join("ultima-comprobacion"),
        );
        std::fs::create_dir_all(&carpeta).expect("se crea");
        std::fs::write(&marca, b"x").expect("se marca");
        guardar_catalogo(&donde, b"[]");
        assert!(donde.is_file() && marca.exists());
        // Una carpeta con cosas en su sitio: ahí no se puede escribir.
        std::fs::remove_file(&donde).expect("se quita");
        std::fs::create_dir_all(donde.join("algo")).expect("se crea");
        guardar_catalogo(&donde, b"[]");
        assert!(!marca.exists());
        std::fs::remove_dir_all(carpeta).expect("limpieza temporal");
    }

    #[tokio::test]
    async fn lo_que_contesta_por_partes_llega_a_quien_lo_espera_o_vuelve() {
        let parte = || {
            let mut parte = Lote::default();
            parte.libro.de(SourceKind::ItchIo).llegaron = 1;
            parte
        };
        assert!(
            adelantar(parte()).is_some(),
            "nadie lo ha pedido por partes"
        );
        let llegadas = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let cuenta = llegadas.clone();
        let ensenar: Arc<dyn Fn(Lote) + Send + Sync> = Arc::new(move |_| {
            cuenta.fetch_add(1, Ordering::Relaxed);
        });
        let vuelve = por_partes(ensenar, async { adelantar(parte()) }).await;
        assert!(vuelve.is_none());
        assert_eq!(llegadas.load(Ordering::Relaxed), 1);
    }
}

/// Busca el catálogo de The Met y completa hasta ocho objetos con su ficha pública.
async fn consultar_met(texto: &str, infra: &InfraRed) -> Result<Lote, String> {
    let cliente = infra
        .cliente(SourceKind::Met)
        .ok_or(t!("The Met no se puede consultar ahora"))?;
    let ruta = rutas(SourceKind::Met, texto, Some(Category::Recursos))
        .into_iter()
        .next()
        .ok_or(t!("Ahora no se puede buscar en The Met"))?;
    let cuerpo = pedir(&cliente, &ruta).await?;
    let iniciales = adaptadores::parsear(SourceKind::Met, &cuerpo, texto)?;
    let mut resultados = Vec::new();
    for mut hit in iniciales.into_iter().take(8) {
        let id = hit.source_url.as_deref().and_then(|u| u.rsplit('/').next());
        let Some(id) = id.filter(|id| id.bytes().all(|b| b.is_ascii_digit())) else {
            continue;
        };
        let detalle = format!("/public/collection/v1.1/objects/{id}");
        if let Ok(cuerpo) = pedir(&cliente, &detalle).await
            && let Some(ampliado) = adaptadores::detalle_met(&cuerpo)?
        {
            hit = ampliado;
        }
        resultados.push(de_hit(hit));
    }
    let mut lote = Lote::default();
    lote.libro.de(SourceKind::Met).llegaron = resultados.len();
    lote.resultados = resultados;
    Ok(lote)
}

/// La página que sigue a otra.
pub async fn consultar_siguiente(s: Siguiente, infra: &InfraRed) -> Result<Lote, String> {
    match s.paso {
        Paso::Web { web, sigue, van } => {
            crate::webs::pagina_siguiente(*web, sigue, van, s.texto, s.categoria, infra).await
        }
        Paso::Indexador { config, desde } => {
            consultar_indexador(config, desde, &s.texto, s.categoria, infra).await
        }
        Paso::Ruta {
            primera,
            ruta,
            numero,
        } => {
            let pagina = vec![(primera, ruta, numero)];
            pedir_paginas(s.kind, &s.texto, s.categoria, pagina, infra).await
        }
    }
}

/// Fuentes que comparan letra a letra: a las demás les da igual una tilde o un guion.
const LETRA_A_LETRA: [SourceKind; 1] = [SourceKind::InternetArchive];

/// Cómo más se le puede preguntar a una fuente que ha dado poco, o `nada`, de lo que menos cambia a lo que
/// más.
pub fn otras_maneras(
    kind: SourceKind,
    texto: &str,
    categoria: Option<Category>,
    nada: bool,
) -> Vec<Siguiente> {
    let consulta = rank::consulta_para_fuentes(texto, categoria);
    let con = |texto: String, ruta: String| Siguiente {
        kind,
        texto,
        categoria,
        paso: Paso::Ruta {
            primera: ruta.clone(),
            ruta,
            numero: 1,
        },
    };
    if LETRA_A_LETRA.contains(&kind) {
        return variantes::de(&consulta, nada, crate::rondas::se_junta(categoria))
            .into_iter()
            .flat_map(|otra| {
                let rutas = rutas(kind, &otra, categoria);
                rutas.into_iter().map(move |ruta| (otra.clone(), ruta))
            })
            .map(|(otra, ruta)| con(otra, ruta))
            .collect();
    }
    rutas(kind, &consulta, categoria)
        .iter()
        .filter_map(|ruta| adaptadores::en_cualquier_idioma(kind, ruta))
        .map(|ruta| con(consulta.clone(), ruta))
        .collect()
}

tokio::task_local! {
    /// A quién se le da lo que ya ha contestado una fuente a la que aún le quedan preguntas.
    static ADELANTO: Arc<dyn Fn(Lote) + Send + Sync>;
}

/// Hace una consulta que puede ir enseñando por partes lo que encuentra.
pub async fn por_partes<T>(
    ensenar: Arc<dyn Fn(Lote) + Send + Sync>,
    consulta: impl Future<Output = T>,
) -> T {
    ADELANTO.scope(ensenar, consulta).await
}

/// Enseña ya esa parte. Si nadie las quiere por separado, la devuelve.
pub(crate) fn adelantar(parte: Lote) -> Option<Lote> {
    match ADELANTO.try_with(Arc::clone) {
        Ok(ensenar) => {
            ensenar(parte);
            None
        }
        Err(_) => Some(parte),
    }
}

use self::pedir_paginas_directa as pedir_paginas;

async fn pedir_paginas_directa(
    kind: SourceKind,
    texto: &str,
    categoria: Option<Category>,
    paginas: Vec<(String, String, u32)>,
    infra: &InfraRed,
) -> Result<Lote, String> {
    let cliente = infra
        .cliente(kind)
        .ok_or(t!("Esta fuente no se puede consultar"))?;
    if kind == SourceKind::WorldBank {
        return pedir_worldbank_bilingue(texto, categoria, paginas, &cliente).await;
    }
    let mut lote = Lote::default();
    // Sus condiciones solo dejan que un programa pregunte con la cuenta de quien lo usa.
    let con_cuenta = (kind == SourceKind::Civitai).then_some(Sitio::Civitai);
    let mut resultados = Vec::new();
    let mut fallo = None;
    let mut adelantado = false;
    for (primera, ruta, numero) in paginas {
        // Con el número de la serie ya no hace falta que su nombre lleve lo escrito.
        let filtro = if ruta.contains("imdb_id=") { "" } else { texto };
        let pedido = match (con_cuenta, adaptadores::cuerpo(kind, texto)) {
            (Some(sitio), _) => infra.con_cuenta(sitio, &ruta).await,
            (None, Some(envio)) => leer(cliente.post(&ruta, &envio).await),
            (None, None) if kind == SourceKind::Gutenberg => infra.en_gutenberg(&ruta).await,
            (None, None) if kind == SourceKind::OpenLibrary => {
                match pedir_busqueda(kind, &cliente, &ruta).await {
                    Ok(cuerpo) => Ok(con_sus_ejemplares(cuerpo, infra).await),
                    fallo => fallo,
                }
            }
            (None, None) => pedir_busqueda(kind, &cliente, &ruta).await,
        };
        match pedido.and_then(|c| {
            let recuento = adaptadores::contar(kind, &ruta, &c);
            parsear(kind, &c, filtro, categoria)
                .map(|mas| (mas, recuento))
                .map_err(|e| {
                    // MediaWiki contesta así, con un 200, cuando su buscador no da abasto.
                    if e.contains("too busy") {
                        SATURADA.to_owned()
                    } else {
                        NO_SE_ENTIENDE.to_owned()
                    }
                })
        }) {
            Ok((mas, recuento)) => {
                let filas = recuento.as_ref().map_or(0, |r| r.filas).max(mas.len());
                let cuenta = lote.libro.de(kind);
                cuenta.llegaron += filas;
                cuenta.ilegibles += filas - mas.len();
                let numero = numero + 1;
                let ruta = recuento
                    .and_then(|r| adaptadores::siguiente(kind, &primera, categoria, numero, &r));
                lote.siguientes.extend(ruta.map(|ruta| Siguiente {
                    kind,
                    texto: texto.to_owned(),
                    categoria,
                    paso: Paso::Ruta {
                        primera,
                        ruta,
                        numero,
                    },
                }));
                resultados.extend(mas);
                // Deja una pregunta cada dos segundos, y son cinco: lo de cada una se enseña según llega.
                if kind == SourceKind::ItchIo {
                    limpiar(&mut resultados);
                    lote.resultados = std::mem::take(&mut resultados);
                    match adelantar(std::mem::take(&mut lote)) {
                        None => adelantado = true,
                        Some(suyo) => {
                            lote = suyo;
                            resultados = std::mem::take(&mut lote.resultados);
                        }
                    }
                }
            }
            Err(error) if es_pasajero(&error) || error == COMPROBACION => {
                fallo = Some(error);
                break;
            }
            Err(error) => fallo = Some(error),
        }
    }
    if let Some(categoria) = categoria {
        // Las fuentes generales no filtran por categoría: lo hace la app.
        lote.de_otra = resultados
            .extract_if(.., |r: &mut Resultado| {
                !puede_ser(kind, categoria, &mut r.hit)
            })
            .collect();
    }
    // Aquí pasan las búsquedas, las series y las copias de repuesto.
    limpiar(&mut resultados);
    lote.resultados = resultados;
    match fallo {
        Some(error) if !adelantado && lote.resultados.is_empty() && lote.de_otra.is_empty() => {
            Err(error)
        }
        _ => Ok(lote),
    }
}

async fn pedir_worldbank_bilingue(
    texto: &str,
    categoria: Option<Category>,
    paginas: Vec<(String, String, u32)>,
    cliente: &undaload_sources::net::SourceClient,
) -> Result<Lote, String> {
    let mut cuerpos = Vec::with_capacity(paginas.len());
    for (_, ruta, _) in paginas {
        cuerpos.push(pedir(cliente, &ruta).await?);
    }
    let [cuerpo_es, cuerpo_en] = cuerpos.as_slice() else {
        return Err(t!("Banco Mundial: faltan los catálogos en español e inglés").to_owned());
    };
    let mut resultados = adaptadores::parsear_worldbank_bilingue(cuerpo_es, cuerpo_en, texto)?
        .into_iter()
        .map(de_hit)
        .collect::<Vec<_>>();
    let mut lote = Lote::default();
    if let Some(categoria) = categoria {
        lote.de_otra = resultados
            .extract_if(.., |r: &mut Resultado| {
                !puede_ser(SourceKind::WorldBank, categoria, &mut r.hit)
            })
            .collect();
    }
    limpiar(&mut resultados);
    lote.libro.de(SourceKind::WorldBank).llegaron = resultados.len() + lote.de_otra.len();
    lote.resultados = resultados;
    Ok(lote)
}

/// Lo que se espera por el índice de una distribución: ninguna retrasa la búsqueda.
const PLAZO_DISTRIBUCION: Duration = Duration::from_secs(8);
/// Lo mismo por Tor, que tarda más.
const PLAZO_DISTRIBUCION_PRIVADA: Duration = Duration::from_secs(60);

/// Las distribuciones que vengan a cuento, todas a la vez y cada una en su servidor.
async fn consultar_sistemas(
    texto: &str,
    categoria: Option<Category>,
    infra: &InfraRed,
) -> Result<Vec<Resultado>, String> {
    let plazo = if infra.privada.load(Ordering::Acquire) {
        PLAZO_DISTRIBUCION_PRIVADA
    } else {
        PLAZO_DISTRIBUCION
    };
    let mut tareas = tokio::task::JoinSet::new();
    for distribucion in sistemas::a_preguntar(texto, categoria) {
        let cliente = infra.cliente_de_distribucion(distribucion);
        let texto = texto.to_owned();
        tareas.spawn(con_la_pregunta(async move {
            tokio::time::timeout(plazo, consultar_distribucion(distribucion, cliente, &texto))
                .await
                .diciendo("fuentes", CAIDA)
                .flatten()
        }));
    }
    let mut partes = Vec::new();
    while let Some(fin) = tareas.join_next().await {
        partes.push(fin.unwrap_or_else(|e| Err(undaload_engines::fallos::frase(&e))));
    }
    juntar(partes).map(|hits| hits.into_iter().map(de_hit).collect())
}

/// Junta lo de varios servidores: si no hay nada y alguno falló, es un fallo, para que se diga y se
/// vuelva a preguntar.
fn juntar(partes: Vec<Result<Vec<SearchHit>, String>>) -> Result<Vec<SearchHit>, String> {
    let (mut hits, mut fallo) = (Vec::new(), None);
    for parte in partes {
        match parte {
            Ok(mas) => hits.extend(mas),
            Err(error) => fallo = Some(error),
        }
    }
    match fallo {
        Some(error) if hits.is_empty() => Err(error),
        _ => {
            // Cada servidor contesta cuando puede: el orden no depende de eso.
            hits.sort_by(|a, b| a.title.cmp(&b.title));
            Ok(hits)
        }
    }
}

/// Las rutas de una distribución, a la vez, y las que descubran sus índices.
async fn consultar_distribucion(
    distribucion: &'static sistemas::Distribucion,
    cliente: undaload_sources::net::SourceClient,
    texto: &str,
) -> Result<Vec<SearchHit>, String> {
    let cliente = Arc::new(cliente);
    let mut lote: Vec<String> = distribucion.rutas.iter().map(|r| (*r).to_owned()).collect();
    let mut partes = Vec::new();
    while !lote.is_empty() {
        let mut tareas = tokio::task::JoinSet::new();
        for ruta in lote.drain(..) {
            let cliente = cliente.clone();
            tareas.spawn(con_la_pregunta(async move {
                let cuerpo = pedir(&cliente, &ruta).await;
                (ruta, cuerpo)
            }));
        }
        while let Some(fin) = tareas.join_next().await {
            let Ok((ruta, cuerpo)) = fin else { continue };
            partes.push(cuerpo.and_then(|cuerpo| {
                let nuevas = sistemas::siguientes(distribucion, &ruta, &cuerpo);
                if nuevas.is_empty() {
                    sistemas::parse(distribucion, &ruta, &cuerpo, texto)
                        .diciendo("fuentes", NO_SE_ENTIENDE)
                } else {
                    lote.extend(nuevas);
                    Ok(Vec::new())
                }
            }));
        }
    }
    juntar(partes)
}

pub(crate) async fn pedir(
    cliente: &undaload_sources::net::SourceClient,
    ruta: &str,
) -> Result<String, String> {
    leer(cliente.get(ruta).await)
}

/// Como [`pedir`], sin tomar por un fallo que la fuente diga con un error que no tiene nada.
async fn pedir_busqueda(
    kind: SourceKind,
    cliente: &undaload_sources::net::SourceClient,
    ruta: &str,
) -> Result<String, String> {
    match cliente.get(ruta).await {
        Ok(r) if r.status == 404 => {
            let cuerpo = r.body_text();
            if adaptadores::es_no_tener_nada(kind, r.status, &cuerpo) {
                Ok(cuerpo)
            } else {
                leer(Ok(r))
            }
        }
        otra => leer(otra),
    }
}

/// Lo de Open Library con lo que dice Internet Archive de sus ejemplares, en dos preguntas como mucho. Si no contesta a
/// tiempo, sale con lo que se sepa: los libros no esperan a su idioma.
async fn con_sus_ejemplares(mut cuerpo: String, infra: &InfraRed) -> String {
    use adaptadores::openlibrary;
    const PREGUNTAS: usize = 2;
    const PLAZO: Duration = Duration::from_secs(3);
    let Some(cliente) = infra.cliente(SourceKind::InternetArchive) else {
        return cuerpo;
    };
    let hasta = tokio::time::Instant::now() + PLAZO;
    for _ in 0..PREGUNTAS {
        let ids = openlibrary::ejemplares(&cuerpo);
        if ids.is_empty() {
            break;
        }
        let ruta = openlibrary::ruta_de_ejemplares(&ids);
        let pedido = pedir_busqueda(SourceKind::InternetArchive, &cliente, &ruta);
        let Ok(Ok(dicho)) = tokio::time::timeout_at(hasta, pedido).await else {
            break;
        };
        cuerpo = openlibrary::con_sus_ejemplares(cuerpo, &dicho);
    }
    cuerpo
}

/// El cuerpo de una respuesta, o el motivo para la persona.
fn leer(
    respuesta: Result<undaload_sources::net::Response, undaload_sources::net::client::SourceError>,
) -> Result<String, String> {
    match respuesta {
        Ok(respuesta) if respuesta.ok() => Ok(respuesta.body_text()),
        Ok(respuesta) if respuesta.status >= 500 => Err(CAIDA.to_owned()),
        Ok(respuesta) => Err(tf!("La fuente respondió con un error {}", respuesta.status)),
        Err(error) => Err(motivo(&error)),
    }
}

/// Motivos que se arreglan solos esperando.
pub(crate) const SIN_CONEXION: &str = "No se pudo conectar";
pub(crate) const SATURADA: &str = "Ahora mismo no da abasto";
pub const CAIDA: &str = "La fuente no responde ahora mismo";
const EN_PAUSA: &str = "En pausa tras varios fallos";
/// No se llega a ella porque el DNS de la conexión la manda a una página de bloqueo.
pub(crate) const BLOQUEADA_AQUI: &str = "Bloqueada en tu conexión";
/// Contestó, pero no lo que se esperaba: su web habrá cambiado.
pub(crate) const NO_SE_ENTIENDE: &str = "La fuente respondió algo que no se entiende";
/// Motivo que solo resuelve una persona, en la web de la fuente.
pub(crate) const COMPROBACION: &str = "Pide ir a su web";

/// La web de una fuente, para seguir allí cuando pide una persona o no contesta: se busca como siempre, y los
/// `magnet:`, `ed2k:` y `.torrent` que se pulsen vuelven solos a Undaload.
pub fn web_de_fuente(kind: SourceKind) -> Option<String> {
    let base = adaptadores::bases(kind)?.first()?;
    Some(
        base.replacen("://api.", "://", 1)
            .replacen("://rss.", "://", 1),
    )
}

/// La web de una de las que la app no puede consultar: a mano sí se entra.
pub(crate) fn web_sin_acceso(kind: SourceKind) -> Option<String> {
    match kind {
        otra => web_de_fuente(otra),
    }
}

/// ¿Merece la pena volver a preguntar dentro de un rato, sin que la persona haga nada?
pub fn es_pasajero(motivo: &str) -> bool {
    [SIN_CONEXION, SATURADA, CAIDA, EN_PAUSA, BLOQUEADA_AQUI]
        .iter()
        .any(|base| {
            motivo == *base
                || motivo
                    .strip_prefix(base)
                    .is_some_and(|resto| resto.starts_with(';'))
        })
}

/// ¿Es que la fuente deja preguntar poco y hay que esperar? No está caída: contesta en un rato.
pub(crate) fn pide_esperar(motivo: &str) -> bool {
    motivo.starts_with(SATURADA)
}

/// Espera solicitada por la fuente, si la respuesta la incluyó.
pub(crate) fn espera_pasajera(motivo: &str) -> Option<Duration> {
    let segundos = motivo
        .strip_prefix(SATURADA)?
        .strip_prefix("; vuelve en ")?
        .strip_suffix(" s")?
        .parse::<u64>()
        .ok()?;
    Some(Duration::from_secs(segundos))
}

fn motivo(error: &undaload_sources::net::client::SourceError) -> String {
    use undaload_sources::net::client::SourceError as E;
    match error {
        // Lo que falla es el proxy de la persona, y no la fuente.
        E::Transport(TransportError::SinSalida(que)) => crate::formato::mayuscula(que),
        E::Transport(_) => SIN_CONEXION.to_owned(),
        E::BloqueadaAqui => BLOQUEADA_AQUI.to_owned(),
        E::Blocked { .. } | E::Challenge => COMPROBACION.to_owned(),
        E::Http { status: 401 | 403 } => COMPROBACION.to_owned(),
        E::RateLimited { retry_after } => retry_after.map_or_else(
            || SATURADA.to_owned(),
            |espera| {
                let segundos = espera
                    .as_secs()
                    .saturating_add(u64::from(espera.subsec_nanos() > 0));
                format!("{SATURADA}; vuelve en {segundos} s")
            },
        ),
        E::Http { status } if *status >= 500 => CAIDA.to_owned(),
        E::Http { status } => format!("La fuente respondió con un error {status}"),
        E::Parse(_) => NO_SE_ENTIENDE.to_owned(),
        E::InvalidTorrent(_) => "No es un archivo .torrent válido".to_owned(),
        E::Broken => EN_PAUSA.to_owned(),
    }
}

/// Por dónde se baja un resultado.
#[derive(Debug)]
pub enum Bajada {
    /// Un magnet o un `.torrent`.
    P2p(Obtenido),
    /// Un archivo por HTTPS.
    Directa(String),
    /// La página de una publicación, que baja `yt-dlp`.
    Video(String),
    /// Los archivos que forman un recurso, el principal delante, cada uno con su huella.
    Varios(Vec<polyhaven::Archivo>),
}

/// Enlace de descarga de un resultado. `PeerTube` y la NASA, por ejemplo, lo dan aparte de la
/// búsqueda y otras fuentes solo publican el archivo `.torrent`.
pub async fn enlace(resultado: &Resultado, infra: &InfraRed) -> Result<Bajada, String> {
    if let Some(pagina) = pagina_de_video(&resultado.hit) {
        return Ok(Bajada::Video(pagina.to_owned()));
    }
    if let Some(url) = torrent_antes_que_magnet(&resultado.hit) {
        match torrent(infra, url).await {
            Ok(obtenido) => return Ok(Bajada::P2p(obtenido)),
            // Sin el archivo queda el magnet, si lo hay.
            Err(error) if resultado.hit.magnet.is_none() => return Err(error),
            Err(_) => {}
        }
    }
    if let Some(magnet) = &resultado.hit.magnet {
        return Ok(Bajada::P2p(Obtenido::Magnet(magnet.clone())));
    }
    if let Some(url) = &resultado.hit.torrent_url {
        return torrent(infra, url).await.map(Bajada::P2p);
    }
    let pagina = resultado.hit.source_url.as_deref().unwrap_or_default();
    match resultado.hit.source {
        SourceKind::PolyHaven => {
            let ruta = polyhaven::ruta_de_archivos(pagina).ok_or(*SIN_FICHA)?;
            let cliente = infra
                .cliente(SourceKind::PolyHaven)
                .ok_or(t!("Esta fuente no se puede consultar"))?;
            let archivos = polyhaven::archivos(&pedir(&cliente, &ruta).await?);
            if archivos.is_empty() {
                return Err(
                    t!("Poly Haven no publica un paquete que se pueda descargar").to_owned(),
                );
            }
            Ok(Bajada::Varios(archivos))
        }
        SourceKind::GoogleFonts => {
            let ruta = abiertas::ruta_de_tipografia(pagina).ok_or(*SIN_FICHA)?;
            let cliente = infra
                .cliente(SourceKind::GoogleFonts)
                .ok_or(t!("Esta fuente no se puede consultar"))?;
            let archivos = abiertas::archivos_de_tipografia(&pedir(&cliente, &ruta).await?);
            if archivos.is_empty() {
                return Err(
                    t!("Google Fonts no dice qué archivos tiene esta tipografía").to_owned(),
                );
            }
            Ok(Bajada::Varios(archivos))
        }
        SourceKind::PeerTube => enlace_peertube(pagina, infra).await,
        SourceKind::Nasa => {
            let url = adaptadores::url_coleccion(pagina).ok_or(*SIN_FICHA)?;
            let cuerpo = ficha(SourceKind::Nasa, &url, infra).await?;
            adaptadores::video_de_coleccion(&cuerpo)
                .map(Bajada::Directa)
                .ok_or_else(|| t!("La NASA no publica el archivo de este vídeo").to_owned())
        }
        SourceKind::Propio => {
            match crate::webs::en_su_pagina(pagina, &resultado.hit.title, infra).await? {
                EnSuPagina::Iman(iman) => Ok(Bajada::P2p(Obtenido::Magnet(iman))),
                EnSuPagina::Torrent(url) => torrent(infra, &url).await.map(Bajada::P2p),
                EnSuPagina::Archivo(url) => Ok(Bajada::Directa(url)),
            }
        }
        _ => Err(t!("Esta fuente no da un enlace de descarga").to_owned()),
    }
}

/// La página de la que se ve y se baja lo que viene de una plataforma.
pub fn pagina_de_video(hit: &SearchHit) -> Option<&str> {
    hit.source_url
        .as_deref()
        .filter(|_| hit.source.es_plataforma() && hit.magnet.is_none() && hit.torrent_url.is_none())
}

/// De qué página salió un resultado que se baja directamente, para pedirle otro enlace si el suyo
/// caduca.
pub fn origen(hit: &SearchHit) -> Option<Origen> {
    let pagina = hit.source_url.as_deref()?;
    pagina.starts_with("https://").then(|| Origen {
        fuente: Some(hit.source.id().to_owned()),
        pagina: pagina.to_owned(),
    })
}

/// Pide a la página de la que salió una descarga su enlace de ahora; `viejo` es el que ya no vale.
pub async fn renovar(origen: &Origen, viejo: &str, infra: &InfraRed) -> Option<String> {
    let fuente = origen.fuente.as_deref()?;
    let kind = SourceKind::ALL.into_iter().find(|k| k.id() == fuente)?;
    match kind {
        SourceKind::PeerTube => {
            let url = adaptadores::url_ficha(&origen.pagina)?;
            let cuerpo = ficha(kind, &url, infra).await.ok()?;
            let enlaces = adaptadores::enlaces_de_ficha(&cuerpo).ok()?;
            enlaces.into_iter().find_map(|e| match e {
                adaptadores::EnlacePeerTube::Directa(url) => Some(url),
                _ => None,
            })
        }
        SourceKind::Nasa => {
            let url = adaptadores::url_coleccion(&origen.pagina)?;
            adaptadores::video_de_coleccion(&ficha(kind, &url, infra).await.ok()?)
        }
        _ => undaload_sources::enlaces_de_pagina::al_mismo_archivo(
            &ficha(kind, &origen.pagina, infra).await.ok()?,
            &origen.pagina,
            viejo,
        ),
    }
}

textos! { const SIN_FICHA: &str = t!("La dirección de este vídeo no es válida"); }

/// Pide la ficha de un resultado, que puede estar en otro servidor: solo `https` y público.
async fn ficha(kind: SourceKind, url: &str, infra: &InfraRed) -> Result<String, String> {
    use undaload_sources::net::client::SourceError;
    let cliente = infra
        .cliente(kind)
        .ok_or(t!("Esta fuente no se puede consultar"))?;
    match cliente.obtener_publico(url).await {
        Ok(respuesta) => Ok(respuesta.body_text()),
        Err(SourceError::InvalidTorrent(_)) => Err((*SIN_FICHA).to_owned()),
        Err(error) => Err(motivo(&error)),
    }
}

/// La ficha la sirve la instancia del vídeo. Se toma el primer enlace que sirva, en su orden.
async fn enlace_peertube(pagina: &str, infra: &InfraRed) -> Result<Bajada, String> {
    use adaptadores::EnlacePeerTube;
    let url = adaptadores::url_ficha(pagina).ok_or(*SIN_FICHA)?;
    let cuerpo = ficha(SourceKind::PeerTube, &url, infra).await?;
    let mut fallo = String::new();
    for candidato in adaptadores::enlaces_de_ficha(&cuerpo)? {
        match candidato {
            EnlacePeerTube::Torrent(url) => match torrent(infra, &url).await {
                Ok(obtenido) => return Ok(Bajada::P2p(obtenido)),
                Err(error) => fallo = error,
            },
            EnlacePeerTube::Directa(url) => return Ok(Bajada::Directa(url)),
            EnlacePeerTube::Magnet(magnet) => {
                return Ok(Bajada::P2p(Obtenido::Magnet(magnet)));
            }
        }
    }
    Err(fallo)
}

/// Los `.torrent` de estos sitios llevan lo que un magnet armado con la huella no: su rastreador y
/// sus semillas web. Se mira la dirección y no la fuente de la fila: al juntar copias, la fila puede
/// ser la de otra fuente que heredó el archivo.
fn torrent_antes_que_magnet(hit: &SearchHit) -> Option<&str> {
    const CON_MAS_QUE_EL_MAGNET: [&str; 3] = [
        "https://rss.linuxtracker.org/download/",
        "https://academictorrents.com/download/",
        "https://openface.co/api/v1/repos/",
    ];
    hit.torrent_url
        .as_deref()
        .filter(|url| CON_MAS_QUE_EL_MAGNET.iter().any(|p| url.starts_with(p)))
}

/// Trae un `.torrent` por su dirección, con los límites y comprobaciones de la capa de red.
pub async fn torrent(infra: &InfraRed, url: &str) -> Result<Obtenido, String> {
    let cliente = infra
        .cliente(SourceKind::InternetArchive)
        .ok_or(t!("No se puede descargar ese archivo"))?;
    cliente.descargar_torrent(url).await.map_err(|e| motivo(&e))
}

/// Segundos Unix de ahora.
pub fn ahora() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// A partir de tantas palabras ya no es un título, es una frase.
const PALABRAS_DE_UNA_FRASE: usize = 6;

/// Las palabras de lo buscado y de sus otros nombres.
pub fn claves(texto: &str, nombres: &[String], categoria: Option<Category>) -> Vec<Vec<String>> {
    std::iter::once(rank::consulta_para_fuentes(texto, categoria).as_str())
        .map(rank::palabras_clave)
        // Un nombre en chino no se parte en palabras: sin ninguna, todo lo cumpliría.
        .chain(
            nombres
                .iter()
                .map(|n| rank::palabras_clave(n))
                .filter(|p| !p.is_empty()),
        )
        .collect()
}

/// Cuántos resultados llevan todo lo buscado.
pub fn con_todo(lista: &[Resultado], claves: &[Vec<String>]) -> usize {
    lista
        .iter()
        .filter(|r| cobertura(r, claves) == Cobertura::Toda)
        .count()
}

/// Cuánto de lo buscado lleva un resultado; de un proyecto cuenta también lo que dice de sí.
pub fn cobertura(r: &Resultado, claves: &[Vec<String>]) -> Cobertura {
    /// Partir un título en palabras cuesta, y al ordenar y agrupar se pregunta varias veces por cada uno.
    #[derive(Default)]
    struct Sabidas {
        claves: Vec<Vec<String>>,
        por_titulo: HashMap<String, Cobertura>,
    }
    const GUARDADAS: usize = 30_000;
    thread_local! {
        static SABIDAS: RefCell<Sabidas> = RefCell::default();
    }
    if let Some(p) = &r.proyecto {
        let dice = format!("{} {} {}", r.hit.title, p.nombre, p.descripcion);
        return rank::cobertura(claves, &dice);
    }
    // De un juego cuenta también lo que es: se piden «puzles» más que un título.
    if let Some(j) = r.juego.as_ref().filter(|j| !j.temas.is_empty()) {
        let genero = j.genero.as_deref().unwrap_or_default();
        let dice = format!("{} {genero} {}", r.hit.title, j.temas.join(" "));
        return rank::cobertura(claves, &dice);
    }
    SABIDAS.with_borrow_mut(|sabidas| {
        if sabidas.claves != claves || sabidas.por_titulo.len() >= GUARDADAS {
            sabidas.claves = claves.to_vec();
            sabidas.por_titulo.clear();
        }
        if let Some(sabida) = sabidas.por_titulo.get(&r.hit.title) {
            return *sabida;
        }
        // «哈姆雷特» no se parte en palabras, y con ellas no se sabe quién lo lleva. Lo escrito en sus letras no se juzga; lo
        // demás, por los otros nombres de lo mismo, si los hay.
        let con_palabras: Vec<Vec<String>> =
            claves.iter().filter(|c| !c.is_empty()).cloned().collect();
        let mudas = con_palabras.len() < claves.len() && !con_palabras.is_empty();
        let claves = if mudas && !en_otras_letras(&r.hit.title) {
            con_palabras.as_slice()
        } else {
            claves
        };
        let nueva = match rank::cobertura(claves, &r.hit.title) {
            Cobertura::Toda => Cobertura::Toda,
            parte => parte.min(cobertura_de_programa(r, claves)),
        };
        sabidas.por_titulo.insert(r.hit.title.clone(), nueva);
        nueva
    })
}

/// ¿Lleva letras que no separan las palabras, como las chinas?
fn en_otras_letras(titulo: &str) -> bool {
    titulo.chars().any(|c| c.is_alphabetic() && c >= '\u{2e80}')
}

/// Lo que cubre un programa que no lo dice con esas letras: «7-Zip», buscando «7zip», y «win64», buscando «windows».
fn cobertura_de_programa(r: &Resultado, claves: &[Vec<String>]) -> Cobertura {
    let Some(p) = aqui::programa(r).filter(|_| aqui::es_programa(r)) else {
        return Cobertura::Nada;
    };
    if claves
        .iter()
        .any(|c| !c.is_empty() && c.concat() == p.familia)
    {
        return Cobertura::Toda;
    }
    let sistema = programa::dicho_de_otra_manera(p);
    if sistema.is_empty() {
        return Cobertura::Nada;
    }
    rank::cobertura(claves, &format!("{} {sistema}", r.hit.title))
}

/// Las palabras que tiene que llevar algo para ser lo que se busca, de lo escrito y de sus otros nombres. Ni el año, ni
/// el idioma, ni la calidad, ni el formato: casi ningún título los dice todos.
fn esenciales(texto: &str, nombres: &[String]) -> Vec<Vec<String>> {
    let entero = crate::entera::solo_nombre(texto);
    let (sin, _) = crate::entera::sin_año(&entero, crate::entera::este_año());
    std::iter::once(sin.as_str())
        .chain(nombres.iter().map(String::as_str))
        .map(rank::palabras_clave)
        .filter(|p| !p.is_empty())
        .collect()
}

/// El año que se ha escrito con el nombre: «nosferatu 1922».
fn año_pedido(texto: &str) -> Option<u16> {
    let entero = crate::entera::solo_nombre(texto);
    crate::entera::sin_año(&entero, crate::entera::este_año()).1
}

/// Cuánto se aleja del año que se ha pedido: el suyo, ninguno o el de otra obra. Si lo dice, los demás años que lleve
/// son de la copia: «Metropolis 1927 (2010 Restored)».
fn lejos_del_año(r: &Resultado, pedido: Option<u16>) -> usize {
    let Some(pedido) = pedido else { return 0 };
    let dice = undaload_sources::publicacion::nombre_llano(&r.hit.title);
    if dice.iter().any(|p| p.parse::<u16>() == Ok(pedido)) {
        return 0;
    }
    match crate::entera::leido(r).lectura.año {
        Some(suyo) if suyo.abs_diff(pedido) <= 1 => 0,
        None => 1,
        Some(_) => 2,
    }
}

/// ¿Consta que no es lo que se ha pedido? Es de otro año, de otra temporada o es otro episodio. De lo que no lo dice no
/// consta nada.
pub(crate) fn consta_que_es_otra(r: &Resultado, texto: &str) -> bool {
    use undaload_sources::publicacion::Numero::{Absoluto, Episodios, Temporadas};
    if lejos_del_año(r, año_pedido(texto)) > 1 {
        return true;
    }
    let se_tocan = |a: (u32, u32), b: (u32, u32)| a.0 <= b.1 && b.0 <= a.1;
    let pedido = undaload_sources::publicacion::leer(texto, false).numero;
    let (Some(pedido), Some(suyo)) = (pedido, crate::entera::leido(r).lectura.numero) else {
        return false;
    };
    let temporadas = |n| match n {
        Episodios { temporada, .. } => Some((temporada, temporada)),
        Temporadas { primera, ultima } => Some((primera, ultima)),
        _ => None,
    };
    let episodios = |n| match n {
        Episodios { desde, hasta, .. } | Absoluto { desde, hasta } => Some((desde, hasta)),
        _ => None,
    };
    let otros = |de: &dyn Fn(undaload_sources::publicacion::Numero) -> Option<(u32, u32)>| {
        let (a, b) = (de(pedido), de(suyo));
        a.zip(b).is_some_and(|(a, b)| !se_tocan(a, b))
    };
    otros(&temporadas) || otros(&episodios)
}

/// ¿Se llama como lo que se busca? Lo que una fuente devuelve no se da por bueno sin mirarlo: con cinco palabras
/// escritas, llevar una es casualidad.
fn se_parece(r: &Resultado, esenciales: &[Vec<String>]) -> bool {
    // Con texto que no es latino no se juzga.
    if esenciales.is_empty() {
        return true;
    }
    let autor = r.hit.procedencia.autor.as_deref().unwrap_or_default();
    let sistema = aqui::programa(r)
        .map(programa::dicho_de_otra_manera)
        .unwrap_or_default();
    if esenciales
        .iter()
        .any(|e| aqui::programa(r).is_some_and(|p| p.familia == e.concat()))
    {
        return true;
    }
    todos_sus_nombres(r).any(|nombre| {
        let suyo = undaload_sources::piezas::sin_sitio(nombre);
        let dice = format!("{suyo} {autor} {sistema}");
        esenciales.iter().any(|e| rank::nombra(e, &dice))
    })
}

/// Con qué se sabe si un título que lleva las palabras buscadas habla de otra cosa.
struct DeOtraCosa {
    orden: Option<rank::EnSuOrden>,
    /// Lo escrito y los nombres que se bastan solos.
    firmes: Vec<Vec<String>>,
    /// «The General»: con su artículo es una película, y sin él, cualquier general.
    flojos: Vec<String>,
    /// Los artículos que esas palabras llevan delante en lo escrito o en sus nombres.
    articulos: HashSet<String>,
}

const ARTICULOS: [&str; 9] = ["el", "la", "los", "las", "un", "una", "the", "a", "an"];

impl DeOtraCosa {
    /// Nada si con llevar las palabras basta.
    fn new(pedido: &Pedido<'_>, claves: &[Vec<String>]) -> Option<Self> {
        let entero = crate::entera::solo_nombre(pedido.texto);
        let (escrito, _) = crate::entera::sin_año(&entero, crate::entera::este_año());
        let clave = rank::palabras_clave(&escrito);
        // Un programa dice su sistema de muchas maneras: «OBS for Mac» es «obs-studio-arm64.dmg».
        let orden = rank::EnSuOrden::de(&escrito)
            .filter(|_| !clave.iter().any(|p| programa::dice_un_sistema(p)));
        let de_una_palabra = |nombre: &String| match rank::tokens(nombre).as_slice() {
            [articulo, palabra] if ARTICULOS.contains(&articulo.as_str()) => Some(palabra.clone()),
            _ => None,
        };
        // Quien solo ha escrito esa palabra la quiere venga como venga.
        let nombres = pedido.nombres.iter().filter(|_| clave.len() > 1);
        let flojos: Vec<String> = nombres.filter_map(de_una_palabra).collect();
        if orden.is_none() && flojos.is_empty() {
            return None;
        }
        let articulos = std::iter::once(&escrito)
            .chain(pedido.nombres)
            .flat_map(|n| {
                let suyas = rank::tokens(n);
                let pares = suyas.windows(2).filter(|par| flojos.contains(&par[1]));
                pares.map(|par| par[0].clone()).collect::<Vec<_>>()
            })
            .collect();
        let firmes = claves
            .iter()
            .filter(|c| !matches!(c.as_slice(), [sola] if flojos.contains(sola)))
            .cloned()
            .collect();
        Some(Self {
            orden,
            firmes,
            flojos,
            articulos,
        })
    }

    /// «El general jefe de la UME», buscando «The General», y «Broke in Summer · Free Music», buscando «Broke for Free».
    fn lo_es(&self, r: &Resultado) -> bool {
        // Un proyecto se busca también por lo que dice de sí, y un juego, por sus temas.
        if r.proyecto.is_some() || r.juego.as_ref().is_some_and(|j| !j.temas.is_empty()) {
            return false;
        }
        let titulo = &r.hit.title;
        // Con otro de sus nombres, el orden de lo escrito no cuenta.
        let otros = self.firmes.get(1..).unwrap_or_default();
        if !otros.is_empty() && rank::cobertura(otros, titulo) == Cobertura::Toda {
            return false;
        }
        if !self.flojos.is_empty() && rank::cobertura(&self.firmes, titulo) != Cobertura::Toda {
            return rank::tokens(titulo).windows(2).any(|par| {
                self.flojos.contains(&par[1])
                    && ARTICULOS.contains(&par[0].as_str())
                    && !self.articulos.contains(&par[0])
            });
        }
        let autor = r.hit.procedencia.autor.as_deref().unwrap_or_default();
        self.orden.as_ref().is_some_and(|o| {
            !todos_sus_nombres(r).any(|nombre| o.lo_dice(&format!("{nombre} {autor}")))
        })
    }
}

/// Cuánta gente sigue al proyecto más seguido de los que se llaman igual y se describen igual.
struct Calcados(HashMap<(String, String), u64>);

impl Calcados {
    fn new(lista: &[Resultado]) -> Self {
        let mut hay: HashMap<_, u64> = HashMap::new();
        for (cual, estrellas) in lista.iter().filter_map(Self::cual) {
            let mas = hay.entry(cual).or_default();
            *mas = estrellas.max(*mas);
        }
        Self(hay)
    }

    fn cual(r: &Resultado) -> Option<((String, String), u64)> {
        let p = r.proyecto.as_ref()?;
        let de_quien_sea = matches!(p.forja, SourceKind::GitHub | SourceKind::GitLab);
        let descripcion = p.descripcion.trim().to_lowercase();
        (de_quien_sea && !descripcion.is_empty())
            .then(|| ((p.nombre.to_lowercase(), descripcion), p.estrellas))
    }

    /// ¿Es la copia de otro, que nadie sigue? Subir el código de «Notepad++» a una cuenta propia no hace otro Notepad++.
    fn es_copia(&self, r: &Resultado) -> bool {
        /// Cuántas veces más seguido tiene que estar el de verdad.
        const VECES: u64 = 100;
        Self::cual(r).is_some_and(|(cual, suyas)| {
            let mas = self.0.get(&cual).copied().unwrap_or_default();
            mas >= suyas.max(1) * VECES
        })
    }
}

/// Los archivos partidos de los que han llegado todos los trozos.
pub fn trozos_completos<'a>(filas: impl IntoIterator<Item = &'a Resultado>) -> HashSet<String> {
    repartir_trozos(filas).0
}

/// Los archivos partidos que están enteros y los que no.
fn repartir_trozos<'a>(
    filas: impl IntoIterator<Item = &'a Resultado>,
) -> (HashSet<String>, HashSet<String>) {
    use undaload_sources::piezas;
    #[derive(Default)]
    struct Partido {
        trozos: Vec<(u32, Option<u64>)>,
        con_instalador: bool,
    }
    let mut hay: HashMap<String, Partido> = HashMap::new();
    let mut instaladores = HashSet::new();
    for r in filas {
        if let Some(t) = piezas::trozo(&r.hit.title) {
            let suyo = hay.entry(t.de).or_default();
            suyo.trozos.push((t.numero, r.hit.size));
            suyo.con_instalador |= t.con_instalador;
        } else {
            instaladores.extend(piezas::instalador(&r.hit.title));
        }
    }
    let (enteros, a_medias): (Vec<_>, Vec<_>) = hay.into_iter().partition(|(de, p)| {
        // Los datos de un instalador pueden caber en uno.
        let todos = piezas::estan_todos(&p.trozos)
            || p.con_instalador && p.trozos.iter().all(|(n, _)| *n == 1);
        todos && (!p.con_instalador || instaladores.contains(de))
    });
    let nombres = |v: Vec<(String, Partido)>| v.into_iter().map(|(de, _)| de).collect();
    (nombres(enteros), nombres(a_medias))
}

/// Por qué un archivo no sirve solo, si es así.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Suelto {
    /// Es un trozo de otro, y faltan los demás.
    Trozo,
    /// Es de las tripas de un programa.
    DeDentro,
}

/// ¿Es un trozo o una tripa de otra cosa? `pedidas` son las palabras de lo buscado: quien escribe «msvcp140.dll» la
/// quiere.
pub fn que_suelto(r: &Resultado, pedidas: &[String]) -> Option<Suelto> {
    use undaload_sources::piezas;
    if r.proyecto.is_some() || r.hit.video.is_some() {
        return None;
    }
    if piezas::trozo(&r.hit.title).is_some() {
        return Some(Suelto::Trozo);
    }
    let de_programa = matches!(
        r.hit.category,
        Category::Games | Category::Programas | Category::Otros
    );
    let extension = r.hit.title.rsplit_once('.').map(|(_, e)| e.to_lowercase());
    let la_pide = extension.is_some_and(|e| pedidas.contains(&e));
    (de_programa && !la_pide && piezas::es_de_dentro(&r.hit.title)).then_some(Suelto::DeDentro)
}

/// Las series de fotos de las que hay más de una: se ven juntas en una fila.
fn series_de_fotos(lista: &[Resultado]) -> HashSet<String> {
    let mut vistas = HashSet::new();
    lista
        .iter()
        .filter_map(|r| r.ficha.obra.as_ref())
        .filter(|o| o.starts_with(obra::DE_FOTOS) && !vistas.insert(o.as_str()))
        .cloned()
        .collect()
}

/// Un instalador va con sus datos, y no se ofrece solo si los tiene aparte.
fn juntar_instaladores(lista: &mut [Resultado], enteros: &HashSet<String>) {
    for r in lista.iter_mut() {
        let suyo = undaload_sources::piezas::instalador(&r.hit.title);
        if let Some(de) = suyo.filter(|de| enteros.contains(de)) {
            r.ficha.obra = Some(format!("{}{de}", obra::DE_TROZOS));
        }
    }
}

/// Un `.torrent` que circula como archivo se junta con el torrent que es: el que se llama igual. Si no ha venido
/// ninguno, los que se llaman igual van en una fila.
fn juntar_torrents_sueltos(lista: &mut [Resultado]) {
    use undaload_sources::piezas;
    let llano = |t: &str| {
        let sin = piezas::sin_extension(piezas::sin_sitio(t));
        undaload_sources::publicacion::nombre_llano(sin).join(" ")
    };
    let sueltos: Vec<(usize, String)> = lista
        .iter()
        .enumerate()
        .filter_map(|(i, r)| {
            let de = obra::de_un_torrent(&r.hit.title)?;
            Some((i, llano(de))).filter(|(_, n)| !n.is_empty())
        })
        .collect();
    if sueltos.is_empty() {
        return;
    }
    let nombres: HashSet<&str> = sueltos.iter().map(|(_, n)| n.as_str()).collect();
    // El torrent suele llamarse como lo que trae, con su extensión o sin ella.
    let mut suyos: HashMap<String, (String, Category)> = HashMap::new();
    for r in lista.iter() {
        if obra::de_un_torrent(&r.hit.title).is_some() || r.hit.infohash.is_none() {
            continue;
        }
        let nombre = llano(&r.hit.title);
        if nombres.contains(nombre.as_str()) {
            suyos
                .entry(nombre)
                .or_insert_with(|| (crate::agrupar::clave_de(r), r.hit.category));
        }
    }
    for (i, nombre) in sueltos {
        let r = &mut lista[i];
        match suyos.get(&nombre) {
            Some((clave, categoria)) => {
                r.ficha.obra = Some(clave.clone());
                r.hit.category = *categoria;
            }
            None => r.ficha.obra = Some(format!("{}{nombre}", obra::DE_TORRENT)),
        }
    }
}

/// Las entidades HTML de los títulos, resueltas, y el idioma que dicen: este es el único sitio por el que
/// pasan todos, y lo que no se enseña nunca se queda aquí.
pub fn limpiar(lista: &mut Vec<Resultado>) {
    for r in &mut *lista {
        let legible = desescapar(&r.hit.title);
        let legible = match bien_leido(&legible) {
            Cow::Owned(arreglado) => Cow::Owned(arreglado),
            Cow::Borrowed(_) => legible,
        };
        if let Cow::Owned(titulo) = legible {
            // De su título salen la calidad y el nombre del enlace.
            r.hit.quality = Some(undaload_sources::hit::parse_quality(&titulo));
            r.hit.title = titulo;
        }
        for otro in &mut r.otros_nombres {
            if let Cow::Owned(arreglado) = bien_leido(otro) {
                *otro = arreglado;
            }
        }
        if r.hit.idioma == Idioma::NoDice
            && r.proyecto.is_none()
            && !adaptadores::dice_su_idioma(r.hit.source)
        {
            r.hit.idioma = idioma::detectar(&r.hit.title);
        }
    }
    lista.retain(|r| se_admite(r, Donde::Corriente));
}

/// ¿Se puede enseñar? Cualquiera de sus nombres lo delata, no solo el que se ve, y también lo que trae dentro.
pub(crate) fn se_admite(r: &Resultado, donde: Donde) -> bool {
    let donde = match r.hit.category {
        Category::Adult => Donde::EntreAdultos,
        _ if r.hit.procedencia.adulta => Donde::EntreAdultos,
        _ => donde,
    };
    let proyecto = r.proyecto.iter().flat_map(|p| [&p.nombre, &p.descripcion]);
    let suyos = todos_sus_nombres(r)
        .chain(r.hit.procedencia.autor.as_deref())
        .chain(r.archivos.iter().map(|a| a.nombre.as_str()))
        .chain(proyecto.map(String::as_str));
    !veto::alguno(suyos, donde) && !r.hit.magnet.as_deref().is_some_and(veto::enlace_vetado)
}

/// Se ha sabido que es para adultos. Dice si se admite también ahí, donde el filtro es más estricto.
pub(crate) fn pasar_a_adultos(r: &mut Resultado) -> bool {
    r.hit.category = Category::Adult;
    se_admite(r, Donde::EntreAdultos)
}

/// Una de las que se apartan, compuesta en el momento para no escribirla en las pruebas.
#[cfg(test)]
pub(crate) fn vetada_de_muestra() -> String {
    format!("{}{} {}yo", "po", "rn", 3 * 4)
}

/// Lee en su título qué obra es. Lo que no pasa por [`preparar`] (series, canales y personas que se siguen) lo
/// necesita igual: sin ello no se sabe de qué serie es un episodio.
pub(crate) fn poner_ficha(r: &mut Resultado) {
    // Un tráiler o un fragmento con el nombre de la obra no es una copia de la obra.
    if !r.hit.source.es_plataforma() {
        // Un juego de su catálogo sí se sabe qué es.
        if r.juego.is_none() && r.proyecto.is_none() {
            r.hit.category = undaload_sources::publicacion::categoria(&r.hit.title, r.hit.category);
        }
        r.ficha = obra::leer(&r.hit.title, r.hit.category);
    }
}

/// Diga lo que diga su nombre, en 99 KB no cabe un vídeo en 4K. Los topes son bajos a propósito: un tráiler de medio
/// minuto los pasa.
fn sin_calidad_imposible(r: &mut Resultado) {
    const MB: u64 = 1_000_000;
    let menos = match r.ficha.calidad {
        Some(obra::Calidad::Uhd) => 15 * MB,
        Some(obra::Calidad::FullHd) => 6 * MB,
        Some(obra::Calidad::Hd) => 3 * MB,
        Some(obra::Calidad::Dvd) => MB,
        _ => return,
    };
    if r.hit.size.is_some_and(|b| b < menos) {
        r.ficha.calidad = None;
    }
}

/// «sitio / 1907 / Sintel» se lee como «sitio»: si el nombre buscado está en otra parte del título, el título es esa.
fn con_el_nombre_buscado(lista: &mut [Resultado], texto: &str) {
    let suyas = esenciales(texto, &[]);
    let Some(buscado) = suyas.first() else { return };
    for r in lista {
        if r.hit.source.es_plataforma() || r.proyecto.is_some() {
            continue;
        }
        let ficha = std::mem::take(&mut r.ficha);
        r.ficha = obra::con_su_nombre(ficha, &r.hit.title, r.hit.category, buscado);
    }
}

/// Deja lo que acaba de llegar como se va a enseñar y le pone su puntuación. Se hace una sola vez y
/// fuera del hilo de la interfaz: analizar mil títulos en cada tanda la congelaba segundos.
pub fn preparar(
    mut lista: Vec<Resultado>,
    texto: &str,
    nombres: &[String],
    categoria: Option<Category>,
    filtros: &Filtros,
) -> Vec<Resultado> {
    limpiar(&mut lista);
    let donde = rank::donde_se_busca(texto, categoria);
    lista.retain(|r| se_admite(r, donde));
    // Lo que su título delata se archiva como lo que es, venga clasificado como venga.
    lista.retain_mut(|r| {
        let ya = r.hit.category == Category::Adult || r.hit.procedencia.adulta;
        if ya || !todos_sus_nombres(r).any(|n| rank::es_adulto(r.hit.category, n)) {
            return true;
        }
        // Al cambiar de sitio cambia también con qué rigor lo mira el filtro de menores.
        if r.hit.source == SourceKind::Civitai && adaptadores::civitai_entero(texto, categoria) {
            // Es un modelo como los demás de esa lista, y lleva su marca.
            r.hit.procedencia.adulta = true;
        } else {
            r.hit.category = Category::Adult;
        }
        se_admite(r, Donde::EntreAdultos)
    });
    lista.iter_mut().for_each(poner_ficha);
    con_el_nombre_buscado(&mut lista, texto);
    lista.iter_mut().for_each(sin_calidad_imposible);
    puntuar(&mut lista, texto, nombres, categoria, filtros);
    // Leer un título cuesta más que todo lo demás: se deja leído aquí, fuera del hilo de la interfaz.
    for r in &lista {
        let _ = crate::entera::leido(r);
    }
    lista
}

/// Prepara un lote entero: las filas que se enseñarán y lo que hay que apuntar de él.
pub fn preparar_lote(
    lote: Lote,
    texto: &str,
    nombres: &[String],
    categoria: Option<Category>,
    filtros: &Filtros,
) -> (Vec<Resultado>, Llegada) {
    let mut libro = lote.libro;
    // Lo que se queda por el camino no se cuenta: es como si no hubiera llegado.
    for r in lote.resultados.iter().chain(&lote.de_otra) {
        libro.no_llego(r.hit.source);
    }
    let lista = |filas| preparar(filas, texto, nombres, categoria, filtros);
    let (resultados, de_otra) = (lista(lote.resultados), lista(lote.de_otra));
    for r in resultados.iter().chain(&de_otra) {
        libro.de(r.hit.source).llegaron += 1;
    }
    let llegada = Llegada {
        libro,
        de_otra,
        siguientes: lote.siguientes,
    };
    (resultados, llegada)
}

/// PeerTube, por ejemplo, busca a su aire: con una palabra suelta de varias, o con ninguna en el
/// título, trae cualquier cosa. Y Wikisource busca dentro del texto entero de cada obra.
fn busca_a_su_aire(kind: SourceKind) -> bool {
    matches!(kind, SourceKind::PeerTube | SourceKind::Wikisource) || kind.es_plataforma()
}

fn todos_sus_nombres(r: &Resultado) -> impl Iterator<Item = &str> {
    std::iter::once(r.hit.title.as_str())
        .chain(r.otros_nombres.iter().map(String::as_str))
        .chain(r.hit.video.iter().flat_map(|video| {
            video
                .autor
                .iter()
                .map(String::as_str)
                .chain(video.palabras_clave.iter().map(String::as_str))
        }))
}

/// Deja listo lo que lee los títulos. La primera vez monta sus reglas y tarda cerca de un segundo, que
/// si no se nota en la primera búsqueda.
pub fn aprender_a_leer() {
    for (titulo, categoria) in [
        (
            "Sintel (2010) 1080p BluRay x265 Castellano.mkv",
            Category::Movies,
        ),
        ("Pioneer One S01E02 720p WEB-DL.mkv", Category::Tv),
        ("Beethoven - Sinfonía 9 [FLAC].zip", Category::Music),
    ] {
        let _ = obra::leer(titulo, categoria);
    }
}

/// Cuántos leen títulos a la vez. Sin acaparar el Mac: es un momento, pero puede haber un vídeo puesto.
const MANOS: usize = 4;

/// Lo que da eD2k de una vez, listo para enseñar.
#[derive(Debug, Default)]
pub struct TandaEd2k {
    /// Archivos nuevos, o que han cambiado de nombre o de gente.
    pub mas: Vec<Resultado>,
    /// Los que por su extensión son de otra categoría.
    pub de_otra: Vec<Resultado>,
    /// Claves de los que no se enseñan nunca: el nombre que llega ahora puede delatar a uno que ya estaba.
    pub vetados: Vec<String>,
}

/// Lee lo que ha dado eD2k.
pub fn preparar_ed2k(
    dados: Vec<ResultadoEd2k>,
    texto: &str,
    categoria: Option<Category>,
    filtros: &Filtros,
) -> TandaEd2k {
    let mut vetados: HashSet<String> = dados.iter().map(|r| clave_ed2k(&r.hash)).collect();
    // Leer un título cuesta lo suyo y llegan de mil en mil: entre varios, se ven antes.
    let trozo = dados.len().div_ceil(MANOS).max(1);
    let trozos: Vec<Vec<ResultadoEd2k>> = dados.chunks(trozo).map(<[_]>::to_vec).collect();
    let leer = |filas| preparar(filas, texto, &[], categoria, filtros);
    let mut tanda = TandaEd2k::default();
    std::thread::scope(|manos| {
        let leyendo: Vec<_> = trozos
            .into_iter()
            .map(|t| {
                manos.spawn(move || {
                    let (suyos, otros) = de_ed2k(t, categoria);
                    (leer(suyos), leer(otros))
                })
            })
            .collect();
        for (mas, de_otra) in leyendo.into_iter().filter_map(|l| l.join().ok()) {
            tanda.mas.extend(mas);
            tanda.de_otra.extend(de_otra);
        }
    });
    for r in tanda.mas.iter().chain(&tanda.de_otra) {
        vetados.remove(&r.clave());
    }
    tanda.vetados = vetados.into_iter().collect();
    tanda
}

/// Qué clases de archivo interesan en cada categoría, para preguntar antes por ellas.
pub fn clases_de(categoria: Option<Category>) -> &'static [Tipo] {
    match categoria {
        None | Some(Category::Otros) => &[],
        Some(Category::Movies | Category::Tv) => &[Tipo::Video],
        Some(Category::Anime) => &[Tipo::Video, Tipo::Comprimido],
        Some(Category::Music) => &[Tipo::Audio],
        Some(Category::Libros) => &[Tipo::Documento, Tipo::Comprimido],
        Some(Category::Programas) => &[Tipo::Programa, Tipo::Disco, Tipo::Comprimido],
        Some(Category::Games) => &[Tipo::Disco, Tipo::Comprimido, Tipo::Programa],
        Some(Category::Adult) => &[Tipo::Video, Tipo::Comprimido, Tipo::Imagen],
        Some(Category::Modelos) => &[Tipo::Comprimido],
        Some(Category::Recursos) => &[Tipo::Comprimido, Tipo::Imagen, Tipo::Documento],
        Some(Category::Android) => &[Tipo::Programa],
    }
}

/// Puntúa cada resultado contra lo buscado o su otro nombre, el que mejor le venga.
pub fn puntuar(
    lista: &mut [Resultado],
    texto: &str,
    nombres: &[String],
    categoria: Option<Category>,
    filtros: &Filtros,
) {
    let config = rank::RankConfig::default();
    let now = ahora();
    // A igualdad, primero lo que está en el idioma pedido o, si no se pide ninguno, en el de la app.
    let de_la_app = undaload_idioma::actual().id();
    let preferido = match filtros.idioma.as_deref().unwrap_or(de_la_app) {
        "es" | "marcas" => Some(Idioma::Castellano),
        "en" => Some(Idioma::Ingles),
        _ => None,
    };
    let consultas: Vec<String> = std::iter::once(rank::consulta_para_fuentes(texto, categoria))
        .chain(nombres.iter().cloned())
        .collect();
    for r in lista {
        r.hit.ensure_magnet();
        r.score = consultas
            .iter()
            .map(|consulta| match &r.proyecto {
                // Nadie «comparte» un proyecto: cuentan su nombre y la gente que lo conoce.
                Some(p) => abierto::puntuar(p, consulta),
                None => {
                    let fiable = confianza(r.hit.source);
                    rank::score(&r.hit, consulta, fiable, now, &config, preferido)
                        .score
                        .total
                }
            })
            .fold(0.0, f64::max);
    }
}

/// Lo que se ha buscado y cómo.
pub struct Pedido<'a> {
    pub texto: &'a str,
    /// El título de la obra en otros idiomas.
    pub nombres: &'a [String],
    pub categoria: Option<Category>,
    /// Qué es lo que más se conoce con ese nombre, según los datos públicos.
    pub conocida: Option<undaload_sources::fichas::Tipo>,
    pub filtros: &'a Filtros,
}

impl<'a> Pedido<'a> {
    /// El de una búsqueda, con esos filtros.
    pub fn de(b: &'a crate::state::Busqueda, filtros: &'a Filtros) -> Self {
        Self {
            texto: &b.texto,
            nombres: &b.nombres,
            categoria: b.categoria,
            // Solo si es lo primero que sale: si delante hay una ciudad o un apellido, el nombre es de muchas cosas.
            conocida: b
                .ficha
                .as_ref()
                .and_then(|f| f.lecturas.first())
                .map(|l| l.tipo),
            filtros,
        }
    }
}

/// Lo que queda de combinar lo que han dado las fuentes.
pub struct Combinado {
    pub lista: Vec<Resultado>,
    pub condiciones: Condiciones,
    /// Lo que se ha apartado y podría valer, sin ordenar. Lo de adultos que nadie ha pedido no está.
    pub dudosos: Vec<Resultado>,
    /// Lo de adultos que ha salido sin pedirlo, como se vería buscando lo mismo en su categoría.
    pub adultos: Vec<Resultado>,
    /// Lo que se ha quitado por decir que no cumple lo pedido: otro idioma, otra calidad.
    pub apartados: Vec<Resultado>,
    /// Qué ha sido de cada fila.
    pub libro: Libro,
}

/// Aparta lo que no toca, une los repetidos y ordena lo que han dado las fuentes. `de_otra` es lo que
/// su fuente dice que es de otra categoría.
pub fn combinar(
    brutos: &[Resultado],
    de_otra: &[Resultado],
    pedido: &Pedido<'_>,
    orden: Orden,
) -> Combinado {
    let filtros = pedido.filtros;
    let adultos = crate::adultos::lo_pide(pedido.texto, pedido.categoria);
    let mut libro = Libro::default();
    // Un regalo que se acaba mientras se mira la lista ya no se ofrece.
    let ahora = ahora();
    let caducado = |r: &&Resultado| r.juego.as_ref().is_some_and(|j| !j.vigente(ahora));
    for r in brutos.iter().filter(caducado) {
        libro.de(r.hit.source).incumplen += 1;
    }
    // Lo que una fuente sabe que es para adultos lo es también en la que no lo dice.
    let vetadas: HashSet<_> = brutos
        .iter()
        .chain(de_otra)
        .filter(|r| !adultos && r.hit.category == Category::Adult)
        .flat_map(|r| dedupe::identidades(&r.hit))
        .collect();
    let mut suyas: Vec<&Resultado> = Vec::new();
    let mut sin_adultos = |filas| -> Vec<&Resultado> {
        let filas: std::slice::Iter<'_, Resultado> = filas;
        let filas = filas.filter(|r| !caducado(r));
        let (caben, fuera): (Vec<&Resultado>, Vec<&Resultado>) = filas.partition(|r| {
            adultos
                || r.hit.category != Category::Adult
                    && !dedupe::identidades(&r.hit).any(|i| vetadas.contains(&i))
        });
        suyas.extend(fuera);
        caben
    };
    let (lista, otras) = (sin_adultos(brutos.iter()), sin_adultos(de_otra.iter()));
    let suyas = en_su_categoria(&suyas, pedido, &mut libro);
    let mut lista = unir(lista, &mut libro);
    let claves = claves(pedido.texto, pedido.nombres, pedido.categoria);
    let otras = rescatar(&mut lista, otras, pedido.categoria, &claves, &mut libro);
    categorias_de_sus_iguales(&mut lista);
    aqui::igualar_nombres(&mut lista);
    // Los catálogos de Android revisan lo que dan: si ya lo tienen, no hace falta la copia de GitHub.
    let en_catalogo: HashSet<String> = lista
        .iter()
        .filter(|r| android::repositorio(r.hit.source).is_some())
        .filter_map(|r| android::github::repositorio_de(r.hit.procedencia.codigo.as_deref()?))
        .collect();
    lista.retain(|r| {
        let ya = android::github::ya_esta(&r.hit, &en_catalogo);
        if ya {
            libro.de(r.hit.source).unidas += 1;
        }
        !ya
    });

    // Con una frase larga, todas las fuentes traen cualquier cosa.
    let larga = claves
        .first()
        .is_some_and(|c| c.len() > PALABRAS_DE_UNA_FRASE);
    let frase = frases::leer(&rank::consulta_para_fuentes(pedido.texto, pedido.categoria));
    let nombres = claves.get(1..).unwrap_or_default();
    let esenciales = esenciales(pedido.texto, pedido.nombres);
    let (enteros, a_medias) = repartir_trozos(&lista);
    juntar_instaladores(&mut lista, &enteros);
    juntar_torrents_sueltos(&mut lista);
    let pedidas = rank::palabras_clave(pedido.texto);
    let series = series_de_fotos(&lista);
    let de_una_serie = |r: &Resultado| {
        // Pidiendo un juego o un libro, veinte escaneos de su caja no son lo pedido.
        matches!(r.hit.category, Category::Recursos | Category::Adult)
            || matches!(pedido.categoria, None | Some(Category::Otros))
                && r.ficha.obra.as_ref().is_some_and(|o| series.contains(o))
    };
    let minimo = segundos_minimos(pedido);
    // «红楼梦» no se parte en palabras: quien lo lleva tal cual responde, aunque otro de sus nombres sí tenga letras. En
    // «呐喊 鲁迅», entre el título y quien lo firma.
    let sin_letras: Vec<Vec<&str>> = std::iter::once(pedido.texto)
        .chain(pedido.nombres.iter().map(String::as_str))
        .filter(|n| rank::palabras_clave(n).is_empty())
        .map(|n| n.split_whitespace().collect::<Vec<_>>())
        .filter(|n| !n.is_empty())
        .collect();
    let lo_lleva = |r: &Resultado| {
        let dice = |n: &&str| todos_sus_nombres(r).any(|suyo| suyo.contains(*n));
        let firma = |n: &&str| {
            let autor = r.hit.procedencia.autor.as_deref();
            autor.is_some_and(|a| a.contains(*n))
        };
        sin_letras
            .iter()
            .any(|n| n.iter().any(dice) && n.iter().all(|x| dice(x) || firma(x)))
    };
    // Una frase normal no es un nombre, y lo de adultos se busca por etiquetas.
    let de_otra_cosa = (!larga && !adultos && frase.is_none())
        .then(|| DeOtraCosa::new(pedido, &claves))
        .flatten();
    let calcados = Calcados::new(&lista);
    // «Krita mac»: un proyecto que solo dice «Mac» no es Krita.
    let sin_sistema: Vec<Vec<String>> = claves
        .iter()
        .map(|c| {
            let dice = c.iter().filter(|p| !programa::dice_un_sistema(p));
            dice.cloned().collect::<Vec<_>>()
        })
        .filter(|c| !c.is_empty())
        .collect();
    let de_que_se_habla = if sin_sistema.is_empty() {
        &claves
    } else {
        &sin_sistema
    };
    // El material se pide por lo que es, y su título puede no decirlo. Pero si alguno lleva el nombre escrito, los que no
    // llevan nada de él no son eso.
    let hay_material_con_nombre = claves.first().is_some_and(|c| c.len() > 1)
        && lista.iter().any(|r| {
            r.hit.category == Category::Recursos && cobertura(r, &claves) == Cobertura::Toda
        });
    // Entre lo de adultos una foto no es la carátula de otra cosa.
    let es_lo_que_se_busca = |r: &Resultado| adultos && rank::es_una_imagen(&r.hit.title);
    let mut dudosos: Vec<Resultado> = lista
        .extract_if(.., |r| {
            // Estas búsquedas las clasifica cada plataforma a partir de sus etiquetas, que pueden
            // no repetirse en el título. La seguridad de Adultos se comprueba después con todos los
            // datos declarados por la publicación.
            if r.hit.source.es_de_adultos() {
                return false;
            }
            let otra_cosa = de_otra_cosa.as_ref().is_some_and(|o| o.lo_es(r)) && !lo_lleva(r);
            if r.hit.video.is_some() {
                return cobertura(r, &claves) != Cobertura::Toda
                    || otra_cosa
                    || es_fragmento(&r.hit, pedido.texto, minimo);
            }
            // Un trozo sin los demás no sirve para nada, se llame como se llame; ni el instalador sin sus datos.
            if undaload_sources::piezas::trozo(&r.hit.title)
                .is_some_and(|t| !enteros.contains(&t.de))
                || undaload_sources::piezas::instalador(&r.hit.title)
                    .is_some_and(|de| a_medias.contains(&de))
                || que_suelto(r, &pedidas) == Some(Suelto::DeDentro)
                || es_suelto(r, &claves) && !de_una_serie(r) && !es_lo_que_se_busca(r)
                || otra_cosa
                || calcados.es_copia(r)
            {
                return true;
            }
            // Lo que lleva todo lo escrito responde a cualquier frase.
            if lo_lleva(r) || cobertura(r, &claves) == Cobertura::Toda {
                return false;
            }
            let vago = (larga || busca_a_su_aire(r.hit.source))
                && cobertura(r, &claves) > Cobertura::Mayoria;
            // El material y las aplicaciones se piden por lo que son, y solo contestan sus catálogos. De un proyecto y de
            // un juego con sus temas cuenta también lo que dicen de sí.
            let de_catalogo = matches!(r.hit.category, Category::Recursos | Category::Android)
                || r.proyecto.is_some()
                || r.juego.as_ref().is_some_and(|j| !j.temas.is_empty());
            // Lo de adultos se busca por etiquetas, que sus títulos no repiten.
            let ajeno = !larga
                && !adultos
                && frase.is_none()
                && if r.proyecto.is_some() {
                    cobertura(r, &claves) != Cobertura::Toda
                        && cobertura(r, de_que_se_habla) == Cobertura::Nada
                } else if de_catalogo {
                    (r.hit.category != Category::Recursos || hay_material_con_nombre)
                        && cobertura(r, &claves) == Cobertura::Nada
                } else {
                    !se_parece(r, &esenciales)
                };
            vago || ajeno
                || frase.as_ref().is_some_and(|f| !match &r.proyecto {
                    Some(p) => {
                        let dice = format!("{} {} {}", r.hit.title, p.nombre, p.descripcion);
                        f.admite(r.hit.category, &dice, nombres)
                    }
                    None => f.admite(r.hit.category, &r.hit.title, nombres),
                })
        })
        .collect();
    // «Little Women 2019 Greta Gerwig»: sin nadie que lleve todas las palabras, un dibujo para juegos que lleva una no puede
    // ir delante de la película, que lleva casi todas.
    if pedido.categoria.is_none() && con_todo(&lista, &claves) == 0 {
        let de_material = |r: &Resultado| r.hit.category == Category::Recursos;
        let quien_mas_lleva = dudosos
            .iter()
            .filter(|r| !de_material(r) && disponibilidad(r) != Disponible::Nadie)
            .map(|r| cobertura(r, &claves))
            .min();
        if let Some(mejor) = quien_mas_lleva {
            let peores = lista.extract_if(.., |r| de_material(r) && cobertura(r, &claves) > mejor);
            dudosos.extend(peores);
        }
    }
    // Ha llegado lo que se busca, y esto solo lleva sus palabras, cada una por su lado: va aparte, con lo que no parece serlo.
    let obra = Obra::de(pedido, &lista);
    dudosos.extend(lista.extract_if(.., |r| r.proyecto.is_none() && obra.salteada(r)));
    for r in &dudosos {
        libro.de(r.hit.source).no_es_eso += 1;
    }
    for r in &otras {
        libro.de(r.hit.source).de_otra += 1;
    }
    dudosos.extend(otras);

    let mut apartados = Vec::new();
    let condiciones = if filtros.resumen().is_empty() {
        Condiciones::Ninguna
    } else if !lista.iter().any(|r| filtros.cumple(r)) {
        Condiciones::NadieCumple
    } else if filtros.relajados {
        Condiciones::Relajadas
    } else {
        // Lo que no lo dice se queda, detrás de lo que cumple.
        let mut ocultos = 0;
        for r in lista.extract_if(.., |r| filtros.incumple(r)) {
            libro.de(r.hit.source).incumplen += 1;
            ocultos += 1;
            apartados.push(r);
        }
        Condiciones::Cumplen { ocultos }
    };
    for r in &lista {
        libro.de(r.hit.source).ensenadas += 1;
    }
    ordenar(&mut lista, pedido, &claves, orden);
    Combinado {
        lista,
        condiciones,
        dudosos,
        adultos: suyas,
        apartados,
        libro,
    }
}

/// Lo de adultos que ha salido buscando otra cosa, combinado como si se hubiera buscado en su categoría: es lo que se
/// verá al ir a ella. Lo que no pasa el filtro de menores, que ahí es más estricto, es como si no hubiera llegado.
fn en_su_categoria(filas: &[&Resultado], pedido: &Pedido<'_>, libro: &mut Libro) -> Vec<Resultado> {
    if filas.is_empty() {
        return Vec::new();
    }
    if !crate::adultos::vale_entre_lo_suyo(pedido.texto) {
        for r in filas {
            libro.de(r.hit.source).vetadas += 1;
        }
        return Vec::new();
    }
    let mut vetadas = HashSet::new();
    let mut suyas: Vec<Resultado> = Vec::with_capacity(filas.len());
    for r in filas {
        // Una fuente dice que lo es, y la otra, con el mismo archivo, no: vale lo que dice la que lo sabe.
        let mut r = (*r).clone();
        let ya = std::mem::replace(&mut r.hit.category, Category::Adult) == Category::Adult;
        if ya || se_admite(&r, Donde::EntreAdultos) {
            suyas.push(r);
        } else {
            vetadas.extend(dedupe::identidades(&r.hit));
            libro.de(r.hit.source).vetadas += 1;
        }
    }
    // Un solo nombre lo delata para todas las copias del mismo archivo.
    suyas.retain(|r| {
        let pasa = !dedupe::identidades(&r.hit).any(|i| vetadas.contains(&i));
        let cuenta = libro.de(r.hit.source);
        *(if pasa {
            &mut cuenta.adultos
        } else {
            &mut cuenta.vetadas
        }) += 1;
        pasa
    });
    let suyo = Pedido {
        categoria: Some(Category::Adult),
        ..*pedido
    };
    combinar(&suyas, &[], &suyo, Orden::Mejores).lista
}

/// Lo de adultos que ha salido en una búsqueda que no lo pedía.
pub fn adultos_sin_pedir(b: &crate::state::Busqueda) -> Vec<Resultado> {
    let pedido = Pedido::de(b, &b.filtros);
    combinar(&b.brutos, &b.de_otra, &pedido, Orden::Mejores).adultos
}

/// Pone entre lo demás lo de adultos que responde del todo a lo buscado: a igual parecido, detrás. Lo demás se queda
/// en el mismo orden que si no estuviera.
pub fn mezclar_adultos(
    lista: &mut Vec<Resultado>,
    suyas: Vec<Resultado>,
    pedido: &Pedido<'_>,
    orden: Orden,
    libro: &mut Libro,
) {
    let claves = claves(pedido.texto, pedido.nombres, pedido.categoria);
    let esenciales = esenciales(pedido.texto, pedido.nombres);
    let responde = |r: &Resultado| {
        cobertura(r, &claves) == Cobertura::Toda
            && (r.hit.video.is_some() || se_parece(r, &esenciales))
    };
    let en_su_sitio = |r: &Resultado| {
        r.aviso.is_none() && !es_suelto(r, &claves) && cobertura(r, &claves) == Cobertura::Toda
    };
    let (de_ver, archivos): (Vec<_>, Vec<_>) = suyas
        .into_iter()
        .filter(responde)
        .partition(|r| r.hit.source.es_plataforma());
    for r in de_ver.iter().chain(&archivos) {
        let cuenta = libro.de(r.hit.source);
        cuenta.adultos = cuenta.adultos.saturating_sub(1);
        cuenta.ensenadas += 1;
    }
    // Las publicaciones van detrás de los archivos, cada una con las suyas.
    let publicadas = lista.partition_point(|r| !r.hit.source.es_plataforma());
    for (suyas, desde, hasta) in [(de_ver, publicadas, lista.len()), (archivos, 0, publicadas)] {
        let tras = lista[desde..hasta]
            .iter()
            .take_while(|r| en_su_sitio(r))
            .count();
        lista.splice(desde + tras..desde + tras, suyas);
    }
    por_su_orden(lista, pedido, &claves, orden);
}

/// Pone una lista en el orden pedido. En cualquiera, las carátulas y los subtítulos que nadie pidió van
/// al final; detrás, lo de eD2k que consta que no tiene nadie; y lo último, lo que no es de fiar.
pub fn ordenar(lista: &mut [Resultado], pedido: &Pedido<'_>, claves: &[Vec<String>], orden: Orden) {
    // A igual calidad, o dentro de cada fuente, lo mejor delante.
    if matches!(
        orden.derecho(),
        Orden::Mejores | Orden::Calidad | Orden::Fuente
    ) {
        mejores_primero(lista, pedido, claves);
    }
    por_su_orden(lista, pedido, claves, orden);
}

/// Lo que cada orden pone delante; en lo que empatan se quedan como estaban.
fn por_su_orden(
    lista: &mut [Resultado],
    pedido: &Pedido<'_>,
    claves: &[Vec<String>],
    orden: Orden,
) {
    let año = año_pedido(pedido.texto);
    let suelto = |r: &Resultado| {
        let nadie = r.hit.source == SourceKind::Ed2k && disponibilidad(r) == Disponible::Nadie;
        // Pidiendo «Nosferatu 1922», la de 2024 no es lo pedido por mucha gente que la comparta.
        let de_otro_año = lejos_del_año(r, año);
        (r.aviso.is_some(), nadie, es_suelto(r, claves), de_otro_año)
    };
    match orden {
        Orden::Mejores => {}
        Orden::Compartidos => {
            lista.sort_by_cached_key(|r| (suelto(r), Reverse(r.hit.seeders)));
        }
        // Lo que no lo dice va al final en los dos sentidos.
        Orden::MenosCompartidos => {
            lista.sort_by_cached_key(|r| (suelto(r), r.hit.seeders.is_none(), r.hit.seeders));
        }
        Orden::Tamano => {
            lista.sort_by_cached_key(|r| (suelto(r), r.hit.size.is_none(), Reverse(r.hit.size)));
        }
        Orden::TamanoMenor => {
            lista.sort_by_cached_key(|r| (suelto(r), r.hit.size.is_none(), r.hit.size));
        }
        Orden::Recientes => lista.sort_by_cached_key(|r| (suelto(r), Reverse(r.hit.added))),
        Orden::Antiguos => {
            lista.sort_by_cached_key(|r| (suelto(r), r.hit.added.is_none(), r.hit.added));
        }
        Orden::PeorCalidad => {
            lista.sort_by_cached_key(|r| {
                let rango = crate::obra::rango_de_calidad(r);
                (suelto(r), rango.is_none(), rango)
            });
        }
        Orden::Calidad => {
            lista.sort_by_cached_key(|r| (suelto(r), Reverse(crate::obra::rango_de_calidad(r))));
        }
        // Lo reparte en apartados `agrupar`, el de lo mejor delante.
        Orden::Fuente | Orden::FuentePorNombre => lista.sort_by_cached_key(suelto),
    }
    lista.sort_by_key(|r| r.hit.source.es_plataforma());
}

/// Mira si lo que una fuente dice que es de otra categoría es en realidad de la pedida: el mismo archivo
/// lo da otra fuente, o esta no lo supo clasificar y se llama igual que algo que sí lo es. Devuelve el
/// resto.
fn rescatar(
    lista: &mut Vec<Resultado>,
    otras: Vec<&Resultado>,
    pedida: Option<Category>,
    claves: &[Vec<String>],
    libro: &mut Libro,
) -> Vec<Resultado> {
    if otras.is_empty() {
        return Vec::new();
    }
    let donde: HashMap<_, usize> = lista
        .iter()
        .enumerate()
        .flat_map(|(i, r)| dedupe::identidades(&r.hit).map(move |id| (id, i)))
        .collect();
    let nombres: HashSet<String> = lista
        .iter()
        .filter(|r| r.hit.video.is_none())
        .map(nombre_llano)
        .collect();
    let mut resto = Vec::new();
    for r in otras {
        if let Some(i) = dedupe::identidades(&r.hit).find_map(|id| donde.get(&id)) {
            let mia = lista[*i].hit.seeders;
            dedupe::fundir(&mut lista[*i].hit, &r.hit);
            lista[*i].quedarse_la_comprobada(mia, r);
            libro.de(r.hit.source).unidas += 1;
        } else if let Some(pedida) = pedida
            && r.hit.category == Category::Otros
            && cobertura(r, claves) == Cobertura::Toda
            && nombres.contains(&nombre_llano(r))
        {
            let mut r = r.clone();
            r.hit.category = pedida;
            lista.push(r);
        } else {
            resto.push(r);
        }
    }
    unir(resto, libro)
}

fn es_suelto(r: &Resultado, claves: &[Vec<String>]) -> bool {
    r.proyecto.is_none()
        && claves
            .first()
            .is_some_and(|c| rank::es_suelto(&r.hit.title, c))
}

/// El mismo contenido visto en varias fuentes es una fila que suma rastreadores. Se queda la copia
/// que más gente comparte. Sin una huella que lo demuestre, dos que se llaman igual no son el mismo: para
/// eso está la obra, que las junta en una fila sin perder ninguna.
fn unir(mut lista: Vec<&Resultado>, libro: &mut Libro) -> Vec<Resultado> {
    lista.sort_by_key(|r| Reverse(r.hit.seeders));
    let mut salida: Vec<Resultado> = Vec::with_capacity(lista.len());
    let mut vistos = HashMap::new();
    let mut fichas = HashSet::new();
    for r in lista {
        let ya = dedupe::identidades(&r.hit).find_map(|i| vistos.get(&i).copied());
        let i = match ya {
            Some(i) => {
                libro.de(r.hit.source).unidas += 1;
                let destino: &mut Resultado = &mut salida[i];
                let mia = destino.hit.seeders;
                dedupe::fundir(&mut destino.hit, &r.hit);
                destino.quedarse_la_comprobada(mia, r);
                if destino.hit.category == Category::Otros {
                    destino.hit.category = r.hit.category;
                }
                if destino.archivos.is_empty() {
                    destino.archivos.clone_from(&r.archivos);
                }
                i
            }
            // Sin huella de torrent, la misma ficha dos veces: la misma dirección en la misma fuente.
            None if r.hit.infohash.is_none() && !fichas.insert(r.clave()) => {
                libro.de(r.hit.source).unidas += 1;
                continue;
            }
            None => {
                salida.push(r.clone());
                salida.len() - 1
            }
        };
        for identidad in dedupe::identidades(&r.hit) {
            vistos.insert(identidad, i);
        }
    }
    salida
}

/// El título sin año ni calidad. Los paréntesis y los puntos se quitan antes para reconocerlos.
fn nombre_llano(r: &Resultado) -> String {
    let llano = r.hit.title.replace(['(', ')', '[', ']', '.', '_'], " ");
    rank::palabras_clave(&solo_titulo(&llano)).join(" ")
}

/// Lo que su fuente deja en «Otros» y se llama igual que algo ya clasificado es lo mismo: el torrent
/// «Sintel» sin categoría es la película «Sintel (2010) 720p».
fn categorias_de_sus_iguales(lista: &mut [Resultado]) {
    if lista.iter().all(|r| r.hit.category != Category::Otros) {
        return;
    }
    let nombre = nombre_llano;
    let mut vistas: HashMap<String, Option<Category>> = HashMap::new();
    // Lo publicado no enseña nada de las copias: su título lo escribe cualquiera.
    for r in lista
        .iter()
        .filter(|r| r.hit.category != Category::Otros && r.hit.video.is_none())
    {
        vistas
            .entry(nombre(r))
            // Si no se ponen de acuerdo, no se adivina.
            .and_modify(|c| *c = c.filter(|c| *c == r.hit.category))
            .or_insert(Some(r.hit.category));
    }
    // Un vídeo publicado con el nombre de una película puede ser su tráiler: no se le pone.
    for r in lista
        .iter_mut()
        .filter(|r| r.hit.category == Category::Otros && r.hit.video.is_none())
    {
        if let Some(Some(categoria)) = vistas.get(&nombre(r)) {
            r.hit.category = *categoria;
        }
    }
}

/// De lo que más pesa a lo que menos: que no sea una publicación de plataforma, que va en su apartado detrás de toda
/// copia; que sea de fiar; que diga ser de la categoría elegida; que cumpla lo pedido; que no sea un archivo suelto que
/// nadie pidió; que no esté muerto; cuánto de lo buscado lleva; que sea lo que se querría (`gusto`); de un programa, que
/// vaya aquí, que venga de quien lo hace y que sea el último (`aqui`); que se sepa que alguien lo tiene; y la
/// puntuación. Es el mismo al llegar los resultados y al compararlos por significado.
pub fn mejores_primero(lista: &mut [Resultado], pedido: &Pedido<'_>, claves: &[Vec<String>]) {
    let filtros = pedido.filtros;
    let elegida = pedido.categoria.filter(|c| *c != Category::Otros);
    let obra = Obra::de(pedido, lista);
    let criterio = Criterio::de(pedido, claves, lista);
    let gusto = Gusto::de(pedido, lista);
    let formatos = crate::entera::formatos_pedidos(pedido.texto);
    let año = año_pedido(pedido.texto);
    let le_faltan = |r: &Resultado| {
        if formatos.is_empty() && año.is_none() {
            return 0;
        }
        let dice = undaload_sources::publicacion::nombre_llano(&r.hit.title);
        // Una biblioteca no dice en el título que da un EPUB: lo dice su dirección.
        let lo_da = |f: &str| {
            let direccion = r.hit.descarga_directa.as_deref().unwrap_or_default();
            gusto.pide_un_clasico() && direccion.to_lowercase().contains(f)
        };
        let faltan = formatos.iter().filter(|f| !dice.contains(f) && !lo_da(f));
        lejos_del_año(r, año) + faltan.count()
    };
    // De lo que no se parte en palabras, primero lo que lo lleva tal cual: «哈姆雷特» antes que «Hamlet».
    let mudo = claves.first().is_some_and(Vec::is_empty);
    let sin_lo_escrito = |r: &Resultado| {
        let lo_lleva = |parte: &str| todos_sus_nombres(r).any(|n| n.contains(parte));
        mudo && !pedido.texto.split_whitespace().any(lo_lleva)
    };
    lista.sort_by_cached_key(|r| {
        // Los agregadores que no dicen de qué es algo: eso no adelanta a lo que sí lo dice.
        let sin_decir = elegida.is_some()
            && r.hit.category == Category::Otros
            && es_general(r.hit.source)
            // Un parche tampoco adelanta a un juego que su fuente no ha clasificado.
            || criterio.es_anadido(r);
        let suyo = gusto.la_nombra(r);
        // Qué tiene que ver con la obra se pregunta dos veces, y mirarlo cuesta. Un vídeo que la nombra de pasada va detrás.
        let relacion = obra.distingue.then(|| obra.relacion(r)).flatten();
        (
            r.hit.source.es_plataforma(),
            r.aviso.is_some(),
            sin_decir,
            !gusto.es_de_clasica()
                && (relacion == Some(undaload_sources::entera::Relacion::Menciona)
                    || obra.salteada(r)),
            (!filtros.cumple(r), filtros.incumple(r)),
            (
                es_suelto(r, claves),
                disponibilidad(r) == Disponible::Nadie || r.hit.procedencia.abandonado,
            ),
            // «Sintel 1080p», «Nosferatu 1922», «Don Quijote epub»: como se ha pedido.
            le_faltan(r),
            (
                if suyo {
                    Cobertura::Toda
                } else if sin_lo_escrito(r) && en_otras_letras(&r.hit.title) {
                    Cobertura::Mayoria
                } else {
                    cobertura(r, claves)
                },
                gusto.no_lo_firma(r),
                !gusto.es_de_clasica()
                    && !(suyo && gusto.pide_un_clasico())
                    && obra.sigue_con_otras_palabras(r, relacion.as_ref()),
            ),
            (gusto.puesto(r), sin_lo_escrito(r), criterio.puesto(r)),
            disponibilidad(r) == Disponible::NoSeSabe,
            // Lo que revisa un catálogo y, detrás, lo que nadie ha revisado: primero lo que más gente conoce.
            (
                r.hit.procedencia.estrellas.is_some(),
                Reverse(r.hit.procedencia.estrellas),
            ),
            Reverse((r.score * 1e6) as i64),
        )
    });
}

/// «(antes Minetest)»: cómo se llamaba.
fn antes_se_llamaba(descripcion: &str) -> Option<&str> {
    ["(antes ", "(formerly ", "(previously "]
        .iter()
        .find_map(|p| descripcion.split_once(p))
        .and_then(|(_, resto)| resto.split_once(')'))
        .map(|(nombre, _)| nombre)
}

/// Los nombres de lo que se busca, para distinguir lo que es la obra de lo que solo la menciona.
struct Obra {
    nombres: undaload_sources::entera::Nombres,
    /// Con una sola palabra no se distingue si nada se llama así: «macleod» está en medio de «Kevin MacLeod» y es él.
    distingue: bool,
    /// Los mismos, sin espacios: «linuxmint». Sin el sistema para el que se pide.
    juntos: Vec<String>,
    /// Con lo que empieza lo escrito, palabra a palabra: «obs», de «obs studio».
    cabezas: Vec<String>,
    /// Las palabras de cada nombre, si ha llegado algo que se llama así. Sin nada que lo sea, lo que solo las lleva se queda donde
    /// estaba: «Nosferatu Murnau» no es el nombre de ninguna copia.
    claves: Vec<Vec<String>>,
}

impl Obra {
    fn de(pedido: &Pedido<'_>, lista: &[Resultado]) -> Self {
        /// Cuántas copias que se llaman justo así hacen de una palabra suelta un título.
        const BASTAN: usize = 3;
        let entera = crate::entera::solo_nombre(pedido.texto);
        let (consulta, _) = crate::entera::sin_año(&entera, crate::entera::este_año());
        let largo = rank::palabras_clave(&consulta).len();
        let sin_sistema = match programa::sistema_pedido(&consulta) {
            Some(_) => consulta
                .rsplit_once(' ')
                .map_or(consulta.as_str(), |(n, _)| n),
            None => &consulta,
        };
        let sin_sistema = sin_sistema
            .trim_end_matches(" para")
            .trim_end_matches(" for");
        let palabras: Vec<&str> = sin_sistema.split_whitespace().collect();
        let mut obra = Self {
            distingue: false,
            claves: Vec::new(),
            cabezas: (1..palabras.len())
                .map(|n| programa::junto(&palabras[..n].join(" ")))
                .filter(|c| c.len() > 2)
                .collect(),
            juntos: [sin_sistema, &entera]
                .into_iter()
                .chain(pedido.nombres.iter().map(String::as_str))
                .map(programa::junto)
                .filter(|n| !n.is_empty())
                .collect(),
            nombres: undaload_sources::entera::Nombres::nuevos(
                [consulta.as_str(), &entera]
                    .into_iter()
                    .chain(pedido.nombres.iter().map(String::as_str)),
            ),
        };
        let se_llama =
            |r: &&Resultado| obra.relacion(r) == Some(undaload_sources::entera::Relacion::Es);
        let hay_alguna = largo > 1
            && lista
                .iter()
                .any(|r| se_llama(&r) || obra.empieza_asi(r) == Some(true));
        obra.distingue = (2..=PALABRAS_DE_UNA_FRASE).contains(&largo)
            || largo == 1 && lista.iter().filter(se_llama).take(BASTAN).count() == BASTAN;
        if hay_alguna {
            let nombres =
                std::iter::once(consulta.as_str()).chain(pedido.nombres.iter().map(String::as_str));
            obra.claves = nombres.map(rank::palabras_clave).collect();
            obra.claves.retain(|c| c.len() > 1);
        }
        obra
    }

    /// Lleva las palabras, pero cada una por su lado, y se llama de otra manera: «The Pioneer Woman S30E08 One Pan Dinners» no es
    /// «Pioneer One».
    fn salteada(&self, r: &Resultado) -> bool {
        let de_otra = self.relacion(r) == Some(undaload_sources::entera::Relacion::Ninguna)
            || self.empieza_asi(r) == Some(false);
        if self.claves.is_empty() || !de_otra {
            return false;
        }
        let dice = rank::palabras_clave(&r.hit.title);
        let nombre = rank::palabras_clave(&crate::entera::leido(r).lectura.nombre.join(" "));
        let trozos: Vec<Vec<String>> = r
            .hit
            .title
            .split(" - ")
            .flat_map(|t| t.split(" — "))
            .map(rank::palabras_clave)
            .collect();
        let mut alguna = false;
        for suyas in &self.claves {
            if !suyas.iter().all(|p| dice.contains(p)) {
                continue;
            }
            let juntas = |v: &[String]| suyas.iter().all(|p| v.contains(p));
            // «Gilbert M. 'Broncho Billy' Anderson»: en su nombre y en su orden, aunque lleve algo en medio.
            let en_orden = |dichas: &[String]| {
                let mut van = dichas.iter();
                suyas.iter().all(|p| van.any(|n| n == p))
            };
            // En un libro, además, sin repartirse entre el autor y el título: «Time Management - The Human Machine».
            let en_su_orden = en_orden(&nombre)
                && (r.hit.category != Category::Libros || trozos.iter().any(|t| en_orden(t)));
            // «Fantasma de la ópera», por «fantasma opera», y lo que su nombre no lleva nada más que lo pedido.
            // Y si está entera detrás del nombre, es quien la hizo o de qué habla: «His Regeneration (1915) Directed By…».
            let ninguna_en_el_nombre = !suyas.iter().any(|p| nombre.contains(p));
            if en_su_orden
                || ninguna_en_el_nombre
                || dice.windows(suyas.len()).any(juntas)
                || nombre.iter().all(|p| suyas.contains(p))
            {
                return false;
            }
            alguna = true;
        }
        alguna
    }

    /// ¿Empieza un libro por el nombre de la obra? «Rutas por la Mancha - Guía de Don Benito y Quijote» no. Nada si no es un libro.
    fn empieza_asi(&self, r: &Resultado) -> Option<bool> {
        use undaload_sources::entera::Relacion;
        if r.hit.category != Category::Libros || r.proyecto.is_some() {
            return None;
        }
        let nombre = &crate::entera::leido(r).lectura.nombre;
        let relacion = self.nombres.relacion(nombre, &[]);
        Some(matches!(relacion, Relacion::Es | Relacion::Deriva(_)))
    }

    /// Qué tiene que ver un vídeo con la obra. En un disco el nombre va donde quiere quien lo publica.
    fn relacion(&self, r: &Resultado) -> Option<undaload_sources::entera::Relacion> {
        let de_ver = matches!(
            r.hit.category,
            Category::Movies | Category::Tv | Category::Anime | Category::Otros
        );
        if !de_ver || r.proyecto.is_some() {
            return None;
        }
        let leido = crate::entera::leido(r);
        let l = &leido.lectura;
        Some(self.nombres.relacion(&l.nombre, &l.trozos))
    }

    /// «La noche de los muertos vivientes: estallido zombi» va detrás de «La noche de los muertos vivientes», y los
    /// cursos de Blender, detrás de «Blender 5.2».
    fn sigue_con_otras_palabras(
        &self,
        r: &Resultado,
        relacion: Option<&undaload_sources::entera::Relacion>,
    ) -> bool {
        use undaload_sources::entera::{Relacion, solo_version};
        let leido = crate::entera::leido(r);
        let de_programa = matches!(r.hit.category, Category::Programas | Category::Games);
        let de_musica = r.hit.category == Category::Music;
        // Lo que no se ve se llama por delante de otras palabras: un libro, un programa y lo que nadie ha clasificado.
        // También un comprimido sin clasificar que se llama como él.
        let puede_serlo =
            de_programa || r.hit.category == Category::Otros && !leido.lectura.de_video;
        if puede_serlo && let Some(suyo) = self.se_llama_justo_asi(r) {
            return !suyo;
        }
        let no_se_ve = de_programa
            || de_musica
            || r.hit.category == Category::Libros
            || r.hit.category == Category::Otros && !leido.lectura.de_video;
        if no_se_ve && r.proyecto.is_none() {
            return match self.nombres.relacion(&leido.lectura.nombre, &[]) {
                Relacion::Es => false,
                // De un grupo, todos sus discos siguen con otras palabras.
                Relacion::Deriva(resto) => !de_musica && !(de_programa && solo_version(&resto)),
                Relacion::Menciona | Relacion::Ninguna => true,
            };
        }
        matches!(relacion, Some(Relacion::Deriva(_)))
    }

    /// ¿Es el programa que se busca, y no otro que lo lleva en el nombre? De un proyecto, por su nombre o por el que le
    /// da su catálogo. Nada si su nombre no basta para decirlo.
    fn se_llama_justo_asi(&self, r: &Resultado) -> Option<bool> {
        let junto = programa::junto;
        if let Some(p) = &r.proyecto {
            let id = p.id.rsplit('/').next().unwrap_or(&p.id);
            let suyos: Vec<String> = [p.nombre.as_str(), id.trim_end_matches("-app")]
                .into_iter()
                .chain(antes_se_llamaba(&p.descripcion))
                .map(junto)
                .collect();
            return Some(self.juntos.iter().any(|pedido| {
                suyos.iter().any(|s| {
                    // «OBS» es «OBS Studio», y «AltTab», «alt-tab-macos».
                    let sin_mac = ["macos", "mac", "osx"]
                        .iter()
                        .find_map(|c| s.strip_suffix(c));
                    s == pedido || sin_mac == Some(pedido.as_str()) || self.cabezas.contains(s)
                })
            }));
        }
        let familia = &aqui::programa(r)?.familia;
        self.juntos.contains(familia).then_some(true)
    }
}

/// Palabras de un vídeo que habla de una obra o enseña un trozo, y no es la obra.
const DE_FRAGMENTO: [&str; 26] = [
    "trailer",
    "teaser",
    "clip",
    "clips",
    "escena",
    "escenas",
    "scene",
    "reaccion",
    "reaction",
    "noticia",
    "noticias",
    "news",
    "resumen",
    "avance",
    "shorts",
    "highlights",
    "making",
    "apertura",
    "opening",
    "aplausos",
    "entrevista",
    "interview",
    "review",
    "critica",
    "analisis",
    "explicado",
];

/// Quien pide esto no pide un vídeo.
const NO_SE_VE: [&str; 8] = [
    "fotos",
    "imagenes",
    "photos",
    "images",
    "wallpaper",
    "epub",
    "pdf",
    "iso",
];

/// Lo que tiene que durar, como poco, lo que se pide: un tráiler no es la película. De cine a secas
/// caben los cortos; quien escribe «película» pide un largo.
fn segundos_minimos(pedido: &Pedido<'_>) -> u32 {
    let palabras = rank::palabras_clave(pedido.texto);
    let dice = |marcas: &[&str]| palabras.iter().any(|p| marcas.contains(&p.as_str()));
    let año = palabras
        .iter()
        .any(|p| p.len() == 4 && p.parse::<u16>().is_ok_and(|a| (1900..2100).contains(&a)));
    let minutos = if dice(&["pelicula", "peliculas", "movie", "film"]) {
        40
    } else if pedido.categoria == Some(Category::Tv) || dice(&["documental", "documentary"]) {
        15
    } else if dice(&["sinfonia", "symphony", "concierto", "concert"]) {
        10
    } else if pedido.categoria == Some(Category::Movies) || pedido.categoria.is_none() && año {
        // Por encima de un tráiler y por debajo de un corto de diez minutos, que se quedan en 9:56.
        4
    } else {
        1
    };
    minutos * 60
}

/// ¿Es una publicación que no puede ser lo buscado: se piden fotos o un archivo que no es un vídeo, dura demasiado poco
/// o su título dice que es un trozo o que habla de la obra?
fn es_fragmento(hit: &SearchHit, texto: &str, minimo: u32) -> bool {
    let Some(video) = &hit.video else {
        return false;
    };
    let pedidas = rank::palabras_clave(texto);
    pedidas.iter().any(|p| NO_SE_VE.contains(&p.as_str()))
        || video.segundos.is_some_and(|s| s < minimo)
        || rank::palabras_clave(&hit.title)
            .iter()
            .any(|p| DE_FRAGMENTO.contains(&p.as_str()) && !pedidas.contains(p))
}

/// Cuántas copias, sin contar lo de las plataformas, llevan todo lo buscado; se deja de contar en
/// `tope`, que mirar miles de filas cuesta.
pub fn copias_con_todo(lista: &[Resultado], claves: &[Vec<String>], tope: usize) -> usize {
    lista
        .iter()
        .filter(|r| !r.hit.source.es_plataforma() && cobertura(r, claves) == Cobertura::Toda)
        .take(tope)
        .count()
}

#[derive(PartialEq, Eq)]
enum Disponible {
    Si,
    NoSeSabe,
    Nadie,
}

fn disponibilidad(r: &Resultado) -> Disponible {
    match r.hit.seeders {
        _ if r.proyecto.is_some() => Disponible::Si,
        // Lo reparte su autor o su tienda: no depende de que alguien lo comparta.
        None if r
            .juego
            .as_ref()
            .is_some_and(|j| j.permiso != Permiso::SinComprobar) =>
        {
            Disponible::Si
        }
        // El listado de la distribución no dice cuántos comparten, pero el torrent es el suyo.
        _ if r.hit.source == SourceKind::Sistemas => Disponible::Si,
        _ if r.hit.source.lo_publica_su_autor() => Disponible::Si,
        // Los siembra el propio sitio, que no cuenta cuántos más hay.
        None if r.hit.source == SourceKind::FossTorrents => Disponible::Si,
        Some(0) => Disponible::Nadie,
        Some(_) => Disponible::Si,
        None => Disponible::NoSeSabe,
    }
}

/// Por qué no fiarse, en pocas palabras.
pub fn aviso_corto(aviso: Aviso) -> &'static str {
    match aviso {
        Aviso::Virus => t!("tenía un virus"),
        Aviso::Falso => t!("falso, según quien lo tiene"),
        Aviso::Disfrazado => t!("un programa disfrazado"),
        Aviso::NombresDistintos => t!("quizá no sea lo que dice"),
    }
}

/// Lo mismo, para su ficha.
pub fn aviso_largo(aviso: Aviso) -> &'static str {
    match aviso {
        Aviso::Virus => t!("Ya lo descargaste una vez y tenía un virus. Mejor elige otro."),
        Aviso::Falso => t!("Quienes lo tienen lo han marcado como falso. Mejor elige otro."),
        Aviso::Disfrazado => {
            t!(
                "Es un programa que se hace pasar por otra cosa, como hacen los virus. Mejor elige otro."
            )
        }
        Aviso::NombresDistintos => {
            t!(
                "Cada persona lo comparte con el nombre de una cosa distinta: puede no ser lo que dice."
            )
        }
    }
}

textos! { /// Su título no lleva nada de lo que se busca.
pub const NO_LO_DICE: &str = t!("No lo dice su título; lo da la fuente"); }

/// Por qué un resultado está donde está, con las mismas razones que lo ordenan.
pub fn motivo_del_puesto(r: &Resultado, claves: &[Vec<String>], criterio: &Criterio) -> String {
    let mut razones: Vec<String> = r
        .aviso
        .map(|a| aviso_corto(a).to_owned())
        .into_iter()
        .collect();
    razones.push(
        match cobertura(r, claves) {
            Cobertura::Toda => t!("Lleva todo lo que buscas"),
            Cobertura::Mayoria => t!("Lleva casi todo lo que buscas"),
            Cobertura::Parte => t!("Lleva solo parte de lo que buscas"),
            Cobertura::Nada => *NO_LO_DICE,
        }
        .to_owned(),
    );
    if es_suelto(r, claves) {
        razones.push(t!("es un archivo suelto").to_owned());
    }
    // De lo publicado en una plataforma nadie «comparte»: no hay nada que decir de eso.
    if r.hit.video.is_some() {
        return razones.join(" · ");
    }
    let de_programa = criterio.razones(r);
    let ya_dicho = !de_programa.is_empty();
    razones.extend(de_programa);
    match (disponibilidad(r), r.hit.seeders) {
        _ if ya_dicho && r.hit.seeders.is_none() => {}
        _ if r.proyecto.is_some() => razones.push(t!("lo publica su autor").to_owned()),
        _ if r.hit.source == SourceKind::Sistemas && r.hit.descarga_directa.is_some() => {
            razones.push(t!("es la imagen oficial, y se comprueba al descargarla").to_owned());
        }
        _ if r.hit.source == SourceKind::Sistemas => {
            razones.push(t!("es el torrent oficial").to_owned());
        }
        _ if r.hit.source.lo_publica_su_autor() => {
            razones.push(t!("lo publica su autor").to_owned())
        }
        (Disponible::Nadie, _) => razones.push(t!("nadie lo comparte").to_owned()),
        (_, Some(n)) => {
            razones.push(r.y_segun_quien(tf!("{} lo comparten", crate::formato::cantidad(n))))
        }
        // Que no se sepa cuántos son no explica nada.
        _ => {}
    }
    razones.join(" · ")
}

/// El título de una obra sin lo que le añade quien la busca: año, temporada, calidad o idioma.
fn solo_titulo(texto: &str) -> String {
    let palabras: Vec<&str> = texto.split_whitespace().collect();
    let sobra = |p: &str| {
        let p = p.to_lowercase();
        let año = p.len() == 4 && (p.starts_with("19") || p.starts_with("20"));
        let calidad = matches!(
            p.as_str(),
            "4k" | "uhd"
                | "1080p"
                | "720p"
                | "2160p"
                | "bluray"
                | "webrip"
                | "temporada"
                | "season"
                | "castellano"
                | "latino"
                | "español"
                | "spanish"
                | "vose"
                | "torrent"
        );
        let numero = p
            .strip_prefix('s')
            .is_some_and(|resto| resto.starts_with(|c: char| c.is_ascii_digit()));
        año && p.chars().all(|c| c.is_ascii_digit()) || calidad || numero
    };
    let corte = palabras
        .iter()
        .position(|p| sobra(p))
        .filter(|&i| i > 0)
        .unwrap_or(palabras.len());
    palabras[..corte].join(" ")
}

/// Cómo más se llama la película o serie que se llama como lo buscado, según Wikidata, y su ficha en
/// IMDb.
pub async fn otros_nombres(texto: &str, infra: &InfraRed) -> (Vec<String>, Option<String>) {
    let titulo = solo_titulo(&rank::consulta_para_fuentes(texto, None));
    let Some(red) = infra.transporte_de_nombres() else {
        return Default::default();
    };
    // Un título no es una frase larga.
    if titulo.split_whitespace().count() > 8 {
        return Default::default();
    }
    let consulta = idioma::resolver_titulos_wikidata(red.as_ref(), &infra.titulos, &titulo);
    match tokio::time::timeout(PLAZO_NOMBRES, consulta).await {
        Ok(Ok(Some(obra))) => {
            let nombres = obra.otros_nombres(&titulo).into_iter().take(1).collect();
            (nombres, obra.imdb)
        }
        _ => Default::default(),
    }
}

/// Lo que dice de lo escrito la lista de títulos que va dentro de la app.
#[derive(Default)]
pub struct EnLaLista {
    /// Con sus palabras enteras, si se ha dejado alguna a medias.
    pub entero: Option<String>,
    /// Como se escribe, si lleva una letra mal.
    pub parece: Option<Correccion>,
    /// El título con el que empieza, si detrás va quien la hizo: «nosferatu murnau».
    pub delante: Option<Correccion>,
    /// Si es una obra de música clásica o un clásico literario, cómo la llaman los demás.
    pub obra: Vec<String>,
}

/// ¿Hay títulos de eso en la lista?
pub fn con_titulos_conocidos(categoria: Option<Category>) -> bool {
    matches!(
        categoria,
        None | Some(
            Category::Movies | Category::Tv | Category::Anime | Category::Games | Category::Libros
        )
    )
}

/// No le pregunta a nadie: se mira en el Mac, aparte, y la lista se suelta después.
pub async fn en_la_lista(texto: &str) -> EnLaLista {
    let de_un_libro = || {
        // «The Time Machine», sin más, es también una película: sus otros nombres los da su ficha.
        let libro = undaload_sources::clasicos::leer(texto).filter(|l| l.es_seguro())?;
        Some(libro.nombres(undaload_idioma::actual().id()))
    };
    let obra = undaload_sources::clasica::leer(texto).map(|p| p.nombres());
    if let Some(obra) = obra.or_else(de_un_libro) {
        // Con las mismas palabras ya se ha preguntado.
        let palabras = |t: &str| {
            let mut suyas = rank::palabras_clave(t);
            suyas.sort();
            if suyas.is_empty() {
                // En chino: «三國演義» y «三国演义» no son lo mismo para quien contesta.
                suyas.push(t.trim().to_owned());
            }
            suyas
        };
        let entero = obra.first().filter(|n| palabras(n) != palabras(texto));
        return EnLaLista {
            entero: entero.cloned(),
            parece: None,
            delante: None,
            obra,
        };
    }
    let texto = texto.to_owned();
    let mirar = move || {
        let titulos = undaload_sources::titulos::Titulos::leer()
            .inspect_err(|e| undaload_sistema::diario::anotar("títulos", e))
            .ok()?;
        Some(EnLaLista {
            entero: titulos.completar(&texto),
            parece: titulos.bien_escrito(&texto),
            delante: titulos.el_de_delante(&texto),
            obra: Vec::new(),
        })
    };
    let mirado = tokio::task::spawn_blocking(mirar).await;
    mirado.ok().flatten().unwrap_or_default()
}

/// Lo que se quiso escribir entre los clásicos de la música y de los libros, y entre los cómics, la música y los juegos libres de la
/// lista: con sus palabras corregidas, o el nombre con el que empieza.
async fn entre_los_demas(
    texto: &str,
    categoria: Option<Category>,
) -> (Option<Correccion>, Option<Correccion>) {
    use undaload_sources::{clasica, clasicos, titulos::Titulos};
    let texto = texto.to_owned();
    let mirar = move || {
        let de_musica = matches!(categoria, None | Some(Category::Music));
        let de_leer = matches!(categoria, None | Some(Category::Libros));
        let musica = clasica::escritos().filter(|_| de_musica);
        let libros = clasicos::escritos().filter(|_| de_leer);
        let titulos = Titulos::leer().ok();
        // El nombre de una película o de un libro no es otro mal escrito.
        if titulos.as_ref().is_some_and(|t| t.consta(&texto)) {
            return Default::default();
        }
        let demas = titulos.map(|t| t.entre_los_demas(&texto, categoria));
        let (bien, delante) = demas.unwrap_or_default();
        let clasico = errata::de_entre(&texto, musica.chain(libros));
        (clasico.or(bien), delante)
    };
    let mirado = tokio::task::spawn_blocking(mirar).await;
    mirado.unwrap_or_default()
}

/// Pregunta por una obra de alguien a los índices que buscan por título y al archivo donde está casi todo lo antiguo.
pub async fn buscar_una_obra(
    titulo: &str,
    categoria: Option<Category>,
    infra: &Arc<InfraRed>,
) -> Vec<Lote> {
    let kinds = [SourceKind::InternetArchive];
    preguntar_a(&kinds, titulo, categoria, infra).await
}

/// Pregunta por lo escrito con sus palabras enteras a quien tiene de todo y a los catálogos de libros.
pub async fn buscar_entero(
    entero: &str,
    categoria: Option<Category>,
    infra: &Arc<InfraRed>,
) -> Vec<Lote> {
    let kinds = [
        SourceKind::InternetArchive,
        SourceKind::Gutenberg,
        SourceKind::OpenLibrary,
        SourceKind::LibriVox,
    ];
    preguntar_a(&kinds, entero, categoria, infra).await
}

/// ¿Tiene alguna fuente, o algún buscador de la persona, algo que se llame así?
pub async fn lo_tiene_alguna(
    nombre: &str,
    categoria: Option<Category>,
    suyo: &Conocido,
    infra: &Arc<InfraRed>,
) -> bool {
    if rank::pide_adultos(nombre) || rank::consulta_vetada(nombre, categoria) {
        return false;
    }
    let consulta = rank::consulta_para_fuentes(nombre, categoria);
    let claves = claves(&consulta, &[], categoria);
    let hay = |lotes: &[Lote]| lotes.iter().any(|l| con_todo(&l.resultados, &claves) > 0);
    let suyos = suyo.indexadores.clone();
    let (lotes, de_los_suyos) = tokio::join!(
        en_las_generales(&consulta, categoria, infra, hay),
        consultar_cada_indexador(suyos, consulta.clone(), categoria, infra.clone(), |_, _| {}),
    );
    hay(&lotes) || de_los_suyos.is_ok_and(|l| hay(&[l]))
}

/// Lo que ya hay en el Mac y sirve para corregir sin preguntar fuera.
#[derive(Clone, Debug, Default)]
pub struct Conocido {
    /// Cómo se llama lo que se tiene y lo que se ha buscado.
    pub nombres: Vec<String>,
    /// Los buscadores que ha añadido la persona: también dicen si lo corregido existe.
    pub indexadores: Vec<TorznabConfig>,
}

/// La corrección de una errata, si es evidente y lo corregido sí está en las fuentes: sin eso solo se
/// cambiaría una búsqueda sin resultados por otra.
pub async fn corregir(
    texto: &str,
    categoria: Option<Category>,
    suyo: &Conocido,
    infra: &Arc<InfraRed>,
) -> Option<Correccion> {
    if !errata::corregible_aqui(texto) {
        return None;
    }
    // En privado y sin Tor no se pregunta fuera, y lo que ya se conoce en el Mac vale igual.
    let red = infra.transporte_de_nombres();
    let en_la_lista = if con_titulos_conocidos(categoria) {
        en_la_lista(texto).await
    } else {
        EnLaLista::default()
    };
    let suyos = || suyo.nombres.iter().map(String::as_str);
    let (de_los_demas, con_quien_la_hizo) = entre_los_demas(texto, categoria).await;
    // «freeoom» es «Freedoom», que está a una letra, y no «FreeCol», que está a dos.
    let parece = en_la_lista
        .parece
        .map(|p| errata::la_mas_cercana(texto, p, de_los_demas.as_ref()));
    let conocido = parece
        .or_else(|| {
            infra.programa_que_se_quiso(texto, categoria, |t, hay| errata::de_entre(t, hay))
        })
        .or_else(|| errata::de_entre(texto, suyos()))
        .or(de_los_demas)
        .or(en_la_lista.delante)
        .or(con_quien_la_hizo)
        .or_else(|| {
            infra.programa_que_se_quiso(texto, categoria, |t, hay| errata::empieza_por_uno(t, hay))
        })
        .or_else(|| errata::empieza_por_uno(texto, suyos()));
    // Lo que ya se conoce en el Mac existe: con que lo tenga alguien basta. Lo que propone otro tiene que verse más.
    let bastan = if conocido.is_some() { 1 } else { 3 };
    let propuesta = match conocido.clone() {
        Some(c) => errata::Propuesta::sabida(c),
        // Fuera, una frase larga se corrige donde estaba bien.
        None if !errata::corregible(texto) => return None,
        None => tokio::time::timeout(PLAZO_ERRATA, errata::corregir(red.as_deref()?, texto))
            .await
            .ok()?
            .ok()??,
    };
    // Corregir no puede convertir una búsqueda corriente en una de adultos.
    if rank::pide_adultos(&propuesta.consulta) && !rank::pide_adultos(texto) {
        return None;
    }
    let claves = claves(&propuesta.consulta, &[], categoria);
    let sin_tildes = Correccion {
        escrita: propuesta.consulta.clone(),
        consulta: propuesta.consulta.clone(),
    };
    let hay_de_sobra = |lotes: &[Lote]| {
        let suyos = lotes.iter().map(|l| con_todo(&l.resultados, &claves));
        suyos.sum::<usize>() >= bastan
    };
    // Mientras las fuentes dicen si hay algo, se mira cómo se escribe. Si tarda, se enseña sin tildes.
    let en_los_suyos = async {
        let consulta = sin_tildes.consulta.clone();
        let suyos = suyo.indexadores.clone();
        consultar_cada_indexador(suyos, consulta, categoria, infra.clone(), |_, _| {}).await
    };
    let (lotes, de_los_suyos, escrita) = tokio::join!(
        en_las_generales(&sin_tildes.consulta, categoria, infra, hay_de_sobra),
        en_los_suyos,
        async {
            let red = red.as_deref().filter(|_| conocido.is_none())?;
            let escrita = errata::con_tildes(red, propuesta);
            tokio::time::timeout(PLAZO_NOMBRES, escrita).await.ok()
        },
    );
    let en_alguno = hay_de_sobra(&lotes) || de_los_suyos.is_ok_and(|l| hay_de_sobra(&[l]));
    en_alguno.then(|| conocido.or(escrita).unwrap_or(sin_tildes))
}

/// Los índices que tienen de todo, y los que hacen su papel donde ellos no llegan. Con lo que `basta` no se espera a los
/// demás, que acaban por su cuenta y dejan su respuesta para la búsqueda que venga detrás.
async fn en_las_generales(
    texto: &str,
    categoria: Option<Category>,
    infra: &Arc<InfraRed>,
    basta: impl Fn(&[Lote]) -> bool,
) -> Vec<Lote> {
    let kinds = match categoria {
        Some(Category::Modelos) => vec![SourceKind::HuggingFace, SourceKind::Openface],
        Some(Category::Anime) => vec![],
        _ => vec![SourceKind::InternetArchive],
    };
    preguntar_hasta(&kinds, texto, categoria, infra, basta).await
}

/// Las que cubren la categoría, a la vez.
async fn preguntar_a(
    kinds: &[SourceKind],
    texto: &str,
    categoria: Option<Category>,
    infra: &Arc<InfraRed>,
) -> Vec<Lote> {
    preguntar_hasta(kinds, texto, categoria, infra, |_| false).await
}

async fn preguntar_hasta(
    kinds: &[SourceKind],
    texto: &str,
    categoria: Option<Category>,
    infra: &Arc<InfraRed>,
    basta: impl Fn(&[Lote]) -> bool,
) -> Vec<Lote> {
    let suyas = fuentes_para(categoria);
    let mut tareas = tokio::task::JoinSet::new();
    for kind in kinds.iter().copied().filter(|kind| suyas.contains(kind)) {
        let (texto, infra) = (texto.to_owned(), infra.clone());
        let consulta = async move { consultar_lote(kind, &texto, categoria, &infra).await };
        let pedida = adaptadores::lenguas::la_pedida();
        tareas.spawn(adaptadores::lenguas::en_la_que_pide(pedida, consulta));
    }
    let mut lotes = Vec::new();
    while let Some(fin) = tareas.join_next().await {
        lotes.extend(fin.ok().and_then(Result::ok));
        if basta(&lotes) {
            tareas.detach_all();
            break;
        }
    }
    lotes
}

/// Pregunta por otro nombre a los índices generales, que buscan por el título y nada más.
pub async fn buscar_otro_nombre(
    nombre: &str,
    categoria: Option<Category>,
    infra: &Arc<InfraRed>,
) -> Vec<Lote> {
    let kinds = [];
    preguntar_a(&kinds, nombre, categoria, infra).await
}

/// Lo que hay con ese nombre en el catálogo de programas para el Mac, que también tiene juegos.
pub async fn buscar_en_los_del_mac(titulo: &str, infra: &Arc<InfraRed>) -> Vec<Lote> {
    let kinds = [SourceKind::HomebrewCasks];
    preguntar_a(&kinds, titulo, Some(Category::Programas), infra).await
}

/// Cómo se llama un libro en español, en inglés y en su idioma, por cualquiera de sus títulos.
pub async fn nombres_de_un_libro(
    titulo: &str,
    infra: &InfraRed,
) -> Option<idioma::TitulosEquivalentes> {
    let red = infra.transporte_de_nombres()?;
    let consulta = idioma::resolver_libro_wikidata(red.as_ref(), &infra.titulos, titulo);
    let a_tiempo = tokio::time::timeout(PLAZO_NOMBRES, consulta).await;
    a_tiempo.ok()?.ok()?
}

/// Pregunta por un hueco concreto a los índices que tienen de todo y al de anime, que también lo tiene en español.
/// Se pregunta sin categoría: en estos índices, lo que está en español casi nunca la dice.
pub async fn volver_a_preguntar(
    pregunta: &str,
    categoria: Option<Category>,
    infra: &Arc<InfraRed>,
) -> Vec<Lote> {
    preguntar_a(&a_quien_volver(categoria), pregunta, None, infra).await
}

/// Los que tienen de todo, y con anime el suyo. Sin ninguno no se vuelve a preguntar, ni se dice que se ha hecho.
pub(crate) fn a_quien_volver(categoria: Option<Category>) -> Vec<SourceKind> {
    let kinds = Vec::new();
    let _ = categoria;
    kinds
}

/// Lo de una frase sin la palabra que dice la clase («fondo mar» entre los vídeos).
pub async fn buscar_sin_la_clase(
    texto: &str,
    categoria: Category,
    infra: &Arc<InfraRed>,
) -> Vec<Lote> {
    let kinds = [
        SourceKind::InternetArchive,
        SourceKind::PeerTube,
        SourceKind::WikimediaCommons,
    ];
    preguntar_a(&kinds, texto, Some(categoria), infra).await
}

/// Qué ha pasado con las condiciones que se pidieron.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Condiciones {
    /// No se pidió ninguna.
    #[default]
    Ninguna,
    /// Se enseña lo que las cumple y, detrás, lo que no dice si las cumple.
    Cumplen {
        /// Resultados apartados por decir que no las cumplen.
        ocultos: usize,
    },
    /// Nada dice cumplirlas: se enseña lo más parecido, avisando.
    NadieCumple,
    /// La persona quiso verlo todo.
    Relajadas,
}

/// «小王子» no dice en qué idioma está, y un libro se titula en el suyo. De una película no se sabe: el título puede ser solo el de su cartel.
pub(crate) fn libro_en_chino(r: &Resultado) -> bool {
    let chino = |c: char| ('\u{4e00}'..='\u{9fff}').contains(&c);
    let de_otra =
        |c: char| ('\u{3040}'..='\u{30ff}').contains(&c) || ('\u{ac00}'..='\u{d7a3}').contains(&c);
    let titulo = &r.hit.title;
    r.hit.category == Category::Libros && titulo.contains(chino) && !titulo.contains(de_otra)
}

/// ¿Declara la fuente que está en ese idioma? Lo hacen las de libros, y en el título no suele constar.
fn lo_declara(r: &Resultado, idioma: &str) -> bool {
    r.hit.procedencia.lengua == Some(idioma)
        || idioma == "en"
            && r.hit.idioma == Idioma::Ingles
            && adaptadores::dice_su_idioma(r.hit.source)
}

/// ¿El título dice que está en ese idioma?
pub(crate) fn en_idioma(titulo: &str, idioma: &str) -> bool {
    let marcas: &[&str] = match idioma {
        "es" => &[
            "spanish",
            "castellano",
            t!("español"),
            "espanol",
            "esp",
            "latino",
            "spa",
        ],
        "en" => &["english", "eng"],
        "fr" => &["french", "truefrench", "vff", "vf", "fr"],
        "it" => &["italian", "ita"],
        "de" => &["german", "deutsch", "ger"],
        "pt" => &["portuguese", "dublado", "pt", "ptbr"],
        "ja" => &["japanese", "jpn", "jap"],
        "ru" => &["russian", "rus"],
        "zh" => &["chinese", "mandarin", "chs", "cht"],
        "ar" => &["arabic", "ara"],
        _ => return false,
    };
    titulo
        .to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .any(|palabra| marcas.contains(&palabra))
}

/// Parsea la respuesta de openface `/api/v1/repos` (items con `manifest.v1`) y
/// adjunta los archivos del manifest (path, tamaño, sha256) al resultado.
fn parse_openface(raw: &str) -> Result<Vec<Resultado>, String> {
    let v: serde_json::Value = serde_json::from_str(raw).map_err(|e| format!("openface: {e}"))?;
    let items = v["items"]
        .as_array()
        .ok_or_else(|| t!("La fuente respondió algo que no se entiende").to_owned())?;
    let mut resultados = vec![];
    for item in items {
        let m = &item["manifest"];
        let repo = m["repo_id"].as_str().unwrap_or("");
        if repo.is_empty() {
            continue;
        }
        let archivos = m["files"]
            .as_array()
            .map(|files| {
                files
                    .iter()
                    .filter_map(|f| {
                        let nombre = f["path"].as_str()?;
                        Some(Archivo {
                            nombre: nombre.to_owned(),
                            tamano: f["size_bytes"].as_u64(),
                            sha256: f["sha256"].as_str().map(str::to_owned),
                        })
                    })
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        let sha256s = archivos
            .iter()
            .filter_map(|a| a.sha256.clone())
            .collect::<Vec<_>>();
        resultados.push(Resultado {
            proyecto: None,
            juego: None,
            hit: SearchHit {
                title: repo.to_owned(),
                source: SourceKind::Openface,
                category: Category::Modelos,
                category_code: Some("model".to_owned()),
                infohash: m["infohash_v1"]
                    .as_str()
                    .and_then(InfoHash::from_hex)
                    .or_else(|| parse_magnet(m["magnet_uri"].as_str()?)?.infohash),
                magnet: m["magnet_uri"].as_str().map(str::to_owned),
                torrent_url: torrent_openface(m["repo_type"].as_str().unwrap_or("model"), repo),
                descarga_directa: None,
                idioma: Idioma::default(),
                trackers: vec![],
                size: m["total_size_bytes"].as_u64(),
                seeders: None,
                leechers: None,
                file_count: Some(archivos.len() as u64),
                grabs: None,
                added: None,
                imdb_id: None,
                sha256s,
                quality: Some(undaload_sources::hit::parse_quality(repo)),
                source_url: m["upstream_url"].as_str().map(str::to_owned),
                private: false,
                trusted: None,
                tambien_en: vec![],
                video: None,
                procedencia: Default::default(),
            },
            score: 0.0,
            archivos,
            ficha: obra::Ficha::default(),
            otros_nombres: vec![],
            aviso: None,
            gente: crate::recuento::Cuenta::default(),
        });
    }
    Ok(resultados)
}

/// Dónde sirve OpenFace el `.torrent` de un modelo o de un conjunto de datos.
fn torrent_openface(clase: &str, repo: &str) -> Option<String> {
    let (autor, nombre) = repo.split_once('/')?;
    let seguro = |parte: &str| !parte.is_empty() && parte != "." && parte != "..";
    (matches!(clase, "model" | "dataset") && seguro(autor) && seguro(nombre)).then(|| {
        use undaload_sources::magnet::encode_component;
        format!(
            "https://openface.co/api/v1/repos/{clase}/{}/{}/torrent",
            encode_component(autor),
            encode_component(nombre)
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn el_ritmo_de_una_casa_se_comparte_entre_peticiones() {
        let turno = Arc::new(tokio::sync::Mutex::new(None));
        let ritmo = Duration::from_millis(20);
        let transporte: Arc<dyn undaload_sources::net::HttpTransport> = Arc::new(
            undaload_sources::net::ReqwestTransport::new(Duration::from_secs(1), None),
        );
        let primera = RitmoEntrePeticiones::nuevo(transporte.clone(), turno.clone(), ritmo);
        let segunda = RitmoEntrePeticiones::nuevo(transporte, turno, ritmo);
        primera.con_ritmo(std::future::ready(())).await;
        let inicio = std::time::Instant::now();
        segunda.con_ritmo(std::future::ready(())).await;
        assert!(inicio.elapsed() >= ritmo);
    }

    #[test]
    fn un_trozo_solo_se_pide_a_los_servidores_de_su_fuente() {
        use SourceKind as F;
        let instancia = Some("https://video.example/videos/watch/1234");
        for (kind, pagina, url) in [
            (
                F::InternetArchive,
                None,
                "https://ia800000.us.archive.org/0/items/obra/video.mp4",
            ),
            (
                F::WikimediaCommons,
                None,
                "https://upload.wikimedia.org/wikipedia/commons/a/a0/c.ogv",
            ),
            (
                F::PeerTube,
                instancia,
                "https://video.example/static/webseed/clip.mp4",
            ),
        ] {
            assert!(medio_admitido(kind, pagina, url), "{url}");
        }
        for (kind, pagina, url) in [
            (
                F::InternetArchive,
                None,
                "https://otroarchive.org/video.mp4",
            ),
            (
                F::InternetArchive,
                None,
                "https://archive.org:8443/video.mp4",
            ),
            (F::PeerTube, instancia, "https://cdn.example/clip.mp4"),
            (F::PeerTube, None, "https://video.example/clip.mp4"),
            (F::GitHub, None, "https://github.com/clip.mp4"),
        ] {
            assert!(!medio_admitido(kind, pagina, url), "{url}");
        }
    }

    #[test]
    fn los_readme_pasan_por_el_lector_y_sus_imagenes_quedan_en_su_repositorio() {
        let markdown = "# Proyecto\n\nUna **descripción** legible.\n\n![Captura](docs/captura.png)\n![Otra](https://raw.githubusercontent.com/autor/proyecto/main/img/otra.png)\n![Ajena](https://raw.githubusercontent.com/otra/persona/main/ajena.png)\n![Externa](https://ejemplo.org/imagen.png)";
        let base = "https://raw.githubusercontent.com/autor/proyecto/main/";

        let leido =
            crate::escrito::Leido::de(&undaload_sources::explorar::Escrito::de_markdown(markdown));
        let textos: Vec<&str> = leido.bloques.iter().filter_map(|b| b.texto()).collect();
        assert_eq!(textos, ["Proyecto", "Una descripción legible."]);
        assert_eq!(
            imagenes_del_readme(markdown, base),
            [
                "https://raw.githubusercontent.com/autor/proyecto/main/docs/captura.png",
                "https://raw.githubusercontent.com/autor/proyecto/main/img/otra.png"
            ]
        );
        assert_eq!(
            imagen_de_readme("docs/../captura.png", base).as_deref(),
            Some("https://raw.githubusercontent.com/autor/proyecto/main/captura.png")
        );
        assert_eq!(imagen_de_readme("../fuera.png", base), None);
        // Las que llevan su tamaño, las repetidas y los dibujos de los escudos.
        let marcado = "<p><img width=\"400\" src=\"docs/una.png\"> ![Dos](dos.jpg \"La segunda\") <img src='tres.webp' alt=\"x\"></p>\n![](escudo.svg) <img src=\"docs/una.png\"><img src=\"https://ejemplo.org/x.png\"><img data-src=\"no.png\">\n[enlace](no.png)";
        assert_eq!(
            imagenes_del_readme(marcado, base),
            ["docs/una.png", "dos.jpg", "tres.webp"].map(|r| format!("{base}{r}"))
        );
    }

    /// Una muestra pública por clase, a través de los mismos adaptadores y transportes de la app.
    /// No abre ni reproduce pistas de audio o vídeo.
    #[test]
    #[ignore = "usa la red; consulta solo metadatos de audio y vídeo"]
    fn en_vivo_una_muestra_por_tipo() {
        use Category::{Libros, Movies, Programas, Recursos};

        let rt = tokio::runtime::Runtime::new().expect("runtime de comprobación");
        let infra = InfraRed::nueva();
        let buscar = |kind, texto: &str, categoria| {
            let hallados = rt
                .block_on(consultar(kind, texto, categoria, &infra))
                .unwrap_or_else(|error| panic!("{}: {error}", kind.id()));
            preparar(hallados, texto, &[], categoria, &Filtros::default())
        };

        let imagenes = buscar(SourceKind::Nasa, "Apollo 11", Some(Recursos));
        let imagen = imagenes
            .iter()
            .find_map(|resultado| rt.block_on(infra.cargar_vistazo(resultado)))
            .and_then(|contenido| contenido.imagenes.into_iter().next())
            .expect("NASA publica una imagen para la ficha consultada");
        let red = infra
            .transporte_de_fichas(SourceKind::Nasa)
            .expect("transporte de NASA");
        let bytes = rt
            .block_on(undaload_sources::caratulas::traer(red.as_ref(), &imagen))
            .expect("imagen real dentro del límite");
        assert!(bytes.starts_with(&[0xff, 0xd8, 0xff]) || bytes.starts_with(b"\x89PNG\r\n\x1a\n"));
        println!("imagen: NASA, manifiesto y archivo de imagen válidos");

        std::thread::sleep(Duration::from_secs(2));
        let libros = buscar(SourceKind::Gutenberg, "Pride and Prejudice", Some(Libros));
        let texto = libros
            .iter()
            .find_map(|resultado| rt.block_on(infra.cargar_vistazo(resultado)))
            .map(|contenido| contenido.dentro.comienzo)
            .filter(|texto| !texto.trim().is_empty())
            .expect("Gutenberg entrega primeras líneas de texto");
        assert!(texto.chars().count() <= 10_000);
        println!("texto: Gutenberg, muestra corta válida");

        std::thread::sleep(Duration::from_secs(2));
        let audio = buscar(SourceKind::LibriVox, "Cervantes", Some(Libros));
        let muestra = audio
            .iter()
            .find_map(|resultado| rt.block_on(infra.cargar_vistazo(resultado)))
            .filter(|contenido| !contenido.dentro.pistas.is_empty() && contenido.audio.is_some())
            .expect("LibriVox entrega metadatos de pista y lista de archivos");
        let trozo_audio = rt
            .block_on(infra.trozo_de_ficha(
                SourceKind::LibriVox,
                None,
                muestra.audio.as_deref().expect("URL de audio"),
                128 * 1024,
            ))
            .expect("LibriVox acepta la petición Range de la muestra");
        assert!(!trozo_audio.is_empty() && trozo_audio.len() <= 128 * 1024);
        println!("audio y archivos: LibriVox, Range corto y lista de metadatos válidos");

        std::thread::sleep(Duration::from_secs(2));
        let zenodo = buscar(SourceKind::Zenodo, "biodiversity", Some(Recursos));
        let archivos = zenodo
            .iter()
            .find_map(|resultado| rt.block_on(infra.cargar_vistazo(resultado)))
            .map(|contenido| contenido.dentro.archivos)
            .filter(|archivos| !archivos.is_empty())
            .expect("Zenodo entrega nombres de archivos en su metadato");
        assert!(archivos.len() <= 200);
        println!("archivos: Zenodo, lista de metadatos válida");

        std::thread::sleep(Duration::from_secs(2));
        let vídeos = buscar(SourceKind::WikimediaCommons, "Big Buck Bunny", Some(Movies));
        let video = vídeos
            .iter()
            .find_map(|resultado| resultado.hit.procedencia.muestra_video.as_deref())
            .filter(|url| medio_admitido(SourceKind::WikimediaCommons, None, url))
            .expect("Commons da un vídeo de ejemplo de su ficha");
        assert!(video.starts_with("https://upload.wikimedia.org/"));
        let trozo_video = rt
            .block_on(infra.trozo_de_ficha(SourceKind::WikimediaCommons, None, video, 128 * 1024))
            .expect("Commons acepta la petición Range de la muestra");
        assert!(!trozo_video.is_empty() && trozo_video.len() <= 128 * 1024);
        println!("vídeo: Commons, Range corto válido; sin reproducir el archivo");

        std::thread::sleep(Duration::from_secs(2));
        let peertube = buscar(SourceKind::PeerTube, "Blender", Some(Movies));
        let (pagina, video) = peertube
            .iter()
            .find_map(|resultado| {
                let contenido = rt.block_on(infra.cargar_vistazo(resultado))?;
                Some((resultado.hit.source_url.clone()?, contenido.video?))
            })
            .expect("PeerTube entrega una URL directa de su propia instancia");
        let trozo_peertube = rt
            .block_on(infra.trozo_de_ficha(SourceKind::PeerTube, Some(&pagina), &video, 128 * 1024))
            .expect("PeerTube acepta Range en el archivo directo");
        assert!(!trozo_peertube.is_empty() && trozo_peertube.len() <= 128 * 1024);
        println!("vídeo: PeerTube, misma instancia y Range corto válido");

        std::thread::sleep(Duration::from_secs(2));
        let repos = buscar(SourceKind::GitHub, "ripgrep", Some(Programas));
        let readme = repos
            .iter()
            .find_map(|resultado| rt.block_on(infra.cargar_vistazo(resultado)))
            .filter(|contenido| !contenido.leidos.is_empty())
            .expect("GitHub entrega README mediante el lector existente");
        println!(
            "README: GitHub, texto válido y {} imágenes del mismo repositorio",
            readme.dentro.imagenes.len()
        );
    }

    /// Lo que se enseña y lo que queda en «Se parecen poco», por sus títulos.
    fn repartido(
        filas: &[Resultado],
        texto: &str,
        nombres: &[&str],
        categoria: Option<Category>,
    ) -> [Vec<String>; 2] {
        let nombres: Vec<String> = nombres.iter().map(|&n| n.to_owned()).collect();
        let pedido = Pedido {
            texto,
            nombres: &nombres,
            categoria,
            conocida: None,
            filtros: &Filtros::default(),
        };
        let c = super::combinar(filas, &[], &pedido, Orden::Mejores);
        [c.lista, c.dudosos].map(|filas| {
            let mut titulos: Vec<String> = filas.into_iter().map(|r| r.hit.title).collect();
            titulos.sort();
            titulos
        })
    }

    #[test]
    fn lo_que_ya_esta_en_un_catalogo_de_android_no_se_repite_desde_github() {
        let app = |fuente, titulo: &str, codigo: &str| {
            let mut r = crate::escenas::resultado(titulo, fuente, Category::Android, 1, 0);
            (r.hit.infohash, r.hit.magnet) = (None, None);
            r.hit.descarga_directa = Some(format!("https://ejemplo.org/{titulo}.apk"));
            r.hit.procedencia.codigo = Some(codigo.to_owned());
            r
        };
        let (catalogo, github) = (SourceKind::Fdroid, SourceKind::GitHub);
        let filas = [
            app(github, "Faro 1.3", "https://github.com/ana/faro"),
            app(github, "Faro nocturno 1.0", "https://github.com/eva/faro"),
            app(catalogo, "Faro 1.2", "https://github.com/Ana/Faro/"),
        ];
        let [salen, fuera] = repartido(&filas, "faro", &[], Some(Category::Android));
        assert_eq!(salen, ["Faro 1.2", "Faro nocturno 1.0"]);
        assert!(fuera.is_empty(), "{fuera:?}");
    }

    #[test]
    fn de_android_primero_el_catalogo_y_despues_lo_mas_conocido() {
        let app = |fuente, titulo: &str, estrellas| {
            let mut r = crate::escenas::resultado(titulo, fuente, Category::Android, 1, 0);
            (r.hit.infohash, r.hit.magnet, r.hit.seeders) = (None, None, None);
            r.hit.descarga_directa = Some(format!("https://ejemplo.org/{titulo}.apk"));
            r.hit.procedencia.estrellas = estrellas;
            r
        };
        let github = SourceKind::GitHub;
        let mut abandonada = app(github, "Faro viejo", Some(90_000));
        abandonada.hit.procedencia.abandonado = true;
        let filas = [
            abandonada,
            app(github, "Faro uno", Some(3)),
            app(github, "Faro dos", Some(40_000)),
            app(SourceKind::Fdroid, "Faro tres", None),
            app(github, "Faro cuatro", Some(0)),
        ];
        let pedido = Pedido {
            texto: "faro",
            nombres: &[],
            categoria: Some(Category::Android),
            conocida: None,
            filtros: &Filtros::default(),
        };
        let (lista, _) = combinar(&filas, &pedido, Orden::Mejores);
        let orden: Vec<&str> = lista.iter().map(|r| r.hit.title.as_str()).collect();
        // Salen todas, también la que no conoce nadie.
        assert_eq!(
            orden,
            [
                "Faro tres",
                "Faro dos",
                "Faro uno",
                "Faro cuatro",
                "Faro viejo"
            ]
        );
    }

    #[test]
    fn de_un_proyecto_ni_sus_copias_ni_los_que_solo_dicen_el_sistema() {
        let proyecto = |forja, autor: &str, nombre: &str, descripcion: &str, estrellas| {
            let mut p = Proyecto {
                forja,
                id: format!("{autor}/{nombre}"),
                autor: autor.to_owned(),
                nombre: nombre.to_owned(),
                descripcion: descripcion.to_owned(),
                estrellas,
                licencia: None,
                lenguaje: None,
                actualizado: None,
                archivado: false,
                web: String::new(),
                rama: "main".to_owned(),
            };
            p.web = format!("https://ejemplo.org/{}", p.id);
            de_proyecto(p)
        };
        let (github, gitlab) = (SourceKind::GitHub, SourceKind::GitLab);
        let oficial = "Notepad++ official repository";
        let filas = [
            proyecto(github, "npp", "notepad-plus-plus", oficial, 30_248),
            proyecto(gitlab, "ana", "notepad-plus-plus", oficial, 0),
            // El mismo nombre, pero otra cosa.
            proyecto(
                github,
                "eva",
                "notepad-plus-plus",
                "Dark theme for Notepad++",
                3,
            ),
        ];
        let [salen, fuera] = repartido(&filas, "notepad++", &[], Some(Category::Programas));
        assert_eq!((salen.len(), fuera.len()), (2, 1), "{salen:?} {fuera:?}");
        let filas = [
            proyecto(github, "kde", "krita", "Digital painting", 9_000),
            proyecto(
                github,
                "ana",
                "nib",
                "Turn an iPad into a tablet for your Mac",
                3,
            ),
        ];
        let [salen, fuera] = repartido(&filas, "krita mac", &[], Some(Category::Programas));
        assert_eq!((salen.len(), fuera.len()), (1, 1), "{salen:?} {fuera:?}");
    }

    /// Los títulos en el orden en que se enseñan.
    fn ordenados(texto: &str, nombres: &[&str], lista: &[Resultado]) -> Vec<String> {
        let nombres: Vec<String> = nombres.iter().map(|n| (*n).to_owned()).collect();
        let filtros = Filtros::default();
        let pedido = Pedido {
            texto,
            nombres: &nombres,
            categoria: None,
            conocida: None,
            filtros: &filtros,
        };
        let claves = claves(texto, &nombres, None);
        let mut lista = lista.to_vec();
        mejores_primero(&mut lista, &pedido, &claves);
        lista.into_iter().map(|r| r.hit.title).collect()
    }

    /// Su título no lo dice, y su dirección acaba en «.epub3.images».
    #[test]
    fn un_libro_de_gutenberg_consta_que_es_un_epub() {
        let mut libro = crate::escenas::resultado(
            "Don Quijote — Miguel de Cervantes Saavedra",
            SourceKind::Gutenberg,
            Category::Libros,
            0,
            0,
        );
        libro.hit.descarga_directa =
            Some("https://www.gutenberg.org/ebooks/2000.epub3.images".into());
        assert_eq!(formato_de(&libro).as_deref(), Some("epub"));
        let pide = |formato: &str| Filtros {
            extension: Some(formato.into()),
            ..Filtros::default()
        };
        assert!(pide("epub").cumple(&libro));
        assert!(!pide("pdf").cumple(&libro));
    }

    /// Llevar las palabras no es llamarse así, por mucha gente que lo comparta; y si nada se llama así, no se aparta nada.
    #[test]
    fn las_palabras_salteadas_van_detras_de_la_obra() {
        let serie = |titulo: &str, gente| {
            crate::escenas::resultado(titulo, SourceKind::DE_MUESTRA, Category::Tv, 1, gente)
        };
        let otra = "The Pioneer Woman S30E08 One Pan Dinners 1080p WEB x264";
        let suya = "Pioneer One S01E02 720p x264";
        for texto in ["pioneer one", "Pioneer One 720p"] {
            let salen = ordenados(texto, &[], &[serie(otra, 900), serie(suya, 2)]);
            assert_eq!(salen[0], suya, "{texto}");
        }
        let peli = |titulo: &str, gente| {
            crate::escenas::resultado(titulo, SourceKind::DE_MUESTRA, Category::Movies, 1, gente)
        };
        let libro = |titulo: &str, gente| {
            crate::escenas::resultado(titulo, SourceKind::DE_MUESTRA, Category::Libros, 0, gente)
        };
        let suya = "Don Quijote de la Mancha - Miguel de Cervantes.epub";
        let otra = "Rutas por la Mancha - Guía de Don Benito y Quijote.epub";
        let salen = ordenados(
            "don quijote de la mancha",
            &[],
            &[libro(otra, 900), libro(suya, 2)],
        );
        assert_eq!(salen[0], suya);
        let suya = "The Time Machine - H G Wells.epub";
        let otra = "Time Management - The Human Machine.epub";
        let salen = ordenados("The Time Machine", &[], &[libro(otra, 900), libro(suya, 2)]);
        assert_eq!(salen[0], suya);
        // Una persona, con un mote en medio o citada detrás: ninguna se mueve.
        let suya = "Broncho Billy's Christmas Dinner - Gilbert M. 'Broncho Billy' Anderson.mkv";
        let detras = "His Regeneration (1915) Directed By Gilbert M. 'Broncho Billy' Anderson";
        let otra = "Seu primeiro passeio (Gilbert M Anderson, 1907)";
        let lista = [peli(suya, 9), peli(detras, 8), peli(otra, 1)];
        let salen = ordenados("Gilbert M. Anderson", &[], &lista);
        assert_eq!(salen, [suya, detras, otra]);
        // Con quien la hizo detrás, sin un nexo o en otro orden sigue siendo ella.
        for (texto, suya) in [
            ("nosferatu murnau", "Nosferatu (1922) F W Murnau 1080p"),
            ("fantasma opera", "El fantasma de la ópera (1925) 1080p"),
            ("murnau nosferatu", "Nosferatu - Murnau (1922) 720p"),
        ] {
            let salen = ordenados(texto, &[], &[peli(suya, 3), peli("Otra cosa 1080p", 900)]);
            assert_eq!(salen[0], suya, "{texto}");
        }
    }

    /// Red real: lo que se pide al descargar, por el mismo camino que la app. No descarga el
    /// archivo.
    #[test]
    #[ignore = "usa la red"]
    fn en_vivo_la_pagina_de_origen_da_otra_vez_su_enlace() {
        let runtime = tokio::runtime::Runtime::new().expect("motor");
        let infra = InfraRed::nueva();
        for (kind, pagina, viejo, lleva) in [
            (
                SourceKind::PeerTube,
                "https://video.blender.org/videos/watch/b29290cc-dc51-4a12-bcb2-2aa5fece7605",
                "https://video.blender.org/caducado.mp4",
                ".mp4",
            ),
            (
                SourceKind::Gutenberg,
                "https://www.gutenberg.org/ebooks/1513",
                "https://www.gutenberg.org/ebooks/1513.epub3.images?firma=vieja",
                "/1513.epub3.images",
            ),
        ] {
            let origen = Origen {
                fuente: Some(kind.id().to_owned()),
                pagina: pagina.to_owned(),
            };
            let nuevo = runtime.block_on(renovar(&origen, viejo, &infra));
            println!("{pagina}: {nuevo:?}");
            assert!(nuevo.is_some_and(|n| n.starts_with("https://") && n.contains(lleva)));
        }
    }

    #[test]
    fn el_canal_se_llama_como_dice_y_no_como_su_primer_elemento() {
        let rss = "<rss><channel><title><![CDATA[Mi canal & yo]]></title><item><title>Uno</title>";
        assert_eq!(titulo_del_canal(rss).as_deref(), Some("Mi canal & yo"));
        let sin = "<rss><channel><item><title>Uno</title></item>";
        assert_eq!(titulo_del_canal(sin), None);
    }

    #[test]
    fn un_modelo_de_hugging_face_no_se_pierde_al_filtrar_por_su_categoria() {
        let ficha = format!(
            r#"[{{"id":"a/b","gated":false,"sha":"{}","tags":["license:mit"]}}]"#,
            "a".repeat(40)
        );
        let resultados = parsear(SourceKind::HuggingFace, &ficha, "b", None).unwrap();
        assert_eq!(resultados[0].hit.category, Category::Modelos);
        assert!(resultados[0].descargable());
    }

    #[test]
    fn solo_lo_de_casa_se_libra_de_tor() {
        for base in [
            "http://127.0.0.1:9117",
            "http://localhost:9696/api",
            "http://192.168.0.5",
            "http://nas.local:9117",
            "http://[::1]:9117",
        ] {
            assert!(en_casa(base), "{base}");
        }
        for base in [
            "https://indexador.example",
            "https://localhost.example",
            "http://127.0.0.1@malo.example",
            "http://127.0.0.1:80@malo.example",
            "http://malo.example#@192.168.1.5/",
            "http://malo.example\\@192.168.1.5/",
            "http://8.8.8.8",
        ] {
            assert!(!en_casa(base), "{base}");
        }
    }

    /// Con una VPN elegida que no está, no se busca: por la conexión de siempre se vería lo que se pide.
    #[tokio::test]
    async fn sin_la_vpn_elegida_no_sale_ninguna_busqueda() {
        use undaload_sources::net::{HttpTransport as _, Request};
        let infra =
            InfraRed::nueva().con_salida(Salida::por(Some("undaload_noexiste_99".to_owned())));
        for url in ["https://example.org/", "https://1.1.1.1/"] {
            let sale = infra
                .directa(Duration::from_secs(4), None)
                .get_no_redirect(Request::get(url, vec![]))
                .await;
            assert!(sale.is_err(), "{url} ha salido por otra red");
        }
    }

    #[test]
    fn parse_openface_convierte_manifests_y_adjunta_archivos() {
        let raw = r#"{"items":[{"manifest":{"repo_id":"black-forest-labs/FLUX.2-klein-4B","total_size_bytes":23740007447,"infohash_v1":"d98aaa19a225bd01edb03a3a036f1761e47290c5","magnet_uri":"magnet:?xt=urn:btmh:1220d98aaa","upstream_url":"https://huggingface.co/black-forest-labs/FLUX.2-klein-4B","files":[{"path":"flux.safetensors","size_bytes":23740007447,"sha256":"ab212f6929f4cdcb7083a35a1a5b1007e26cd6ffea9b0d6a45d46039aae350b1"}]}},{"manifest":{"repo_id":"sin-archivos"}}]}"#;
        let resultados = parse_openface(raw).unwrap();
        assert_eq!(resultados.len(), 2);
        let r = &resultados[0];
        assert_eq!(r.hit.title, "black-forest-labs/FLUX.2-klein-4B");
        assert_eq!(r.hit.category, Category::Modelos);
        assert_eq!(r.hit.size, Some(23_740_007_447));
        assert_eq!(
            r.hit.magnet.as_deref(),
            Some("magnet:?xt=urn:btmh:1220d98aaa")
        );
        assert_eq!(
            r.hit.sha256s,
            vec!["ab212f6929f4cdcb7083a35a1a5b1007e26cd6ffea9b0d6a45d46039aae350b1"]
        );
        assert_eq!(
            r.hit.source_url.as_deref(),
            Some("https://huggingface.co/black-forest-labs/FLUX.2-klein-4B")
        );
        assert_eq!(r.archivos.len(), 1);
        assert_eq!(r.archivos[0].nombre, "flux.safetensors");
        assert_eq!(r.archivos[0].tamano, Some(23_740_007_447));
        assert_eq!(
            torrent_antes_que_magnet(&r.hit),
            Some(
                "https://openface.co/api/v1/repos/model/black-forest-labs/FLUX.2-klein-4B/torrent"
            )
        );
        assert_eq!(
            resultados[1].archivos.len(),
            0,
            "manifest sin files da cero archivos"
        );
    }

    #[test]
    fn una_denegacion_de_acceso_pide_abrir_la_web() {
        use undaload_sources::net::client::SourceError;

        for status in [401, 403] {
            assert_eq!(motivo(&SourceError::Http { status }), COMPROBACION);
        }
    }

    fn resultado(titulo: &str, hash: char, gib: u64, seeders: u64) -> Resultado {
        let mut r = crate::escenas::resultado(
            titulo,
            SourceKind::OTRA_DE_MUESTRA,
            Category::Movies,
            gib,
            seeders,
        );
        r.hit.infohash = InfoHash::from_hex(&hash.to_string().repeat(40));
        r
    }

    fn combinar(
        brutos: &[Resultado],
        pedido: &Pedido<'_>,
        orden: Orden,
    ) -> (Vec<Resultado>, Condiciones) {
        let c = super::combinar(brutos, &[], pedido, orden);
        (c.lista, c.condiciones)
    }

    /// Como la app: se prepara al llegar y después se combina.
    fn como_la_app(
        brutos: &[Resultado],
        texto: &str,
        filtros: &Filtros,
        orden: Orden,
    ) -> (Vec<Resultado>, Condiciones) {
        let preparados = preparar(brutos.to_vec(), texto, &[], None, filtros);
        let pedido = Pedido {
            texto,
            nombres: &[],
            categoria: None,
            conocida: None,
            filtros,
        };
        combinar(&preparados, &pedido, orden)
    }

    #[test]
    fn lo_sin_clasificar_toma_la_categoria_de_sus_iguales() {
        let mut suelto = resultado("Sintel", 'a', 1, 272);
        suelto.hit.category = Category::Otros;
        let mut pelicula = resultado("Sintel (2010) 720p bluray", 'b', 2, 33);
        pelicula.hit.category = Category::Movies;
        let (lista, _) = como_la_app(
            &[suelto.clone(), pelicula.clone()],
            "sintel",
            &Filtros::default(),
            Orden::Mejores,
        );
        assert!(lista.iter().all(|r| r.hit.category == Category::Movies));
        // Con dos opiniones distintas no se adivina.
        let mut libro = resultado("Sintel 1080p", 'c', 3, 5);
        libro.hit.category = Category::Libros;
        let (lista, _) = como_la_app(
            &[suelto, pelicula, libro],
            "sintel",
            &Filtros::default(),
            Orden::Mejores,
        );
        assert!(lista.iter().any(|r| r.hit.category == Category::Otros));
    }

    #[test]
    fn entre_copias_del_mismo_programa_va_antes_la_version_nueva() {
        let programa = |titulo: &str, hash, gente| {
            let mut r = resultado(titulo, hash, 1, gente);
            r.hit.category = Category::Programas;
            r
        };
        let brutos = [
            programa("Linux Mint 18.1 Cinnamon", 'a', 90),
            programa("Linux Mint 22.3 Cinnamon", 'b', 2),
            programa("Linux Mint 9 Fluxbox", 'c', 40),
        ];
        let titulos = |texto: &str| {
            let (lista, _) = como_la_app(&brutos, texto, &Filtros::default(), Orden::Mejores);
            lista.into_iter().map(|r| r.hit.title).collect::<Vec<_>>()
        };
        assert_eq!(titulos("linux mint")[0], "Linux Mint 22.3 Cinnamon");
        assert_eq!(titulos("linux mint")[2], "Linux Mint 9 Fluxbox");
        // Una versión nueva que nadie comparte no adelanta a una viva.
        let muerta = [
            programa("Linux Mint 18.1 Cinnamon", 'a', 90),
            programa("Linux Mint 22.3 Cinnamon", 'b', 0),
        ];
        let (lista, _) = como_la_app(&muerta, "linux mint", &Filtros::default(), Orden::Mejores);
        assert_eq!(lista[0].hit.title, "Linux Mint 18.1 Cinnamon");
        // Pidiendo una versión, manda lo de siempre.
        assert_eq!(titulos("linux mint 18.1")[0], "Linux Mint 18.1 Cinnamon");
    }

    #[test]
    fn por_tamano_se_ordena_en_los_dos_sentidos_y_lo_que_no_lo_dice_va_al_final() {
        let mut sin = resultado("sintel c", 'c', 1, 1);
        sin.hit.size = None;
        let brutos = [
            resultado("sintel a", 'a', 2, 1),
            resultado("sintel b", 'b', 7, 1),
            sin,
        ];
        let orden = |orden| {
            let (lista, _) = como_la_app(&brutos, "sintel", &Filtros::default(), orden);
            lista.into_iter().map(|r| r.hit.title).collect::<Vec<_>>()
        };
        assert_eq!(orden(Orden::Tamano), ["sintel b", "sintel a", "sintel c"]);
        assert_eq!(
            orden(Orden::TamanoMenor),
            ["sintel a", "sintel b", "sintel c"]
        );
    }

    #[test]
    fn una_frase_sin_nada_bueno_se_queda_sin_filas() {
        let brutos = [
            resultado("La biblioteca de las maravillas", 'a', 1, 3),
            resultado("Poemas de risa", 'b', 1, 3),
        ];
        let (lista, _) = como_la_app(
            &brutos,
            "películas antiguas de risa",
            &Filtros::default(),
            Orden::Mejores,
        );
        assert!(lista.is_empty(), "{lista:?}");
    }

    #[test]
    fn los_filtros_del_asistente_se_cumplen() {
        let brutos = [
            resultado("Dune 2021 1080p English", 'a', 4, 900),
            resultado("Dune 2021 1080p Spanish", 'b', 6, 30),
            resultado("Dune 2021 720p Spanish", 'c', 2, 500),
            resultado("Dune 2021 1080p Spanish Remux", 'd', 60, 700),
        ];
        let filtros = Filtros {
            idioma: Some("es".into()),
            resolucion: Some(1080),
            max_bytes: Some(10_000_000_000),
            formato: Vec::new(),
            relajados: false,
            ..Filtros::default()
        };
        let (lista, condiciones) = como_la_app(&brutos, "Dune 2021", &filtros, Orden::Mejores);
        let titulos: Vec<&str> = lista.iter().map(|r| r.hit.title.as_str()).collect();
        assert_eq!(titulos, ["Dune 2021 1080p Spanish"]);
        assert_eq!(condiciones, Condiciones::Cumplen { ocultos: 3 });

        let todo = Filtros {
            relajados: true,
            ..filtros.clone()
        };
        let (lista, condiciones) = como_la_app(&brutos, "Dune 2021", &todo, Orden::Mejores);
        // Al pedir verlo todo sale todo, y lo que cumple va primero.
        assert_eq!(lista.len(), 4);
        assert_eq!(lista[0].hit.title, "Dune 2021 1080p Spanish");
        assert_eq!(condiciones, Condiciones::Relajadas);

        let imposible = Filtros {
            idioma: Some("ja".into()),
            ..Filtros::default()
        };
        let (lista, condiciones) = como_la_app(&brutos, "Dune 2021", &imposible, Orden::Mejores);
        assert_eq!(lista.len(), 4);
        assert_eq!(condiciones, Condiciones::NadieCumple);
        assert_eq!(filtros.resumen(), "en español · 1080p · hasta 10 GB");
    }

    #[test]
    fn manda_lo_que_se_busca_y_lo_que_nadie_comparte_va_al_final() {
        let mut sin_dato = resultado("Dune parte dos", 'a', 1, 0);
        sin_dato.hit.seeders = None;
        let brutos = [
            resultado("Dune parte dos", 'b', 1, 0),
            sin_dato,
            resultado("Dune parte con más cosas detrás", 'c', 1, 3),
        ];
        let (lista, _) = como_la_app(
            &brutos,
            "dune parte dos",
            &Filtros::default(),
            Orden::Mejores,
        );
        let seeders: Vec<_> = lista.iter().map(|r| r.hit.seeders).collect();
        // El exacto sin dato gana al que solo se parece; el que nadie tiene, al final.
        assert_eq!(seeders, [None, Some(3), Some(0)]);
    }

    /// Red real: cada distribución contesta y todos sus `.torrent` lo son.
    #[test]
    #[ignore = "usa la red"]
    fn en_vivo_cada_distribucion_da_torrents_de_verdad() {
        let rt = tokio::runtime::Runtime::new().unwrap();
        let infra = InfraRed::nueva();
        for distribucion in &sistemas::DISTRIBUCIONES {
            let cliente = infra.cliente_de_distribucion(distribucion);
            let antes = std::time::Instant::now();
            let hits = rt
                .block_on(consultar_distribucion(distribucion, cliente, "linux"))
                .expect(distribucion.nombre);
            println!(
                "{}: {} en {:.1} s",
                distribucion.nombre,
                hits.len(),
                antes.elapsed().as_secs_f64()
            );
            assert!(!hits.is_empty(), "{}", distribucion.nombre);
            for hit in &hits {
                let url = hit.torrent_url.as_deref().unwrap();
                let bajado = rt.block_on(torrent(&infra, url));
                assert!(
                    matches!(bajado, Ok(Obtenido::Torrent(_))),
                    "{url}: {bajado:?}"
                );
                std::thread::sleep(Duration::from_millis(1100));
            }
        }
    }

    #[test]
    fn si_no_hay_nada_y_un_servidor_fallo_se_dice() {
        let hit = || resultado("debian", 'a', 1, 0).hit;
        let caida = || Err(CAIDA.to_owned());
        assert_eq!(juntar(vec![caida()]), Err(CAIDA.to_owned()));
        assert_eq!(juntar(vec![Ok(vec![]), caida()]), Err(CAIDA.to_owned()));
        assert_eq!(
            juntar(vec![Ok(vec![hit()]), caida()]).map(|h| h.len()),
            Ok(1)
        );
        assert_eq!(juntar(vec![]), Ok(vec![]));
    }

    #[test]
    fn el_torrent_oficial_de_una_distribucion_no_queda_bajo_lo_que_nadie_tiene() {
        let mut oficial = resultado("debian netinst", 'a', 1, 0);
        oficial.hit.source = SourceKind::Sistemas;
        oficial.hit.seeders = None;
        let brutos = [resultado("debian netinst viejo", 'b', 1, 0), oficial];
        let (lista, _) = como_la_app(
            &brutos,
            "debian netinst",
            &Filtros::default(),
            Orden::Mejores,
        );
        assert_eq!(lista[0].hit.source, SourceKind::Sistemas);
    }

    #[test]
    fn dos_videos_con_el_mismo_titulo_no_son_repetidos() {
        let cuerpo = r#"{"data":[
            {"name":"Capítulo 1","uuid":"11111111-1111-1111-1111-111111111111","url":"https://uno.example/w/a"},
            {"name":"Capítulo 1","uuid":"22222222-2222-2222-2222-222222222222","url":"https://dos.example/w/b"}
        ]}"#;
        let brutos = parsear(SourceKind::PeerTube, cuerpo, "", None).unwrap();
        assert!(brutos.iter().all(Resultado::descargable));
        let (lista, _) = como_la_app(&brutos, "capítulo", &Filtros::default(), Orden::Mejores);
        assert_eq!(lista.len(), 2);
    }

    #[test]
    fn de_dos_copias_queda_la_mas_compartida() {
        let brutos = [
            resultado("Copia pobre", 'a', 1, 2),
            resultado("Copia buena", 'a', 1, 200),
        ];
        let (lista, _) = como_la_app(&brutos, "copia", &Filtros::default(), Orden::Tamano);
        assert_eq!(lista.len(), 1);
        assert_eq!(lista[0].hit.seeders, Some(200));
    }

    #[test]
    fn lo_ajeno_y_lo_suelto_no_encabezan() {
        let mut ficha = resultado("Sintel.jpg", 'a', 1, 500);
        ficha.hit.size = Some(2000);
        let brutos = [
            ficha,
            resultado("Otra cosa distinta", 'b', 1, 900),
            resultado("Sintel 2010 720p", 'c', 1, 3),
        ];
        for orden in [Orden::Mejores, Orden::Tamano, Orden::Compartidos] {
            let (lista, _) = como_la_app(&brutos, "sintel", &Filtros::default(), orden);
            assert_ne!(lista[0].hit.title, "Sintel.jpg", "{orden:?}");
        }
        // Pedido a propósito, deja de ser ruido.
        let (lista, _) = como_la_app(&brutos, "sintel jpg", &Filtros::default(), Orden::Mejores);
        assert_eq!(lista[0].hit.title, "Sintel.jpg");
        let motivo = motivo_del_puesto(
            &lista[0],
            &claves("sintel", &[], None),
            &Criterio::default(),
        );
        assert_eq!(
            motivo,
            "Lleva todo lo que buscas · es un archivo suelto · 500 lo comparten"
        );
    }

    fn de_la_red(hash: &str, nombre: &str, otros: &[&str]) -> ResultadoEd2k {
        ResultadoEd2k {
            hash: hash.repeat(32),
            nombre: nombre.to_owned(),
            tamano: 700,
            fuentes: Some(3),
            completas: 0,
            enlace: format!(
                "ed2k://|file|{nombre}|700|{}|/",
                hash.repeat(32).to_uppercase()
            ),
            otros_nombres: otros.iter().map(|o| (*o).to_owned()).collect(),
            aviso: None,
        }
    }

    #[test]
    fn un_archivo_de_ed2k_es_una_fila_aunque_cambie_de_nombre() {
        let filtros = Filtros::default();
        let pedido = Pedido {
            texto: "sintel",
            nombres: &[],
            categoria: None,
            conocida: None,
            filtros: &filtros,
        };
        let mut b = crate::state::Busqueda::default();
        let mut llega = |r: ResultadoEd2k| {
            b.poner_al_dia(preparar_ed2k(vec![r], "sintel", None, &filtros));
            let mut libro = b
                .llegadas
                .clone()
                .con(&super::combinar(&b.brutos, &b.de_otra, &pedido, Orden::Mejores).libro);
            assert!(libro.de(SourceKind::Ed2k).cuadra(), "{libro:?}");
            b.brutos.clone()
        };
        llega(de_la_red("a", "sintel.mkv", &[]));
        llega(de_la_red("b", "Sintel trailer.mkv", &[]));
        let hay = llega(de_la_red("a", "Sintel (2010) 720p.mkv", &["sintel.mkv"]));
        assert_eq!(hay.len(), 2);
        assert_eq!(hay[0].hit.title, "Sintel (2010) 720p.mkv");
        assert_eq!(hay[0].otros_nombres, ["sintel.mkv"]);
        // Otro de sus nombres dice lo que es: se quita aunque ya se viera.
        let hay = llega(de_la_red(
            "b",
            "Sintel trailer.mkv",
            &[&format!("{}.mkv", vetada_de_muestra())],
        ));
        assert_eq!(hay.len(), 1);
        let hay = llega(de_la_red(
            "a",
            "Sintel (2010) 720p.mkv",
            &["Sintel XXX.mkv"],
        ));
        assert_eq!(hay[0].hit.category, Category::Adult);
    }

    /// Se miraba quién sube un vídeo, pero no de quién es un libro o un juego.
    #[test]
    fn el_autor_tambien_lo_delata() {
        let mut r = resultado("Un libro cualquiera", 'a', 1, 9);
        r.hit.procedencia.autor = Some("Una autora".to_owned());
        assert!(se_admite(&r, Donde::Corriente));
        r.hit.procedencia.autor = Some(vetada_de_muestra());
        assert!(!se_admite(&r, Donde::Corriente));
    }

    /// Ni sale ni se cuenta, venga como venga: en lo que se pide, en lo de otra categoría, dentro de un torrent o en
    /// lo que hace un proyecto.
    #[test]
    fn lo_vetado_es_como_si_no_hubiera_llegado() {
        let vetado = vetada_de_muestra();
        let bueno = resultado("Sintel (2010) 720p", 'a', 1, 9);
        let por_su_titulo = resultado(&vetado, 'b', 1, 9);
        let mut por_dentro = resultado("Vacaciones", 'c', 1, 9);
        por_dentro.archivos = vec![crate::state::Archivo {
            nombre: format!("{vetado}.avi"),
            tamano: None,
            sha256: None,
        }];
        let kind = bueno.hit.source;
        let mut lote = Lote {
            resultados: vec![bueno, por_su_titulo.clone()],
            de_otra: vec![por_dentro.clone()],
            ..Lote::default()
        };
        lote.libro.de(kind).llegaron = 3;
        let mut lote = lote.sin_lo_vetado(Donde::Corriente);
        assert_eq!((lote.resultados.len(), lote.de_otra.len()), (1, 0));
        assert_eq!(lote.libro.de(kind).llegaron, 1);
        let mut sueltos = vec![por_su_titulo, por_dentro];
        limpiar(&mut sueltos);
        assert!(sueltos.is_empty(), "lo que no pasa por una búsqueda");
    }

    /// Con otro nombre resulta ser de otra categoría: cambia de lista y no se cuenta dos veces.
    #[test]
    fn uno_de_ed2k_que_cambia_de_categoria_se_aparta_y_vuelve() {
        let filtros = Filtros::default();
        let mut b = crate::state::Busqueda::default();
        let mut llega = |nombre: &str| {
            let dado = vec![de_la_red("a", nombre, &[])];
            b.poner_al_dia(preparar_ed2k(
                dado,
                "sintel",
                Some(Category::Movies),
                &filtros,
            ));
            let llegaron = b.llegadas.de(SourceKind::Ed2k).llegaron;
            (b.brutos.len(), b.de_otra.len(), llegaron)
        };
        assert_eq!(llega("sintel.mkv"), (1, 0, 1));
        assert_eq!(llega("sintel.mp3"), (0, 1, 1));
        assert_eq!(llega("sintel.mkv"), (1, 0, 1));
        assert_eq!(llega(&vetada_de_muestra()), (0, 0, 0));
    }

    #[test]
    fn lo_que_no_es_de_fiar_va_al_final_en_cualquier_orden() {
        let filtros = Filtros::default();
        let mut malo = de_la_red("a", "Sintel (2010) 1080p.mkv", &[]);
        malo.fuentes = Some(900);
        malo.tamano = 9_000_000_000;
        malo.aviso = Some(Aviso::Falso);
        let TandaEd2k { mas: lista, .. } = preparar_ed2k(
            vec![malo, de_la_red("b", "Sintel (2010) 720p.mkv", &[])],
            "sintel",
            None,
            &filtros,
        );
        for orden in [Orden::Mejores, Orden::Compartidos, Orden::Tamano] {
            let pedido = Pedido {
                texto: "sintel",
                nombres: &[],
                categoria: None,
                conocida: None,
                filtros: &filtros,
            };
            let (salen, _) = combinar(&lista, &pedido, orden);
            assert_eq!(salen[1].aviso, Some(Aviso::Falso), "{orden:?}");
            let mut nadie = lista.clone();
            for r in &mut nadie {
                if r.aviso.take().is_some() {
                    r.hit.seeders = Some(0);
                }
            }
            let (con_nadie, _) = combinar(&nadie, &pedido, orden);
            assert_eq!(con_nadie[1].hit.seeders, Some(0), "{orden:?}");
            assert!(
                motivo_del_puesto(
                    &salen[1],
                    &claves("sintel", &[], None),
                    &Criterio::default(),
                )
                .starts_with("falso")
            );
        }
    }

    #[test]
    fn lo_de_ed2k_no_se_pierde_por_no_decir_su_categoria() {
        let de = |nombre: &str| ResultadoEd2k {
            hash: nombre.to_owned(),
            nombre: nombre.to_owned(),
            tamano: 1,
            fuentes: Some(3),
            completas: 0,
            enlace: String::new(),
            otros_nombres: vec![],
            aviso: None,
        };
        let nombres = [
            "Una actriz conocida.avi",
            "Escena XXX.mpg",
            "El libro.epub",
            "Todo junto.rar",
            "Instalador.exe",
            "Canción.mp3",
        ];
        let salen = |c: Category| -> Vec<String> {
            de_ed2k(nombres.map(de).to_vec(), Some(c))
                .0
                .into_iter()
                .map(|r| r.hit.title)
                .collect()
        };
        assert_eq!(salen(Category::Adult), nombres[..5]);
        assert_eq!(salen(Category::Anime), [nombres[0], nombres[1], nombres[3]]);
        assert_eq!(salen(Category::Libros), nombres[2..4]);
        assert_eq!(salen(Category::Programas), nombres[3..5]);
        assert_eq!(salen(Category::Games), nombres[3..5]);
        assert_eq!(salen(Category::Music), nombres[5..]);
        assert_eq!(salen(Category::Movies), nombres[..2]);
        // Lo que no se sabe no se afirma.
        let (sin_decir, _) = de_ed2k(vec![de(nombres[0])], Some(Category::Adult));
        assert_eq!(sin_decir[0].hit.category, Category::Otros);
    }

    #[test]
    fn un_dibujo_con_una_palabra_no_va_delante_de_quien_las_lleva_casi_todas() {
        let dibujo = |titulo: &str, hash| {
            let mut r = resultado(titulo, hash, 1, 5);
            r.hit.category = Category::Recursos;
            r
        };
        let filtros = Filtros::default();
        let salen = |filas: &[Resultado], texto: &str| {
            let pedido = Pedido {
                texto,
                nombres: &[],
                categoria: None,
                conocida: None,
                filtros: &filtros,
            };
            let lista = super::combinar(filas, &[], &pedido, Orden::Mejores).lista;
            lista.into_iter().map(|r| r.hit.title).collect::<Vec<_>>()
        };
        let ajeno = dibujo("The Brave Little Drummer", 'a');
        let pelicula = resultado("Little Women 2019 1080p BluRay", 'b', 1, 61);
        let filas = [ajeno.clone(), pelicula];
        assert_eq!(
            salen(&filas, "Little Women 2019 Greta Gerwig")[0],
            filas[1].hit.title
        );
        // Con algo más en su nombre, la película queda entre las dudosas, y el dibujo, con ella.
        let otra = resultado("Little Women (2019) - Saoirse Ronan 1080p", 'c', 1, 61);
        let con_otra = [ajeno.clone(), otra];
        assert!(salen(&con_otra, "Little Women 2019 Greta Gerwig").is_empty());
        // Quien busca el dibujo lo encuentra.
        assert_eq!(salen(&filas, "brave little drummer"), [ajeno.hit.title]);
    }

    #[test]
    fn los_adultos_solo_salen_si_se_piden() {
        let mut adulto = resultado("Parodia de Dune XXX", 'a', 1, 900);
        adulto.hit.category = Category::Adult;
        let brutos = [adulto, resultado("Dune 2021", 'b', 1, 3)];
        let filtros = Filtros::default();
        let con = |texto: &str, categoria| {
            let pedido = Pedido {
                texto,
                nombres: &[],
                categoria,
                conocida: None,
                filtros: &filtros,
            };
            combinar(&brutos, &pedido, Orden::Mejores).0.len()
        };
        assert_eq!(con("dune", None), 1);
        assert_eq!(con("dune", Some(Category::Adult)), 2);
        assert_eq!(con("dune xxx", None), 2);
    }

    #[test]
    fn las_entidades_se_resuelven_vengan_de_donde_vengan() {
        let brutos = [resultado("VA &ndash; Grand Theft Auto VI", 'a', 1, 1)];
        let (lista, _) = como_la_app(&brutos, "grand theft", &Filtros::default(), Orden::Mejores);
        assert_eq!(lista[0].hit.title, "VA – Grand Theft Auto VI");
        assert!(lista[0].hit.magnet.as_deref().unwrap().contains("Grand"));
    }

    #[test]
    fn el_total_no_tiene_tope() {
        let brutos: Vec<Resultado> = (0..450)
            .map(|i| {
                let mut r = resultado("Sintel", 'a', 1, 1);
                r.hit.infohash = InfoHash::from_hex(&format!("{i:040x}"));
                r.hit.title = format!("Sintel {i}");
                r
            })
            .collect();
        let (lista, _) = como_la_app(&brutos, "sintel", &Filtros::default(), Orden::Mejores);
        assert_eq!(lista.len(), 450);
    }

    #[test]
    fn una_obra_se_encuentra_por_su_otro_titulo() {
        let brutos = vec![
            resultado("Pan's Labyrinth 2006 1080p", 'a', 1, 90),
            resultado("El laberinto del fauno 1080p", 'b', 1, 5),
        ];
        let nombres = vec!["Pan's Labyrinth".to_owned()];
        let filtros = Filtros::default();
        let pedido = Pedido {
            texto: "el laberinto del fauno",
            nombres: &nombres,
            categoria: None,
            conocida: None,
            filtros: &filtros,
        };
        let preparados = preparar(brutos, pedido.texto, &nombres, None, &filtros);
        let (lista, _) = combinar(&preparados, &pedido, Orden::Mejores);
        // Los dos llevan «todo lo buscado»: manda quién tiene más gente.
        assert_eq!(lista[0].hit.title, "Pan's Labyrinth 2006 1080p");
        assert_eq!(
            solo_titulo("el laberinto del fauno 2006 1080p"),
            "el laberinto del fauno"
        );
        assert_eq!(solo_titulo("1917"), "1917");
        assert_eq!(solo_titulo("blade runner 2049 bluray"), "blade runner");
    }

    #[test]
    fn varios_archivos_de_una_misma_pagina_son_varias_filas() {
        let mut brutos = Vec::new();
        for (fuente, pagina) in [
            (
                SourceKind::Sistemas,
                "https://www.debian.org/CD/torrent-cd/",
            ),
            (SourceKind::Zenodo, "https://zenodo.org/records/1"),
        ] {
            for archivo in ["amd64", "arm64"] {
                let mut r = resultado("sintel", 'a', 1, 0);
                r.hit.source = fuente;
                r.hit.infohash = None;
                r.hit.magnet = None;
                r.hit.title = format!("sintel {archivo}");
                r.hit.source_url = Some(pagina.to_owned());
                let url = format!("{pagina}/{archivo}");
                if fuente == SourceKind::Zenodo {
                    r.hit.descarga_directa = Some(url);
                } else {
                    r.hit.torrent_url = Some(url);
                }
                brutos.push(r);
            }
        }
        let (lista, _) = como_la_app(&brutos, "sintel", &Filtros::default(), Orden::Mejores);
        assert_eq!(lista.len(), 4);
    }

    #[test]
    fn solo_se_recorta_lo_que_no_es_parte_de_un_nombre() {
        use rank::consulta_para_fuentes as para;
        let musica = Some(Category::Music);
        assert_eq!(
            para("búscame música libre de Kevin MacLeod", musica),
            "Kevin MacLeod"
        );
        for nombre in ["música de cámara", "canciones de Navidad", "buscar a Nemo"] {
            assert_eq!(para(nombre, None), nombre);
        }
        assert!(!rank::pide_adultos("Sexo en Nueva York"));
        assert!(!rank::pide_adultos("educación de adultos"));
        assert!(rank::es_suelto(
            "portada.jpeg · cc-by-4.0",
            &["sintel".to_owned()]
        ));
    }

    #[test]
    fn con_una_frase_larga_no_vale_una_palabra_suelta() {
        let brutos = || {
            vec![
                resultado("Cuentos de una película antigua", 'a', 1, 1),
                resultado("Nosferatu", 'b', 1, 1),
            ]
        };
        let filtros = Filtros::default();
        let larga = "quiero encontrar una película antigua muda en blanco y negro de vampiros";
        let salen = |texto| {
            como_la_app(&brutos(), texto, &filtros, Orden::Mejores)
                .0
                .len()
        };
        assert_eq!(salen(larga), 0);
        // Ni con un título corto: no lo dice su nombre ni quién lo hizo.
        assert_eq!(salen("julio verne"), 0);
        let mut suyo = resultado("Viaje al centro de la Tierra", 'c', 1, 1);
        suyo.hit.procedencia.autor = Some("Jules Verne".to_owned());
        let lista = [brutos(), vec![suyo]].concat();
        let (salen, _) = como_la_app(&lista, "jules verne", &filtros, Orden::Mejores);
        assert_eq!(salen.len(), 1, "lo dice su ficha");
    }

    /// Todo lo que da combinar, buscando en una categoría.
    fn en(
        categoria: Option<Category>,
        texto: &str,
        suyas: Vec<Resultado>,
        otras: Vec<Resultado>,
        filtros: &Filtros,
    ) -> Combinado {
        let listas = |filas| preparar(filas, texto, &[], categoria, filtros);
        let pedido = Pedido {
            texto,
            nombres: &[],
            categoria,
            conocida: None,
            filtros,
        };
        super::combinar(&listas(suyas), &listas(otras), &pedido, Orden::Mejores)
    }

    fn titulos(filas: &[Resultado]) -> Vec<&str> {
        filas.iter().map(|r| r.hit.title.as_str()).collect()
    }

    #[test]
    fn callarse_no_es_incumplir() {
        let filtros = Filtros {
            idioma: Some("es".into()),
            resolucion: Some(1080),
            max_bytes: Some(10_000_000_000),
            formato: vec!["x265".into()],
            relajados: false,
            ..Filtros::default()
        };
        let mut sin_tamano = resultado("Dune 2021 Castellano 1080p x265", 'f', 4, 2);
        sin_tamano.hit.size = None;
        let brutos = vec![
            resultado("Dune 2021 Castellano 1080p HEVC", 'a', 4, 5),
            resultado("Dune 2021", 'b', 4, 900),
            resultado("Dune 2021 Castellano 1080p x264", 'c', 4, 900),
            resultado("Dune 2021 Castellano 720p", 'd', 4, 900),
            resultado("Dune 2021 French 1080p x265", 'e', 4, 900),
            sin_tamano,
            resultado("Dune 2021 Castellano 1080p x265 larga", '1', 40, 900),
            resultado("Dune 2021 MULTi 1080p x265", '2', 4, 1),
        ];
        let c = en(None, "dune 2021", brutos, vec![], &filtros);
        assert_eq!(
            titulos(&c.lista),
            [
                "Dune 2021 Castellano 1080p HEVC",
                "Dune 2021 MULTi 1080p x265",
                // Lo que no lo dice, detrás.
                "Dune 2021",
                "Dune 2021 Castellano 1080p x265",
            ]
        );
        assert_eq!(c.condiciones, Condiciones::Cumplen { ocultos: 4 });
        assert!(c.dudosos.is_empty(), "se ven con su propio botón");
    }

    /// El título de un libro no dice en qué idioma está: lo declara la fuente.
    #[test]
    fn un_libro_esta_en_el_idioma_que_declara_su_fuente() {
        let libro = |titulo: &str, idioma, lengua| {
            let mut r = resultado(titulo, 'a', 0, 0);
            r.hit.source = SourceKind::Gutenberg;
            r.hit.category = Category::Libros;
            r.hit.idioma = idioma;
            r.hit.procedencia.lengua = lengua;
            r
        };
        let chino = libro("紅樓夢", Idioma::Otro, Some("zh"));
        let ingles = libro("Treasure Island", Idioma::Ingles, None);
        let espanol = libro("La isla del tesoro", Idioma::Castellano, None);
        let sin_decir = libro("Zadig", Idioma::NoDice, None);
        for (pedido, suyo) in [("zh", &chino), ("en", &ingles), ("es", &espanol)] {
            let filtros = Filtros {
                idioma: Some(pedido.to_owned()),
                ..Filtros::default()
            };
            for r in [&chino, &ingles, &espanol, &sin_decir] {
                let es_suyo = std::ptr::eq(r, suyo);
                assert_eq!(filtros.cumple(r), es_suyo, "{pedido}: {}", r.hit.title);
                let calla = std::ptr::eq(r, &sin_decir);
                assert_eq!(
                    filtros.incumple(r),
                    !es_suyo && !calla,
                    "{pedido}: {}",
                    r.hit.title
                );
            }
        }
    }

    /// El caso real: aMule dio más de mil seiscientos y se enseñaban tres.
    #[test]
    fn de_mil_seiscientos_de_ed2k_se_sabe_que_ha_sido_de_cada_uno() {
        let extensiones = ["avi", "mkv", "mp3", "pdf", "rar", "exe", "jpg", "iso"];
        let dados: Vec<ResultadoEd2k> = (0..1_600)
            .map(|i| ResultadoEd2k {
                hash: format!("{i:032X}"),
                // Muchos se llaman igual y son otro archivo.
                nombre: format!("ENP {}.{}", i % 200, extensiones[i % 8]),
                tamano: 1_000_000 + i as u64,
                fuentes: Some(3),
                completas: 0,
                enlace: format!("ed2k://|file|ENP {}|1|{i:032X}|/", i % 200),
                otros_nombres: vec![],
                aviso: None,
            })
            .collect();
        let filtros = Filtros::default();
        for (categoria, minimo) in [
            (None, 1_600),
            (Some(Category::Adult), 1_400),
            (Some(Category::Programas), 600),
        ] {
            let (suyas, otras) = de_ed2k(dados.clone(), categoria);
            let c = en(categoria, "ENP", suyas, otras, &filtros);
            assert!(c.lista.len() >= minimo, "{categoria:?}: {}", c.lista.len());
            // Lo que no está en la lista se puede ver: no falta ninguno.
            assert_eq!(c.lista.len() + c.dudosos.len(), dados.len());
            let mut libro = c.libro;
            let cuenta = libro.de(SourceKind::Ed2k);
            cuenta.llegaron = dados.len();
            assert!(cuenta.cuadra(), "{cuenta:?}");
            assert_eq!(cuenta.ensenadas, c.lista.len());
        }
    }

    #[test]
    fn lo_que_una_fuente_sabe_que_es_de_adultos_no_sale_por_otra() {
        let mut dicho = resultado("Una escena", 'a', 1, 5);
        dicho.hit.category = Category::Adult;
        let callado = resultado("Una escena", 'a', 1, 50);
        let c = en(
            None,
            "escena",
            vec![callado, dicho],
            vec![],
            &Filtros::default(),
        );
        assert!(c.lista.is_empty() && c.dudosos.is_empty());
        // Apartado es uno solo, y consta como lo que es.
        assert_eq!(c.adultos.len(), 1);
        assert_eq!(c.adultos[0].hit.category, Category::Adult);
    }

    #[test]
    fn lo_que_no_responde_a_la_frase_se_aparta_y_se_puede_ver() {
        let c = en(
            None,
            "cómo tocar la guitarra",
            vec![
                resultado("Como tocar la guitarra bajo", 'a', 1, 1),
                resultado("La Bella Luna", 'b', 1, 90),
            ],
            vec![],
            &Filtros::default(),
        );
        assert_eq!(titulos(&c.lista), ["Como tocar la guitarra bajo"]);
        assert_eq!(titulos(&c.dudosos), ["La Bella Luna"]);
    }

    #[test]
    fn el_nombre_que_hay_en_una_descripcion_larga_vale_como_lo_buscado() {
        let largo = "quiero encontrar una película antigua muda en blanco y negro sobre un vampiro \
                     llamado conde Orlok, dirigida por Murnau en Alemania: Nosferatu";
        let nombres: Vec<String> = variantes::nombre_dentro(largo).into_iter().collect();
        let filtros = Filtros::default();
        let brutos = vec![
            resultado("Nosferatu (1922)", 'a', 1, 1),
            resultado("Blanco y negro", 'b', 1, 90),
        ];
        let brutos = preparar(brutos, largo, &nombres, None, &filtros);
        let pedido = Pedido {
            texto: largo,
            nombres: &nombres,
            categoria: None,
            conocida: None,
            filtros: &filtros,
        };
        let (lista, _) = combinar(&brutos, &pedido, Orden::Mejores);
        assert_eq!(titulos(&lista), ["Nosferatu (1922)"]);
    }

    /// LibriVox, con un audiolibro en chino y nada en los demás idiomas. Apunta en cuáles se le pregunta.
    #[derive(Default)]
    struct SoloEnChino(std::sync::Mutex<Vec<String>>);

    #[async_trait::async_trait]
    impl undaload_sources::net::HttpTransport for SoloEnChino {
        async fn get(
            &self,
            pregunta: undaload_sources::net::Request,
        ) -> Result<undaload_sources::net::Response, TransportError> {
            let ruta = undaload_sources::magnet::decode_component(&pregunta.url);
            let en = ruta.split_once("language:").map_or("todos", |(_, l)| l);
            let en = en.split('&').next().unwrap_or_default().to_owned();
            let lo_tiene = en == "todos" || en.contains("chi");
            self.0.lock().unwrap().push(en);
            let suyo =
                r#"{"identifier":"tang","title":"Three Hundred Tang Poems","language":"zho"}"#;
            let docs = if lo_tiene { suyo } else { "" };
            Ok(undaload_sources::net::Response {
                status: 200,
                headers: Vec::new(),
                body: format!(r#"{{"response":{{"numFound":0,"docs":[{docs}]}}}}"#).into_bytes(),
            })
        }
    }

    /// Open Library con una obra francesa que también hay en español, e Internet Archive con sus ejemplares, si contesta.
    struct DosBibliotecas {
        contesta: bool,
    }

    #[async_trait::async_trait]
    impl undaload_sources::net::HttpTransport for DosBibliotecas {
        async fn get(
            &self,
            pregunta: undaload_sources::net::Request,
        ) -> Result<undaload_sources::net::Response, TransportError> {
            let de_archive = pregunta.url.starts_with("https://archive.org/");
            if de_archive && !self.contesta {
                std::future::pending::<()>().await;
            }
            let body = if de_archive {
                r#"{"response":{"docs":[{"identifier":"en_frances","language":"fre"},
                    {"identifier":"en_espanol","language":"spa","title":"Veinte mil leguas"}]}}"#
            } else {
                r#"{"numFound":1,"docs":[{"title":"Vingt mille lieues","ebook_access":"public",
                    "language":["fre","spa"],"ia":["en_frances","en_espanol"]}]}"#
            };
            Ok(undaload_sources::net::Response {
                status: 200,
                headers: Vec::new(),
                body: body.as_bytes().to_vec(),
            })
        }
    }

    #[tokio::test]
    async fn de_open_library_sale_el_ejemplar_en_su_idioma_y_nunca_se_pierde_el_libro() {
        for (contesta, titulo, idioma) in [
            (true, "Veinte mil leguas", Idioma::Castellano),
            (false, "Vingt mille lieues", Idioma::NoDice),
        ] {
            let red = Arc::new(DosBibliotecas { contesta });
            let infra = InfraRed::nueva().con_red_de_mentira(red);
            let hay = consultar(SourceKind::OpenLibrary, "leguas", None, &infra).await;
            let hay = hay.expect("contesta");
            assert_eq!(titulos(&hay), [titulo]);
            assert_eq!(hay[0].hit.idioma, idioma, "{titulo}");
        }
    }

    /// Sin nada en el idioma de la app se busca en todos, y cada uno dice el suyo. En español, como siempre: solo en español
    /// hasta ver si lo que ha llegado sirve.
    #[test]
    fn un_libro_se_busca_en_el_idioma_de_la_app_y_si_no_hay_en_todos() {
        use undaload_idioma::Idioma as De;
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("tokio");
        let busca = |app, pedida: Option<&str>| {
            let red = Arc::new(SoloEnChino::default());
            let infra = InfraRed::nueva().con_red_de_mentira(red.clone());
            let consulta = consultar(SourceKind::LibriVox, "tang poems", None, &infra);
            let consulta =
                adaptadores::lenguas::en_la_que_pide(pedida.map(str::to_owned), consulta);
            let hay = undaload_idioma::con(app, || rt.block_on(consulta)).expect("contesta");
            let dicen: Vec<_> = hay
                .iter()
                .filter_map(|r| crate::obra::calidad_e_idioma(r).1)
                .collect();
            let en = red.0.lock().unwrap().clone();
            (en, dicen)
        };
        let ingles = "(eng OR english)".to_owned();
        let chino = "(chi OR zho OR cmn OR yue OR lzh OR chinese)".to_owned();
        let todos = "todos".to_owned();
        assert_eq!(
            busca(De::Ingles, None),
            (vec![ingles.clone(), todos.clone()], vec!["Chino"])
        );
        assert_eq!(busca(De::Chino, None), (vec![chino.clone()], vec!["Chino"]));
        assert_eq!(busca(De::Espanol, None), (vec!["spa".to_owned()], vec![]));
        assert_eq!(
            busca(De::Espanol, Some("en")),
            (vec![ingles, todos], vec!["Chino"])
        );
        assert_eq!(busca(De::Ingles, Some("zh")), (vec![chino], vec!["Chino"]));
        // Lo que se pregunta aparte por su nombre entero, también.
        let red = Arc::new(SoloEnChino::default());
        let infra = Arc::new(InfraRed::nueva().con_red_de_mentira(red.clone()));
        let entero = buscar_entero("tang poems", Some(Category::Libros), &infra);
        rt.block_on(adaptadores::lenguas::en_la_que_pide(
            Some("zh".into()),
            entero,
        ));
        let en = red.0.lock().unwrap().clone();
        assert!(en.iter().any(|l| l.contains("chi OR zho")), "{en:?}");
        assert!(!en.iter().any(|l| l == "spa"), "{en:?}");
    }

    /// Red real: ninguna fuente rechaza una pregunta larga por serlo.
    #[test]
    #[ignore = "usa la red"]
    fn en_vivo_una_pregunta_larga_no_se_rechaza() {
        let rt = tokio::runtime::Runtime::new().unwrap();
        let infra = InfraRed::nueva();
        let larga =
            "documental antiguo de naturaleza sobre volcanes glaciares océanos y desiertos \
                     rodado en blanco y negro por exploradores noruegos "
                .repeat(5);
        let mut fallan = Vec::new();
        for kind in FUENTES {
            let categoria = Category::ALL.into_iter().find(|c| {
                !fuentes_para(None).contains(&kind) && fuentes_para(Some(*c)).contains(&kind)
            });
            let corta = rt.block_on(consultar(kind, "volcanes", categoria, &infra));
            let dice = rt.block_on(consultar(kind, &larga, categoria, &infra));
            if let (Ok(_), Err(error)) = (corta, dice) {
                fallan.push(format!("{}: {error}", kind.label()));
            }
        }
        assert!(fallan.is_empty(), "{fallan:#?}");
    }

    /// Red real: una errata evidente se corrige, y lo que no se entiende se queda como está.
    #[test]
    #[ignore = "usa la red"]
    fn en_vivo_las_erratas_evidentes_se_corrigen() {
        let rt = tokio::runtime::Runtime::new().unwrap();
        let infra = Arc::new(InfraRed::nueva());
        for (escrito, corregido) in [
            ("metropils", Some("metrópolis")),
            ("nosfertu", Some("nosferatu")),
            ("asdkfjh qwoeiur zzxqv", None),
            ("blendr", Some("blender")),
            ("audacty", Some("audacity")),
        ] {
            let c = rt.block_on(corregir(escrito, None, &Conocido::default(), &infra));
            println!("{escrito}: {c:?}");
            // Si Wikipedia está ocupada se enseña sin tildes: eso lo comprueba `errata.rs` sin red.
            let sin_tildes = |t: &str| undaload_sources::publicacion::nombre_llano(t).join(" ");
            assert_eq!(
                c.map(|c| sin_tildes(&c.escrita)),
                corregido.map(sin_tildes),
                "{escrito}"
            );
            std::thread::sleep(Duration::from_secs(3));
        }
    }
}

#[cfg(test)]
mod pruebas_en_vivo {
    use super::*;

    #[derive(Clone, Copy)]
    struct Consulta {
        idioma: &'static str,
        texto: &'static str,
        categoria: Category,
    }

    fn categoria(kind: SourceKind) -> Category {
        use SourceKind as F;
        match kind {
            F::ItchIo | F::HomebrewHub | F::MsxDev | F::Mame | F::Aventuras | F::Modrinth => {
                Category::Games
            }

            F::Openface | F::HuggingFace | F::Civitai => Category::Modelos,

            F::Gutenberg
            | F::OpenLibrary
            | F::LibriVox
            | F::Wikisource
            | F::Gallica
            | F::PepperCarrot
            | F::FreeProgrammingBooks
            | F::FreeTechBooks
            | F::MitOcw
            | F::OpenStax => Category::Libros,

            F::Fdroid | F::IzzyOnDroid => Category::Android,
            F::Homebrew | F::HomebrewCasks => Category::Programas,
            F::AmbientCg
            | F::PolyHaven
            | F::Smithsonian
            | F::Mutopia
            | F::Met
            | F::Imslp
            | F::GoogleFonts
            | F::Openclipart
            | F::Geofabrik
            | F::OpenGameArt
            | F::LoopLoop => Category::Recursos,
            F::AcademicTorrents
            | F::Zenodo
            | F::DatosGob
            | F::OpenAlex
            | F::WorldBank
            | F::EuropePmc
            | F::OpenAire => Category::Otros,
            F::WikimediaCommons | F::Nasa | F::PeerTube => Category::Movies,

            F::InternetArchive => Category::Libros,
            F::LinuxTracker
            | F::FossTorrents
            | F::Sistemas
            | F::Tiendas
            | F::GitHub
            | F::GitLab => Category::Programas,

            F::Kiwix => Category::Libros,
            F::Incompetech => Category::Music,

            F::Torznab | F::Ed2k | F::Propio | F::Kenney => Category::Otros,
        }
    }

    fn consultas(kind: SourceKind) -> [Consulta; 3] {
        let categoria = categoria(kind);
        let personalizada = match kind {
            SourceKind::Zenodo => Some(("biodiversidad", "climate", "ocean plastic")),
            SourceKind::DatosGob => Some(("calidad del aire", "public transport", "bibliotecas")),
            SourceKind::OpenAlex => Some(("Cervantes Quijote", "climate change", "open data")),
            SourceKind::EuropePmc => Some(("cáncer de mama", "breast cancer", "malaria")),
            SourceKind::OpenAire => Some(("cambio climático", "climate change", "open data")),
            SourceKind::Met => Some(("arte mexicano", "Mexican art", "Mayan sculpture")),
            SourceKind::PepperCarrot => Some((
                "cómic independiente",
                "independent webcomic",
                "Pepper and Carrot",
            )),
            SourceKind::WorldBank => Some(("energía solar", "solar energy", "climate change")),
            SourceKind::HomebrewHub => Some(("serpiente", "snake", "Puzzle")),
            SourceKind::MsxDev => Some(("juego para MSX", "MSX homebrew", "Trix")),
            SourceKind::Mame => Some(("juego recreativo", "arcade game", "Robot Bowl")),
            SourceKind::Aventuras => Some(("aventura gráfica", "dragon", "Dračí historie")),
            SourceKind::PolyHaven => Some(("bosque", "forest", "forest HDRI")),
            SourceKind::FossTorrents => Some(("juego libre", "open source game", "0 A.D.")),
            SourceKind::LinuxTracker => {
                Some(("distribución Linux", "Linux distribution", "Ubuntu"))
            }
            SourceKind::Sistemas => Some(("distribución Linux", "Linux distribution", "Fedora")),
            SourceKind::Kiwix => Some(("enciclopedia libre", "online encyclopedia", "Wikipedia")),
            _ => None,
        };
        if let Some((es, en, tema)) = personalizada {
            return [
                Consulta {
                    idioma: "ES",
                    texto: es,
                    categoria,
                },
                Consulta {
                    idioma: "EN",
                    texto: en,
                    categoria,
                },
                Consulta {
                    idioma: "tema",
                    texto: tema,
                    categoria,
                },
            ];
        }
        if kind == SourceKind::WikimediaCommons {
            return [
                Consulta {
                    idioma: "ES",
                    texto: "vídeo de volcán",
                    categoria,
                },
                Consulta {
                    idioma: "EN",
                    texto: "volcano video",
                    categoria,
                },
                Consulta {
                    idioma: "tema",
                    texto: "Mars rover",
                    categoria,
                },
            ];
        }
        if kind == SourceKind::Mutopia {
            return [
                Consulta {
                    idioma: "ES",
                    texto: "partitura clásica",
                    categoria,
                },
                Consulta {
                    idioma: "EN",
                    texto: "classical sheet music",
                    categoria,
                },
                Consulta {
                    idioma: "tema",
                    texto: "Moonlight Sonata",
                    categoria,
                },
            ];
        }
        let (es, en, tema) = match categoria {
            Category::Movies => ("película documental", "documentary film", "Planet Earth"),
            Category::Tv => ("serie española", "science fiction series", "The Expanse"),
            Category::Games => ("juego de estrategia", "open source game", "OpenTTD"),
            Category::Music => ("música clásica", "classical music", "Moonlight Sonata"),
            Category::Anime => ("anime japonés", "Japanese anime", "Frieren"),
            Category::Adult => ("cine para adultos", "adult cinema", "romance"),
            Category::Modelos => ("modelo de lenguaje", "open language model", "Mistral"),
            Category::Libros => ("Don Quijote", "Pride and Prejudice", "Frankenstein"),
            Category::Programas => ("software libre", "open source software", "Firefox"),
            Category::Recursos => ("textura de madera", "wood texture", "PBR wood"),
            Category::Android => ("aplicación libre", "open source Android app", "F-Droid"),
            Category::Otros => ("energía solar", "solar energy", "climate change"),
        };
        [
            Consulta {
                idioma: "ES",
                texto: es,
                categoria,
            },
            Consulta {
                idioma: "EN",
                texto: en,
                categoria,
            },
            Consulta {
                idioma: "tema",
                texto: tema,
                categoria,
            },
        ]
    }

    #[test]
    fn fuentes_sin_cliente_generico_pueden_comprobar_un_enlace_publico() {
        let infra = InfraRed::nueva();
        assert!(
            cliente_para_enlace(
                SourceKind::Mame,
                "https://www.mamedev.org/roms/robotbwl/",
                &infra,
            )
            .is_some()
        );
        assert!(
            cliente_para_enlace(
                SourceKind::Sistemas,
                "https://torrent.fedoraproject.org/rss20.xml",
                &infra,
            )
            .is_some()
        );
        assert!(cliente_para_enlace(SourceKind::Mame, "http://127.0.0.1/", &infra).is_none());
    }

    /// Qué se busca también se le dice a Wikidata: en privado va por Tor, y si Tor no está, no va.
    #[tokio::test]
    async fn en_privado_y_sin_tor_no_se_pregunta_que_es() {
        let infra = InfraRed::nueva();
        assert!(infra.transporte_de_obras().is_some());
        infra.privada(true);
        assert!(infra.transporte_de_obras().is_none());
        assert!(infra.transporte_de_nombres().is_none());

        // Lo hay, pero está apagado: la pregunta falla sin salir por la conexión de siempre.
        let carpeta = std::env::temp_dir().join(format!("undaload-sin-tor-{}", std::process::id()));
        let infra = InfraRed::con_red_privada(&carpeta);
        infra.privada(true);
        for red in [infra.transporte_de_obras(), infra.transporte_de_nombres()] {
            let pregunta =
                undaload_sources::net::Request::get("https://ejemplo.invalid", Vec::new());
            let fallo = red.expect("va por Tor").get(pregunta).await;
            let fallo = fallo.expect_err("está apagado").to_string();
            assert!(fallo.contains("Tor está apagado"), "{fallo}");
        }
        let _ = std::fs::remove_dir_all(&carpeta);
    }

    /// En privado, por Tor o nada. Lo que está en casa de la persona sí se alcanza.
    #[tokio::test]
    async fn en_privado_y_sin_tor_solo_se_llega_a_lo_de_casa() {
        use std::io::{Read as _, Write as _};
        let casa = std::net::TcpListener::bind("127.0.0.1:0").expect("hay un puerto");
        let url = format!("http://{}/", casa.local_addr().expect("lo tiene"));
        let pregunta = || undaload_sources::net::Request::get(url.clone(), Vec::new());
        let infra = InfraRed::nueva();
        infra.privada(true);
        for kind in [SourceKind::Zenodo, SourceKind::Torznab] {
            let fuera = infra.transporte(kind, false).get(pregunta()).await;
            assert!(
                matches!(fuera, Err(TransportError::SinSalida(_))),
                "{kind:?}: {fuera:?}"
            );
        }
        casa.set_nonblocking(true).expect("se puede");
        assert!(casa.accept().is_err(), "no ha llamado nadie");

        casa.set_nonblocking(false).expect("se puede");
        let contesta = std::thread::spawn(move || {
            let (mut quien, _) = casa.accept().expect("llama");
            let _ = quien.read(&mut [0; 1024]);
            quien
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok")
                .expect("se contesta");
        });
        let dentro = infra.transporte(SourceKind::Torznab, true);
        let dentro = dentro.get(pregunta()).await.expect("está en casa");
        assert_eq!(dentro.body, b"ok");
        contesta.join().expect("acaba");
    }

    /// Una Internet que apunta cada petición. Contesta a las primeras con un fallo pasajero, para que haya reintentos, y a
    /// las demás no les contesta nunca.
    #[derive(Default)]
    struct Lenta {
        pedidas: std::sync::Mutex<Vec<String>>,
        contesta_a: usize,
    }

    impl Lenta {
        fn cuantas(&self) -> usize {
            self.pedidas.lock().unwrap().len()
        }
    }

    #[async_trait::async_trait]
    impl undaload_sources::net::HttpTransport for Lenta {
        async fn get(
            &self,
            pregunta: undaload_sources::net::Request,
        ) -> Result<undaload_sources::net::Response, TransportError> {
            let van = {
                let mut pedidas = self.pedidas.lock().unwrap();
                pedidas.push(pregunta.url);
                pedidas.len()
            };
            if van > self.contesta_a {
                std::future::pending::<()>().await;
            }
            Ok(undaload_sources::net::Response {
                status: 503,
                headers: Vec::new(),
                body: Vec::new(),
            })
        }
    }

    /// Cien cosas en cola —fuentes, fichas, portadas, imágenes y sus reintentos—, y la búsqueda privada encendida a la
    /// mitad: desde ese momento no sale ni una más por la conexión de siempre, y ninguna se queda esperando.
    #[tokio::test(flavor = "multi_thread")]
    async fn con_cien_en_cola_al_encender_la_privada_no_sale_ni_una_mas() {
        let red = Arc::new(Lenta {
            contesta_a: 20,
            ..Lenta::default()
        });
        let infra = Arc::new(InfraRed::nueva().con_red_de_mentira(red.clone()));
        let fuentes = [
            SourceKind::Zenodo,
            SourceKind::GitHub,
            SourceKind::DE_MUESTRA_CON_ANIME,
            SourceKind::OpenLibrary,
            SourceKind::Torznab,
        ];
        let mut cola = tokio::task::JoinSet::new();
        for i in 0..100 {
            let (infra, kind) = (infra.clone(), fuentes[i % fuentes.len()]);
            let url = format!("https://cola-{}.example.org/{i}", i % 25);
            // Todo se prepara con el modo apagado, como lo que ya está en cola.
            match i % 4 {
                0 => {
                    let cliente = infra.cliente_de_web(format!("https://cola-{i}.example.org"));
                    cola.spawn(async move { cliente.get(&url).await.is_ok() });
                }
                1 => {
                    let fichas = infra
                        .transporte_de_fichas(kind)
                        .expect("sin privada las hay");
                    let pide = undaload_sources::net::Request::get(url, Vec::new());
                    cola.spawn(async move { fichas.get(pide).await.is_ok() });
                }
                2 => {
                    let suya = infra.transporte(kind, false);
                    let pide = undaload_sources::net::Request::get(url, Vec::new());
                    cola.spawn(async move { suya.get_no_redirect(pide).await.is_ok() });
                }
                _ => {
                    let suya = infra.transporte(kind, false);
                    cola.spawn(async move {
                        // Le toca más tarde, con el modo ya encendido.
                        tokio::time::sleep(Duration::from_millis(1500)).await;
                        let pide = undaload_sources::net::Request::get(url, Vec::new());
                        suya.get(pide).await.is_ok()
                    });
                }
            }
        }
        tokio::time::timeout(Duration::from_secs(5), async {
            while red.cuantas() < 40 {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .expect("salen las primeras");
        infra.la_pide(true);
        // La que estuviera entregándose en ese mismo instante.
        tokio::time::sleep(Duration::from_millis(50)).await;
        let al_encender = red.cuantas();
        assert!(al_encender < 100, "quedaba cola: {al_encender}");
        let acaban = async { while cola.join_next().await.is_some() {} };
        let acaban = tokio::time::timeout(Duration::from_secs(10), acaban).await;
        assert!(acaban.is_ok(), "se quedan esperando {}", cola.len());
        let pedidas = red.pedidas.lock().unwrap();
        assert_eq!(
            pedidas.len(),
            al_encender,
            "han salido después: {:?}",
            &pedidas[al_encender..]
        );
    }

    /// Y con ella apagada otra vez, como siempre.
    #[tokio::test]
    async fn al_apagar_la_privada_se_vuelve_a_salir() {
        let red = Arc::new(Lenta {
            contesta_a: usize::MAX,
            ..Lenta::default()
        });
        let infra = InfraRed::nueva().con_red_de_mentira(red.clone());
        let suya = infra.transporte(SourceKind::Zenodo, false);
        let pide = || undaload_sources::net::Request::get("https://ejemplo.invalid", Vec::new());
        infra.la_pide(true);
        assert!(matches!(
            suya.get(pide()).await,
            Err(TransportError::SinTor(_))
        ));
        assert_eq!(red.cuantas(), 0);
        infra.la_pide(false);
        assert!(suya.get(pide()).await.is_ok());
        assert_eq!(red.cuantas(), 1);
    }

    /// Una red que no está: Tor lo intenta y no sale nada del Mac.
    fn con_tor_sin_red(que: &str) -> (InfraRed, std::path::PathBuf) {
        let carpeta =
            std::env::temp_dir().join(format!("undaload-sin-red-{que}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&carpeta);
        let (_, donde) = tokio::sync::watch::channel(Some("utun-que-no-existe".to_owned()));
        let mut infra = InfraRed::con_red_privada(&carpeta);
        infra.tor = infra.tor.map(|tor| tor.por(donde));
        (infra, carpeta)
    }

    /// Una fuente a la que no se llega, o que contesta con un 403, se queda sin contestar: Tor solo lo enciende la persona.
    #[tokio::test(flavor = "multi_thread")]
    async fn un_bloqueo_no_enciende_tor() {
        for conecta in [false, true] {
            let normal = Arc::new(Prohibido {
                conecta,
                ..Prohibido::default()
            });
            let arranques = Arc::new(std::sync::atomic::AtomicU32::new(0));
            let cuenta = arranques.clone();
            let tor = RedPrivada::de_ensayo(
                move || {
                    cuenta.fetch_add(1, Ordering::Relaxed);
                },
                |_| tokio::io::duplex(1).0,
            );
            let infra = InfraRed {
                tor: Some(tor),
                ensayo: Some(Ensayo {
                    base: "http://ensayo.onion".to_owned(),
                    normal: normal.clone(),
                }),
                ..InfraRed::nueva()
            };
            for texto in ["faro", "marea"] {
                let ruta = rutas(SourceKind::Zenodo, texto, None).remove(0);
                let paginas = vec![(ruta.clone(), ruta, 1)];
                let fin = pedir_paginas(SourceKind::Zenodo, texto, None, paginas, &infra).await;
                assert!(fin.is_err(), "nadie la ha contestado: {fin:?}");
            }
            assert!(!normal.pedidas.lock().expect("cerrojo").is_empty());
            assert_eq!(arranques.load(Ordering::Relaxed), 0, "Tor no arranca solo");
            assert!(!infra.privada.load(Ordering::Acquire) && !infra.cuentas.calladas());
        }
    }

    /// Lo que pide la persona en privado no sale por la conexión normal sin haberlo dicho. Con «Parar y esperar», no sale.
    /// Tor es el de verdad, sin red por la que entrar.
    #[tokio::test(flavor = "multi_thread")]
    async fn lo_pedido_en_privado_no_sale_sin_haber_avisado() {
        let veces = [(false, true), (false, false)];
        for (ya_salto, seguir) in veces {
            let (mut infra, carpeta) = con_tor_sin_red(&format!("persona-{ya_salto}-{seguir}"));
            let normal = Arc::new(Prohibido {
                conecta: true,
                ..Prohibido::default()
            });
            infra.ensayo = Some(Ensayo {
                normal: normal.clone(),
                base: "https://ejemplo.invalid".to_owned(),
            });
            let infra = Arc::new(infra);
            infra.la_pide(true);
            infra.relevo().si_falla_seguir(seguir);
            let (cuenta, mut cambios) = tokio::sync::mpsc::unbounded_channel();
            infra.relevar_con(Duration::from_millis(400), move |via| {
                let _ = cuenta.send(via);
            });
            let _ =
                tokio::time::timeout(Duration::from_secs(1), infra.encender_privada(|_| {})).await;
            assert!(infra.privada.load(Ordering::Acquire) && infra.cuentas.calladas());
            let salidas = [
                Some(infra.transporte(SourceKind::GitHub, false)),
                infra.transporte_de_obras(),
                infra.transporte_de_nombres(),
                Some(infra.para_una_cuenta(Sitio::Civitai, Duration::from_secs(20), None)),
            ];
            let piden: Vec<_> = salidas
                .into_iter()
                .flatten()
                .enumerate()
                .map(|(i, red)| {
                    tokio::spawn(async move {
                        // Cada una al suyo: un 403 se recuerda, y a la segunda le contestaría el recordado sin salir.
                        let url = format!("https://ejemplo{i}.invalid/");
                        red.get(undaload_sources::net::Request::get(url, Vec::new()))
                            .await
                    })
                })
                .collect();
            assert_eq!(piden.len(), 4);
            let salidas = || normal.pedidas.lock().expect("cerrojo").len();
            let via = tokio::time::timeout(Duration::from_secs(10), cambios.recv()).await;
            let primera = if seguir {
                Via::Avisando
            } else {
                Via::Esperando
            };
            assert_eq!(via, Ok(Some(primera)));
            // Nadie lo ha enseñado todavía: no sale nada, tarde lo que tarde.
            tokio::time::sleep(Duration::from_secs(1)).await;
            assert_eq!(salidas(), 0, "ha salido sin avisar");
            infra.relevo().dicho();
            tokio::time::sleep(Duration::from_secs(1)).await;
            if seguir {
                assert_eq!(
                    cambios.recv().await,
                    Some(Via::Normal),
                    "una vez, para todas"
                );
                for una in piden {
                    let fin = una.await.expect("acaba");
                    assert_eq!(fin.map(|r| r.status).ok(), Some(403), "contesta la normal");
                }
                // Las cuatro, una vez cada una, y nada más.
                let mut fuera = normal.pedidas.lock().expect("cerrojo").clone();
                fuera.sort_unstable();
                let suyas = [0, 1, 2, 3].map(|i| format!("https://ejemplo{i}.invalid/"));
                assert_eq!(fuera, suyas);
            } else {
                assert_eq!(salidas(), 0, "eligió parar y esperar");
                piden.iter().for_each(tokio::task::JoinHandle::abort);
            }
            assert!(infra.cuentas.calladas(), "y sin decir quién pregunta");
            infra.la_pide(false);
            assert_eq!(infra.relevo().via(), Via::Tor);
            let _ = std::fs::remove_dir_all(&carpeta);
        }
    }

    /// Apagada, no hay nada mirando ni nada arrancado, y se sale por donde siempre.
    #[tokio::test]
    async fn sin_la_busqueda_privada_nadie_mira_a_tor() {
        let carpeta = std::env::temp_dir().join(format!("undaload-ni-tor-{}", std::process::id()));
        let infra = InfraRed::con_red_privada(&carpeta);
        assert!(
            infra.para_bajar_por_tor().is_some(),
            "se sabe con qué se saldría"
        );
        assert!(infra.relevando.lock().expect("cerrojo").is_none());
        assert_eq!(
            infra.tor.as_ref().expect("lo hay").estado(),
            EstadoTor::Apagada
        );
        assert!(!carpeta.exists(), "ni ha tocado el disco");
        infra.la_pide(true);
        infra.relevar(|_| {});
        infra.la_pide(false);
        assert!(
            infra.relevando.lock().expect("cerrojo").is_none(),
            "al apagarla se deja"
        );
    }

    fn de_civitai(marcas: &str) -> String {
        format!(
            r#"{{"items":[{{"id":1,"name":"Faro",{marcas}"modelVersions":[{{"name":"v1","downloadUrl":"https://civitai.com/api/download/models/1"}}]}}]}}"#
        )
    }

    /// Lo de adultos de Civitai sale marcado al buscar modelos, o si se pide con sus palabras. Al buscar otra cosa, no.
    #[test]
    fn lo_de_adultos_de_civitai_solo_sale_donde_se_le_pregunta_por_ello() {
        let lee = |marcas: &str, texto: &str, categoria| {
            let leidos = parsear(SourceKind::Civitai, &de_civitai(marcas), texto, categoria)
                .expect("se lee");
            preparar(leidos, texto, &[], categoria, &Filtros::default())
        };
        let modelos = Some(Category::Modelos);
        let suyo = "\"nsfw\":true,\"nsfwLevel\":31,";
        for (marcas, adulta) in [("", false), (suyo, true)] {
            let salen = lee(marcas, "faro", modelos);
            assert_eq!(salen.len(), 1);
            assert_eq!(salen[0].hit.procedencia.adulta, adulta);
            assert_eq!(salen[0].hit.category, Category::Modelos);
        }
        assert!(lee(suyo, "faro", None).is_empty(), "en «Todo» no se mezcla");
        assert_eq!(lee("", "faro", None).len(), 1);
        // Lo buscado tiene que valer también entre lo de adultos.
        assert!(lee(suyo, "faro para niños", modelos).is_empty());
        // Lo de menores, lo de personas reales y lo bloqueado, por ningún camino.
        for marca in [
            "\"minor\":true,",
            "\"poi\":true,",
            "\"nsfwLevel\":32,",
            &format!("\"tags\":[\"{}\"],", vetada_de_muestra()),
        ] {
            for adultos in ["", "\"nsfw\":true,"] {
                for categoria in [None, modelos, Some(Category::Adult)] {
                    for texto in ["faro", "faro porno"] {
                        assert!(lee(&format!("{adultos}{marca}"), texto, categoria).is_empty());
                    }
                }
            }
        }
    }

    /// Lo que lo delata es su título: sigue siendo un modelo, con su marca y con el filtro más estricto.
    #[test]
    fn un_modelo_de_titulo_adulto_sigue_entre_los_modelos() {
        let pone = |titulo: &str, categoria| {
            let r = crate::escenas::resultado(titulo, SourceKind::Civitai, Category::Modelos, 1, 1);
            preparar(vec![r], "faro", &[], categoria, &Filtros::default())
        };
        let r = pone("Faro porno XXX", Some(Category::Modelos)).remove(0);
        assert!(r.hit.procedencia.adulta && r.hit.category == Category::Modelos);
        let r = pone("Faro porno XXX", None).remove(0);
        assert_eq!(r.hit.category, Category::Adult, "en «Todo», aparte");
        assert!(pone(&vetada_de_muestra(), Some(Category::Modelos)).is_empty());
    }

    /// Con la búsqueda privada, la cuenta de Civitai sigue la regla de todo: si Tor falla se avisa y va por la normal, y con
    /// «Parar y esperar» no va. Tor es el de verdad, sin red por la que entrar.
    #[tokio::test(flavor = "multi_thread")]
    async fn en_privado_a_civitai_se_le_pregunta_como_a_los_demas() {
        let normal = Arc::new(Prohibido {
            conecta: true,
            ..Prohibido::default()
        });
        let con_cuenta = |mut infra: InfraRed| {
            infra.ensayo = Some(Ensayo {
                base: String::new(),
                normal: normal.clone(),
            });
            let clave = undaload_sources::cuentas::Clave::nueva("prueba").expect("clave");
            infra.cuentas.poner(Sitio::Civitai, clave);
            infra
        };
        let salidas = || normal.pedidas.lock().expect("cerrojo").len();
        let infra = con_cuenta(InfraRed::nueva());
        // Fuera de privado va por la de siempre, y un «no» suyo se dice que es de su cuenta.
        let dicho = infra.con_cuenta(Sitio::Civitai, "/api/v1/models").await;
        assert!(dicho.expect_err("un 403").contains("Tu cuenta de Civitai"));
        assert_eq!(salidas(), 1);
        for seguir in [true, false] {
            let (infra, carpeta) = con_tor_sin_red(&format!("civitai-{seguir}"));
            let infra = Arc::new(con_cuenta(infra));
            infra.la_pide(true);
            infra.relevo().si_falla_seguir(seguir);
            let (cuenta, mut cambios) = tokio::sync::mpsc::unbounded_channel();
            infra.relevar_con(Duration::from_millis(400), move |via| {
                let _ = cuenta.send(via);
            });
            let _ =
                tokio::time::timeout(Duration::from_secs(1), infra.encender_privada(|_| {})).await;
            let antes = salidas();
            let suya = infra.clone();
            let pide = tokio::spawn(async move {
                suya.con_cuenta(Sitio::Civitai, "/api/v1/models?en=privado")
                    .await
            });
            let via = tokio::time::timeout(Duration::from_secs(10), cambios.recv()).await;
            assert!(matches!(via, Ok(Some(Via::Avisando | Via::Esperando))));
            tokio::time::sleep(Duration::from_millis(500)).await;
            assert_eq!(salidas(), antes, "la clave no sale antes de avisar");
            infra.relevo().dicho();
            if seguir {
                let dicho = tokio::time::timeout(Duration::from_secs(20), pide).await;
                let dicho = dicho.expect("a tiempo").expect("acaba");
                assert!(dicho.expect_err("un 403").contains("Tu cuenta de Civitai"));
                assert_eq!(salidas(), antes + 1, "ya se ha dicho: va por la normal");
            } else {
                tokio::time::sleep(Duration::from_secs(1)).await;
                assert_eq!(salidas(), antes, "eligió parar y esperar");
                pide.abort();
            }
            infra.la_pide(false);
            let _ = std::fs::remove_dir_all(&carpeta);
        }
    }

    /// El camino normal, que no conecta o contesta a todo con un 403, y apunta lo que se le pide.
    #[derive(Default)]
    struct Prohibido {
        pedidas: std::sync::Mutex<Vec<String>>,
        conecta: bool,
    }

    #[async_trait::async_trait]
    impl undaload_sources::net::HttpTransport for Prohibido {
        async fn get(
            &self,
            pregunta: undaload_sources::net::Request,
        ) -> Result<undaload_sources::net::Response, TransportError> {
            let url = pregunta.url;
            self.pedidas.lock().expect("cerrojo").push(url.clone());
            if !self.conecta {
                return Err(TransportError::Connect {
                    url,
                    message: "de mentira".to_owned(),
                });
            }
            Ok(undaload_sources::net::Response {
                status: 403,
                headers: Vec::new(),
                body: b"no".to_vec(),
            })
        }
    }

    /// En privado no contesta lo recordado de antes. El salto que hace la app sola no olvida nada, y apagarla tampoco.
    #[tokio::test(flavor = "multi_thread")]
    async fn al_pedir_en_privado_se_olvida_lo_que_se_pregunto_fuera() {
        let ahora = std::time::Instant::now();
        let hay = |infra: &InfraRed| {
            (
                infra.cache.get("pregunta", ahora).is_some(),
                infra.snapshots.conocido("pregunta").is_some(),
                infra.snapshots.conocido("catalogo").is_some(),
                infra
                    .snapshots
                    .fresh("catalogo", ahora, Duration::from_secs(60))
                    .is_some(),
            )
        };
        let infra = InfraRed::nueva();
        let respuesta = undaload_sources::net::Response {
            status: 200,
            headers: Vec::new(),
            body: b"de fuera".to_vec(),
        };
        let marca = || "marca".to_owned();
        infra.cache.insert("pregunta", respuesta, ahora);
        infra
            .snapshots
            .store_pasajera("pregunta", marca(), b"de fuera".to_vec(), ahora);
        infra
            .snapshots
            .store_at("catalogo", Some(marca()), b"entero".to_vec(), ahora);
        assert_eq!(hay(&infra), (true, true, true, true));
        infra.la_pide(true);
        assert_eq!(hay(&infra), (false, false, false, true));
    }

    #[test]
    fn por_tor_se_espera_mas_a_cada_fuente() {
        let infra = InfraRed::nueva();
        assert_eq!(infra.plazo_de_una_fuente(), PLAZO_BUSQUEDA_FUENTE);
        infra.privada(true);
        assert!(infra.plazo_de_una_fuente() > PLAZO_DISTRIBUCION_PRIVADA);
    }

    #[test]
    fn una_fuente_lenta_corta_la_busqueda_y_se_anota_como_timeout() {
        let infra = InfraRed::nueva();
        let runtime = tokio::runtime::Runtime::new().expect("runtime");
        let descansa = || {
            let ahora = std::time::Instant::now();
            infra.salud.is_open(SourceKind::Zenodo, ahora)
        };
        // A la tercera se la deja descansar.
        for _ in 0..3 {
            assert!(!descansa());
            let error = runtime
                .block_on(con_plazo_de_fuente(
                    SourceKind::Zenodo,
                    &infra,
                    std::time::Duration::from_millis(5),
                    async {
                        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
                        Ok::<(), String>(())
                    },
                ))
                .expect_err("se respeta el tope");
            assert_eq!(error, CAIDA);
        }
        assert!(descansa());
    }

    fn tema_obligatorio(kind: SourceKind) -> bool {
        matches!(
            kind,
            SourceKind::Zenodo
                | SourceKind::DatosGob
                | SourceKind::OpenAlex
                | SourceKind::EuropePmc
                | SourceKind::OpenAire
                | SourceKind::Met
                | SourceKind::PepperCarrot
                | SourceKind::WorldBank
                | SourceKind::AmbientCg
                | SourceKind::PolyHaven
                | SourceKind::HomebrewHub
                | SourceKind::MsxDev
                | SourceKind::Mame
                | SourceKind::Aventuras
                | SourceKind::FossTorrents
                | SourceKind::LinuxTracker
                | SourceKind::Sistemas
                | SourceKind::Kiwix
        )
    }

    fn ajuste(kind: SourceKind) -> &'static str {
        match kind {
            SourceKind::WorldBank => {
                "sinónimos solar/clima; busca también en notas y temas del indicador"
            }
            SourceKind::AmbientCg => "quita palabras de categoría; madera → wood",
            SourceKind::Zenodo => {
                "cada búsqueda se limita a 30 s; HEAD se limita a 10 s; datasets abiertos"
            }

            SourceKind::HomebrewHub => "serpiente → snake; busca por título de juego",
            SourceKind::MsxDev => "consulta el nombre exacto de un juego MSX",
            SourceKind::Mame => "consulta el catálogo oficial autorizado",
            SourceKind::Aventuras => "consulta la lista que va dentro de la app",

            SourceKind::FossTorrents => "consulta el feed por proyecto de juego libre",
            SourceKind::LinuxTracker => "consulta su buscador por distribución Linux",
            SourceKind::Sistemas => "HEAD con cliente del servidor de la distribución",
            SourceKind::Kiwix => "consulta su catálogo de archivos ZIM",
            SourceKind::WikimediaCommons | SourceKind::Wikisource => {
                "maxlag, Retry-After y ritmo compartido; pausa suave"
            }
            _ => "ritmo y caché compartidos por dominio",
        }
    }

    fn enlace_candidato(lote: &Lote) -> Option<(String, &'static str)> {
        lote.resultados.iter().find_map(|resultado| {
            let hit = &resultado.hit;
            [
                ("descarga directa", hit.descarga_directa.as_deref()),
                ("torrent", hit.torrent_url.as_deref()),
                ("ficha", hit.source_url.as_deref()),
            ]
            .into_iter()
            .find_map(|(tipo, url)| {
                url.filter(|url| url.starts_with("https://"))
                    .map(|url| (url.to_owned(), tipo))
            })
        })
    }

    fn cliente_para_enlace(
        kind: SourceKind,
        url: &str,
        infra: &InfraRed,
    ) -> Option<undaload_sources::net::SourceClient> {
        if let Some(cliente) = infra.cliente(kind) {
            return Some(cliente);
        }
        let url = reqwest::Url::parse(url).ok()?;
        if url.scheme() != "https" {
            return None;
        }
        if kind != SourceKind::Sistemas {
            // Los catálogos locales no tienen una API de búsqueda. El host
            // del enlace se sigue validando como público por head_publico; este origen solo evita
            // que una dirección devuelta se trate como base local de confianza.
            return Some(infra.cliente_en(kind, vec!["https://example.org".to_owned()]));
        }
        let host = url.host_str()?.to_owned();
        if let Some(distribucion) = sistemas::DISTRIBUCIONES.iter().find(|distribucion| {
            reqwest::Url::parse(distribucion.base)
                .ok()
                .and_then(|base| base.host_str().map(str::to_owned))
                .is_some_and(|base| base.eq_ignore_ascii_case(&host))
        }) {
            return Some(infra.cliente_de_distribucion(distribucion));
        }
        Some(infra.cliente_en(kind, vec!["https://example.org".to_owned()]))
    }

    fn es_requiere_persona(error: &str) -> bool {
        error == COMPROBACION
            || error.to_ascii_lowercase().contains("captcha")
            || error.to_ascii_lowercase().contains("cloudflare")
            || error.to_ascii_lowercase().contains("abrir su web")
            || error.to_ascii_lowercase().contains("cuenta")
    }

    fn texto_pausa(espera: Option<std::time::Duration>) -> String {
        espera.map_or_else(
            || "vuelve cuando el servicio lo permita".to_owned(),
            |espera| {
                let segundos = espera
                    .as_secs()
                    .saturating_add(u64::from(espera.subsec_nanos() > 0));
                format!("vuelve en {segundos} s")
            },
        )
    }

    /// Como la búsqueda normal, con lo que se amplía aparte.
    async fn consultar_en_vivo(
        kind: SourceKind,
        texto: &str,
        categoria: Category,
        buscar_serie_por_titulo: bool,
        infra: &InfraRed,
    ) -> Result<Lote, String> {
        let lote = consultar_lote(kind, texto, Some(categoria), infra).await;
        let _ = buscar_serie_por_titulo;
        lote
    }

    /// Matriz bajo demanda; se mantiene fuera de `cargo test` porque sale a la red pública.
    #[test]
    #[ignore = "usa la red pública; ejecutar scripts/fuentes.sh"]
    fn todas_las_fuentes_en_tres_busquedas_reales() {
        let runtime = tokio::runtime::Runtime::new().expect("runtime");
        runtime.block_on(async {
            let infra = InfraRed::nueva();
            let mut fallan = Vec::new();
            let solo = std::env::var("UNDALOAD_FUENTE").ok();
            if let Some(nombre) = solo.as_deref() {
                assert!(
                    FUENTES
                        .iter()
                        .chain(NO_DISPONIBLES.iter().map(|(kind, _)| kind))
                        .any(|kind| kind.label().eq_ignore_ascii_case(nombre)),
                    "fuente desconocida: {nombre}"
                );
            }
            println!("| Fuente | ES | EN | Tema | Tiempo | Resultado comprobado | Cambio |");
            println!("|---|---|---|---|---:|---|---|");
            for kind in FUENTES.into_iter().filter(|kind| {
                solo.as_deref()
                    .is_none_or(|nombre| kind.label().eq_ignore_ascii_case(nombre))
            }) {
                if kind == SourceKind::Civitai {
                    println!(
                        "| {} | abrir su web | abrir su web | abrir su web | 0.0 s | requiere cuenta; no consultado | se conserva; sin usar credenciales |",
                        kind.label()
                    );
                    continue;
                }
                let inicio = std::time::Instant::now();
                let mut filas = Vec::new();
                let mut enlaces = None;
                let mut hay_enlace_p2p = false;
                let mut requiere_persona = false;
                let mut pausa: Option<Option<std::time::Duration>> = None;
                for consulta in consultas(kind) {
                    if requiere_persona {
                        filas.push(format!(
                            "{} «{}»: abrir su web",
                            consulta.idioma, consulta.texto
                        ));
                        continue;
                    }
                    if let Some(espera) = pausa {
                        filas.push(format!(
                            "{} «{}»: pausa; {} (no se vuelve a preguntar)",
                            consulta.idioma,
                            consulta.texto,
                            texto_pausa(espera)
                        ));
                        continue;
                    }
                    let inicio_consulta = std::time::Instant::now();
                    match consultar_en_vivo(
                        kind,
                        consulta.texto,
                        consulta.categoria,
                        consulta.idioma == "tema",
                        &infra,
                    )
                        .await
                    {
                        Ok(lote) => {
                            if enlaces.is_none() {
                                enlaces = enlace_candidato(&lote);
                            }
                            hay_enlace_p2p |= lote.resultados.iter().any(|resultado| {
                                resultado.hit.infohash.is_some()
                                    || resultado.hit.magnet.is_some()
                                    || resultado.hit.torrent_url.is_some()
                            });
                            let muestra = muestra_matriz(kind, &lote.resultados);
                            if consulta.idioma == "tema"
                                && tema_obligatorio(kind)
                                && lote.resultados.is_empty()
                            {
                                fallan.push(format!(
                                    "{} (tema «{}» sin resultados)",
                                    kind.label(),
                                    consulta.texto
                                ));
                            }
                            filas.push(format!(
                                "{} «{}»: {} resultados{} ({:.1} s)",
                                consulta.idioma,
                                consulta.texto,
                                lote.resultados.len(),
                                muestra,
                                inicio_consulta.elapsed().as_secs_f64()
                            ));
                        }
                        Err(error) if es_requiere_persona(&error) => {
                            requiere_persona = true;
                            filas.push(format!(
                                "{} «{}»: abrir su web",
                                consulta.idioma, consulta.texto
                            ));
                        }
                        Err(error) if error.starts_with(SATURADA) => {
                            let espera = espera_pasajera(&error);
                            pausa = Some(espera);
                            fallan.push(format!(
                                "{} (pausa solicitada: {})",
                                kind.label(),
                                texto_pausa(espera)
                            ));
                            filas.push(format!(
                                "{} «{}»: pausa; {} ({:.1} s)",
                                consulta.idioma,
                                consulta.texto,
                                texto_pausa(espera),
                                inicio_consulta.elapsed().as_secs_f64()
                            ));
                        }
                        Err(error) => {
                            filas.push(format!(
                                "{} «{}»: {} ({:.1} s)",
                                consulta.idioma,
                                consulta.texto,
                                limpio(&error),
                                inicio_consulta.elapsed().as_secs_f64()
                            ));
                            fallan.push(format!("{} ({})", kind.label(), consulta.idioma));
                        }
                    }
                }
                let comprobacion = if !requiere_persona
                    && pausa.is_none()
                    && let Some((url, tipo)) = enlaces
                {
                    let Some(cliente) = cliente_para_enlace(kind, &url, &infra) else {
                        println!(
                            "| {} | {} | {} | {} | {:.1} s | HEAD no aplicable para {} | {} |",
                            kind.label(),
                            limpia_celda(&filas[0]),
                            limpia_celda(&filas[1]),
                            limpia_celda(&filas[2]),
                            inicio.elapsed().as_secs_f64(),
                            tipo,
                            ajuste(kind)
                        );
                        continue;
                    };
                    let inicio_head = std::time::Instant::now();
                    match tokio::time::timeout(
                        std::time::Duration::from_secs(10),
                        cliente.head_publico(&url),
                    )
                    .await
                    {
                        Err(_) => {
                            fallan.push(format!("{} (HEAD agotó 10 s)", kind.label()));
                            format!("HEAD: sin respuesta en 10 s ({tipo})")
                        }
                        Ok(Ok(response)) if matches!(response.status, 401 | 403) => {
                            format!("HEAD: abrir su web ({tipo}; {:.1} s)", inicio_head.elapsed().as_secs_f64())
                        }
                        Ok(Ok(response)) if (200..400).contains(&response.status) => {
                            format!("HEAD {}: sí ({tipo}; {:.1} s)", response.status, inicio_head.elapsed().as_secs_f64())
                        }
                        Ok(Ok(response)) if matches!(response.status, 405 | 501) => {
                            format!("HEAD {}: no admite HEAD ({tipo}; {:.1} s)", response.status, inicio_head.elapsed().as_secs_f64())
                        }
                        Ok(Ok(response)) => {
                            fallan.push(format!("{} (HEAD {})", kind.label(), response.status));
                            format!("HEAD {}: no ({tipo}; {:.1} s)", response.status, inicio_head.elapsed().as_secs_f64())
                        }
                        Ok(Err(undaload_sources::net::SourceError::Challenge
                        | undaload_sources::net::SourceError::Blocked { .. }
                        | undaload_sources::net::SourceError::Http {
                            status: 401 | 403,
                        })) =>
                        {
                            format!("HEAD: abrir su web ({tipo}; {:.1} s)", inicio_head.elapsed().as_secs_f64())
                        }
                        Ok(Err(undaload_sources::net::SourceError::Http { status: 405 | 501 })) => {
                            format!("HEAD: el sitio no admite HEAD ({tipo}; {:.1} s)", inicio_head.elapsed().as_secs_f64())
                        }
                        Ok(Err(undaload_sources::net::SourceError::RateLimited { retry_after })) => {
                            fallan.push(format!(
                                "{} (HEAD pidió una pausa: {})",
                                kind.label(),
                                texto_pausa(retry_after)
                            ));
                            format!("HEAD: pausa; {} ({tipo}; {:.1} s)", texto_pausa(retry_after), inicio_head.elapsed().as_secs_f64())
                        }
                        Ok(Err(error)) => {
                            fallan.push(format!("{} (HEAD)", kind.label()));
                            format!("HEAD: {} ({tipo}; {:.1} s)", limpio(&error.message()), inicio_head.elapsed().as_secs_f64())
                        }
                    }
                } else if requiere_persona {
                    "abrir su web".to_owned()
                } else if let Some(espera) = pausa {
                    format!("pausa; {}", texto_pausa(espera))
                } else if hay_enlace_p2p {
                    "enlace P2P válido; HEAD no aplica".to_owned()
                } else {
                    "sin URL HTTPS para HEAD".to_owned()
                };
                let cambios = if infra.salud.is_open(kind, std::time::Instant::now()) {
                    format!("pausada automáticamente tras fallos; {}", ajuste(kind))
                } else {
                    ajuste(kind).to_owned()
                };
                println!(
                    "| {} | {} | {} | {} | {:.1} s | {} | {} |",
                    kind.label(),
                    limpia_celda(&filas[0]),
                    limpia_celda(&filas[1]),
                    limpia_celda(&filas[2]),
                    inicio.elapsed().as_secs_f64(),
                    limpia_celda(&comprobacion),
                    cambios
                );
            }
            for (kind, motivo) in NO_DISPONIBLES.iter().filter(|(kind, _)| {
                solo.as_deref()
                    .is_none_or(|nombre| kind.label().eq_ignore_ascii_case(nombre))
            }) {
                println!(
                    "| {} | abrir su web | abrir su web | abrir su web | — | no consultado: {} | se conserva; acceso restringido o clave pendiente |",
                    kind.label(),
                    limpia_celda(motivo)
                );
            }
            println!("\nFuentes con fallo: {}", fallan.join(", "));
            assert!(
                fallan.is_empty(),
                "fuentes que requieren corrección: {fallan:#?}"
            );
        });
    }

    fn limpio(texto: &str) -> String {
        texto.replace(['\n', '\r'], " ")
    }

    fn muestra_matriz(kind: SourceKind, resultados: &[Resultado]) -> String {
        let _ = kind;
        let titulos = resultados
            .iter()
            .take(2)
            .map(|resultado| limpio(&resultado.hit.title))
            .collect::<Vec<_>>()
            .join(", ");
        if titulos.is_empty() {
            String::new()
        } else {
            format!("; {titulos}")
        }
    }

    fn limpia_celda(texto: &str) -> String {
        limpio(texto).replace('|', "/")
    }

    #[test]
    fn una_pausa_con_retry_after_sigue_siendo_pasajera_y_conserva_el_tiempo() {
        let mensaje = format!("{SATURADA}; vuelve en 7 s");
        assert!(es_pasajero(&mensaje));
        assert_eq!(espera_pasajera(&mensaje), Some(Duration::from_secs(7)));
        assert!(!es_pasajero("La fuente cambió de formato"));
        assert!(pide_esperar(&mensaje) && !pide_esperar(CAIDA));
    }

    /// Con el disco lleno no se puede apuntar nada, y el catálogo de la otra semana sigue sirviendo. No sale a la red.
    #[tokio::test]
    async fn sin_poder_escribir_se_busca_en_el_catalogo_de_gutenberg_que_hubiera() {
        use std::os::unix::fs::PermissionsExt as _;
        let base = std::env::temp_dir().join(format!("undaload-gutenberg-{}", std::process::id()));
        let suya = base.join(SourceKind::Gutenberg.id());
        std::fs::create_dir_all(&suya).expect("carpeta");
        let catalogo = suya.join("catalogo");
        let quijote = "2000\t1999-12-01\tes\tDon Quijote\tMiguel de Cervantes Saavedra\n";
        std::fs::write(&catalogo, quijote).expect("catálogo");
        let hace_mucho = std::time::SystemTime::now() - 2 * VIDA_DEL_CATALOGO_DE_GUTENBERG;
        std::fs::File::options()
            .write(true)
            .open(&catalogo)
            .and_then(|a| a.set_modified(hace_mucho))
            .expect("fecha");
        let permiso = |modo| {
            let modo = std::fs::Permissions::from_mode(modo);
            std::fs::set_permissions(&suya, modo).expect("permisos");
        };
        permiso(0o500);
        let mut infra = InfraRed::nueva();
        infra.catalogos = Some(base.clone());
        let ruta = "/catalogo?q=quijote&idioma=es";
        let hay = infra.en_gutenberg(ruta).await;
        permiso(0o700);
        assert!(hay.is_ok_and(|h| h.contains("Don Quijote")));
        // Sin ninguno, se dice por qué.
        std::fs::remove_file(&catalogo).expect("quitarlo");
        permiso(0o500);
        let hay = infra.en_gutenberg(ruta).await;
        permiso(0o700);
        assert!(hay.is_err());
        let _ = std::fs::remove_dir_all(&base);
    }
}
