//! Cliente por fuente: el pipeline completo de anti-bloqueo (capas 1-8) sobre un transporte.
//!
//! `SourceClient::get` recorre: caché TTL → pacer → singleflight → cadena de hosts → DoH
//! fallback → envío con UA/`If-None-Match` → 304 de snapshot → detección de challenge
//! (la fuente se da por bloqueada) → abort 503 ddos-guard/CF → retries con jitter y
//! `Retry-After` → caché de exitosas + salud.

use std::fmt;
use std::net::SocketAddr;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use async_trait::async_trait;
use reqwest::header::{HeaderMap, HeaderName, HeaderValue};
use reqwest::{Client, ClientBuilder, Proxy};

use super::bloqueo::{self, Dns};
use super::cache::Cache;
use super::doh::DohResolver;
use super::pace::{Pacer, PacerConfig, Singleflight};
use super::policy::{
    Jitter, RetryPolicy, aborts_on_503, backoff, espera_pedida, is_retryable_status, pide_calma,
};
use super::por_turno::espera_en_el_cuerpo;
use super::snapshot::SnapshotStore;
use super::transport::{
    HttpTransport, MAX_RESPONSE_BYTES, Method, Request, Response, TransportError,
};
use crate::health::{HealthBoard, SourceStatus};
use crate::source::SourceKind;

/// Máximo de redirecciones seguidas al descargar un archivo `.torrent`.
const MAX_REDIRECTS: usize = 10;

/// Resultado de descargar una URL de torrent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Obtenido {
    /// Contenido binario bencode de un archivo `.torrent` válido (`d…4:info…e`).
    Torrent(Vec<u8>),
    /// Redirección hacia un enlace `magnet:`.
    Magnet(String),
}

/// Dónde acaba una dirección tras seguir sus redirecciones.
enum Seguida {
    /// Respuesta final, sin error HTTP.
    Respuesta { url: String, response: Response },
    /// Una redirección apunta a un magnet.
    Magnet(String),
}

/// Lo que no se busca no se le pregunta a ninguna.
fn no_vetada(url: &str, cuerpo: Option<&str>) -> Result<(), SourceError> {
    if crate::veto::peticion_vetada(url, cuerpo) {
        return Err(SourceError::Transport(TransportError::Other(
            crate::veto::NO.to_owned(),
        )));
    }
    Ok(())
}

/// Lo que lleva de más una petición de las que siguen redirecciones.
#[derive(Clone, Copy, Default)]
struct Ademas<'a> {
    rango: Option<(u64, u64)>,
    cuerpo: Option<&'a str>,
    /// El cuerpo es JSON, y no los campos de un formulario.
    en_json: bool,
    propias: Option<&'a Propias>,
    /// El servidor de la casa de la persona al que se pregunta, y ninguno más: ni otro, ni otro puerto.
    casa: Option<&'a str>,
    /// Si la mandan a su misma dirección sin cifrar, se va a la cifrada en vez de dejarlo.
    sube: bool,
    /// Se apaga si por el camino la mandan a otra web sin decir que es para siempre.
    para_siempre: Option<&'a AtomicBool>,
}

/// Lo que le dice a un servidor quién es la persona. No va a ningún otro, tampoco si él lo pide.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Propias {
    /// A quién: esquema, servidor y puerto.
    pub origenes: Vec<String>,
    pub cabeceras: Vec<(String, String)>,
    /// Una clave de las que van en la dirección.
    pub parametro: Option<(String, String)>,
}

impl fmt::Debug for Propias {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Propias")
            .field("origenes", &self.origenes)
            .finish_non_exhaustive()
    }
}

impl Propias {
    /// ¿Es para él?
    fn son_de(&self, url: &str) -> bool {
        reqwest::Url::parse(url)
            .is_ok_and(|u| self.origenes.contains(&u.origin().ascii_serialization()))
    }

    /// La dirección que se pide de verdad: no se enseña ni se guarda.
    fn con_clave(&self, url: &str) -> String {
        let Some((nombre, valor)) = &self.parametro else {
            return url.to_owned();
        };
        reqwest::Url::parse(url).map_or_else(
            |_| url.to_owned(),
            |mut u| {
                u.query_pairs_mut().append_pair(nombre, valor);
                u.into()
            },
        )
    }

    /// Lo que no puede ver otro servidor. De las galletas, las largas: «lang=es» no dice quién es nadie.
    fn claves(&self) -> impl Iterator<Item = &str> {
        let en_cabeceras = self.cabeceras.iter().flat_map(|(nombre, v)| {
            let galletas = nombre.eq_ignore_ascii_case("cookie");
            v.split(if galletas { ';' } else { ' ' })
                .map(move |t| match t.split_once('=') {
                    Some((_, valor)) if galletas => valor.trim(),
                    _ => t.trim(),
                })
                .filter(|t| t.len() >= LARGA)
        });
        let suya = self.parametro.iter().map(|(_, v)| v.as_str());
        suya.chain(en_cabeceras).filter(|c| !c.is_empty())
    }

    /// La dirección a la que manda ese servidor, sin la clave si la ha puesto él. Nada si se la quiere dar a otro.
    fn sin_clave(&self, url: &str) -> Option<String> {
        if !self.son_de(url) {
            let la_da = self.claves().any(|c| lleva_la_clave(url, c));
            return (!la_da).then(|| url.to_owned());
        }
        let Some((nombre, valor)) = &self.parametro else {
            return Some(url.to_owned());
        };
        let Ok(mut u) = reqwest::Url::parse(url) else {
            return Some(url.to_owned());
        };
        let pares: Vec<(String, String)> = u.query_pairs().into_owned().collect();
        if pares.iter().all(|(n, v)| n != nombre || v != valor) {
            return Some(url.to_owned());
        }
        let quedan: Vec<_> = pares
            .into_iter()
            .filter(|(n, v)| n != nombre || v != valor)
            .collect();
        if quedan.is_empty() {
            u.set_query(None);
        } else {
            u.query_pairs_mut().clear().extend_pairs(&quedan);
        }
        Some(u.into())
    }

    /// Ese texto sin nada de lo guardado, se llame como se llame.
    fn tapar(&self, texto: &str) -> String {
        let clave = self.parametro.iter().map(|(_, v)| v.as_str());
        // «Basic dXN1…» y «sid=…; otra=…»: también por trozos.
        let trozos = self
            .cabeceras
            .iter()
            .flat_map(|(_, v)| v.split([' ', ';']).chain([v.as_str()]))
            .flat_map(|t| [t, t.split_once('=').map_or("", |(_, v)| v)])
            .filter(|t| t.chars().count() >= CORTA);
        let mut todos: Vec<String> = clave
            .chain(trozos)
            .filter(|t| !t.is_empty())
            .flat_map(como_se_escribe)
            .collect();
        todos.sort_by_key(|t| std::cmp::Reverse(t.len()));
        todos
            .iter()
            .fold(texto.to_owned(), |t, suyo| t.replace(&**suyo, "***"))
    }

    fn tapar_en(&self, error: SourceError) -> SourceError {
        use TransportError as T;
        match error {
            SourceError::Transport(e) => SourceError::Transport(match e {
                T::Connect { url, message } => T::Connect {
                    url: self.tapar(&url),
                    message: self.tapar(&message),
                },
                T::Timeout { url } => T::Timeout {
                    url: self.tapar(&url),
                },
                T::ResponseTooLarge { url, limit } => T::ResponseTooLarge {
                    url: self.tapar(&url),
                    limit,
                },
                T::SinTor(m) => T::SinTor(self.tapar(&m)),
                T::Other(m) => T::Other(self.tapar(&m)),
                dicho @ (T::SinSalida(_) | T::Espera(_)) => dicho,
            }),
            SourceError::Parse(m) => SourceError::Parse(self.tapar(&m)),
            SourceError::InvalidTorrent(m) => SourceError::InvalidTorrent(self.tapar(&m)),
            otro => otro,
        }
    }
}

/// Con menos letras, algo guardado puede ser una palabra cualquiera.
const CORTA: usize = 5;

/// Desde aquí, algo de una cabecera puede ser una sesión.
const LARGA: usize = 16;

/// ¿Va esa clave en la dirección, en el sitio que sea y escapada las veces que sea? Una corta puede salir por casualidad en
/// medio de una palabra: esa cuenta si va suelta.
fn lleva_la_clave(url: &str, clave: &str) -> bool {
    // El servidor va siempre en minúsculas, y en la consulta un espacio puede ser un «+».
    let llano = |t: &str| t.to_lowercase().replace('+', " ");
    let (clave, corta) = (llano(clave), clave.chars().count() < CORTA);
    let suelta = |t: &str, desde: usize| {
        let pega = |c: Option<char>| c.is_some_and(char::is_alphanumeric);
        !pega(t[..desde].chars().next_back()) && !pega(t[desde + clave.len()..].chars().next())
    };
    let mut texto = url.to_owned();
    loop {
        let t = llano(&texto);
        if t.match_indices(&*clave)
            .any(|(i, _)| !corta || suelta(&t, i))
        {
            return true;
        }
        let dentro = crate::magnet::sin_porcentajes(&texto);
        let dentro = String::from_utf8_lossy(&dentro).into_owned();
        // Cada vez es más corto: acaba.
        if dentro.len() >= texto.len() {
            return false;
        }
        texto = dentro;
    }
}

/// Tal cual, y como va dentro de una dirección.
fn como_se_escribe(valor: &str) -> Vec<String> {
    let mut formas = vec![valor.to_owned()];
    if let Ok(mut u) = reqwest::Url::parse("https://a.invalid/") {
        u.query_pairs_mut().append_pair("v", valor);
        let en_la_consulta = u.query().unwrap_or_default().trim_start_matches("v=");
        formas.push(en_la_consulta.replace('+', "%20"));
        formas.push(en_la_consulta.to_owned());
    }
    formas.dedup();
    formas
}

/// Error de una consulta a una fuente.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SourceError {
    /// Falló el transporte (conexión, timeout u otro).
    Transport(TransportError),
    /// No se ha llegado a ella, y el DNS de la conexión la manda a una página de bloqueo.
    BloqueadaAqui,
    /// 503 de ddos-guard/cloudflare: aborta sin retry.
    Blocked {
        /// Status recibido.
        status: u16,
        /// Header `server` que gatilló el abort.
        server: String,
    },
    /// La fuente pidió pausa o MediaWiki avisó de maxlag; se agotó el plazo de reintentos.
    RateLimited {
        /// `Retry-After` en segundos, si venía.
        retry_after: Option<Duration>,
    },
    /// La fuente pide a una persona que demuestre serlo.
    Challenge,
    /// Status no reintentable agotado (lo decide el adaptador; reserved para 5xx agotado).
    Http {
        /// Status recibido.
        status: u16,
    },
    /// Parseo del body (mensaje del adaptador).
    Parse(String),
    /// Breaker abierto (cooldown en curso).
    Broken,
    /// Descarga de `.torrent` rechazada (esquema inválido, redirección bloqueada o no es bencode).
    InvalidTorrent(String),
}

impl SourceError {
    /// Lo que se puede enseñar; lo técnico va al diario.
    pub fn message(&self) -> String {
        match self {
            Self::Transport(TransportError::SinSalida(motivo)) => (*motivo).to_owned(),
            Self::Transport(error) => {
                undaload_sistema::diario::anotar("fuentes", error);
                "no se pudo conectar".to_owned()
            }
            Self::BloqueadaAqui => "bloqueada en tu conexión".to_owned(),
            Self::Blocked { .. } => "su servidor no deja pasar ahora".to_owned(),
            Self::RateLimited { .. } => "demasiadas consultas seguidas".to_owned(),
            Self::Challenge => "la fuente pide una comprobación".to_owned(),
            Self::Http { status } => format!("respondió con un error {status} varias veces"),
            Self::Parse(detalle) => {
                undaload_sistema::diario::anotar("fuentes", detalle);
                "su respuesta no se entiende".to_owned()
            }
            Self::Broken => "en pausa tras varios fallos".to_owned(),
            Self::InvalidTorrent(detalle) => {
                undaload_sistema::diario::anotar("fuentes", detalle);
                if detalle.starts_with(BLOQUEADA) {
                    "su dirección apunta a tu propia red y se ha bloqueado".to_owned()
                } else {
                    "lo que ha enviado no es un archivo .torrent".to_owned()
                }
            }
        }
    }
}

/// Arranque del detalle de una dirección que apunta a la red de casa: se cuenta de otra manera.
const BLOQUEADA: &str = "redirección o URL bloqueada a red local/loopback";

/// Config de construcción de un [`SourceClient`].
#[derive(Clone)]
pub struct SourceClientConfig {
    /// Fuente.
    pub kind: SourceKind,
    /// Transporte HTTP.
    pub transport: Arc<dyn HttpTransport>,
    /// Cadena de hosts base (URL base de cada intento).
    pub chain: Vec<String>,
    /// User-Agent de la fuente (capa 2 de identidad).
    pub ua: String,
    /// Política de retries por clase.
    pub policy: RetryPolicy,
    /// Config del pacer (conc. 2, intervalo 1 s por defecto).
    pub pacer: PacerConfig,
    /// Caché TTL compartida (sólo exitosas).
    pub cache: Arc<Cache>,
    /// Singleflight compartido (un término, una vez).
    pub singleflight: Arc<Singleflight>,
    /// Tablero de salud compartido.
    pub health: Arc<HealthBoard>,
    /// Resolver DoH (fallback de DNS local).
    pub doh: DohResolver,
    /// Store de snapshots ETag/304.
    pub snapshots: Arc<SnapshotStore>,
    /// Semilla del jitter de backoff (tiempo por defecto).
    pub jitter_seed: u64,
}

/// Cliente de una fuente: cachea, pacea, deduplica, reintenta y mide salud.
pub struct SourceClient {
    kind: SourceKind,
    transport: Arc<dyn HttpTransport>,
    chain: Vec<String>,
    ua: String,
    policy: RetryPolicy,
    pacer: Pacer,
    cache: Arc<Cache>,
    singleflight: Arc<Singleflight>,
    health: Arc<HealthBoard>,
    doh: DohResolver,
    snapshots: Arc<SnapshotStore>,
    jitter: Mutex<Jitter>,
    max_response_bytes: usize,
    snapshot_ttl: Option<Duration>,
    /// Lo que conteste se queda en la memoria, por si se repite la pregunta.
    guarda: bool,
}

impl SourceClient {
    /// Cliente desde su config (límite de respuesta por defecto: 16 MiB).
    /// Para feeds completos (`Academic Torrents`), reutiliza el snapshot en local
    /// durante 30 minutos y valida con `ETag`/`If-None-Match` al expirar.
    pub fn new(config: SourceClientConfig) -> Self {
        let snapshot_ttl = crate::adaptadores::ttl_feed(config.kind);
        Self {
            kind: config.kind,
            transport: config.transport,
            chain: config.chain,
            ua: config.ua,
            policy: config.policy,
            pacer: Pacer::with_config(config.pacer),
            cache: config.cache,
            singleflight: config.singleflight,
            health: config.health,
            doh: config.doh,
            snapshots: config.snapshots,
            jitter: Mutex::new(Jitter::new(config.jitter_seed)),
            max_response_bytes: MAX_RESPONSE_BYTES,
            snapshot_ttl,
            guarda: true,
        }
    }

    /// Nada de lo que conteste se queda en la memoria: quien lo pide lo lleva al disco.
    #[must_use]
    pub fn sin_guardar(mut self) -> Self {
        self.guarda = false;
        self
    }

    /// Ajusta el límite máximo de respuesta (en bytes ya descomprimidos) para esta fuente.
    pub fn with_max_response_bytes(mut self, max_bytes: usize) -> Self {
        self.max_response_bytes = max_bytes;
        self
    }

    /// Con qué nombre se guarda la respuesta a una consulta: la misma para todas las fuentes que la hacen.
    pub fn clave(&self, metodo: Method, url: &str, cuerpo: Option<&str>) -> String {
        let target = self
            .chain
            .first()
            .and_then(|base| rewrite(url, base))
            .unwrap_or_else(|| url.to_owned());
        let clave = format!("{metodo:?}|{}|{target}", self.max_response_bytes);
        match cuerpo {
            Some(cuerpo) => format!("{clave}|{cuerpo}"),
            None => clave,
        }
    }

    /// Consulta `url` por el pipeline completo (cache → snapshot TTL → pacer → cadena de hosts → singleflight).
    pub async fn get(&self, url: &str) -> Result<Response, SourceError> {
        self.pedir(url, None, Method::Get).await
    }

    /// Como [`Self::get`], mandando un JSON con `POST`: lo que se envía forma parte de la consulta.
    pub async fn post(&self, url: &str, cuerpo: &str) -> Result<Response, SourceError> {
        self.pedir(url, Some(cuerpo), Method::Post).await
    }

    async fn pedir(
        &self,
        url: &str,
        cuerpo: Option<&str>,
        metodo: Method,
    ) -> Result<Response, SourceError> {
        no_vetada(url, cuerpo)?;
        let key = self.clave(metodo, url, cuerpo);
        let now = Instant::now();
        let guardado = self.guarda && !super::de_verdad::sin_copias(self.kind);
        if guardado && let Some(hit) = self.cache.get(&key, now) {
            self.health.record_success(self.kind);
            return Ok(hit);
        }
        if guardado
            && let Some(ttl) = self.snapshot_ttl
            && let Some(body) = self.snapshots.fresh(&key, now, ttl)
        {
            self.health.record_success(self.kind);
            return Ok(Response {
                status: 200,
                headers: vec![],
                body,
            });
        }
        if self.health.is_open(self.kind, now) {
            return Err(if self.health.bloqueada(self.kind) {
                SourceError::BloqueadaAqui
            } else {
                SourceError::Broken
            });
        }
        let _permit = self.pacer.acquire().await;
        let respuesta = self.attempt_chain(url, cuerpo, metodo).await;
        // Con el proxy o con Tor caídos no contesta ninguna: no es para dejar a esta en pausa.
        if let Err(SourceError::Transport(error)) = &respuesta
            && !matches!(
                error,
                TransportError::SinSalida(_) | TransportError::SinTor(_)
            )
        {
            let estado = if matches!(error, TransportError::Timeout { .. }) {
                SourceStatus::Timeout
            } else {
                SourceStatus::Failed
            };
            self.health.record_failure(self.kind, estado);
            if self.esta_bloqueada().await {
                self.health.anotar_bloqueo(self.kind);
                return Err(SourceError::BloqueadaAqui);
            }
        }
        respuesta
    }

    /// Ya no se ha podido llegar a ninguna de sus direcciones: ¿es porque la conexión las bloquea?
    async fn esta_bloqueada(&self) -> bool {
        for host in self.chain.iter().filter_map(|base| host_of(base)) {
            if self.transport.lleva_a_un_bloqueo(&host).await {
                return true;
            }
        }
        false
    }

    /// Descarga un archivo `.torrent` (o devuelve el `magnet:` si una redirección apunta a él).
    ///
    /// - Máximo `self.max_response_bytes` (16 MiB por defecto), leído por trozos.
    /// - Solo esquemas `http`/`https`.
    /// - No accede ni sigue redirecciones a direcciones locales/loopback salvo que la base del
    ///   indexador (`chain`) ya sea local.
    /// - Comprueba que el cuerpo descargado sea bencode de torrent (`d…4:info…e`).
    pub async fn descargar_torrent(&self, url: &str) -> Result<Obtenido, SourceError> {
        match self.seguir(url, false, Method::Get).await? {
            Seguida::Magnet(magnet) => Ok(Obtenido::Magnet(magnet)),
            Seguida::Respuesta { url, response } => {
                if !es_bencode_torrent(&response.body) {
                    return Err(SourceError::InvalidTorrent(format!(
                        "el contenido de {} no es un torrent bencode válido",
                        sanitizar_url(&url)
                    )));
                }
                Ok(Obtenido::Torrent(response.body))
            }
        }
    }

    /// Pide una dirección que viene de fuera (la ficha de un resultado): solo `https`, con las
    /// mismas comprobaciones de dirección pública que un `.torrent`. No usa caché ni cuenta para la
    /// salud de la fuente, porque el servidor puede no ser el suyo.
    pub async fn obtener_publico(&self, url: &str) -> Result<Response, SourceError> {
        match self.seguir(url, true, Method::Get).await? {
            Seguida::Magnet(_) => Err(SourceError::InvalidTorrent(
                "redirige a un magnet en vez de contestar".to_owned(),
            )),
            Seguida::Respuesta { response, .. } => {
                if super::challenge::detect_challenge(&response) {
                    return Err(SourceError::Challenge);
                }
                Ok(response)
            }
        }
    }

    /// Como [`Self::obtener_publico`], para una fuente de la persona: dice también adónde se ha llegado y, con `cuerpo`,
    /// envía los campos de un formulario. Lo escrito para un servidor no va a otro.
    pub async fn preguntar_publico(
        &self,
        url: &str,
        cuerpo: Option<&str>,
        propias: Option<&Propias>,
    ) -> Result<(String, Response), SourceError> {
        no_vetada(url, cuerpo)?;
        let metodo = if cuerpo.is_some() {
            Method::Post
        } else {
            Method::Get
        };
        match self
            .seguir_con(
                url,
                true,
                metodo,
                Ademas {
                    cuerpo,
                    propias,
                    sube: true,
                    ..Ademas::default()
                },
            )
            .await?
        {
            Seguida::Magnet(_) => Err(SourceError::InvalidTorrent(
                "redirige a un magnet en vez de contestar".to_owned(),
            )),
            Seguida::Respuesta { url, response } => {
                if super::challenge::detect_challenge(&response) {
                    return Err(SourceError::Challenge);
                }
                Ok((url, response))
            }
        }
    }

    /// Le manda un JSON a un servicio público, sin caché ni cuenta. Solo por `https`.
    pub async fn mandar_json(&self, url: &str, cuerpo: &str) -> Result<Response, SourceError> {
        no_vetada(url, Some(cuerpo))?;
        let ademas = Ademas {
            cuerpo: Some(cuerpo),
            en_json: true,
            ..Ademas::default()
        };
        match self.seguir_con(url, true, Method::Post, ademas).await? {
            Seguida::Magnet(_) => Err(SourceError::InvalidTorrent(
                "redirige a un magnet en vez de contestar".to_owned(),
            )),
            Seguida::Respuesta { response, .. } => Ok(response),
        }
    }

    /// Sigue una dirección para saber si la web se ha mudado: a dónde lleva, qué hay allí y si todo lo que manda a otro
    /// servidor dice que es para siempre. Solo direcciones públicas y cifradas, y sin decir quién es la persona.
    pub async fn seguir_la_mudanza(
        &self,
        url: &str,
    ) -> Result<(String, Response, bool), SourceError> {
        let para_siempre = AtomicBool::new(true);
        let ademas = Ademas {
            sube: true,
            para_siempre: Some(&para_siempre),
            ..Ademas::default()
        };
        match self.seguir_con(url, true, Method::Get, ademas).await? {
            Seguida::Magnet(_) => Err(SourceError::InvalidTorrent(
                "redirige a un magnet en vez de contestar".to_owned(),
            )),
            Seguida::Respuesta { url, response } => Ok((
                url,
                response,
                para_siempre.load(std::sync::atomic::Ordering::Acquire),
            )),
        }
    }

    /// Pregunta a un servidor que la persona ha escrito y que puede estar en su red o en su Mac: `casa` es su esquema, su
    /// nombre y su puerto. De ahí no se sale, y si su nombre lleva a Internet no se le pregunta.
    pub async fn preguntar_en_casa(
        &self,
        metodo: Method,
        url: &str,
        cuerpo: Option<&str>,
        propias: Option<&Propias>,
        casa: &str,
    ) -> Result<(String, Response), SourceError> {
        let ademas = Ademas {
            cuerpo,
            propias,
            casa: Some(casa),
            ..Ademas::default()
        };
        match self.seguir_con(url, false, metodo, ademas).await? {
            Seguida::Magnet(_) => Err(SourceError::InvalidTorrent(
                "redirige a un magnet en vez de contestar".to_owned(),
            )),
            Seguida::Respuesta { url, response } => Ok((url, response)),
        }
    }

    /// Lo mismo en Internet: qué hay en una carpeta de un servidor WebDAV cifrado.
    pub async fn carpeta_publica(
        &self,
        url: &str,
        propias: Option<&Propias>,
    ) -> Result<(String, Response), SourceError> {
        let ademas = Ademas {
            cuerpo: Some(crate::propio::dav::PREGUNTA),
            propias,
            ..Ademas::default()
        };
        match self.seguir_con(url, true, Method::Propfind, ademas).await? {
            Seguida::Magnet(_) => Err(SourceError::InvalidTorrent(
                "redirige a un magnet en vez de contestar".to_owned(),
            )),
            Seguida::Respuesta { url, response } => Ok((url, response)),
        }
    }

    /// Pide un tramo acotado de una dirección pública, sin caché ni cuenta.
    ///
    /// Cada redirección pasa las mismas comprobaciones de HTTPS y dirección pública que
    /// [`Self::obtener_publico`]; el transporte conserva la salida de red de esta fuente.
    pub async fn obtener_publico_con_rango(
        &self,
        url: &str,
        inicio: u64,
        fin: u64,
    ) -> Result<Response, SourceError> {
        let Some(_longitud) = fin
            .checked_sub(inicio)
            .and_then(|n| n.checked_add(1))
            .filter(|n| *n <= self.max_response_bytes as u64)
        else {
            return Err(SourceError::InvalidTorrent(
                "tramo de muestra inválido".to_owned(),
            ));
        };
        match self
            .seguir_con(
                url,
                true,
                Method::Get,
                Ademas {
                    rango: Some((inicio, fin)),
                    ..Ademas::default()
                },
            )
            .await?
        {
            Seguida::Magnet(_) => Err(SourceError::InvalidTorrent(
                "redirige a un magnet en vez de contestar".to_owned(),
            )),
            Seguida::Respuesta { response, .. } => {
                if super::challenge::detect_challenge(&response) {
                    return Err(SourceError::Challenge);
                }
                Ok(response)
            }
        }
    }

    /// Comprueba la respuesta HTTP sin leer el archivo completo, con la misma validación pública
    /// de cada salto que usa [`Self::obtener_publico`].
    pub async fn head_publico(&self, url: &str) -> Result<Response, SourceError> {
        match self.seguir(url, true, Method::Head).await? {
            Seguida::Magnet(_) => Err(SourceError::InvalidTorrent(
                "redirige a un magnet en vez de contestar".to_owned(),
            )),
            Seguida::Respuesta { response, .. } => {
                if super::challenge::detect_challenge(&response) {
                    return Err(SourceError::Challenge);
                }
                Ok(response)
            }
        }
    }

    /// Recorre las redirecciones comprobando cada salto y devuelve la respuesta final.
    async fn seguir(
        &self,
        url: &str,
        solo_https: bool,
        metodo: Method,
    ) -> Result<Seguida, SourceError> {
        self.seguir_con(url, solo_https, metodo, Ademas::default())
            .await
    }

    async fn seguir_con(
        &self,
        url: &str,
        solo_https: bool,
        metodo: Method,
        ademas: Ademas<'_>,
    ) -> Result<Seguida, SourceError> {
        // Un error lleva la dirección que se ha pedido, y en ella puede ir la clave de la persona.
        self.seguir_paso_a_paso(url, solo_https, metodo, ademas)
            .await
            .map_err(|e| match ademas.propias {
                Some(suyas) => suyas.tapar_en(e),
                None => e,
            })
    }

    async fn seguir_paso_a_paso(
        &self,
        url: &str,
        solo_https: bool,
        mut metodo: Method,
        ademas: Ademas<'_>,
    ) -> Result<Seguida, SourceError> {
        let Ademas {
            rango,
            cuerpo,
            en_json,
            propias,
            casa,
            sube,
            para_siempre,
        } = ademas;
        no_vetada(url, None)?;
        let permitir_local = self.base_es_local() || casa.is_some();
        let mut actual = if url.starts_with('/') {
            let base = self.chain.first().ok_or_else(|| {
                SourceError::InvalidTorrent("sin base para resolver ruta de torrent".to_owned())
            })?;
            rewrite(url, base)
                .ok_or_else(|| SourceError::InvalidTorrent("ruta de torrent inválida".to_owned()))?
        } else {
            url.trim().to_owned()
        };

        for salto in 0..=MAX_REDIRECTS {
            if !es_url_http(&actual) || (solo_https && !actual.starts_with("https://")) {
                return Err(SourceError::InvalidTorrent(format!(
                    "esquema no permitido: {}",
                    sanitizar_url(&actual)
                )));
            }
            if let Some(casa) = casa {
                self.sigue_en_casa(&actual, casa).await?;
            }
            if !permitir_local && url_es_local(&actual) {
                return Err(SourceError::InvalidTorrent(format!(
                    "{BLOQUEADA}: {}",
                    sanitizar_url(&actual)
                )));
            }
            if !permitir_local
                && let Ok(parsed) = reqwest::Url::parse(&actual)
                && let Some(host) = parsed.host_str()
            {
                let port = parsed.port_or_known_default().unwrap_or(80);
                let resuelta = self
                    .transport
                    .resolver_y_verificar_publico(host, port)
                    .await
                    .map_err(|e| {
                        let msg = sanitizar_texto_clave(&e.to_string());
                        if msg.contains("local") || msg.contains("privada") {
                            SourceError::InvalidTorrent(format!(
                                "{BLOQUEADA}: {}",
                                sanitizar_url(&actual)
                            ))
                        } else {
                            SourceError::Transport(sanitizar_error_transporte(e))
                        }
                    })?;
                if let Some(addr) = resuelta {
                    // Fija la IP comprobada antes de conectar para impedir DNS rebinding.
                    self.transport.pin(host, &addr.to_string());
                }
            }
            let _permit = self.pacer.acquire().await;
            // Se mira en cada salto: a otro servidor no le llegan.
            let suyas = propias.filter(|p| p.son_de(&actual));
            let pedida = suyas.map_or_else(|| actual.clone(), |p| p.con_clave(&actual));
            let mut request = match metodo {
                Method::Head => {
                    Request::head(&pedida, vec![("User-Agent".to_owned(), self.ua.clone())])
                }
                Method::Get => {
                    let mut headers = vec![("User-Agent".to_owned(), self.ua.clone())];
                    if let Some((inicio, fin)) = rango {
                        headers.push(("Range".to_owned(), format!("bytes={inicio}-{fin}")));
                    } else {
                        // Sin decirlo, hay webs que en su buscador dan un canal que no hace caso de lo buscado.
                        headers.push(("Accept".to_owned(), SE_LEE.to_owned()));
                    }
                    Request::get(&pedida, headers)
                        .with_max_response_bytes(self.max_response_bytes)
                        .sin_cache()
                }
                Method::Propfind => {
                    let mut suya = Request::post(
                        &pedida,
                        cuerpo.unwrap_or_default(),
                        vec![
                            ("User-Agent".to_owned(), self.ua.clone()),
                            (
                                "Content-Type".to_owned(),
                                "application/xml; charset=utf-8".to_owned(),
                            ),
                            ("Depth".to_owned(), "1".to_owned()),
                        ],
                    );
                    suya.metodo = Method::Propfind;
                    suya.with_max_response_bytes(self.max_response_bytes)
                }
                Method::Post => Request::post(
                    &pedida,
                    cuerpo.unwrap_or_default(),
                    vec![
                        ("User-Agent".to_owned(), self.ua.clone()),
                        (
                            "Content-Type".to_owned(),
                            if en_json {
                                "application/json"
                            } else {
                                "application/x-www-form-urlencoded"
                            }
                            .to_owned(),
                        ),
                    ],
                )
                .with_max_response_bytes(self.max_response_bytes),
            };
            if let Some(suyas) = suyas {
                request.headers.extend(suyas.cabeceras.iter().cloned());
            }
            let response = self.transport.get_no_redirect(request).await;
            self.apuntar_si_ha_salido(&response);
            let response = response.map_err(sin_respuesta)?;

            if response.body.len() > self.max_response_bytes {
                return Err(SourceError::Transport(TransportError::ResponseTooLarge {
                    url: sanitizar_url(&actual),
                    limit: self.max_response_bytes,
                }));
            }

            if matches!(response.status, 301 | 302 | 303 | 307 | 308) {
                if salto == MAX_REDIRECTS {
                    return Err(SourceError::InvalidTorrent(
                        "demasiadas redirecciones".to_owned(),
                    ));
                }
                let Some(location) = response.header("location").map(str::trim) else {
                    return Err(SourceError::InvalidTorrent(format!(
                        "el servidor manda a otra dirección sin decir cuál (error {})",
                        response.status
                    )));
                };
                if location.to_ascii_lowercase().starts_with("magnet:") {
                    return Ok(Seguida::Magnet(location.to_owned()));
                }
                let siguiente = resolver_redireccion(&actual, location).ok_or_else(|| {
                    SourceError::InvalidTorrent(format!(
                        "redirección inválida desde {}",
                        sanitizar_url(&actual)
                    ))
                })?;
                // Muchas webs cifradas mandan aún a su dirección de antes. Cifrada es la misma, y sin cifrar no se va.
                let siguiente = match siguiente.strip_prefix("http://") {
                    Some(resto)
                        if sube
                            && host_of(&siguiente) == host_of(&actual)
                            && !siguiente.contains(":80") =>
                    {
                        format!("https://{resto}")
                    }
                    _ => siguiente,
                };
                if sale_de_su_web(url, &siguiente) {
                    return Err(SourceError::InvalidTorrent(FUERA_DE_SU_WEB.to_owned()));
                }
                let siguiente = match propias {
                    Some(suyas) => suyas.sin_clave(&siguiente).ok_or_else(|| {
                        SourceError::InvalidTorrent(
                            "quiere dar la clave de la persona a otro servidor".to_owned(),
                        )
                    })?,
                    None => siguiente,
                };
                if let Some(si) = para_siempre
                    && host_of(&siguiente) != host_of(&actual)
                    && !matches!(response.status, 301 | 308)
                {
                    si.store(false, std::sync::atomic::Ordering::Release);
                }
                if metodo == Method::Post || metodo == Method::Propfind {
                    if metodo == Method::Propfind || matches!(response.status, 307 | 308) {
                        // Pide que se le envíe lo mismo a la otra: solo si es el mismo servidor.
                        if host_de(&actual) != host_de(&siguiente) {
                            return Err(SourceError::InvalidTorrent(
                                "quiere que lo escrito vaya a otro servidor".to_owned(),
                            ));
                        }
                    } else {
                        metodo = Method::Get;
                    }
                }
                actual = siguiente;
                continue;
            }

            if let Some(retry_after) = espera_pedida(&response) {
                self.transport.posponer(&actual, retry_after).await;
                return Err(SourceError::RateLimited {
                    retry_after: Some(retry_after),
                });
            }

            if response.status >= 400 {
                return Err(SourceError::Http {
                    status: response.status,
                });
            }
            return Ok(Seguida::Respuesta {
                url: actual,
                response,
            });
        }

        Err(SourceError::InvalidTorrent(
            "demasiadas redirecciones".to_owned(),
        ))
    }

    /// ¿Es ese servidor, y está de verdad en la red de la persona? Su nombre pudo cambiar de dirección.
    async fn sigue_en_casa(&self, url: &str, casa: &str) -> Result<(), SourceError> {
        let fuera = || SourceError::InvalidTorrent(format!("{BLOQUEADA}: {}", sanitizar_url(url)));
        let u = reqwest::Url::parse(url).map_err(|_| fuera())?;
        if u.origin().ascii_serialization() != casa {
            return Err(fuera());
        }
        let host = u.host_str().unwrap_or_default();
        let pelado = host.trim_start_matches('[').trim_end_matches(']');
        if let Ok(ip) = pelado.parse::<std::net::IpAddr>() {
            return ip_es_local(ip).then_some(()).ok_or_else(fuera);
        }
        let puerto = u.port_or_known_default().unwrap_or(80);
        let suyas = tokio::net::lookup_host((pelado, puerto))
            .await
            .map_err(|e| SourceError::Transport(TransportError::Other(e.to_string())))?;
        let primera = todas_de_casa(suyas).ok_or_else(fuera)?;
        // La comprobada, y no la que diga su nombre dentro de un momento.
        self.transport.pin(host, &primera.to_string());
        Ok(())
    }

    fn base_es_local(&self) -> bool {
        self.chain.iter().any(|base| url_es_local(base))
    }

    /// Envío de una petición (pasa por el singleflight: misma URL = un término, una vez).
    async fn fetch(
        &self,
        url: &str,
        headers: Vec<(String, String)>,
        cuerpo: Option<&str>,
        metodo: Method,
    ) -> Result<Response, TransportError> {
        let mut request =
            Request::get(url, headers).with_max_response_bytes(self.max_response_bytes);
        request.cuerpo = cuerpo.map(str::to_owned);
        request.metodo = metodo;
        request.reintentar_en_cliente = true;
        if !self.guarda {
            request = request.sin_cache();
        }
        let response = self
            .transport
            .get(request)
            .await
            .map_err(sanitizar_error_transporte)?;
        if response.body.len() > self.max_response_bytes {
            return Err(TransportError::ResponseTooLarge {
                url: sanitizar_url(url),
                limit: self.max_response_bytes,
            });
        }
        Ok(response)
    }

    /// Intenta la cadena de hosts (DoH fallback dentro de cada host).
    async fn attempt_chain(
        &self,
        url: &str,
        cuerpo: Option<&str>,
        metodo: Method,
    ) -> Result<Response, SourceError> {
        let mut last = None;
        for base in &self.chain {
            let target = rewrite(url, base).unwrap_or_else(|| url.to_owned());
            match self.attempt(&target, cuerpo, metodo).await {
                Ok(response) => return Ok(response),
                Err(error) => {
                    // Si no se llega al host se prueba el siguiente; si contestó, es su respuesta.
                    if !matches!(error, SourceError::Transport(_)) {
                        return Err(error);
                    }
                    last = Some(error);
                }
            }
        }
        Err(last.unwrap_or_else(|| {
            SourceError::Transport(TransportError::Connect {
                url: url.to_owned(),
                message: "cadena de hosts agotada".to_owned(),
            })
        }))
    }

    /// Sin por dónde salir, o esperando su rato, no se ha llegado a preguntar.
    fn apuntar_si_ha_salido(&self, response: &Result<Response, TransportError>) {
        if !matches!(
            response,
            Err(TransportError::SinSalida(_)
                | TransportError::SinTor(_)
                | TransportError::Espera(_))
        ) {
            super::de_verdad::ha_salido(self.kind);
        }
    }

    /// Intentos de un host: DoH una vez, retries con jitter, challenges y snapshots.
    async fn attempt(
        &self,
        url: &str,
        cuerpo: Option<&str>,
        metodo: Method,
    ) -> Result<Response, SourceError> {
        let mut key = format!("{metodo:?}|{}|{url}", self.max_response_bytes);
        if let Some(cuerpo) = cuerpo {
            key = format!("{key}|{cuerpo}");
        }
        let mut attempt = 0u32;
        let mut pinned = false;
        let fin_reintentos = Instant::now() + self.policy.max;
        loop {
            attempt += 1;
            let mut headers = vec![("User-Agent".to_owned(), self.ua.clone())];
            let sabido = self.guarda.then(|| self.snapshots.conocido(&key)).flatten();
            if let Some((etag, _)) = &sabido {
                headers.push(("If-None-Match".to_owned(), etag.clone()));
            }
            let response = self
                .singleflight
                .shared(&key, || self.fetch(url, headers, cuerpo, metodo))
                .await;
            self.apuntar_si_ha_salido(&response);
            match response {
                // No es que falle: se ha gastado lo que deja preguntar.
                Err(TransportError::Espera(rato)) => {
                    self.health
                        .record_failure(self.kind, SourceStatus::RateLimited);
                    return Err(SourceError::RateLimited {
                        retry_after: Some(rato),
                    });
                }
                Err(error) => {
                    // Fallback DoH una vez por host cuando getaddrinfo falla.
                    if error.is_connect()
                        && !pinned
                        && let Some(host) = host_of(url)
                        && let Some(ip) = self.doh.lookup(self.transport.as_ref(), &host).await
                    {
                        self.transport.pin(&host, &ip);
                        pinned = true;
                        continue;
                    }
                    return Err(SourceError::Transport(error));
                }
                Ok(response) => {
                    // 304 → body cacheado del snapshot (y renueva la ventana TTL).
                    if response.status == 304 {
                        if let Some((_, body)) = sabido {
                            self.snapshots.touch(&key, Instant::now());
                            let ok = Response {
                                status: 200,
                                headers: vec![],
                                body: body.to_vec(),
                            };
                            self.cache.insert(&key, ok.clone(), Instant::now());
                            self.health.record_success(self.kind);
                            return Ok(ok);
                        }
                        return Ok(response);
                    }
                    // Challenge Cloudflare/ddos-guard.
                    if super::challenge::detect_challenge(&response) {
                        self.health
                            .record_failure(self.kind, SourceStatus::Challenged);
                        return Err(SourceError::Challenge);
                    }
                    // 503 de ddos-guard/cloudflare: abort sin retry.
                    if response.status == 503
                        && aborts_on_503(response.header("server").unwrap_or(""))
                    {
                        self.health
                            .record_failure(self.kind, SourceStatus::Challenged);
                        return Err(SourceError::Blocked {
                            status: 503,
                            server: response.header("server").unwrap_or("").to_owned(),
                        });
                    }
                    // MediaWiki comunica `maxlag` dentro de un JSON HTTP 200: no es una búsqueda
                    // vacía y tampoco se guarda en caché como si fuera un resultado.
                    if let Some(retry_after) = espera_en_el_cuerpo(&response) {
                        if attempt < self.policy.attempts
                            && retry_after
                                <= fin_reintentos.saturating_duration_since(Instant::now())
                        {
                            self.health
                                .record_failure(self.kind, SourceStatus::RateLimited);
                            self.transport.posponer(url, retry_after).await;
                            tokio::time::sleep(retry_after).await;
                            continue;
                        }
                        self.transport.posponer(url, retry_after).await;
                        self.health
                            .record_failure(self.kind, SourceStatus::RateLimited);
                        return Err(SourceError::RateLimited {
                            retry_after: Some(retry_after),
                        });
                    }
                    // Statuses reintentables: backoff jitter + Retry-After como suelo.
                    if is_retryable_status(response.status) || pide_calma(&response) {
                        let retry_after = espera_pedida(&response);
                        if attempt < self.policy.attempts {
                            if let Some(espera) = retry_after
                                && espera > fin_reintentos.saturating_duration_since(Instant::now())
                            {
                                self.transport.posponer(url, espera).await;
                                self.health
                                    .record_failure(self.kind, SourceStatus::RateLimited);
                                return Err(SourceError::RateLimited {
                                    retry_after: Some(espera),
                                });
                            }
                            let jitter = self
                                .jitter
                                .lock()
                                .unwrap_or_else(PoisonError::into_inner)
                                .next_unit();
                            let espera = backoff(&self.policy, attempt, jitter)
                                .max(retry_after.unwrap_or(Duration::ZERO));
                            if espera > fin_reintentos.saturating_duration_since(Instant::now()) {
                                if let Some(espera) = retry_after {
                                    self.health
                                        .record_failure(self.kind, SourceStatus::RateLimited);
                                    self.transport.posponer(url, espera).await;
                                    return Err(SourceError::RateLimited {
                                        retry_after: Some(espera),
                                    });
                                }
                                self.health.record_failure(self.kind, SourceStatus::Failed);
                                return Err(SourceError::Http {
                                    status: response.status,
                                });
                            }
                            self.transport.posponer(url, espera).await;
                            tokio::time::sleep(espera).await;
                            continue;
                        }
                        if let Some(espera) = retry_after {
                            self.health
                                .record_failure(self.kind, SourceStatus::RateLimited);
                            self.transport.posponer(url, espera).await;
                            return Err(SourceError::RateLimited {
                                retry_after: Some(espera),
                            });
                        }
                        // Un servidor caído sin `Retry-After` no pide una espera concreta.
                        if response.status != 429 {
                            self.health.record_failure(self.kind, SourceStatus::Failed);
                            return Err(SourceError::Http {
                                status: response.status,
                            });
                        }
                        self.health
                            .record_failure(self.kind, SourceStatus::RateLimited);
                        return Err(SourceError::RateLimited { retry_after: None });
                    }
                    // Éxito o status no reintentable: lo decide el adaptador.
                    self.health.record_success(self.kind);
                    if response.status < 400 && self.guarda {
                        let now = Instant::now();
                        self.cache.insert(&key, response.clone(), now);
                        let etag = response.header("etag").map(str::to_owned);
                        let body = || response.body.clone();
                        if self.snapshot_ttl.is_some() {
                            self.snapshots.store_at(&key, etag, body(), now);
                        } else if let Some(etag) = etag {
                            self.snapshots.store_pasajera(&key, etag, body(), now);
                        }
                    }
                    return Ok(response);
                }
            }
        }
    }
}

/// Comprueba que `url` sea una URL `http://` o `https://` válida con host y sin caracteres de control.
pub fn es_url_http(url: &str) -> bool {
    let url = url.trim();
    if url.is_empty() || url.bytes().any(|b| b <= b' ' || b == 0x7f) {
        return false;
    }
    let Ok(parsed) = reqwest::Url::parse(url) else {
        return false;
    };
    matches!(parsed.scheme(), "http" | "https") && parsed.host_str().is_some()
}

/// Oculta en una URL lo que por su nombre es una clave, para errores y logs.
pub(crate) fn sanitizar_url(url: &str) -> String {
    let Some((antes_q, resto)) = url.split_once('?') else {
        return url.to_owned();
    };
    let (query, frag) = match resto.split_once('#') {
        Some((q, f)) => (q, Some(f)),
        None => (resto, None),
    };
    let mut out = String::with_capacity(url.len());
    out.push_str(antes_q);
    out.push('?');
    for (i, par) in query.split('&').enumerate() {
        if i > 0 {
            out.push('&');
        }
        match par.split_once('=') {
            Some((k, _)) if crate::propio::es_de_una_clave(&crate::magnet::decodificar(k)) => {
                out.push_str(k);
                out.push_str("=***");
            }
            _ => out.push_str(par),
        }
    }
    if let Some(f) = frag {
        out.push('#');
        out.push_str(f);
    }
    out
}

/// Lo que se dice cuando no ha llegado ninguna respuesta.
fn sin_respuesta(error: TransportError) -> SourceError {
    match error {
        TransportError::Espera(rato) => SourceError::RateLimited {
            retry_after: Some(rato),
        },
        otro => SourceError::Transport(sanitizar_error_transporte(otro)),
    }
}

fn sanitizar_error_transporte(err: TransportError) -> TransportError {
    match err {
        TransportError::Connect { url, message } => TransportError::Connect {
            url: sanitizar_url(&url),
            message: sanitizar_texto_clave(&message),
        },
        TransportError::Timeout { url } => TransportError::Timeout {
            url: sanitizar_url(&url),
        },
        TransportError::ResponseTooLarge { url, limit } => TransportError::ResponseTooLarge {
            url: sanitizar_url(&url),
            limit,
        },
        dicho @ (TransportError::SinSalida(_) | TransportError::Espera(_)) => dicho,
        TransportError::SinTor(message) => TransportError::SinTor(sanitizar_texto_clave(&message)),
        TransportError::Other(message) => TransportError::Other(sanitizar_texto_clave(&message)),
    }
}

/// Oculta parámetros sensibles incrustados en mensajes de error de reqwest/hyper.
pub(crate) fn sanitizar_texto_clave(texto: &str) -> String {
    let mut out = String::with_capacity(texto.len());
    let mut resto = texto;
    while let Some(i) = resto.find('=') {
        let (antes, tras) = resto.split_at(i + 1);
        out.push_str(antes);
        resto = tras;
        let nombre = antes[..i]
            .rsplit(|c: char| !(c.is_ascii_alphanumeric() || "_-.%".contains(c)))
            .next()
            .unwrap_or_default();
        if crate::propio::es_de_una_clave(&crate::magnet::decodificar(nombre)) {
            let fin = tras
                .find(|c: char| c.is_whitespace() || "&#)\"".contains(c))
                .unwrap_or(tras.len());
            out.push_str("***");
            resto = &tras[fin..];
        }
    }
    out.push_str(resto);
    out
}

/// ¿La URL apunta a loopback, red privada, enlace local o un nombre `.local`/`localhost`?
pub fn url_es_local(url: &str) -> bool {
    let Ok(parsed) = reqwest::Url::parse(url.trim()) else {
        return false;
    };
    parsed.host_str().is_some_and(es_host_local)
}

pub(super) fn es_host_local(host: &str) -> bool {
    let limpio = host
        .trim()
        .trim_start_matches('[')
        .trim_end_matches(']')
        .trim_end_matches('.')
        .to_ascii_lowercase();
    if limpio == "localhost"
        || limpio.ends_with(".localhost")
        || limpio.ends_with(".local")
        || limpio.is_empty()
    {
        return true;
    }
    let Ok(ip) = limpio.parse::<std::net::IpAddr>() else {
        return false;
    };
    ip_es_local(ip)
}

/// Indica si `ip` es local, privada, reservada, CGNAT, multicast, broadcast o mapeada IPv4.
pub fn ip_es_local(ip: std::net::IpAddr) -> bool {
    match ip {
        std::net::IpAddr::V4(v4) => {
            let [a, b, c, _] = v4.octets();
            v4.is_loopback()
                || v4.is_private()
                || v4.is_link_local()
                || v4.is_unspecified()
                || v4.is_broadcast()
                || v4.is_multicast()
                || (a == 100 && (64..=127).contains(&b))
                || a == 0
                || a >= 240
                || (a, b, c) == (192, 0, 0)
        }
        std::net::IpAddr::V6(v6) => {
            if let Some(v4) = v6.to_ipv4_mapped() {
                return ip_es_local(std::net::IpAddr::V4(v4));
            }
            let segs = v6.segments();
            // Una IPv4 metida en una IPv6: llega a la misma red de casa por el traductor (NAT64) o el
            // túnel (6to4), y las antiguas compatibles no son de nadie.
            let dentro = |alto: u16, bajo: u16| {
                let [a, b] = alto.to_be_bytes();
                let [c, d] = bajo.to_be_bytes();
                ip_es_local(std::net::Ipv4Addr::new(a, b, c, d).into())
            };
            match segs {
                [0x64, 0xff9b, 0, 0, 0, 0, alto, bajo] => return dentro(alto, bajo),
                [0x64, 0xff9b, 1, ..] | [0, 0, 0, 0, 0, 0, ..] => return true,
                [0x2002, alto, bajo, ..] => return dentro(alto, bajo),
                _ => {}
            }
            v6.is_loopback()
                || v6.is_unspecified()
                || v6.is_multicast()
                || (segs[0] & 0xfe00) == 0xfc00
                || (segs[0] & 0xff80) == 0xfe80
        }
    }
}

fn resolver_redireccion(actual: &str, location: &str) -> Option<String> {
    let base = reqwest::Url::parse(actual).ok()?;
    base.join(location).ok().map(|u| u.to_string())
}

/// Comprueba que `datos` sea un diccionario bencode de torrent (`d…4:info…e`) con una
/// clave de primer nivel `info` cuyo valor sea un diccionario. Sin recursión ni asignaciones.
pub fn es_bencode_torrent(datos: &[u8]) -> bool {
    if datos.len() < 12 || datos.first() != Some(&b'd') || datos.last() != Some(&b'e') {
        return false;
    }
    let mut pos = 1usize;
    let mut tiene_info = false;
    while pos < datos.len() && datos[pos] != b'e' {
        let Some(clave) = bencode_leer_bytes(datos, &mut pos) else {
            return false;
        };
        if clave == b"info" {
            if datos.get(pos) != Some(&b'd') {
                return false;
            }
            tiene_info = true;
        }
        if !bencode_saltar_valor(datos, &mut pos) {
            return false;
        }
    }
    tiene_info && datos.get(pos) == Some(&b'e') && pos + 1 == datos.len()
}

fn bencode_leer_bytes<'a>(datos: &'a [u8], pos: &mut usize) -> Option<&'a [u8]> {
    let inicio = *pos;
    let mut fin_len = inicio;
    while fin_len < datos.len() && datos[fin_len].is_ascii_digit() {
        fin_len += 1;
    }
    if fin_len == inicio || datos.get(fin_len) != Some(&b':') {
        return None;
    }
    let len_str = std::str::from_utf8(&datos[inicio..fin_len]).ok()?;
    let len: usize = len_str.parse().ok()?;
    let start = fin_len.checked_add(1)?;
    let end = start.checked_add(len)?;
    if end > datos.len() {
        return None;
    }
    *pos = end;
    Some(&datos[start..end])
}

/// Salta un valor bencode completo usando una pila iterativa (tope de profundidad: 64).
fn bencode_saltar_valor(datos: &[u8], pos: &mut usize) -> bool {
    const MAX_PROFUNDIDAD: usize = 64;
    // `true` = diccionario (alterna clave/valor), `false` = lista.
    let mut pila: Vec<(bool, bool)> = Vec::new();
    loop {
        if let Some((es_dict, esperando_clave)) = pila.last_mut() {
            if datos.get(*pos) == Some(&b'e') {
                if *es_dict && !*esperando_clave {
                    return false;
                }
                *pos += 1;
                pila.pop();
                if pila.is_empty() {
                    return true;
                }
                if let Some((true, esp)) = pila.last_mut() {
                    *esp = true;
                }
                continue;
            }
            if *es_dict && *esperando_clave {
                if bencode_leer_bytes(datos, pos).is_none() {
                    return false;
                }
                *esperando_clave = false;
            }
        }
        let Some(&b) = datos.get(*pos) else {
            return false;
        };
        match b {
            b'd' | b'l' => {
                if pila.len() >= MAX_PROFUNDIDAD {
                    return false;
                }
                *pos += 1;
                pila.push((b == b'd', b == b'd'));
            }
            b'i' => {
                *pos += 1;
                let inicio = *pos;
                if datos.get(*pos) == Some(&b'-') {
                    *pos += 1;
                }
                let digitos = *pos;
                while *pos < datos.len() && datos[*pos].is_ascii_digit() {
                    *pos += 1;
                }
                if *pos == digitos || *pos == inicio || datos.get(*pos) != Some(&b'e') {
                    return false;
                }
                *pos += 1;
                if pila.is_empty() {
                    return true;
                }
                if let Some((true, esp)) = pila.last_mut() {
                    *esp = true;
                }
            }
            b'0'..=b'9' => {
                if bencode_leer_bytes(datos, pos).is_none() {
                    return false;
                }
                if pila.is_empty() {
                    return true;
                }
                if let Some((true, esp)) = pila.last_mut() {
                    *esp = true;
                }
            }
            _ => return false,
        }
    }
}

/// A quién se le preguntan los nombres: con una interfaz elegida, por dentro de ella y nunca al sistema, que
/// contaría fuera de la VPN con qué servidores se habla.
struct Nombres {
    interfaz: Option<String>,
    /// Descarta las direcciones locales y privadas.
    solo_publico: bool,
    plazo: Duration,
}

impl reqwest::dns::Resolve for Nombres {
    fn resolve(&self, nombre: reqwest::dns::Name) -> reqwest::dns::Resolving {
        let (interfaz, solo_publico, plazo) =
            (self.interfaz.clone(), self.solo_publico, self.plazo);
        Box::pin(async move {
            let mut ips: Vec<SocketAddr> = match interfaz {
                Some(interfaz) => {
                    super::doh::resolver_ips_por_doh_en_interfaz(nombre.as_str(), &interfaz, plazo)
                        .await?
                        .into_iter()
                        .map(|ip| SocketAddr::new(ip, 0))
                        .collect()
                }
                None => tokio::net::lookup_host((nombre.as_str(), 0))
                    .await?
                    .collect(),
            };
            ips.retain(|a| !solo_publico || !ip_es_local(a.ip()));
            if ips.is_empty() {
                return Err("dirección DNS local/privada bloqueada".into());
            }
            Ok(Box::new(ips.into_iter()) as reqwest::dns::Addrs)
        })
    }
}

fn es_onion(url: &str) -> bool {
    host_of(url).is_some_and(|host| host.ends_with(".onion"))
}

/// Lo que se dice cuando una web que lo tiene todo en casa manda a otra.
pub const FUERA_DE_SU_WEB: &str = "esa web manda a otra que no es suya";

/// ¿Manda `siguiente` a otra web, viniendo de una que da todo lo suyo desde su dominio? A Project Gutenberg le metieron
/// enlaces a una web ajena en noviembre de 2026: lo que se pide allí, de allí viene.
#[must_use]
pub fn sale_de_su_web(desde: &str, siguiente: &str) -> bool {
    const EN_CASA: [&str; 1] = ["gutenberg.org"];
    let es_de = |url: &str, dominio: &str| {
        host_de(url).is_some_and(|(host, _)| {
            host == dominio || host.strip_suffix(dominio).is_some_and(|h| h.ends_with('.'))
        })
    };
    EN_CASA
        .iter()
        .any(|dominio| es_de(desde, dominio) && !es_de(siguiente, dominio))
}

fn host_de(url: &str) -> Option<(String, u16)> {
    let url = reqwest::Url::parse(url).ok()?;
    Some((url.host_str()?.to_owned(), url.port_or_known_default()?))
}

/// ¿Se le puede mandar esa cabecera a un servidor distinto del que se eligió? Las conocidas que no dicen quién es la
/// persona. Cada servicio llama a su clave como quiere (`x-apikey`, `api-key`…): las demás se quedan.
fn vale_en_otro(cabecera: &str) -> bool {
    const VALEN: [&str; 8] = [
        "accept",
        "accept-language",
        "content-type",
        "if-modified-since",
        "if-none-match",
        "range",
        "referer",
        "user-agent",
    ];
    VALEN.contains(&cabecera.to_ascii_lowercase().as_str())
}

/// Del puerto normal sin cifrar al cifrado, en el mismo servidor.
fn solo_pasa_a_cifrar(de: &str, a: &str) -> bool {
    let (Ok(de), Ok(a)) = (reqwest::Url::parse(de), reqwest::Url::parse(a)) else {
        return false;
    };
    let normales = de.port().is_none() && a.port().is_none();
    normales && de.host_str() == a.host_str() && de.scheme() == "http" && a.scheme() == "https"
}

fn redireccion_local() -> TransportError {
    TransportError::Other("redirección a una red local o privada bloqueada".to_owned())
}

/// Host de una URL (sin puerto), leído como lo lee quien conecta: en `http://a.onion:1@otro.example` es el otro.
fn host_of(url: &str) -> Option<String> {
    Some(reqwest::Url::parse(url).ok()?.host_str()?.to_owned())
}

/// Dirección completa de `url` en `base`. Admite una ruta («/q.php?q=x»), que es lo que dan los
/// adaptadores, o una dirección completa, de la que conserva ruta y consulta.
fn rewrite(url: &str, base: &str) -> Option<String> {
    let ruta = if url.starts_with('/') {
        url
    } else {
        let rest = url.split_once("://")?.1;
        &rest[rest.find('/')?..]
    };
    Some(format!("{}{ruta}", base.trim_end_matches('/')))
}

/// Transporte HTTP sobre reqwest: timeout, UA, límite de cuerpo, resolve pins (DoH) y proxy
/// SOCKS5 para `.onion`.
pub struct ReqwestTransport {
    timeout: Duration,
    ua: String,
    onion_proxy: Option<String>,
    max_response_bytes: usize,
    interfaz: Mutex<Option<String>>,
    /// Solo servidores de Internet: ni este equipo ni la red de casa, los nombre quien los nombre.
    solo_publico: bool,
    /// Ninguno si no se ha podido crear: entonces no se pide nada, que con otro iría por otra red.
    client: Mutex<Option<Client>>,
    pins: Mutex<Vec<(String, SocketAddr)>>,
    onion: Mutex<Option<Client>>,
    /// A quién se le pregunta si una web está bloqueada.
    dns: Dns,
}

impl ReqwestTransport {
    /// Todas las direcciones de un servidor, comprobadas: quien conecta puede probar otra si la primera no
    /// contesta, que con IPv6 a medias es lo normal. Ninguna si es de la red Tor, que no se resuelve.
    ///
    /// # Errors
    /// Si no se resuelve o alguna es de la red de casa.
    pub async fn resolver_y_verificar_todas(
        &self,
        host: &str,
        port: u16,
    ) -> Result<Vec<SocketAddr>, TransportError> {
        if host.ends_with(".onion") {
            return Ok(Vec::new());
        }
        let limpio = host.trim().trim_start_matches('[').trim_end_matches(']');
        if let Ok(ip) = limpio.parse::<std::net::IpAddr>() {
            if ip_es_local(ip) {
                return Err(TransportError::Other(
                    "dirección DNS local/privada bloqueada".to_owned(),
                ));
            }
            return Ok(vec![SocketAddr::new(ip, port)]);
        }
        let interfaz = match self.interfaz.lock() {
            Ok(g) => g.clone(),
            Err(p) => p.into_inner().clone(),
        };
        let addrs: Vec<SocketAddr> = if let Some(iface) = interfaz {
            super::doh::resolver_ips_por_doh_en_interfaz(limpio, &iface, self.timeout)
                .await
                .map_err(|message| {
                    self.o_el_proxy(TransportError::Connect {
                        url: limpio.to_owned(),
                        message,
                    })
                })?
                .into_iter()
                .map(|ip| SocketAddr::new(ip, port))
                .collect()
        } else {
            tokio::net::lookup_host((limpio, port))
                .await
                .map_err(|error| TransportError::Connect {
                    url: limpio.to_owned(),
                    message: error.to_string(),
                })?
                .collect()
        };
        if addrs.is_empty() {
            return Err(TransportError::Connect {
                url: limpio.to_owned(),
                message: "resolución DNS vacía".to_owned(),
            });
        }
        if addrs.iter().any(|addr| ip_es_local(addr.ip())) {
            return Err(TransportError::Other(
                "dirección DNS local/privada bloqueada".to_owned(),
            ));
        }
        Ok(addrs)
    }

    /// Transporte con timeout y proxy onion (tor daemon SOCKS5 9050). Límite por defecto: 16 MiB.
    pub fn new(timeout: Duration, onion_proxy: Option<String>) -> Self {
        let ua = crate::agente();
        let client = ClientBuilder::new()
            .timeout(timeout)
            .user_agent(ua.clone())
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .expect("reqwest client sin IO");
        Self {
            timeout,
            ua,
            onion_proxy,
            max_response_bytes: MAX_RESPONSE_BYTES,
            interfaz: Mutex::new(None),
            solo_publico: false,
            client: Mutex::new(Some(client)),
            pins: Mutex::new(Vec::new()),
            onion: Mutex::new(None),
            dns: bloqueo::del_sistema,
        }
    }

    /// Para fuentes de Internet: rechaza cualquier dirección local o privada antes de conectar,
    /// también si es el DNS quien la da.
    #[must_use]
    pub fn solo_publico(mut self) -> Self {
        self.solo_publico = true;
        self.rebuild();
        self
    }

    /// Ata el transporte a una interfaz de red concreta (p. ej. una VPN).
    ///
    /// Cuando está fijada, `resolver_y_verificar_publico` resuelve nombres exclusivamente por DoH
    /// contra direcciones IP fijas (`1.1.1.1`, `9.9.9.9`) a través de esa interfaz, sin recurrir
    /// nunca al DNS del sistema.
    pub fn with_interface(self, interfaz: Option<String>) -> Self {
        self.set_interface(interfaz);
        self
    }

    /// Actualiza la interfaz de red del transporte y reconstruye sus clientes HTTP.
    pub fn set_interface(&self, interfaz: Option<String>) {
        let limpia = interfaz
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty());
        let mut slot = match self.interfaz.lock() {
            Ok(g) => g,
            Err(p) => p.into_inner(),
        };
        *slot = limpia;
        drop(slot);
        self.rebuild();
    }

    /// Ajusta el límite máximo de bytes (ya descomprimidos) por respuesta.
    pub fn with_max_response_bytes(mut self, max_bytes: usize) -> Self {
        self.max_response_bytes = max_bytes;
        self
    }

    /// UA por defecto del transporte.
    pub fn user_agent(&self) -> &str {
        &self.ua
    }

    /// Las redirecciones nunca las sigue `reqwest`: hay que comprobar adónde llevan.
    fn template(&self, aplicar_interfaz: bool) -> ClientBuilder {
        let mut builder = ClientBuilder::new()
            .timeout(self.timeout)
            .user_agent(self.ua.clone())
            .redirect(reqwest::redirect::Policy::none());
        let interfaz = aplicar_interfaz
            .then(|| match self.interfaz.lock() {
                Ok(g) => g.clone(),
                Err(p) => p.into_inner().clone(),
            })
            .flatten();
        if let Some(iface) = &interfaz {
            builder = super::proxy::atar(builder, iface);
        }
        if self.solo_publico || interfaz.is_some() {
            builder = builder.dns_resolver(Arc::new(Nombres {
                interfaz,
                solo_publico: self.solo_publico,
                plazo: self.timeout,
            }));
        }
        builder
    }

    /// Reconstruye los clients reaplicando los pins DoH y la interfaz fijada.
    fn rebuild(&self) {
        let pins = match self.pins.lock() {
            Ok(p) => p.clone(),
            Err(p) => p.into_inner().clone(),
        };
        let mut builder = self.template(true);
        for (host, addr) in &pins {
            builder = builder.resolve(host, *addr);
        }
        let client = builder.build().ok();
        let mut slot = match self.client.lock() {
            Ok(g) => g,
            Err(p) => p.into_inner(),
        };
        *slot = client;
    }

    fn por_donde(&self) -> Option<String> {
        self.interfaz
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    /// El mismo error, o que no se puede salir si lo que falla es el proxy.
    fn o_el_proxy(&self, error: TransportError) -> TransportError {
        self.por_donde()
            .and_then(|p| super::proxy::fallo(&p))
            .map_or(error, |f| TransportError::SinSalida(f.dicho()))
    }

    fn va_por_proxy(&self) -> bool {
        self.por_donde().is_some_and(|p| super::proxy::lo_es(&p))
    }

    fn client_for(&self, url: &str) -> Result<Client, TransportError> {
        let onion = host_of(url).is_some_and(|host| host.ends_with(".onion"));
        if onion {
            // El Tor que tenga puesto este Mac sale por donde quiera, no por la interfaz elegida.
            let atado = match self.interfaz.lock() {
                Ok(g) => g.is_some(),
                Err(p) => p.into_inner().is_some(),
            };
            if atado {
                return Err(TransportError::Other(
                    "un .onion no puede ir por la interfaz elegida".to_owned(),
                ));
            }
            let mut slot = match self.onion.lock() {
                Ok(g) => g,
                Err(p) => p.into_inner(),
            };
            if let Some(client) = slot.as_ref() {
                return Ok(client.clone());
            }
            let proxy = self
                .onion_proxy
                .as_deref()
                .unwrap_or("socks5h://127.0.0.1:9050");
            let proxy =
                Proxy::all(proxy).map_err(|error| TransportError::Other(error.to_string()))?;
            let client = self
                .template(false)
                .proxy(proxy)
                .build()
                .map_err(|error| TransportError::Other(error.to_string()))?;
            *slot = Some(client.clone());
            Ok(client)
        } else {
            let slot = match self.client.lock() {
                Ok(g) => g,
                Err(p) => p.into_inner(),
            };
            slot.clone()
                .ok_or_else(|| TransportError::Other("sin cliente para esta red".to_owned()))
        }
    }

    /// Pide y sigue las redirecciones. Un servidor de Internet no puede mandar la petición a este
    /// equipo ni a la red de casa; uno propio (Jackett en el NAS) sí puede moverse por ella.
    async fn seguir_redirecciones(&self, mut request: Request) -> Result<Response, TransportError> {
        let mut client = self.client_for(&request.url)?;
        let por_tor = es_onion(&request.url);
        for _ in 0..=MAX_REDIRECTS {
            // Una IP escrita tal cual no pasa por el resolutor de nombres.
            if self.solo_publico && url_es_local(&request.url) {
                return Err(redireccion_local());
            }
            let (response, contesto) = self.execute(&client, &request).await?;
            let siguiente = matches!(response.status, 301 | 302 | 303 | 307 | 308)
                .then(|| response.header("location"))
                .flatten()
                .and_then(|l| resolver_redireccion(&request.url, l.trim()));
            let Some(siguiente) = siguiente else {
                return Ok(response);
            };
            if !es_url_http(&siguiente) {
                return Ok(response);
            }
            let (antes, ahora) = (host_de(&request.url), host_de(&siguiente));
            if antes != ahora {
                // Lo escrito para un servidor tampoco es para otro: puede llevar dentro una clave. Al mismo, que solo
                // pasa a cifrar, sí.
                if request.cuerpo.is_some() && !solo_pasa_a_cifrar(&request.url, &siguiente) {
                    return Ok(response);
                }
                // Las credenciales de un servidor no son para otro.
                request.headers.retain(|(nombre, _)| vale_en_otro(nombre));
            }
            // Lo que empezó por Tor sigue por Tor, sin resolver nombres fuera.
            if por_tor {
                if url_es_local(&siguiente) {
                    return Err(redireccion_local());
                }
            } else if es_onion(&siguiente) {
                client = self.client_for(&siguiente)?;
            } else if !url_es_local(&request.url) {
                let Some((host, puerto)) = ahora else {
                    return Ok(response);
                };
                // En el mismo servidor se sigue con quien ha contestado, sin volver a resolver
                // su nombre: entre una petición y otra podría apuntar a otro sitio.
                let ip = match contesto {
                    Some(ip) if antes.is_some_and(|(antes, _)| antes == host) => {
                        Some(SocketAddr::new(ip, puerto))
                    }
                    _ => self.resolver_y_verificar_publico(&host, puerto).await?,
                };
                let mut builder = self.template(true);
                if let Some(ip) = ip {
                    // La misma IP que se ha comprobado.
                    builder = builder.resolve(&host, ip);
                }
                client = builder
                    .build()
                    .map_err(|error| TransportError::Other(error.to_string()))?;
            }
            request.url = siguiente;
        }
        Err(TransportError::Other("demasiadas redirecciones".to_owned()))
    }

    /// Hace la petición y dice también qué dirección ha contestado.
    async fn execute(
        &self,
        client: &Client,
        request: &Request,
    ) -> Result<(Response, Option<std::net::IpAddr>), TransportError> {
        let limit = request
            .max_response_bytes
            .unwrap_or(self.max_response_bytes);
        let mut builder = match request.metodo {
            Method::Get => client.get(&request.url),
            Method::Head => client.head(&request.url),
            Method::Propfind => {
                let propfind = reqwest::Method::from_bytes(b"PROPFIND")
                    .map_err(|e| TransportError::Other(e.to_string()))?;
                let builder = client.request(propfind, &request.url);
                match &request.cuerpo {
                    Some(cuerpo) => builder.body(cuerpo.clone()),
                    None => builder,
                }
            }
            Method::Post => {
                let mut builder = client
                    .post(&request.url)
                    .header(reqwest::header::CONTENT_TYPE, "application/json");
                if let Some(cuerpo) = &request.cuerpo {
                    builder = builder.body(cuerpo.clone());
                }
                builder
            }
        };
        let mut headers = HeaderMap::new();
        for (name, value) in &request.headers {
            if let (Ok(name), Ok(value)) = (
                HeaderName::try_from(name.as_str()),
                HeaderValue::try_from(value.as_str()),
            ) {
                headers.insert(name, value);
            }
        }
        builder = builder.headers(headers);
        let built = builder
            .build()
            .map_err(|error| TransportError::Other(sanitizar_texto_clave(&error.to_string())))?;
        #[cfg(test)]
        tests::anotar(&built);
        let url_segura = sanitizar_url(built.url().as_str());
        let mut response = client.execute(built).await.map_err(|error| {
            let msg = sanitizar_texto_clave(&error.to_string());
            self.o_el_proxy(if error.is_timeout() {
                TransportError::Timeout {
                    url: url_segura.clone(),
                }
            } else if error.is_connect() {
                TransportError::Connect {
                    url: url_segura.clone(),
                    message: msg,
                }
            } else {
                TransportError::Other(msg)
            })
        })?;
        // Por un proxy, quien contesta es la pasarela de este Mac.
        let contesto = response
            .remote_addr()
            .map(|a| a.ip())
            .filter(|_| !self.va_por_proxy());
        let status = response.status().as_u16();
        let headers = response
            .headers()
            .iter()
            .map(|(name, value)| {
                (
                    name.as_str().to_owned(),
                    value.to_str().unwrap_or("").to_owned(),
                )
            })
            .collect();
        // Lectura por trozos: reqwest descomprime gzip en streaming, así que el tope se aplica
        // también al tamaño ya descomprimido.
        let mut body = Vec::new();
        loop {
            let chunk = match response.chunk().await {
                Ok(Some(chunk)) => chunk,
                Ok(None) => break,
                // Los hay que cierran sin despedirse como manda TLS. Un navegador da la página por buena.
                Err(error) if cierra_sin_despedirse(&error) && acaba_bien(&body) => break,
                Err(error) => {
                    let msg = sanitizar_texto_clave(&error.to_string());
                    return Err(TransportError::Other(msg));
                }
            };
            if body.len().saturating_add(chunk.len()) > limit {
                return Err(TransportError::ResponseTooLarge {
                    url: url_segura,
                    limit,
                });
            }
            body.extend_from_slice(&chunk);
        }
        let response = Response {
            status,
            headers,
            body,
        };
        Ok((response, contesto))
    }
}

#[async_trait]
impl HttpTransport for ReqwestTransport {
    async fn get(&self, request: Request) -> Result<Response, TransportError> {
        self.seguir_redirecciones(request).await
    }

    async fn get_no_redirect(&self, request: Request) -> Result<Response, TransportError> {
        let client = self.client_for(&request.url)?;
        self.execute(&client, &request)
            .await
            .map(|(response, _)| response)
    }

    async fn resolver_y_verificar_publico(
        &self,
        host: &str,
        port: u16,
    ) -> Result<Option<SocketAddr>, TransportError> {
        let todas = self.resolver_y_verificar_todas(host, port).await?;
        Ok(todas.first().copied())
    }

    async fn lleva_a_un_bloqueo(&self, host: &str) -> bool {
        // Por la interfaz elegida no se usa el DNS de la conexión, y preguntarle contaría fuera qué se busca.
        self.solo_publico
            && self.por_donde().is_none()
            && bloqueo::lleva_a_un_bloqueo(host, self.dns).await
    }

    fn pin(&self, host: &str, ip: &str) {
        let addr = match ip.parse::<SocketAddr>() {
            Ok(a) => a,
            Err(_) => match ip.parse::<std::net::IpAddr>() {
                Ok(a) => SocketAddr::new(a, 0),
                Err(_) => return,
            },
        };
        if self.solo_publico && ip_es_local(addr.ip()) {
            return;
        }
        let mut pins = match self.pins.lock() {
            Ok(g) => g,
            Err(p) => p.into_inner(),
        };
        if let Some(existing) = pins.iter_mut().find(|(h, _)| h == host) {
            existing.1 = addr;
        } else {
            pins.push((host.to_owned(), addr));
        }
        drop(pins);
        self.rebuild();
    }
}

/// ¿Ha cerrado la conexión sin avisar de que era el final?
fn cierra_sin_despedirse(error: &dyn std::error::Error) -> bool {
    let mut este = Some(error);
    while let Some(e) = este {
        if e.to_string().contains("close_notify") {
            return true;
        }
        este = e.source();
    }
    false
}

/// ¿Ha llegado entera? Sin esa despedida solo lo dice ella: un JSON se lee hasta el final, y una página o un XML acaban cerrando
/// lo primero que abrieron, tantas veces como lo abrieron. De un archivo no se sabe, y no se da por bueno.
fn acaba_bien(cuerpo: &[u8]) -> bool {
    let cuerpo = cuerpo.trim_ascii();
    match cuerpo.first() {
        Some(b'{' | b'[') => serde_json::from_slice::<serde::de::IgnoredAny>(cuerpo).is_ok(),
        Some(b'<') => cierra_lo_que_abre(&String::from_utf8_lossy(cuerpo).to_ascii_lowercase()),
        _ => false,
    }
}

fn cierra_lo_que_abre(texto: &str) -> bool {
    let de_nombre = |c: char| c.is_alphanumeric() || matches!(c, ':' | '-' | '_');
    // Lo primero que no es «<?xml…>», «<!doctype…>» ni un comentario.
    let mut resto = texto;
    let raiz = loop {
        let Some(i) = resto.find('<') else {
            return false;
        };
        resto = &resto[i + 1..];
        let salta = if resto.starts_with("!--") {
            "-->"
        } else if resto.starts_with(['?', '!']) {
            ">"
        } else {
            break resto.split(|c| !de_nombre(c)).next().unwrap_or_default();
        };
        let Some(fin) = resto.find(salta) else {
            return false;
        };
        resto = &resto[fin + salta.len()..];
    };
    if raiz.is_empty() {
        return false;
    }
    let veces = |marca: String| {
        texto
            .match_indices(&marca)
            .filter(|(i, _)| !texto[i + marca.len()..].starts_with(de_nombre))
            .count()
    };
    let cierra = format!("</{raiz}");
    let Some(ultima) = texto.rfind(&cierra) else {
        return false;
    };
    // Detrás puede quedar un comentario, y nada más.
    let detras = texto[ultima + cierra.len()..].trim_start();
    let detras = detras.strip_prefix('>').map(str::trim);
    detras.is_some_and(|d| d.is_empty() || d.starts_with("<!--") && d.ends_with("-->"))
        && veces(format!("<{raiz}")) == veces(cierra)
}

/// Lo que se sabe leer de una web, con la página delante.
const SE_LEE: &str =
    "text/html,application/xhtml+xml;q=0.95,application/xml;q=0.9,application/json;q=0.9,*/*;q=0.8";

/// La primera, si todas son de la red de la persona.
fn todas_de_casa(suyas: impl IntoIterator<Item = SocketAddr>) -> Option<SocketAddr> {
    let mut primera = None;
    for suya in suyas {
        if !ip_es_local(suya.ip()) {
            return None;
        }
        primera = primera.or(Some(suya));
    }
    primera
}

#[cfg(test)]
mod tests {
    use super::super::de_verdad::{con_la_pregunta, de_verdad};
    use super::*;

    /// Lo que ha salido hacia cada servidor: quién es y los nombres de las cabeceras.
    static PEDIDO: Mutex<Vec<(String, Vec<String>)>> = Mutex::new(Vec::new());

    pub(super) fn anotar(pedido: &reqwest::Request) {
        let quien = pedido.url().host_str().unwrap_or_default().to_owned();
        let lleva = pedido.headers().keys().map(ToString::to_string).collect();
        PEDIDO.lock().expect("lock").push((quien, lleva));
    }

    /// Manda a otro servidor, y a ese no le llega ninguna clave. Son inventadas y no sirven para nada.
    async fn a_quien_guarda_el_archivo_no_le_llega_ninguna_clave(url: &str) {
        /// Lo pedido se apunta en un solo sitio.
        static DE_UNA_EN_UNA: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
        let _sola = DE_UNA_EN_UNA.lock().await;
        let transporte = ReqwestTransport::new(Duration::from_secs(30), None);
        PEDIDO.lock().expect("lock").clear();
        let mut cabeceras = vec![
            ("x-apikey", "inventada"),
            ("Cookie", "inventada=1"),
            ("Range", "bytes=100-199"),
            ("User-Agent", "Undaload"),
        ];
        // A quien lo manda, SourceForge le da su página en vez del archivo.
        let con_referer = !url.contains("sourceforge");
        if con_referer {
            cabeceras.push(("Referer", url));
        }
        let cabeceras = cabeceras
            .into_iter()
            .map(|(n, v)| (n.to_owned(), v.to_owned()))
            .collect();
        let dado = transporte
            .get(Request::get(url, cabeceras))
            .await
            .expect(url);
        let pedido = PEDIDO.lock().expect("lock").clone();
        println!("{url}");
        for (quien, lleva) in &pedido {
            println!("   {quien}: {}", lleva.join(", "));
        }
        assert_eq!((dado.status, dado.body.len()), (206, 100), "{url}");
        let primero = pedido[0].0.clone();
        for (quien, lleva) in &pedido {
            let tiene = |n: &str| lleva.iter().any(|l| l == n);
            assert!(tiene("range") && tiene("user-agent"), "{quien}");
            assert_eq!(tiene("referer"), con_referer, "{quien}");
            for clave in ["x-apikey", "cookie"] {
                assert_eq!(tiene(clave), *quien == primero, "{quien}: {clave}");
            }
        }
        assert!(
            pedido.iter().any(|(quien, _)| *quien != primero),
            "{url} ya no manda a otro servidor"
        );
    }

    /// MIT o Unlicense.
    #[tokio::test]
    #[ignore = "usa la red"]
    async fn en_vivo_sin_claves_github() {
        a_quien_guarda_el_archivo_no_le_llega_ninguna_clave(
            "https://github.com/BurntSushi/ripgrep/releases/download/14.1.1/ripgrep-14.1.1-aarch64-apple-darwin.tar.gz",
        )
        .await;
    }

    /// MIT.
    #[tokio::test]
    #[ignore = "usa la red"]
    async fn en_vivo_sin_claves_hugging_face() {
        a_quien_guarda_el_archivo_no_le_llega_ninguna_clave(
            "https://huggingface.co/prajjwal1/bert-tiny/resolve/main/pytorch_model.bin",
        )
        .await;
    }

    /// Dominio público.
    #[tokio::test]
    #[ignore = "usa la red"]
    async fn en_vivo_sin_claves_internet_archive() {
        a_quien_guarda_el_archivo_no_le_llega_ninguna_clave(
            "https://archive.org/download/aliceinwonderlan00carriala/aliceinwonderlan00carriala_djvu.txt",
        )
        .await;
    }

    /// LGPL.
    #[tokio::test]
    #[ignore = "usa la red"]
    async fn en_vivo_sin_claves_sourceforge() {
        a_quien_guarda_el_archivo_no_le_llega_ninguna_clave(
            "https://downloads.sourceforge.net/project/sevenzip/7-Zip/23.01/7z2301-src.tar.xz",
        )
        .await;
    }

    /// La clave de VirusTotal va en `x-apikey` y la de cada servicio en la suya: ninguna llega al servidor al que manda
    /// otro, ni lo que se le escribió.
    #[tokio::test]
    async fn al_saltar_a_otro_servidor_no_viajan_ni_claves_ni_lo_escrito() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        // Contesta a una petición con lo que se le diga y da lo que le ha llegado.
        async fn atender(escucha: tokio::net::TcpListener, dice: String) -> String {
            let (mut s, _) = escucha.accept().await.expect("llega");
            let mut leido = vec![0; 4096];
            let n = s.read(&mut leido).await.expect("se lee");
            let _ = s.write_all(dice.as_bytes()).await;
            String::from_utf8_lossy(&leido[..n]).to_ascii_lowercase()
        }
        /// GitHub, Hugging Face, Internet Archive, SourceForge y Google Drive mandan a otro servidor, que las pide.
        const SIN_ELLAS_NO_BAJA: [(&str, &str); 5] = [
            ("accept", "application/json"),
            ("if-none-match", "\"v1\""),
            ("range", "bytes=10-19"),
            ("referer", "https://a.example/ficha"),
            ("user-agent", "undaload/pruebas"),
        ];
        let bien = "HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok";
        let transporte = ReqwestTransport::new(Duration::from_secs(5), None);
        for escrito in [false, true] {
            let nuevo = || tokio::net::TcpListener::bind("127.0.0.1:0");
            let (uno, otro) = (nuevo().await.expect("uno"), nuevo().await.expect("otro"));
            let url = format!("http://{}/", uno.local_addr().expect("puerto"));
            let manda = format!(
                "HTTP/1.1 307 Temporary Redirect\r\nLocation: http://{}/\r\nContent-Length: 0\r\n\
                 Connection: close\r\n\r\n",
                otro.local_addr().expect("puerto")
            );
            let cabeceras = ["x-apikey", "X-Emby-Token", "Authorization", "Cookie"]
                .map(|n| (n.to_owned(), "secreta".to_owned()))
                .into_iter()
                .chain(SIN_ELLAS_NO_BAJA.map(|(n, v)| (n.to_owned(), v.to_owned())))
                .collect();
            let pedido = if escrito {
                Request::post(&url, "clave=secreta", cabeceras)
            } else {
                Request::get(&url, cabeceras)
            };
            let al_otro = tokio::spawn(atender(otro, bien.to_owned()));
            let (dado, al_uno) = tokio::join!(transporte.get(pedido), atender(uno, manda));
            let estado = dado.expect("contesta").status;
            assert!(al_uno.contains("x-apikey: secreta"), "{al_uno}");
            if escrito {
                assert_eq!(estado, 307, "se queda en lo que dijo el primero");
                assert!(!al_otro.is_finished());
                al_otro.abort();
            } else {
                assert_eq!(estado, 200);
                let suyo = al_otro.await.expect("le llega");
                for (n, v) in SIN_ELLAS_NO_BAJA {
                    assert!(suyo.contains(&format!("{n}: {v}")), "falta {n}: {suyo}");
                }
                assert!(!suyo.contains("secreta"), "{suyo}");
            }
        }
    }

    #[test]
    fn lo_escrito_solo_sigue_si_es_el_mismo_servidor_que_pasa_a_cifrar() {
        assert!(solo_pasa_a_cifrar(
            "http://a.example/x",
            "https://a.example/y"
        ));
        for (de, a) in [
            ("https://a.example/x", "http://a.example/x"),
            ("http://a.example/x", "https://b.example/x"),
            ("http://a.example/x", "https://a.example:8443/x"),
            ("http://a.example:8080/x", "https://a.example/x"),
        ] {
            assert!(!solo_pasa_a_cifrar(de, a), "{de} → {a}");
        }
    }

    #[tokio::test]
    async fn una_fuente_no_puede_mandar_la_peticion_a_la_red_de_casa() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let escucha = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind");
        let puerto = escucha.local_addr().expect("puerto").port();
        let visto = Arc::new(Mutex::new(Vec::new()));
        let anotar = visto.clone();
        tokio::spawn(async move {
            while let Ok((mut s, _)) = escucha.accept().await {
                let mut leido = vec![0; 4096];
                let n = s.read(&mut leido).await.unwrap_or(0);
                let peticion = String::from_utf8_lossy(&leido[..n]).into_owned();
                let ruta = peticion.split(' ').nth(1).unwrap_or_default().to_owned();
                anotar.lock().expect("lock").push(ruta.clone());
                let respuesta = if ruta == "/fin" {
                    "HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok".to_owned()
                } else {
                    let adonde = if ruta == "/cerca" {
                        "/fin".to_owned()
                    } else {
                        format!("http://127.0.0.1:{puerto}/fin")
                    };
                    format!(
                        "HTTP/1.1 302 Found\r\nLocation: {adonde}\r\nContent-Length: 0\r\n\
                         Connection: close\r\n\r\n"
                    )
                };
                let _ = s.write_all(respuesta.as_bytes()).await;
            }
        });
        let transporte = ReqwestTransport::new(Duration::from_secs(5), None);
        // Hace de servidor de Internet.
        transporte.pin("fuente.example", &format!("127.0.0.1:{puerto}"));
        let pedir = |url: String| transporte.get(Request::get(&url, vec![]));

        let fallo = pedir(format!("http://fuente.example:{puerto}/lejos")).await;
        assert!(fallo.is_err(), "{fallo:?}");
        assert_eq!(*visto.lock().expect("lock"), ["/lejos"]);

        let cerca = pedir(format!("http://fuente.example:{puerto}/cerca"))
            .await
            .expect("mismo servidor");
        assert_eq!(cerca.body, b"ok");
        // Una fuente de Internet no llega ni aunque sea su DNS el que la mande.
        let publico = ReqwestTransport::new(Duration::from_secs(5), None).solo_publico();
        let antes = visto.lock().expect("lock").len();
        for servidor in ["localhost", "127.0.0.1"] {
            let url = format!("http://{servidor}:{puerto}/fin");
            assert!(publico.get(Request::get(&url, vec![])).await.is_err());
        }
        // Un nombre que lleva a este Mac, como el que podría dar un DNS con mala idea.
        for (solo_publico, llega) in [(true, false), (false, true)] {
            let nombres = Nombres {
                interfaz: None,
                solo_publico,
                plazo: Duration::from_secs(5),
            };
            let nombre = "localhost".parse().expect("nombre");
            let hallado = reqwest::dns::Resolve::resolve(&nombres, nombre).await;
            assert_eq!(hallado.is_ok(), llega);
        }
        assert_eq!(visto.lock().expect("lock").len(), antes);
        // Un indexador propio sí puede moverse por la red de casa.
        let propio = pedir(format!("http://localhost:{puerto}/lejos"))
            .await
            .expect("indexador propio");
        assert_eq!(propio.body, b"ok");
    }

    #[test]
    fn lo_que_se_dice_de_un_fallo() {
        assert_eq!(
            SourceError::Blocked {
                status: 503,
                server: "ddos-guard".to_owned()
            }
            .message(),
            "su servidor no deja pasar ahora"
        );
        assert_eq!(
            SourceError::RateLimited {
                retry_after: Some(Duration::from_secs(90))
            }
            .message(),
            "demasiadas consultas seguidas"
        );
    }

    #[test]
    fn ningun_error_de_una_fuente_repite_lo_que_vino_de_fuera() {
        const AJENO: &str = "connection refused (os error 61) token=abc123 /Users/yo";
        let todos = [
            SourceError::Transport(TransportError::Other(AJENO.to_owned())),
            SourceError::Transport(TransportError::Timeout {
                url: AJENO.to_owned(),
            }),
            SourceError::BloqueadaAqui,
            SourceError::Blocked {
                status: 503,
                server: AJENO.to_owned(),
            },
            SourceError::RateLimited { retry_after: None },
            SourceError::Challenge,
            SourceError::Http { status: 500 },
            SourceError::Parse(AJENO.to_owned()),
            SourceError::Broken,
            SourceError::InvalidTorrent(AJENO.to_owned()),
            SourceError::InvalidTorrent(format!("{BLOQUEADA}: {AJENO}")),
        ];
        for error in todos {
            // Si aparece una clase nueva, esto deja de compilar hasta que entre en la lista.
            match error {
                SourceError::Transport(_)
                | SourceError::BloqueadaAqui
                | SourceError::Blocked { .. }
                | SourceError::RateLimited { .. }
                | SourceError::Challenge
                | SourceError::Http { .. }
                | SourceError::Parse(_)
                | SourceError::Broken
                | SourceError::InvalidTorrent(_) => {}
            }
            let dicho = error.message();
            for resto in ["refused", "os error", "abc123", "/Users", "::"] {
                assert!(!dicho.contains(resto), "{error:?}: {dicho}");
            }
        }
    }

    #[test]
    fn sanitiza_claves_en_urls_y_errores() {
        assert_eq!(
            sanitizar_url("http://127.0.0.1:9117/api?t=search&apikey=secreta%2B1&q=test#frag"),
            "http://127.0.0.1:9117/api?t=search&apikey=***&q=test#frag"
        );
        assert_eq!(
            sanitizar_texto_clave("error sending request for url (http://h/api?APIKEY=abc123&q=x)"),
            "error sending request for url (http://h/api?APIKEY=***&q=x)"
        );
    }

    #[test]
    fn valida_bencode_torrent() {
        let valido = b"d8:announce15:http://t/ann4:info4:name4:testee";
        assert!(!es_bencode_torrent(valido), "info debe ser dict");
        let torrent_ok =
            b"d8:announce16:http://t/announc4:infod4:name4:test12:piece lengthi16384eee";
        assert!(es_bencode_torrent(torrent_ok));
        assert!(!es_bencode_torrent(b""));
        assert!(!es_bencode_torrent(b"<html>no es torrent</html>"));
        assert!(!es_bencode_torrent(b"d4:name4:test1:a1:be"));
        assert!(!es_bencode_torrent(b"d4:infod4:name4:testee basura"));
        assert!(!es_bencode_torrent(b"d4:infod99999999999999999:xee"));
        assert!(!es_bencode_torrent(b"d4:infod1:aee"));
        assert!(es_bencode_torrent(
            b"d4:infod1:ad1:bi1ee5:filesld6:lengthi10e4:pathl3:a.teeeee"
        ));
    }

    /// Lo que se le ha pedido.
    type Vistas<T> = Arc<Mutex<Vec<T>>>;

    struct StubTorrent {
        respuestas: Mutex<Vec<Response>>,
        urls: Arc<Mutex<Vec<String>>>,
        peticiones: Arc<Mutex<Vec<Request>>>,
    }

    #[async_trait]
    impl HttpTransport for StubTorrent {
        async fn get(&self, request: Request) -> Result<Response, TransportError> {
            self.get_no_redirect(request).await
        }

        async fn get_no_redirect(&self, request: Request) -> Result<Response, TransportError> {
            self.urls.lock().expect("lock").push(request.url.clone());
            self.peticiones.lock().expect("lock").push(request);
            let mut cola = self.respuestas.lock().expect("lock");
            if cola.is_empty() {
                Err(TransportError::Other("sin respuestas".to_owned()))
            } else {
                Ok(cola.remove(0))
            }
        }
    }

    fn cliente_torrent(
        chain: &[&str],
        respuestas: Vec<Response>,
        max: usize,
    ) -> (SourceClient, Arc<Mutex<Vec<String>>>) {
        let (cliente, urls, _) = cliente_torrent_con_peticiones(chain, respuestas, max);
        (cliente, urls)
    }

    fn cliente_torrent_con_peticiones(
        chain: &[&str],
        respuestas: Vec<Response>,
        max: usize,
    ) -> (SourceClient, Vistas<String>, Vistas<Request>) {
        let urls = Arc::new(Mutex::new(Vec::new()));
        let peticiones = Arc::new(Mutex::new(Vec::new()));
        let cliente = SourceClient::new(SourceClientConfig {
            kind: SourceKind::Torznab,
            transport: Arc::new(StubTorrent {
                respuestas: Mutex::new(respuestas),
                urls: urls.clone(),
                peticiones: peticiones.clone(),
            }),
            chain: chain.iter().map(|s| (*s).to_owned()).collect(),
            ua: "undaload-test".to_owned(),
            policy: RetryPolicy::one_shot(),
            pacer: PacerConfig {
                concurrency: 2,
                interval: Duration::ZERO,
            },
            cache: Arc::new(Cache::new()),
            singleflight: Arc::new(Singleflight::new()),
            health: Arc::new(HealthBoard::new()),
            doh: DohResolver::new(),
            snapshots: Arc::new(SnapshotStore::new()),
            jitter_seed: 1,
        })
        .with_max_response_bytes(max);
        (cliente, urls, peticiones)
    }

    #[tokio::test]
    async fn muestra_publica_pide_solo_el_tramo_y_conserva_range_tras_redirigir() {
        let (cliente, urls, peticiones) = cliente_torrent_con_peticiones(
            &["https://index.example"],
            vec![
                Response {
                    status: 302,
                    headers: vec![(
                        "Location".to_owned(),
                        "https://cdn.example/audio.flac".to_owned(),
                    )],
                    body: vec![],
                },
                Response {
                    status: 206,
                    headers: vec![("Content-Range".to_owned(), "bytes 0-3/100".to_owned())],
                    body: b"fLaC".to_vec(),
                },
            ],
            16,
        );
        let respuesta = cliente
            .obtener_publico_con_rango("https://ficha.example/audio.flac", 0, 3)
            .await
            .expect("muestra pública acotada");
        assert_eq!(respuesta.body, b"fLaC");
        assert_eq!(
            urls.lock().expect("lock").as_slice(),
            [
                "https://ficha.example/audio.flac",
                "https://cdn.example/audio.flac"
            ]
        );
        assert_eq!(
            peticiones
                .lock()
                .expect("lock")
                .iter()
                .map(|r| r.header("Range"))
                .collect::<Vec<_>>(),
            [Some("bytes=0-3"), Some("bytes=0-3")]
        );
    }

    #[tokio::test]
    async fn muestra_publica_rechaza_un_rango_mayor_que_su_tope() {
        let (cliente, urls) = cliente_torrent(&["https://index.example"], vec![], 16);
        assert!(
            cliente
                .obtener_publico_con_rango("https://ficha.example/audio.flac", 0, 16)
                .await
                .is_err()
        );
        assert!(urls.lock().expect("lock").is_empty());
    }

    #[tokio::test]
    async fn descargar_torrent_valido_y_redireccion_magnet() {
        let torrent = b"d4:infod4:name4:test12:piece lengthi16384eee".to_vec();
        let (cliente, _) = cliente_torrent(
            &["https://index.example"],
            vec![
                Response {
                    status: 302,
                    headers: vec![("Location".to_owned(), "/archivo/1.torrent".to_owned())],
                    body: vec![],
                },
                Response {
                    status: 200,
                    headers: vec![],
                    body: torrent.clone(),
                },
            ],
            1024,
        );
        assert_eq!(
            cliente
                .descargar_torrent("https://index.example/dl/1")
                .await
                .expect("torrent"),
            Obtenido::Torrent(torrent)
        );

        let magnet = "magnet:?xt=urn:btih:08ada5a7a6183aae1e09d831df6748d566095a10&dn=Sintel";
        let (cliente_m, _) = cliente_torrent(
            &["https://index.example"],
            vec![Response {
                status: 302,
                headers: vec![("Location".to_owned(), magnet.to_owned())],
                body: vec![],
            }],
            1024,
        );
        assert_eq!(
            cliente_m
                .descargar_torrent("https://index.example/dl/2")
                .await
                .expect("magnet"),
            Obtenido::Magnet(magnet.to_owned())
        );
    }

    /// Lo que se pide a Gutenberg viene de Gutenberg: ni un dominio que se le parece ni otro cualquiera.
    #[tokio::test]
    async fn gutenberg_no_puede_mandar_a_otra_web() {
        const LIBRO: &str = "https://www.gutenberg.org/ebooks/2000.epub3.images";
        let salto = |destino: &str| Response {
            status: 302,
            headers: vec![("Location".to_owned(), destino.to_owned())],
            body: vec![],
        };
        for destino in [
            "https://otra.example/2000.epub",
            "https://gutenberg.org.otra.example/2000.epub",
            "https://migutenberg.org/2000.epub",
            "//otra.example/2000.epub",
        ] {
            let (cliente, urls) =
                cliente_torrent(&["https://index.example"], vec![salto(destino)], 1024);
            let fuera = matches!(
                cliente.obtener_publico(LIBRO).await,
                Err(SourceError::InvalidTorrent(motivo)) if motivo == FUERA_DE_SU_WEB
            );
            assert!(fuera, "{destino}");
            assert_eq!(
                urls.lock().expect("lock").len(),
                1,
                "a la otra no se le pide nada"
            );
        }
        let suyo = Response {
            status: 200,
            headers: vec![],
            body: b"PK".to_vec(),
        };
        let (cliente, _) = cliente_torrent(
            &["https://index.example"],
            vec![salto("/cache/epub/2000/pg2000-images-3.epub"), suyo],
            1024,
        );
        assert_eq!(
            cliente
                .obtener_publico(LIBRO)
                .await
                .expect("sigue en casa")
                .body,
            b"PK"
        );
        assert!(!sale_de_su_web(
            "https://otra.example/a",
            "https://mas.example/b"
        ));
    }

    /// El catálogo de Gutenberg se trae así, y en su propia tarea: se decía que no se le había preguntado.
    #[tokio::test]
    async fn lo_que_se_trae_en_otra_tarea_tambien_cuenta_como_preguntado() {
        let bien = || Response {
            status: 200,
            headers: Vec::new(),
            body: b"si".to_vec(),
        };
        let kind = SourceKind::Torznab;
        for lleva_la_pregunta in [true, false] {
            let (cliente, urls) = cliente_torrent(&["https://index.example"], vec![bien()], 1024);
            let trae = async move { cliente.obtener_publico("https://ficha.example/v").await };
            let consulta = async move {
                if lleva_la_pregunta {
                    tokio::spawn(con_la_pregunta(trae)).await
                } else {
                    tokio::spawn(trae).await
                }
            };
            let (fin, le_ha_preguntado) = de_verdad(kind, consulta).await;
            assert!(fin.expect("acaba").is_ok());
            assert_eq!(le_ha_preguntado, lleva_la_pregunta);
            assert_eq!(urls.lock().expect("lock").len(), 1);
        }
    }

    #[tokio::test]
    async fn obtener_publico_exige_https_y_direccion_publica_en_cada_salto() {
        for url in [
            "http://ficha.example/v",
            "https://127.0.0.1/v",
            "https://localhost/v",
        ] {
            let (cliente, urls) = cliente_torrent(&["https://index.example"], vec![], 1024);
            assert!(cliente.obtener_publico(url).await.is_err(), "{url}");
            assert!(urls.lock().expect("lock").is_empty(), "{url}");
        }
        for destino in ["http://ficha.example/v", "https://192.168.1.1/v"] {
            let (cliente, urls) = cliente_torrent(
                &["https://index.example"],
                vec![Response {
                    status: 302,
                    headers: vec![("Location".to_owned(), destino.to_owned())],
                    body: vec![],
                }],
                1024,
            );
            assert!(
                cliente
                    .obtener_publico("https://ficha.example/v")
                    .await
                    .is_err(),
                "{destino}"
            );
            assert_eq!(urls.lock().expect("lock").len(), 1, "{destino}");
        }
        let (cliente, _) = cliente_torrent(
            &["https://index.example"],
            vec![Response {
                status: 200,
                headers: vec![],
                body: b"{}".to_vec(),
            }],
            1024,
        );
        let respuesta = cliente
            .obtener_publico("https://ficha.example/v")
            .await
            .expect("ficha");
        assert_eq!(respuesta.body, b"{}");
    }

    /// Lo que se envía a un servidor no acaba en otro, y detrás de un formulario la respuesta se pide como siempre.
    #[tokio::test]
    async fn un_formulario_se_envia_una_vez_y_a_nadie_mas() {
        let contesta = |status, lleva: &str| Response {
            status,
            headers: vec![("location".into(), lleva.into())],
            body: b"hola".to_vec(),
        };
        for (status, lleva, bien, hechas) in [
            (303, "/r", true, 2),
            (302, "https://otra.example/r", true, 2),
            (307, "https://otra.example/r", false, 1),
            (303, "https://192.168.1.1/r", false, 1),
            (303, "http://otra.example/r", false, 1),
            (303, "http://a.example/r", true, 2),
        ] {
            let (cliente, _, peticiones) = cliente_torrent_con_peticiones(
                &["https://a.example"],
                vec![contesta(status, lleva), contesta(200, "")],
                1_000,
            );
            let fin = cliente
                .preguntar_publico("https://a.example/b", Some("q=faros"), None)
                .await;
            assert_eq!(fin.is_ok(), bien, "{status} {lleva}: {fin:?}");
            let suyas = peticiones.lock().expect("lista").clone();
            assert_eq!(suyas.len(), hechas, "{status} {lleva}");
            assert_eq!(suyas[0].cuerpo.as_deref(), Some("q=faros"));
            assert_eq!(
                suyas[0].header("content-type"),
                Some("application/x-www-form-urlencoded")
            );
            assert!(
                suyas[1..]
                    .iter()
                    .all(|r| r.metodo == Method::Get && r.cuerpo.is_none()),
                "{suyas:?}"
            );
        }
    }

    /// Con lo que se entra en un servidor no le llega a otro, aunque él mande allí, ni se queda escrito en ningún sitio.
    #[tokio::test]
    async fn lo_que_dice_quien_es_la_persona_solo_va_a_su_servidor() {
        let propias = Propias {
            origenes: vec!["https://a.example".into()],
            cabeceras: vec![("Cookie".into(), "sid=secreto".into())],
            parametro: Some(("apikey".into(), "secreta".into())),
        };
        assert!(!format!("{propias:?}").contains("secret"));
        for (url, lleva, suyas) in [
            ("https://a.example/b", "/r", vec![true, true]),
            (
                "https://a.example/b",
                "https://b.example/r",
                vec![true, false],
            ),
            (
                "https://a.example/b",
                "https://a.example:8443/r",
                vec![true, false],
            ),
            (
                "https://www.a.example/b",
                "https://a.example/r",
                vec![false, true],
            ),
        ] {
            let contesta = |status| Response {
                status,
                headers: vec![("location".into(), lleva.into())],
                body: Vec::new(),
            };
            let (cliente, _, peticiones) =
                cliente_torrent_con_peticiones(&[], vec![contesta(302), contesta(200)], 1_000);
            let (direccion, _) = cliente
                .preguntar_publico(url, None, Some(&propias))
                .await
                .expect("contesta");
            assert!(!direccion.contains("secreta"), "{direccion}");
            let hechas = peticiones.lock().expect("lista").clone();
            let llegan: Vec<bool> = hechas
                .iter()
                .map(|r| r.header("cookie").is_some())
                .collect();
            assert_eq!(llegan, suyas, "{lleva}");
            let claves: Vec<bool> = hechas.iter().map(|r| r.url.contains("secreta")).collect();
            assert_eq!(claves, suyas, "{lleva}");
        }
    }

    /// Se llame como se llame, lo guardado no sale en un error, y a otra web no llega ni aunque la redirección lo lleve puesto.
    #[tokio::test]
    async fn lo_guardado_no_sale_en_un_error_ni_en_una_redireccion() {
        const VALOR: &str = "s3cr/t o&x";
        let propias = Propias {
            origenes: vec!["https://a.example".into()],
            cabeceras: vec![("Cookie".into(), "sid=galleta-larga; n=1".into())],
            parametro: Some(("key".into(), VALOR.into())),
        };
        let tapado = |e: &str| !["s3cr", "galleta-larga"].iter().any(|s| e.contains(s));
        let pedida = propias.con_clave("https://a.example/b?q=faros");
        for error in [
            TransportError::Timeout {
                url: pedida.clone(),
            },
            TransportError::Connect {
                url: pedida.clone(),
                message: format!("no contesta {pedida}, con sid=galleta-larga"),
            },
            TransportError::Other(format!("con {VALOR}")),
        ] {
            let dicho = format!("{:?}", propias.tapar_en(SourceError::Transport(error)));
            assert!(tapado(&dicho), "{dicho}");
        }
        assert!(sanitizar_url("https://a.example/b?key=secreto&q=1").ends_with("key=***&q=1"));
        let suya = pedida.split_once("key=").expect("va").1;
        // A sí misma con la clave puesta: se sigue, y la dirección que se devuelve no la lleva.
        for (lleva, sigue) in [
            (format!("https://a.example/r?key={suya}&p=2"), true),
            (format!("https://b.example/r?key={suya}"), false),
            (format!("https://b.example/r?otra={suya}"), false),
            (format!("https://b.example/{suya}/r"), false),
            ("https://b.example/r?key=otra".to_owned(), true),
        ] {
            let contesta = |status| Response {
                status,
                headers: vec![("location".into(), lleva.clone())],
                body: Vec::new(),
            };
            let (cliente, _, hechas) =
                cliente_torrent_con_peticiones(&[], vec![contesta(302), contesta(200)], 1_000);
            let fin = cliente
                .preguntar_publico("https://a.example/b", None, Some(&propias))
                .await;
            assert_eq!(fin.is_ok(), sigue, "{lleva}");
            assert!(tapado(&format!("{fin:?}").replace(&lleva, "")), "{fin:?}");
            if let Ok((direccion, _)) = fin {
                assert!(tapado(&direccion), "{direccion}");
            }
            let fuera = |r: &Request| r.url.starts_with("https://b.example") && !tapado(&r.url);
            assert!(!hechas.lock().expect("lista").iter().any(fuera), "{lleva}");
        }
    }

    /// Corta, escapada o partida por donde sea: a otro servidor no va, y a lo que se le parece no se le hace caso.
    #[tokio::test]
    async fn una_redireccion_no_lleva_la_clave_a_otro_servidor_vaya_donde_vaya() {
        let con = |clave: &str| Propias {
            origenes: vec!["https://a.example".into()],
            cabeceras: Vec::new(),
            parametro: Some(("key".into(), clave.into())),
        };
        for (clave, lleva, sigue) in [
            (
                "secreto",
                "https://b.example/%73%65%63%72%65%74%6f/r",
                false,
            ),
            ("abc", "https://b.example/abc/r", false),
            ("abc", "https://b.example/r?x=1#abc", false),
            ("abc", "https://b.example/r-abc.txt", false),
            ("abc", "https://b.example/%61%62%63/r", false),
            ("abc", "https://abc.b.example/r", false),
            ("abc", "https://abc@b.example/r", false),
            ("aBc", "https://abc.b.example/r", false),
            ("abc", "https://b.example/abcdario/r", true),
            ("secreto", "https://b.example/%2573%2565creto/r", false),
            ("secreto", "https://b.example/r?a=xx%73ecretoxx", false),
            ("secreto", "https://secreto.b.example/r", false),
            ("a/b+c=", "https://b.example/r?t=a%2Fb%2Bc%3D", false),
            ("a/b+c=", "https://b.example/a/b+c=", false),
            ("ñandú", "https://b.example/%C3%B1and%C3%BA", false),
            ("secreto", "https://b.example/otra/cosa?p=2", true),
        ] {
            let contesta = |status| Response {
                status,
                headers: vec![("location".into(), lleva.into())],
                body: Vec::new(),
            };
            let (cliente, _, hechas) =
                cliente_torrent_con_peticiones(&[], vec![contesta(302), contesta(200)], 1_000);
            let fin = cliente
                .preguntar_publico("https://a.example/b", None, Some(&con(clave)))
                .await;
            assert_eq!(fin.is_ok(), sigue, "{clave} en {lleva}");
            let cuantas = hechas.lock().expect("lista").len();
            assert_eq!(cuantas, 1 + usize::from(sigue), "{clave} en {lleva}");
        }
    }

    /// Lo que por su nombre es una clave no se escribe en un error ni en el diario.
    #[test]
    fn ninguna_clave_se_queda_a_la_vista_por_su_nombre() {
        for nombre in [
            "authorization",
            "Authorization",
            "auth",
            "key",
            "secret",
            "x-token",
            "sid",
        ] {
            let url = format!("https://a.example/api?{nombre}=secreto&q=faros");
            assert!(!sanitizar_url(&url).contains("secreto"), "{nombre}");
            let dicho = format!("error sending request for url ({url})");
            let limpio = sanitizar_texto_clave(&dicho);
            assert!(!limpio.contains("secreto"), "{limpio}");
            assert!(limpio.ends_with("&q=faros)"), "{limpio}");
        }
        for igual in [
            "https://a.example/?author=ana&authors=luis&q=faros",
            "no contesta: a = b, c=d y ñ=1",
        ] {
            assert_eq!(sanitizar_texto_clave(igual), igual);
            assert_eq!(sanitizar_url(igual), igual);
        }
    }

    /// Mudarse es para siempre: de una redirección de paso no se fía nadie, y a la red de casa no lleva ninguna.
    #[tokio::test]
    async fn se_sabe_si_una_web_se_ha_mudado_para_siempre() {
        let manda = |status, adonde: &str| Response {
            status,
            headers: vec![("location".into(), adonde.into())],
            body: Vec::new(),
        };
        let bien = || Response {
            status: 200,
            headers: Vec::new(),
            body: b"hola".to_vec(),
        };
        for (pasos, siempre) in [
            (vec![manda(301, "https://nueva.example/"), bien()], true),
            (
                vec![
                    manda(302, "/inicio"),
                    manda(308, "https://nueva.example/"),
                    bien(),
                ],
                true,
            ),
            (vec![manda(302, "https://nueva.example/"), bien()], false),
            (
                vec![
                    manda(301, "https://paso.example/"),
                    manda(307, "https://nueva.example/"),
                    bien(),
                ],
                false,
            ),
        ] {
            let (cliente, _, _) = cliente_torrent_con_peticiones(&[], pasos, 1_000);
            let fin = cliente
                .seguir_la_mudanza("https://vieja.example/")
                .await
                .expect("llega");
            assert_eq!((&*fin.0, fin.2), ("https://nueva.example/", siempre));
        }
        for casa in [
            "https://192.168.1.1/",
            "http://nueva.example/",
            "https://127.0.0.1/",
        ] {
            let (cliente, _, hechas) =
                cliente_torrent_con_peticiones(&[], vec![manda(301, casa), bien()], 1_000);
            assert!(
                cliente
                    .seguir_la_mudanza("https://vieja.example/")
                    .await
                    .is_err(),
                "{casa}"
            );
            assert_eq!(hechas.lock().expect("lista").len(), 1);
        }
    }

    #[test]
    fn la_que_cierra_sin_despedirse_vale_si_ha_llegado_entera() {
        #[derive(Debug)]
        struct Fuera(std::io::Error);
        impl fmt::Display for Fuera {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("error decoding response body")
            }
        }
        impl std::error::Error for Fuera {
            fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
                Some(&self.0)
            }
        }
        let con = |motivo: &str| Fuera(std::io::Error::other(motivo.to_owned()));
        assert!(cierra_sin_despedirse(&con(
            "peer closed connection without sending TLS close_notify"
        )));
        assert!(!cierra_sin_despedirse(&con("corrupt deflate stream")));
        for si in ["<html>…</html>\n", "{\"a\":[1]}", "\n<rss></rss>"] {
            assert!(acaba_bien(si.as_bytes()), "{si}");
        }
        for si in [
            "<?xml version=\"1.0\"?><!-- a --><feed><entry></entry></feed>",
            "<!DOCTYPE html><HTML><header></header></HTML> <!-- en 0,1 s -->",
        ] {
            assert!(acaba_bien(si.as_bytes()), "{si}");
        }
        for no in [
            "<html><p>a medi",
            "{\"a\":[1",
            "",
            "d4:infod4:name4:teste",
            // Parecen acabadas: su última letra cierra algo, pero no lo primero.
            "{\"a\":{}",
            "[{\"a\":1}",
            "<rss><item></item>",
            "<html><body></body>",
            "<div><div></div>",
            "<!doctype html>",
        ] {
            assert!(!acaba_bien(no.as_bytes()), "{no}");
        }
    }

    /// El permiso es para el servidor que ha escrito la persona, con su puerto: ni él, ni una web, ni su nombre llevan a otro.
    #[tokio::test]
    async fn del_servidor_de_casa_no_se_sale() {
        const CASA: &str = "http://192.168.1.5:8080";
        let manda = |adonde: &str| Response {
            status: 302,
            headers: vec![("location".into(), adonde.into())],
            body: Vec::new(),
        };
        let bien = || Response {
            status: 200,
            headers: Vec::new(),
            body: b"hola".to_vec(),
        };
        for (url, adonde, llega) in [
            ("http://192.168.1.5:8080/b", "/otra", true),
            (
                "http://192.168.1.5:8080/b",
                "http://192.168.1.5:9090/",
                false,
            ),
            ("http://192.168.1.5:8080/b", "http://192.168.1.1/", false),
            ("http://192.168.1.5:8080/b", "https://ejemplo.org/", false),
        ] {
            let (cliente, _, hechas) =
                cliente_torrent_con_peticiones(&[], vec![manda(adonde), bien()], 1_000);
            let fin = cliente
                .preguntar_en_casa(Method::Get, url, None, None, CASA)
                .await;
            assert_eq!(fin.is_ok(), llega, "{adonde}");
            assert_eq!(
                hechas.lock().expect("lista").len(),
                1 + usize::from(llega),
                "{adonde}"
            );
        }
        // Una web de Internet no lleva a ese servidor, aunque la persona lo tenga puesto.
        let (cliente, _, hechas) =
            cliente_torrent_con_peticiones(&[], vec![manda(CASA), bien()], 1_000);
        assert!(
            cliente
                .preguntar_publico("https://ejemplo.org/b", None, None)
                .await
                .is_err()
        );
        assert_eq!(hechas.lock().expect("lista").len(), 1);
        // Su nombre, dicho por otro, puede acabar en cualquier sitio.
        let son = |ips: &[&str]| {
            todas_de_casa(
                ips.iter()
                    .map(|ip| SocketAddr::new(ip.parse().expect("ip"), 80)),
            )
        };
        assert!(son(&["192.168.1.5", "fe80::1"]).is_some());
        assert!(son(&["192.168.1.5", "93.184.216.34"]).is_none());
        assert!(son(&["93.184.216.34"]).is_none() && son(&[]).is_none());
    }

    #[tokio::test]
    async fn head_publico_con_retry_after_es_una_pausa() {
        let (cliente, urls) = cliente_torrent(
            &["https://index.example"],
            vec![Response {
                status: 503,
                headers: vec![("Retry-After".to_owned(), "90".to_owned())],
                body: vec![],
            }],
            1024,
        );

        assert_eq!(
            cliente.head_publico("https://index.example/archivo").await,
            Err(SourceError::RateLimited {
                retry_after: Some(Duration::from_secs(90))
            })
        );
        assert_eq!(urls.lock().expect("lock").len(), 1);
    }

    #[tokio::test]
    async fn descargar_torrent_bloquea_loopback_salvo_base_local() {
        let torrent = b"d4:infod4:name4:test12:piece lengthi16384eee".to_vec();
        let (remoto, urls_remoto) = cliente_torrent(
            &["https://index.example"],
            vec![Response {
                status: 302,
                headers: vec![(
                    "Location".to_owned(),
                    "http://127.0.0.1:9117/secret.torrent".to_owned(),
                )],
                body: vec![],
            }],
            1024,
        );
        let err = remoto
            .descargar_torrent("https://index.example/dl/1")
            .await
            .expect_err("loopback bloqueado");
        assert!(
            err.message().contains("apunta a tu propia red"),
            "{}",
            err.message()
        );
        assert_eq!(urls_remoto.lock().expect("lock").len(), 1);

        let (local, _) = cliente_torrent(
            &["http://127.0.0.1:9117"],
            vec![Response {
                status: 200,
                headers: vec![],
                body: torrent.clone(),
            }],
            1024,
        );
        assert_eq!(
            local
                .descargar_torrent("http://127.0.0.1:9117/dl/1.torrent")
                .await
                .expect("local permitido"),
            Obtenido::Torrent(torrent)
        );

        // Rechaza no-bencode y esquemas inválidos y exceso de tamaño.
        let (invalido, _) = cliente_torrent(
            &["https://index.example"],
            vec![Response {
                status: 200,
                headers: vec![],
                body: b"<html>error</html>".to_vec(),
            }],
            1024,
        );
        assert!(matches!(
            invalido.descargar_torrent("https://index.example/x").await,
            Err(SourceError::InvalidTorrent(_))
        ));
        assert!(matches!(
            invalido
                .descargar_torrent("ftp://index.example/x.torrent")
                .await,
            Err(SourceError::InvalidTorrent(_))
        ));
        let (grande, _) = cliente_torrent(
            &["https://index.example"],
            vec![Response {
                status: 200,
                headers: vec![],
                body: vec![b'd'; 200],
            }],
            100,
        );
        assert!(matches!(
            grande.descargar_torrent("https://index.example/big").await,
            Err(SourceError::Transport(
                TransportError::ResponseTooLarge { .. }
            ))
        ));
    }

    #[tokio::test]
    async fn reqwest_transport_corta_cuerpo_y_gzip_grande() {
        use std::io::{Read, Write};
        use std::net::TcpListener;

        // 97 bytes gzip → 65536 bytes descomprimidos ('A' * 65536).
        const GZIP_64K: [u8; 97] = [
            31, 139, 8, 0, 0, 0, 0, 0, 2, 255, 237, 193, 129, 0, 0, 0, 0, 128, 32, 182, 253, 165,
            22, 169, 10, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
            0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
            0, 0, 0, 0, 0, 0, 0, 0, 0, 106, 128, 6, 155, 160, 0, 0, 1, 0,
        ];

        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let addr = listener.local_addr().expect("addr");
        let handle = std::thread::spawn(move || {
            for _ in 0..2 {
                let (mut stream, _) = listener.accept().expect("accept");
                let mut req_buf = [0u8; 1024];
                let n = stream.read(&mut req_buf).unwrap_or(0);
                let req = String::from_utf8_lossy(&req_buf[..n]);
                if req.contains("GET /gzip ") {
                    let header = format!(
                        "HTTP/1.1 200 OK\r\nContent-Encoding: gzip\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        GZIP_64K.len()
                    );
                    let _ = stream.write_all(header.as_bytes());
                    let _ = stream.write_all(&GZIP_64K);
                } else {
                    let body = vec![b'X'; 4096];
                    let header = format!(
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        body.len()
                    );
                    let _ = stream.write_all(header.as_bytes());
                    let _ = stream.write_all(&body);
                }
            }
        });

        let transport =
            ReqwestTransport::new(Duration::from_secs(5), None).with_max_response_bytes(1024);

        let err_raw = transport
            .get(Request::get(format!("http://{addr}/raw"), vec![]))
            .await
            .expect_err("raw supera 1 KiB");
        assert!(
            matches!(
                err_raw,
                TransportError::ResponseTooLarge { limit: 1024, .. }
            ),
            "{err_raw:?}"
        );

        let err_gzip = transport
            .get(Request::get(format!("http://{addr}/gzip"), vec![]))
            .await
            .expect_err("gzip descomprimido supera 1 KiB");
        assert!(
            matches!(
                err_gzip,
                TransportError::ResponseTooLarge { limit: 1024, .. }
            ),
            "{err_gzip:?}"
        );

        let _ = handle.join();
    }

    type RegistroLlamadas = Arc<Mutex<Vec<(String, Option<String>)>>>;

    struct StubDns {
        resuelto: Result<Option<SocketAddr>, TransportError>,
        pins: Arc<Mutex<Vec<(String, String)>>>,
        llamadas: RegistroLlamadas,
        respuestas: Mutex<Vec<Response>>,
    }

    #[async_trait]
    impl HttpTransport for StubDns {
        async fn get(&self, request: Request) -> Result<Response, TransportError> {
            self.get_no_redirect(request).await
        }

        async fn get_no_redirect(&self, request: Request) -> Result<Response, TransportError> {
            let etag = request.header("if-none-match").map(str::to_owned);
            self.llamadas
                .lock()
                .expect("lock")
                .push((request.url, etag));
            let mut cola = self.respuestas.lock().expect("lock");
            if cola.is_empty() {
                Err(TransportError::Other("sin respuestas".to_owned()))
            } else {
                Ok(cola.remove(0))
            }
        }

        async fn resolver_y_verificar_publico(
            &self,
            _host: &str,
            _port: u16,
        ) -> Result<Option<SocketAddr>, TransportError> {
            self.resuelto.clone()
        }

        fn pin(&self, host: &str, ip: &str) {
            self.pins
                .lock()
                .expect("lock")
                .push((host.to_owned(), ip.to_owned()));
        }
    }

    /// No se llega a ninguna web; la conexión bloquea las que se le digan.
    struct SinLlegar {
        bloquea: bool,
        pedidas: Arc<Mutex<Vec<String>>>,
    }

    #[async_trait]
    impl HttpTransport for SinLlegar {
        async fn get(&self, request: Request) -> Result<Response, TransportError> {
            self.pedidas.lock().expect("lock").push(request.url.clone());
            Err(TransportError::Connect {
                url: request.url,
                message: "certificado de otro".to_owned(),
            })
        }

        async fn lleva_a_un_bloqueo(&self, host: &str) -> bool {
            self.bloquea && host == "fuente.example"
        }
    }

    #[tokio::test]
    async fn una_web_bloqueada_lo_dice_y_se_le_pregunta_igual_que_a_una_caida() {
        let mirar = async |bloquea| {
            let pedidas = Arc::new(Mutex::new(Vec::new()));
            let cliente = SourceClient::new(SourceClientConfig {
                kind: SourceKind::Kiwix,
                transport: Arc::new(SinLlegar {
                    bloquea,
                    pedidas: pedidas.clone(),
                }),
                chain: vec!["https://fuente.example".to_owned()],
                ua: crate::agente(),
                policy: RetryPolicy::one_shot(),
                pacer: PacerConfig {
                    concurrency: 1,
                    interval: Duration::ZERO,
                },
                cache: Arc::new(Cache::new()),
                singleflight: Arc::new(Singleflight::new()),
                health: Arc::new(HealthBoard::new()),
                doh: DohResolver::new(),
                snapshots: Arc::new(SnapshotStore::new()),
                jitter_seed: 1,
            });
            let mut errores = Vec::new();
            for _ in 0..4 {
                errores.push(cliente.get("/x").await.expect_err("no se llega"));
            }
            let pedidas = pedidas.lock().expect("lock").clone();
            (errores, pedidas)
        };
        let (bloqueada, sus_peticiones) = mirar(true).await;
        // También la cuarta, que ya la encuentra en pausa.
        assert_eq!(bloqueada, vec![SourceError::BloqueadaAqui; 4]);
        let (caida, las_de_una_caida) = mirar(false).await;
        assert!(matches!(caida[0], SourceError::Transport(_)));
        assert_eq!(caida[3], SourceError::Broken);
        // Decirlo no cambia por dónde se pregunta ni cuántas veces.
        assert_eq!(sus_peticiones, las_de_una_caida);
    }

    #[tokio::test]
    async fn dos_fuentes_no_repiten_la_misma_peticion_cacheada() {
        let llamadas = Arc::new(Mutex::new(Vec::new()));
        let transporte = Arc::new(StubDns {
            resuelto: Ok(None),
            pins: Arc::new(Mutex::new(Vec::new())),
            llamadas: llamadas.clone(),
            respuestas: Mutex::new(vec![Response {
                status: 200,
                headers: vec![],
                body: b"resultado compartible".to_vec(),
            }]),
        });
        let cache = Arc::new(Cache::new());
        let singleflight = Arc::new(Singleflight::new());
        let snapshots = Arc::new(SnapshotStore::new());
        let configurar = |kind| {
            SourceClient::new(SourceClientConfig {
                kind,
                transport: transporte.clone(),
                chain: vec!["https://example.test".to_owned()],
                ua: crate::agente(),
                policy: RetryPolicy::one_shot(),
                pacer: PacerConfig {
                    concurrency: 1,
                    interval: Duration::ZERO,
                },
                cache: cache.clone(),
                singleflight: singleflight.clone(),
                health: Arc::new(HealthBoard::new()),
                doh: DohResolver::new(),
                snapshots: snapshots.clone(),
                jitter_seed: 1,
            })
        };
        let una = configurar(SourceKind::WikimediaCommons);
        let otra = configurar(SourceKind::Wikisource);
        let respuesta = una
            .get("/api/search?q=misma")
            .await
            .expect("respuesta inicial");
        let repetida = otra
            .get("/api/search?q=misma")
            .await
            .expect("respuesta cacheada");
        assert_eq!(respuesta.body, repetida.body);
        assert_eq!(llamadas.lock().expect("lock").len(), 1);
        // Servido de la copia, nadie le ha preguntado: solo cuenta lo que se le pregunta a ella, y entonces la copia no vale.
        let ruta = "/api/search?q=misma";
        let (_, le_ha_preguntado) = de_verdad(SourceKind::Wikisource, una.get(ruta)).await;
        assert!(!le_ha_preguntado);
        assert_eq!(llamadas.lock().expect("lock").len(), 1);
        let (_, le_ha_preguntado) = de_verdad(SourceKind::WikimediaCommons, una.get(ruta)).await;
        assert!(le_ha_preguntado);
        assert_eq!(llamadas.lock().expect("lock").len(), 2);
    }

    /// Un catálogo de veinte megas se quedaba en la memoria después de guardarlo en el disco.
    #[tokio::test]
    async fn sin_guardar_no_se_queda_nada_en_la_memoria() {
        let llamadas = Arc::new(Mutex::new(Vec::new()));
        let catalogo = Response {
            status: 200,
            headers: vec![("ETag".to_owned(), "\"uno\"".to_owned())],
            body: b"un catalogo entero".to_vec(),
        };
        let (cache, snapshots) = (Arc::new(Cache::new()), Arc::new(SnapshotStore::new()));
        let cliente = SourceClient::new(SourceClientConfig {
            kind: SourceKind::HomebrewCasks,
            transport: Arc::new(StubDns {
                resuelto: Ok(None),
                pins: Arc::new(Mutex::new(Vec::new())),
                llamadas: llamadas.clone(),
                respuestas: Mutex::new(vec![catalogo.clone(), catalogo]),
            }),
            chain: vec!["https://example.test".to_owned()],
            ua: crate::agente(),
            policy: RetryPolicy::one_shot(),
            pacer: PacerConfig {
                concurrency: 1,
                interval: Duration::ZERO,
            },
            cache: cache.clone(),
            singleflight: Arc::new(Singleflight::new()),
            health: Arc::new(HealthBoard::new()),
            doh: DohResolver::new(),
            snapshots: snapshots.clone(),
            jitter_seed: 1,
        })
        .sin_guardar();
        for _ in 0..2 {
            let respuesta = cliente.get("/catalogo.json").await.expect("catálogo");
            assert_eq!(respuesta.body, b"un catalogo entero");
        }
        assert_eq!(llamadas.lock().expect("lock").len(), 2);
        assert!(cache.is_empty());
        let clave = cliente.clave(Method::Get, "/catalogo.json", None);
        assert!(snapshots.conocido(&clave).is_none());
    }

    #[tokio::test]
    async fn descargar_torrent_fija_dns_publico_y_bloquea_rebinding() {
        let torrent = b"d4:infod4:name4:test12:piece lengthi16384eee".to_vec();
        // Dominio que resuelve a loopback -> bloqueado antes de conectar.
        let llamadas_blk = Arc::new(Mutex::new(Vec::new()));
        let c_blk = SourceClient::new(SourceClientConfig {
            kind: SourceKind::Torznab,
            transport: Arc::new(StubDns {
                resuelto: Err(TransportError::Other(
                    "dirección DNS local/privada bloqueada".to_owned(),
                )),
                pins: Arc::new(Mutex::new(Vec::new())),
                llamadas: llamadas_blk.clone(),
                respuestas: Mutex::new(vec![]),
            }),
            chain: vec!["https://index.example".to_owned()],
            ua: "undaload-test".to_owned(),
            policy: RetryPolicy::one_shot(),
            pacer: PacerConfig {
                concurrency: 2,
                interval: Duration::ZERO,
            },
            cache: Arc::new(Cache::new()),
            singleflight: Arc::new(Singleflight::new()),
            health: Arc::new(HealthBoard::new()),
            doh: DohResolver::new(),
            snapshots: Arc::new(SnapshotStore::new()),
            jitter_seed: 1,
        });
        let err = c_blk
            .descargar_torrent("https://evil.example/a.torrent")
            .await
            .expect_err("rebinding bloqueado");
        assert!(
            err.message().contains("apunta a tu propia red"),
            "{}",
            err.message()
        );
        assert!(llamadas_blk.lock().expect("lock").is_empty());

        // Dominio que resuelve a IP pública -> fijado antes de conectar.
        let pins = Arc::new(Mutex::new(Vec::new()));
        let c_ok = SourceClient::new(SourceClientConfig {
            kind: SourceKind::Torznab,
            transport: Arc::new(StubDns {
                resuelto: Ok(Some("93.184.216.34:443".parse().expect("addr"))),
                pins: pins.clone(),
                llamadas: Arc::new(Mutex::new(Vec::new())),
                respuestas: Mutex::new(vec![Response {
                    status: 200,
                    headers: vec![],
                    body: torrent.clone(),
                }]),
            }),
            chain: vec!["https://index.example".to_owned()],
            ua: "undaload-test".to_owned(),
            policy: RetryPolicy::one_shot(),
            pacer: PacerConfig {
                concurrency: 2,
                interval: Duration::ZERO,
            },
            cache: Arc::new(Cache::new()),
            singleflight: Arc::new(Singleflight::new()),
            health: Arc::new(HealthBoard::new()),
            doh: DohResolver::new(),
            snapshots: Arc::new(SnapshotStore::new()),
            jitter_seed: 1,
        });
        assert_eq!(
            c_ok.descargar_torrent("https://public.example/a.torrent")
                .await
                .expect("ok"),
            Obtenido::Torrent(torrent)
        );
        assert_eq!(
            *pins.lock().expect("lock"),
            vec![("public.example".to_owned(), "93.184.216.34:443".to_owned())]
        );

        // Prueba real de resolver_y_verificar_publico sobre localhost.
        let real = ReqwestTransport::new(Duration::from_secs(2), None);
        assert!(
            real.resolver_y_verificar_publico("localhost", 80)
                .await
                .is_err()
        );
        assert!(
            real.resolver_y_verificar_publico("127.0.0.1", 80)
                .await
                .is_err()
        );
    }

    /// El sistema sabe quién es `localhost` y `lo0` llega hasta él: si la petición entra, es que el nombre se ha
    /// preguntado fuera de la interfaz.
    #[tokio::test]
    async fn con_una_interfaz_los_nombres_no_se_preguntan_al_sistema() {
        let escucha = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("puerto");
        let url = format!(
            "http://localhost:{}/",
            escucha.local_addr().expect("dirección").port()
        );
        for publico in [false, true] {
            let mut t = ReqwestTransport::new(Duration::from_secs(2), None)
                .with_interface(Some("lo0".to_owned()));
            if publico {
                t = t.solo_publico();
            }
            // Sin mirar antes si es de casa, que lo pararía por otro motivo.
            let cliente = t.client_for(&url).expect("cliente");
            let entra = tokio::select! {
                r = cliente.get(&url).send() => r.is_ok(),
                _ = escucha.accept() => true,
            };
            assert!(!entra, "solo_publico: {publico}");
        }
    }

    /// Los `.onion` van a otro programa de este Mac, que no sabe nada de la interfaz: con una elegida no se le pide.
    #[tokio::test]
    async fn con_una_interfaz_un_onion_no_se_pide_a_otro_programa() {
        let tor = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("puerto");
        let proxy = format!("socks5h://{}", tor.local_addr().expect("dirección"));
        for (interfaz, se_pide) in [(None, true), (Some("lo0".to_owned()), false)] {
            let t = ReqwestTransport::new(Duration::from_secs(2), Some(proxy.clone()))
                .with_interface(interfaz);
            let llega = tokio::select! {
                _ = t.get(Request::get("http://ejemplo.onion/", vec![])) => false,
                _ = tor.accept() => true,
            };
            assert_eq!(llega, se_pide);
        }
    }

    #[tokio::test]
    async fn resolver_con_interfaz_inexistente_no_usa_dns_del_sistema() {
        let t = ReqwestTransport::new(Duration::from_secs(2), None)
            .with_interface(Some("undaload_noexiste_99".to_owned()));
        let err = t
            .resolver_y_verificar_publico("example.com", 443)
            .await
            .expect_err("debe fallar en lugar de llamar a lookup_host");
        let msg = err.to_string();
        assert!(
            msg.contains("DoH") || msg.contains("undaload_noexiste_99"),
            "mensaje inesperado: {msg}"
        );
    }
}

#[cfg(test)]
mod pruebas_de_retry {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;

    #[derive(Default)]
    struct PideEsperar(Mutex<Option<Duration>>);

    #[async_trait]
    impl HttpTransport for PideEsperar {
        async fn get(&self, _: Request) -> Result<Response, TransportError> {
            Ok(Response {
                status: 503,
                headers: vec![("Retry-After".to_owned(), "90".to_owned())],
                body: Vec::new(),
            })
        }

        async fn posponer(&self, _: &str, duracion: Duration) {
            *self.0.lock().expect("lock") = Some(duracion);
        }
    }

    #[tokio::test]
    async fn retry_after_de_503_se_muestra_como_pausa() {
        for policy in [
            RetryPolicy::one_shot(),
            RetryPolicy {
                attempts: 2,
                base: Duration::ZERO,
                max: Duration::from_secs(20),
            },
        ] {
            let transporte = Arc::new(PideEsperar::default());
            let cliente = SourceClient::new(SourceClientConfig {
                kind: SourceKind::GitHub,
                transport: transporte.clone(),
                chain: vec!["https://api.github.com".to_owned()],
                ua: crate::agente(),
                policy,
                pacer: PacerConfig {
                    concurrency: 1,
                    interval: Duration::ZERO,
                },
                cache: Arc::new(Cache::new()),
                singleflight: Arc::new(Singleflight::new()),
                health: Arc::new(HealthBoard::new()),
                doh: DohResolver::new(),
                snapshots: Arc::new(SnapshotStore::new()),
                jitter_seed: 1,
            });
            assert_eq!(
                cliente.get("/search").await,
                Err(SourceError::RateLimited {
                    retry_after: Some(Duration::from_secs(90))
                })
            );
            assert_eq!(
                *transporte.0.lock().expect("lock"),
                Some(Duration::from_secs(90))
            );
        }
    }

    #[derive(Default)]
    struct PideMaxlag(AtomicUsize);

    #[async_trait]
    impl HttpTransport for PideMaxlag {
        async fn get(&self, _: Request) -> Result<Response, TransportError> {
            let intento = self.0.fetch_add(1, Ordering::SeqCst);
            Ok(if intento == 0 {
                Response {
                    status: 200,
                    headers: vec![("Retry-After".to_owned(), "1".to_owned())],
                    body: br#"{"error":{"code":"maxlag"}}"#.to_vec(),
                }
            } else {
                Response {
                    status: 200,
                    headers: vec![],
                    body: br#"{"query":{"search":[]}}"#.to_vec(),
                }
            })
        }
    }

    #[tokio::test]
    async fn maxlag_reintenta_dentro_del_plazo_de_la_busqueda() {
        let transporte = Arc::new(PideMaxlag::default());
        let compartido = Arc::new(crate::net::PorTurno::nuevo(
            transporte.clone(),
            Arc::new(crate::net::Turnos::default()),
        ));
        let cliente = SourceClient::new(SourceClientConfig {
            kind: SourceKind::Wikisource,
            transport: compartido,
            chain: vec!["https://es.wikisource.org".to_owned()],
            ua: crate::agente(),
            policy: RetryPolicy {
                attempts: 2,
                base: Duration::ZERO,
                max: Duration::from_secs(8),
            },
            pacer: PacerConfig {
                concurrency: 1,
                interval: Duration::ZERO,
            },
            cache: Arc::new(Cache::new()),
            singleflight: Arc::new(Singleflight::new()),
            health: Arc::new(HealthBoard::new()),
            doh: DohResolver::new(),
            snapshots: Arc::new(SnapshotStore::new()),
            jitter_seed: 1,
        });

        let response = cliente.get("/w/api.php?action=query").await;
        assert!(
            response.is_ok(),
            "maxlag fue confundido con resultado: {response:?}"
        );
        assert_eq!(transporte.0.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn maxlag_de_mediawiki_no_se_considera_resultado() {
        let response = Response {
            status: 200,
            headers: vec![("Retry-After".to_owned(), "2".to_owned())],
            body: br#"{"error":{"code":"maxlag"}}"#.to_vec(),
        };
        assert_eq!(espera_en_el_cuerpo(&response), Some(Duration::from_secs(5)));
        let saturado = Response {
            body: br#"{"error":{"code":"cirrussearch-too-busy-error"}}"#.to_vec(),
            ..response
        };
        assert_eq!(espera_en_el_cuerpo(&saturado), Some(Duration::from_secs(5)));
        let normal = Response {
            status: 200,
            headers: vec![],
            body: br#"{"query":{"search":[]}}"#.to_vec(),
        };
        assert_eq!(espera_en_el_cuerpo(&normal), None);
    }
}

#[cfg(test)]
mod pruebas_de_direcciones {
    use super::*;

    /// Lo que viene de Internet no puede llevar a la red de casa, se escriba la dirección como se escriba.
    #[test]
    fn una_direccion_de_casa_se_reconoce_de_todas_las_maneras() {
        for si in [
            "127.0.0.1",
            "10.1.2.3",
            "172.31.0.1",
            "192.168.1.1",
            "169.254.169.254",
            "100.64.0.1",
            "0.1.2.3",
            "224.0.0.251",
            "255.255.255.255",
            "192.0.0.8",
            "::",
            "::1",
            "fe80::1",
            "fd00::1",
            "ff02::fb",
            "::ffff:192.168.1.1",
            "::192.168.1.1",
            "64:ff9b::c0a8:101",
            "64:ff9b:1::1",
            "2002:c0a8:101::1",
        ] {
            assert!(ip_es_local(si.parse().unwrap()), "{si}");
        }
        for no in [
            "1.1.1.1",
            "172.32.0.1",
            "100.128.0.1",
            "192.0.1.1",
            "223.255.255.254",
            "2606:4700::1111",
            "::ffff:1.1.1.1",
            "64:ff9b::101:101",
            "2002:101:101::1",
        ] {
            assert!(!ip_es_local(no.parse().unwrap()), "{no}");
        }
    }
}
