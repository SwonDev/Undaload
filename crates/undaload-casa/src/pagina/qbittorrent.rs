//! Subconjunto de la API Web v2 que usan Sonarr y Radarr.
//!
//! Cada programa solo ve lo que ha pedido él, y eso consta en la base: sigue siendo suyo al reiniciar Undaload o al
//! caducar su sesión. Las peticiones terminan en `Mando`, que las devuelve al
//! hilo de la app; el servidor no accede al motor ni a carpetas de descarga directamente.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::future::Future;
use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use bytes::Bytes;
use http_body_util::BodyExt as _;
use hyper::body::{Body, Incoming};
use hyper::header::{CONTENT_LENGTH, CONTENT_TYPE, COOKIE, HOST, ORIGIN, REFERER, SET_COOKIE};
use hyper::{Method, Request, Response, StatusCode};
use serde_json::{Value, json};
use sha2::{Digest as _, Sha256};
use subtle::ConstantTimeEq as _;
use undaload_engines::store::Store;
use undaload_engines::store::programas::{DePrograma, Pedida};

use super::{QbFallo, QbOpcionesAlta, QbPide, VisitaApi, Yo};
use crate::escucha::{Quien, Respuesta, estado, lleno};

const VERSION_APP: &str = "v5.0.0";
const VERSION_API: &str = "2.11.3";
const MAX_CUERPO_NORMAL: usize = 4 * 1024;
const MAX_CUERPO_ALTA: usize = 16 * 1024 * 1024;
const MAX_ARCHIVO: usize = 12 * 1024 * 1024;
const INTENTOS: u8 = 5;
const VENTANA_INTENTOS: Duration = Duration::from_secs(10 * 60);
const MAX_VISITAS: usize = 20;
const MAX_SESIONES: usize = 32;
const CADUCA_SESION: Duration = Duration::from_secs(30 * 24 * 60 * 60);
const PLAZO_TROZO: Duration = Duration::from_secs(45);
const MAX_IPS_INTENTANDO: usize = 1024;

/// Quien ha entrado, con lo que consta de él.
struct Sesion {
    /// Quién es. Sale de la clave y del nombre del programa, y de aquí no se saca ninguna de las dos.
    de: String,
    propios: BTreeSet<String>,
    /// Altas repetidas que se presentan con una fila neutra para no revelar si la descarga existe.
    pendientes: BTreeSet<String>,
    categorias: BTreeMap<String, String>,
    categoria_de: HashMap<String, String>,
    rutas: HashMap<String, String>,
}

impl Sesion {
    fn con(de: String, consta: DePrograma) -> Self {
        let mut sesion = Self {
            de,
            propios: BTreeSet::new(),
            pendientes: BTreeSet::new(),
            categorias: consta.categorias,
            categoria_de: HashMap::new(),
            rutas: HashMap::new(),
        };
        for (hash, pedida) in consta.pedidas {
            if !pedida.categoria.is_empty() {
                sesion.categoria_de.insert(hash.clone(), pedida.categoria);
            }
            if !pedida.ruta.is_empty() {
                sesion.rutas.insert(hash.clone(), pedida.ruta);
            }
            if pedida.suya {
                sesion.propios.insert(hash);
            } else {
                sesion.pendientes.insert(hash);
            }
        }
        sesion
    }

    fn conoce(&self, hash: &str) -> bool {
        self.propios.contains(hash) || self.pendientes.contains(hash)
    }

    fn todas(&self) -> Vec<String> {
        self.propios.union(&self.pendientes).cloned().collect()
    }
}

struct Abierta {
    de: String,
    ultimo_uso: Instant,
}

struct Credenciales {
    usuario: String,
    clave: String,
}

struct Limite {
    desde: Instant,
    fallos: u8,
    bloqueado_hasta: Option<Instant>,
}

pub(super) struct Api {
    credenciales: Mutex<Credenciales>,
    /// 0 apagada, 1 solo direcciones de este Mac y 2 red de casa.
    alcance: AtomicU8,
    estado: Mutex<EstadoApi>,
    base: Store,
}

#[derive(Default)]
struct EstadoApi {
    sesiones: HashMap<String, Abierta>,
    intentos: HashMap<IpAddr, Limite>,
    visitas: Vec<VisitaApi>,
}

impl Api {
    pub fn nueva(config: super::QbittorrentConfig) -> Self {
        Self {
            credenciales: Mutex::new(Credenciales {
                usuario: config.usuario,
                clave: config.clave,
            }),
            alcance: AtomicU8::new(0),
            estado: Mutex::default(),
            base: config.base,
        }
    }

    pub fn configurar(&self, encendida: bool, red_de_casa: bool) {
        let alcance = match (encendida, red_de_casa) {
            (false, _) => 0,
            (true, false) => 1,
            (true, true) => 2,
        };
        self.alcance.store(alcance, Ordering::Release);
        if !encendida {
            let mut estado = self.estado.lock().unwrap_or_else(PoisonError::into_inner);
            estado.sesiones.clear();
        }
    }

    pub fn cambiar_clave(&self, clave: String) {
        let mut credenciales = self
            .credenciales
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        credenciales.clave = clave;
        // Lo que pidieron con la de antes ya no es de nadie: con otra clave no se puede volver a ver.
        if let Err(e) = self.base.olvidar_programas() {
            undaload_sistema::diario::anotar("casa", e);
        }
        self.estado
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .sesiones
            .clear();
    }

    fn encendida(&self) -> bool {
        self.alcance.load(Ordering::Acquire) != 0
    }

    fn permite_ip(&self, ip: IpAddr) -> bool {
        match self.alcance.load(Ordering::Acquire) {
            1 => ip.is_loopback(),
            2 => match ip {
                IpAddr::V4(ip) => ip.is_private() || ip.is_loopback(),
                IpAddr::V6(ip) => ip.is_unique_local() || ip.is_loopback(),
            },
            _ => false,
        }
    }

    pub fn visitas(&self) -> Vec<VisitaApi> {
        self.estado
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .visitas
            .clone()
    }

    fn puede_intentar(&self, ip: IpAddr, ahora: Instant) -> bool {
        let mut estado = self.estado.lock().unwrap_or_else(PoisonError::into_inner);
        estado.intentos.retain(|_, limite| {
            ahora.duration_since(limite.desde) < VENTANA_INTENTOS
                || limite.bloqueado_hasta.is_some_and(|hasta| ahora < hasta)
        });
        if !estado.intentos.contains_key(&ip) {
            if estado.intentos.len() >= MAX_IPS_INTENTANDO {
                return false;
            }
            estado.intentos.insert(
                ip,
                Limite {
                    desde: ahora,
                    fallos: 0,
                    bloqueado_hasta: None,
                },
            );
        }
        let Some(limite) = estado.intentos.get_mut(&ip) else {
            return false;
        };
        if limite.bloqueado_hasta.is_some_and(|hasta| ahora < hasta) {
            return false;
        }
        if ahora.duration_since(limite.desde) >= VENTANA_INTENTOS {
            *limite = Limite {
                desde: ahora,
                fallos: 0,
                bloqueado_hasta: None,
            };
        }
        true
    }

    fn fallo_login(&self, ip: IpAddr, ahora: Instant) -> bool {
        let mut estado = self.estado.lock().unwrap_or_else(PoisonError::into_inner);
        let Some(limite) = estado.intentos.get_mut(&ip) else {
            return true;
        };
        if ahora.duration_since(limite.desde) >= VENTANA_INTENTOS {
            limite.desde = ahora;
            limite.fallos = 0;
            limite.bloqueado_hasta = None;
        }
        limite.fallos = limite.fallos.saturating_add(1);
        if limite.fallos >= INTENTOS {
            limite.bloqueado_hasta = Some(ahora + VENTANA_INTENTOS);
            true
        } else {
            false
        }
    }

    /// Lo que consta de quien trae esa llave.
    fn sesion(&self, token: &str) -> Result<Sesion, StatusCode> {
        self.sesion_en(token, Instant::now())
    }

    fn sesion_en(&self, token: &str, ahora: Instant) -> Result<Sesion, StatusCode> {
        let de = self.quien_en(token, ahora).ok_or(StatusCode::FORBIDDEN)?;
        let consta = self.base.de_programa(&de).map_err(no_se_apunta)?;
        Ok(Sesion::con(de, consta))
    }

    /// Quién ha entrado con esa llave, si sigue valiendo.
    fn quien_en(&self, token: &str, ahora: Instant) -> Option<String> {
        let mut estado = self.estado.lock().unwrap_or_else(PoisonError::into_inner);
        estado
            .sesiones
            .retain(|_, sesion| ahora.duration_since(sesion.ultimo_uso) < CADUCA_SESION);
        let sesion = estado.sesiones.get_mut(token)?;
        sesion.ultimo_uso = ahora;
        Some(sesion.de.clone())
    }

    fn registrar(&self, token: String, ip: IpAddr, agente: String, clave: &str) -> VisitaApi {
        self.registrar_en(token, ip, agente, clave, Instant::now())
    }

    fn registrar_en(
        &self,
        token: String,
        ip: IpAddr,
        agente: String,
        clave: &str,
        ahora: Instant,
    ) -> VisitaApi {
        let de = quien_es(clave, &agente);
        let cuando = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        let visita = VisitaApi {
            programa: agente.clone(),
            ip: ip.to_string(),
            cuando,
        };
        let mut estado = self.estado.lock().unwrap_or_else(PoisonError::into_inner);
        estado
            .sesiones
            .retain(|_, sesion| ahora.duration_since(sesion.ultimo_uso) < CADUCA_SESION);
        if estado.sesiones.len() >= MAX_SESIONES
            && let Some(antigua) = estado
                .sesiones
                .iter()
                .min_by_key(|(_, sesion)| sesion.ultimo_uso)
                .map(|(token, _)| token.clone())
        {
            estado.sesiones.remove(&antigua);
        }
        estado.sesiones.insert(
            token,
            Abierta {
                de,
                ultimo_uso: ahora,
            },
        );
        estado
            .visitas
            .retain(|v| v.ip != visita.ip || v.programa != visita.programa);
        estado.visitas.insert(0, visita.clone());
        estado.visitas.truncate(MAX_VISITAS);
        visita
    }

    fn borrar_sesion(&self, token: &str) {
        self.estado
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .sesiones
            .remove(token);
    }

    /// Apunta lo que ha pedido. `nueva` es que ha entrado por él; si ya estaba, solo se recuerda que lo pidió.
    fn apuntar(
        &self,
        sesion: &Sesion,
        hash: &str,
        nueva: bool,
        categoria: &str,
        save_path: Option<&str>,
    ) -> Result<(), StatusCode> {
        let ruta = sesion.categorias.get(categoria).map(String::as_str);
        let pedida = Pedida {
            suya: nueva,
            categoria: categoria.to_owned(),
            ruta: ruta.or(save_path).unwrap_or_default().to_owned(),
        };
        self.base
            .apuntar_de_programa(&sesion.de, hash, &pedida)
            .map_err(no_se_apunta)
    }

    fn soltar(&self, sesion: &Sesion, hashes: &[String]) -> Result<(), StatusCode> {
        for hash in hashes {
            self.base
                .soltar_de_programa(&sesion.de, hash)
                .map_err(no_se_apunta)?;
        }
        Ok(())
    }
}

/// Un programa es el mismo mientras traiga la misma clave y se llame igual, aunque cambie de versión. La clave tiene
/// 256 bits al azar: de la suma no se saca.
fn quien_es(clave: &str, agente: &str) -> String {
    let programa = agente
        .split(['/', ' '])
        .next()
        .unwrap_or_default()
        .to_lowercase();
    let suma = Sha256::digest(format!("undaload programa\0{clave}\0{programa}"));
    suma.iter().map(|b| format!("{b:02x}")).collect()
}

fn no_se_apunta(motivo: impl std::fmt::Display) -> StatusCode {
    undaload_sistema::diario::anotar("casa", motivo);
    StatusCode::INTERNAL_SERVER_ERROR
}

pub(super) async fn atender(
    yo: &Yo,
    api: &Api,
    peticion: Request<Incoming>,
    quien: Quien,
    aqui: &str,
) -> Respuesta {
    let ruta = peticion.uri().path().to_owned();
    let query = match peticion.uri().query().map(decodificar_campos).transpose() {
        Ok(Some(query)) => query,
        Ok(None) => BTreeMap::new(),
        Err(codigo) => return estado(codigo),
    };
    let token = token_de(peticion.headers());
    let content_type = peticion
        .headers()
        .get(CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default()
        .to_owned();
    let agente = peticion
        .headers()
        .get("user-agent")
        .and_then(|v| v.to_str().ok())
        .map_or_else(|| "Cliente qBittorrent".to_owned(), limpio_agente);
    let limite_cuerpo = if ruta == "/api/v2/torrents/add" {
        MAX_CUERPO_ALTA
    } else {
        MAX_CUERPO_NORMAL
    };
    if !api.encendida() {
        return estado(StatusCode::NOT_FOUND);
    }
    if !api.permite_ip(quien.ip) {
        return estado(StatusCode::FORBIDDEN);
    }
    if let Err(codigo) = comprobar_origen(&peticion, aqui) {
        return estado(codigo);
    }
    let Some(metodo) = metodo(&ruta) else {
        return estado(StatusCode::NOT_FOUND);
    };
    if peticion.method() != metodo {
        return estado(StatusCode::METHOD_NOT_ALLOWED);
    }
    if let Some(longitud) = peticion.headers().get(CONTENT_LENGTH) {
        let Some(longitud) = longitud.to_str().ok().and_then(|v| v.parse::<usize>().ok()) else {
            return estado(StatusCode::BAD_REQUEST);
        };
        if longitud > limite_cuerpo {
            return estado(StatusCode::PAYLOAD_TOO_LARGE);
        }
    }
    if ruta != "/api/v2/auth/login" {
        let Some(token) = token.as_deref() else {
            return estado(StatusCode::FORBIDDEN);
        };
        if api.quien_en(token, Instant::now()).is_none() {
            return estado(StatusCode::FORBIDDEN);
        }
    }
    let cuerpo = peticion.into_body();
    let leido = if ruta == "/api/v2/torrents/add" {
        leer_cuerpo(cuerpo, limite_cuerpo).await
    } else {
        leer_corto(cuerpo, limite_cuerpo).await
    };
    let cuerpo = match leido {
        Ok(cuerpo) => cuerpo,
        Err(codigo) => return estado(codigo),
    };
    let campos = if ruta == "/api/v2/torrents/add" {
        Forma::default()
    } else {
        match parsear_forma(&cuerpo) {
            Ok(campos) => campos,
            Err(codigo) => return estado(codigo),
        }
    };

    if ruta == "/api/v2/auth/login" {
        return login(yo, api, quien, agente, &campos).await;
    }

    let Some(token) = token.as_deref() else {
        return estado(StatusCode::FORBIDDEN);
    };
    let sesion = match api.sesion(token) {
        Ok(sesion) => sesion,
        Err(codigo) => return estado(codigo),
    };
    match ruta.as_str() {
        "/api/v2/auth/logout" => {
            api.borrar_sesion(token);
            texto(StatusCode::OK, "Ok.")
        }
        "/api/v2/app/version" => texto(StatusCode::OK, VERSION_APP),
        "/api/v2/app/webapiVersion" => texto(StatusCode::OK, VERSION_API),
        "/api/v2/app/preferences" => mandar(yo, QbPide::Preferences).await,
        "/api/v2/torrents/info" => info(yo, &sesion, &query).await,
        "/api/v2/torrents/properties" => {
            let Some(hash) = query
                .get("hash")
                .map(|h| h.to_ascii_lowercase())
                .filter(|h| sesion.conoce(h))
            else {
                return estado(StatusCode::NOT_FOUND);
            };
            if sesion.pendientes.contains(&hash) {
                return propiedades_pendientes(&sesion, &hash);
            }
            let pide = QbPide::Properties {
                hash: hash.clone(),
                save_path: sesion.rutas.get(&hash).cloned(),
            };
            match yo.mando.qbittorrent(pide).await {
                // Suya, y aún no se enseña: lo mismo que una repetida.
                Err(QbFallo::NoEncontrado) => propiedades_pendientes(&sesion, &hash),
                Ok(valor) => json_response(StatusCode::OK, valor),
                Err(error) => estado(codigo(error)),
            }
        }
        "/api/v2/torrents/files" => {
            let Some(hash) = query
                .get("hash")
                .map(|h| h.to_ascii_lowercase())
                .filter(|h| sesion.conoce(h))
            else {
                return estado(StatusCode::NOT_FOUND);
            };
            if sesion.pendientes.contains(&hash) {
                return json_response(StatusCode::OK, json!([]));
            }
            match yo.mando.qbittorrent(QbPide::Files { hash }).await {
                Err(QbFallo::NoEncontrado) => json_response(StatusCode::OK, json!([])),
                Ok(valor) => json_response(StatusCode::OK, valor),
                Err(error) => estado(codigo(error)),
            }
        }
        "/api/v2/torrents/add" => alta(yo, api, &sesion, &cuerpo, &content_type).await,
        "/api/v2/torrents/categories" => categorias(&sesion),
        "/api/v2/torrents/createCategory" => crear_categoria(yo, api, &sesion, &campos).await,
        "/api/v2/torrents/setCategory" => categoria(yo, api, &sesion, &campos).await,
        "/api/v2/torrents/pause" | "/api/v2/torrents/stop" => {
            mando_hashes(yo, &sesion, &campos, Orden::Pausar).await
        }
        "/api/v2/torrents/resume" | "/api/v2/torrents/start" => {
            mando_hashes(yo, &sesion, &campos, Orden::Seguir).await
        }
        "/api/v2/torrents/delete" => borrar(yo, api, &sesion, &campos).await,
        "/api/v2/torrents/setShareLimits" => compartir(yo, &sesion, &campos).await,
        "/api/v2/torrents/topPrio" => mando_hashes(yo, &sesion, &campos, Orden::Primera).await,
        "/api/v2/transfer/info" => {
            mandar(
                yo,
                QbPide::TransferInfo {
                    hashes: sesion.propios.into_iter().collect(),
                },
            )
            .await
        }
        _ => estado(StatusCode::NOT_FOUND),
    }
}

pub(super) fn es_ruta_api(ruta: &str) -> bool {
    ruta == "/api/v2" || ruta.starts_with("/api/v2/")
}

#[derive(Clone, Copy)]
enum Orden {
    Pausar,
    Seguir,
    Primera,
}

async fn login(yo: &Yo, api: &Api, quien: Quien, agente: String, campos: &Forma) -> Respuesta {
    let ahora = Instant::now();
    if !api.puede_intentar(quien.ip, ahora) {
        return estado(StatusCode::FORBIDDEN);
    }
    let usuario = campos.valor("username").unwrap_or_default();
    let clave = campos.valor("password").unwrap_or_default();
    let credenciales = api
        .credenciales
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    let valido = bool::from(usuario.as_bytes().ct_eq(credenciales.usuario.as_bytes()))
        && bool::from(clave.as_bytes().ct_eq(credenciales.clave.as_bytes()));
    if !valido {
        let bloqueado = api.fallo_login(quien.ip, ahora);
        return texto(
            if bloqueado {
                StatusCode::FORBIDDEN
            } else {
                StatusCode::OK
            },
            "Fails.",
        );
    }
    let token = crate::escucha::al_azar();
    api.registrar(token.clone(), quien.ip, agente, &credenciales.clave);
    drop(credenciales);
    yo.publicar();
    let mut respuesta = texto(StatusCode::OK, "Ok.");
    if let Ok(cookie) = format!("SID={token}; Path=/; Secure; HttpOnly; SameSite=Strict").parse() {
        respuesta.headers_mut().insert(SET_COOKIE, cookie);
    }
    respuesta
}

async fn info(yo: &Yo, sesion: &Sesion, query: &BTreeMap<String, String>) -> Respuesta {
    let solicitados: Vec<String> = query
        .get("hashes")
        .map(|h| {
            if h == "all" {
                sesion.todas()
            } else {
                h.split('|')
                    .map(str::to_ascii_lowercase)
                    .filter(|h| sesion.conoce(h))
                    .collect()
            }
        })
        .unwrap_or_else(|| sesion.todas());
    let reales: Vec<String> = solicitados
        .iter()
        .filter(|hash| sesion.propios.contains(*hash))
        .cloned()
        .collect();
    let mut lista = if reales.is_empty() {
        Vec::new()
    } else {
        let Ok(respuesta) = yo
            .mando
            .qbittorrent(QbPide::Info {
                hashes: reales.clone(),
            })
            .await
        else {
            return estado(StatusCode::INTERNAL_SERVER_ERROR);
        };
        let Some(mut lista) = respuesta.as_array().cloned() else {
            return estado(StatusCode::INTERNAL_SERVER_ERROR);
        };
        lista.retain(|fila| reales.iter().any(|propio| es_de(fila, propio)));
        lista
    };
    // Las repetidas, y las suyas que la app aún no enseña: que salgan igual, o se sabría cuál es cuál.
    for hash in &solicitados {
        if !lista.iter().any(|fila| es_de(fila, hash)) {
            lista.push(info_pendiente(sesion, hash));
        }
    }
    for fila in &mut lista {
        if let Some(hash) = fila.get("hash").and_then(Value::as_str).map(str::to_owned) {
            if let Some(categoria) = sesion.categoria_de.get(&hash) {
                fila["category"] = json!(categoria);
                fila["label"] = json!(categoria);
            }
            if let Some(ruta) = sesion.rutas.get(&hash) {
                fila["save_path"] = json!(ruta);
            }
        }
    }
    if let Some(categoria) = query.get("category") {
        lista.retain(|fila| fila["category"].as_str() == Some(categoria));
    }
    json_response(StatusCode::OK, Value::Array(lista))
}

fn es_de(fila: &Value, hash: &str) -> bool {
    fila["hash"]
        .as_str()
        .is_some_and(|suyo| suyo.eq_ignore_ascii_case(hash))
}

fn info_pendiente(sesion: &Sesion, hash: &str) -> Value {
    json!({
        "hash": hash,
        "name": "Descarga en cola",
        "state": "queuedDL",
        "progress": 0.0,
        "dlspeed": 0,
        "upspeed": 0,
        "total_size": 0,
        "ratio": 0.0,
        "ratio_limit": -2,
        "seeding_time": 0,
        "seeding_time_limit": -2,
        "inactive_seeding_time_limit": -2,
        "stopped": false,
        "sequential": false,
        "category": sesion.categoria_de.get(hash).cloned().unwrap_or_default(),
        "save_path": sesion.rutas.get(hash).cloned().unwrap_or_default()
    })
}

fn propiedades_pendientes(sesion: &Sesion, hash: &str) -> Respuesta {
    json_response(
        StatusCode::OK,
        json!({
            "hash": hash,
            "name": "Descarga en cola",
            "progress": 0.0,
            "total_size": 0,
            "ratio": 0.0,
            "ratio_limit": -2,
            "seeding_time": 0,
            "seeding_time_limit": -2,
            "inactive_seeding_time_limit": -2,
            "files": 0,
            "save_path": sesion.rutas.get(hash).cloned().unwrap_or_default()
        }),
    )
}

async fn alta(yo: &Yo, api: &Api, sesion: &Sesion, cuerpo: &[u8], content_type: &str) -> Respuesta {
    let forma = match parsear_forma_add(cuerpo, content_type) {
        Ok(forma) => forma,
        Err(codigo) => return estado(codigo),
    };
    let opciones = match opciones_alta(&forma) {
        Ok(opciones) => opciones,
        Err(codigo) => return estado(codigo),
    };
    let admitida = match opciones_admitidas(&forma) {
        Ok(admitida) => admitida,
        Err(codigo) => return estado(codigo),
    };
    if !admitida {
        return texto(StatusCode::OK, "Fails.");
    }
    if forma.archivo.is_some() && forma.valor("urls").is_some() {
        return estado(StatusCode::BAD_REQUEST);
    }
    let categoria = forma.campo("category").unwrap_or_default().to_owned();
    if let Some((nombre, bytes)) = forma.archivo {
        if bytes.is_empty() || bytes.len() > MAX_ARCHIVO {
            return estado(StatusCode::PAYLOAD_TOO_LARGE);
        }
        let save_path = opciones.guardar_en.clone();
        if !categoria.is_empty() && !sesion.categorias.contains_key(&categoria) {
            return estado(StatusCode::CONFLICT);
        }
        let res = yo
            .mando
            .qbittorrent(QbPide::AddFile {
                nombre,
                bytes,
                categoria: categoria.clone(),
                opciones,
            })
            .await;
        return match res {
            Ok(valor) => {
                let Some(hash) = valor.get("hash").and_then(Value::as_str) else {
                    return estado(StatusCode::INTERNAL_SERVER_ERROR);
                };
                let nueva = !valor["queued"].as_bool().unwrap_or(false);
                match api.apuntar(sesion, hash, nueva, &categoria, save_path.as_deref()) {
                    Ok(()) => texto(StatusCode::OK, "Ok."),
                    Err(codigo) => estado(codigo),
                }
            }
            Err(error) => estado(codigo(error)),
        };
    }
    let Some(urls) = forma.campo("urls") else {
        return estado(StatusCode::BAD_REQUEST);
    };
    if !urls.lines().any(|url| !url.trim().is_empty()) {
        return estado(StatusCode::BAD_REQUEST);
    }
    let categoria = forma.campo("category").unwrap_or_default();
    let save_path = opciones.guardar_en.clone();
    if !categoria.is_empty() && !sesion.categorias.contains_key(categoria) {
        return estado(StatusCode::CONFLICT);
    }
    for url in urls.lines().map(str::trim).filter(|u| !u.is_empty()) {
        if !url_admitida(url) {
            return estado(StatusCode::BAD_REQUEST);
        }
        let resultado = yo
            .mando
            .qbittorrent(QbPide::AddUrl {
                url: url.to_owned(),
                categoria: categoria.to_owned(),
                opciones: opciones.clone(),
            })
            .await;
        let (hash, nueva) = match resultado {
            Ok(valor) => {
                let referencia = valor
                    .get("hash")
                    .and_then(Value::as_str)
                    .map(str::to_owned)
                    .or_else(|| undaload_engines::engine::magnet_infohash(url));
                let Some(referencia) = referencia else {
                    return estado(StatusCode::INTERNAL_SERVER_ERROR);
                };
                (referencia, !valor["queued"].as_bool().unwrap_or(false))
            }
            Err(QbFallo::Conflicto) => {
                let Some(hash) = undaload_engines::engine::magnet_infohash(url) else {
                    return estado(StatusCode::CONFLICT);
                };
                (hash, false)
            }
            Err(error) => return estado(codigo(error)),
        };
        if let Err(codigo) = api.apuntar(sesion, &hash, nueva, categoria, save_path.as_deref()) {
            return estado(codigo);
        }
    }
    texto(StatusCode::OK, "Ok.")
}

async fn crear_categoria(yo: &Yo, api: &Api, sesion: &Sesion, campos: &Forma) -> Respuesta {
    let Some(categoria) = campos.valor("category") else {
        return estado(StatusCode::BAD_REQUEST);
    };
    if categoria.is_empty() {
        return estado(StatusCode::BAD_REQUEST);
    }
    if !nombre_categoria_valido(categoria) {
        return estado(StatusCode::CONFLICT);
    }
    let preferencias = match yo.mando.qbittorrent(QbPide::Preferences).await {
        Ok(v) => v,
        Err(e) => return estado(codigo(e)),
    };
    let Some(raiz) = preferencias["save_path"].as_str() else {
        return estado(StatusCode::INTERNAL_SERVER_ERROR);
    };
    let esperado = Path::new(raiz).join(categoria);
    if let Some(savepath) = campos.valor("savePath")
        && Path::new(savepath) != esperado
    {
        return estado(StatusCode::CONFLICT);
    }
    match yo
        .mando
        .qbittorrent(QbPide::CreateCategory {
            categoria: categoria.to_owned(),
        })
        .await
    {
        Ok(valor) => {
            let destino = valor
                .get("savePath")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned();
            if destino.is_empty() || !ruta_de_casa(raiz, &destino) {
                return estado(StatusCode::CONFLICT);
            }
            match api
                .base
                .crear_categoria_de_programa(&sesion.de, categoria, &destino)
            {
                Ok(()) => texto(StatusCode::OK, "Ok."),
                Err(e) => estado(no_se_apunta(e)),
            }
        }
        Err(error) => estado(codigo(error)),
    }
}

async fn categoria(yo: &Yo, api: &Api, sesion: &Sesion, campos: &Forma) -> Respuesta {
    let Some(categoria) = campos.valor("category") else {
        return estado(StatusCode::BAD_REQUEST);
    };
    if !categoria.is_empty() && !sesion.categorias.contains_key(categoria) {
        return estado(StatusCode::CONFLICT);
    }
    let hashes = match conocidos(campos, sesion) {
        Ok(hashes) => hashes,
        Err(codigo) => return estado(codigo),
    };
    let pide = QbPide::SetCategory {
        categoria: categoria.to_owned(),
    };
    if let Err(error) = yo.mando.qbittorrent(pide).await {
        return estado(codigo(error));
    }
    for hash in &hashes {
        // Lo suyo se queda en la carpeta en la que está; de lo repetido no se dice dónde está de verdad.
        let ruta = (!sesion.propios.contains(hash)).then(|| {
            let suya = sesion.categorias.get(categoria);
            suya.map(String::as_str).unwrap_or_default()
        });
        let hecho = api
            .base
            .categoria_de_programa(&sesion.de, hash, categoria, ruta);
        if let Err(e) = hecho {
            return estado(no_se_apunta(e));
        }
    }
    texto(StatusCode::OK, "Ok.")
}

async fn mando_hashes(yo: &Yo, sesion: &Sesion, campos: &Forma, orden: Orden) -> Respuesta {
    let hashes = match conocidos(campos, sesion) {
        Ok(hashes) => hashes,
        Err(codigo) => return estado(codigo),
    };
    let reales: Vec<String> = hashes
        .into_iter()
        .filter(|hash| sesion.propios.contains(hash))
        .collect();
    if reales.is_empty() {
        return texto(StatusCode::OK, "Ok.");
    }
    let pide = match orden {
        Orden::Pausar => QbPide::Pause { hashes: reales },
        Orden::Seguir => QbPide::Resume { hashes: reales },
        Orden::Primera => QbPide::TopPrio { hashes: reales },
    };
    match yo.mando.qbittorrent(pide).await {
        Ok(_) => texto(StatusCode::OK, "Ok."),
        Err(error) => estado(codigo(error)),
    }
}

async fn borrar(yo: &Yo, api: &Api, sesion: &Sesion, campos: &Forma) -> Respuesta {
    let hashes = match conocidos(campos, sesion) {
        Ok(hashes) => hashes,
        Err(codigo) => return estado(codigo),
    };
    let papelera = campos
        .valor("deleteFiles")
        .and_then(si_o_no)
        .unwrap_or(false);
    let reales: Vec<String> = hashes
        .iter()
        .filter(|hash| sesion.propios.contains(*hash))
        .cloned()
        .collect();
    if !reales.is_empty() {
        let pide = QbPide::Delete {
            hashes: reales,
            papelera,
        };
        if let Err(error) = yo.mando.qbittorrent(pide).await {
            return estado(codigo(error));
        }
    }
    match api.soltar(sesion, &hashes) {
        Ok(()) => texto(StatusCode::OK, "Ok."),
        Err(codigo) => estado(codigo),
    }
}

async fn compartir(yo: &Yo, sesion: &Sesion, campos: &Forma) -> Respuesta {
    let hashes = match conocidos(campos, sesion) {
        Ok(hashes) => hashes,
        Err(codigo) => return estado(codigo),
    };
    if hashes.is_empty() {
        return texto(StatusCode::OK, "Ok.");
    }
    let hashes: Vec<String> = hashes
        .into_iter()
        .filter(|hash| sesion.propios.contains(hash))
        .collect();
    if hashes.is_empty() {
        return texto(StatusCode::OK, "Ok.");
    }
    let ratio = match campos.valor("ratioLimit") {
        Some(v) => match v.parse::<f64>() {
            Ok(v) if v.is_finite() && v >= -2.0 => Some(v),
            _ => return estado(StatusCode::BAD_REQUEST),
        },
        None => None,
    };
    let entero = |nombre| -> Result<Option<i64>, ()> {
        campos
            .valor(nombre)
            .map(|v| v.parse::<i64>().map_err(|_| ()))
            .transpose()
    };
    let seed_minutos = match entero("seedingTimeLimit") {
        Ok(v) => v,
        Err(()) => return estado(StatusCode::BAD_REQUEST),
    };
    let inactivo_minutos = match entero("inactiveSeedingTimeLimit") {
        Ok(v) => v,
        Err(()) => return estado(StatusCode::BAD_REQUEST),
    };
    if campos
        .valor("shareLimitAction")
        .is_some_and(|accion| accion != "Default")
    {
        return estado(StatusCode::NOT_IMPLEMENTED);
    }
    if ratio.is_none() && seed_minutos.is_none() && inactivo_minutos.is_none() {
        return estado(StatusCode::BAD_REQUEST);
    }
    match yo
        .mando
        .qbittorrent(QbPide::ShareLimits {
            hashes,
            ratio,
            seed_minutos,
            inactivo_minutos,
        })
        .await
    {
        Ok(_) => texto(StatusCode::OK, "Ok."),
        Err(error) => estado(codigo(error)),
    }
}

async fn mandar(yo: &Yo, pide: QbPide) -> Respuesta {
    match yo.mando.qbittorrent(pide).await {
        Ok(valor) => json_response(StatusCode::OK, valor),
        Err(error) => estado(codigo(error)),
    }
}

/// De los que nombra, los que ha pedido él. A los demás no se les hace nada, y tampoco se dice: así contesta qBittorrent.
fn conocidos(campos: &Forma, sesion: &Sesion) -> Result<Vec<String>, StatusCode> {
    let hashes = campos.valor("hashes").ok_or(StatusCode::BAD_REQUEST)?;
    if hashes == "all" {
        return Ok(sesion.todas());
    }
    if hashes.is_empty() {
        return Err(StatusCode::BAD_REQUEST);
    }
    Ok(hashes
        .split('|')
        .map(str::to_ascii_lowercase)
        .filter(|hash| sesion.conoce(hash))
        .collect())
}

fn comprobar_origen(peticion: &Request<Incoming>, aqui: &str) -> Result<(), StatusCode> {
    let host: Vec<_> = peticion.headers().get_all(HOST).iter().collect();
    if host.len() != 1
        || host[0].to_str().ok() != Some(aqui)
        || peticion.uri().authority().is_some()
    {
        return Err(StatusCode::MISDIRECTED_REQUEST);
    }
    let fetch = peticion
        .headers()
        .get("sec-fetch-site")
        .map(|v| v.to_str().map_err(|_| StatusCode::FORBIDDEN))
        .transpose()?;
    if matches!(fetch, Some("cross-site" | "same-site")) {
        return Err(StatusCode::FORBIDDEN);
    }
    for (nombre, es_origen) in [(ORIGIN, true), (REFERER, false)] {
        let cabeceras: Vec<_> = peticion.headers().get_all(nombre).iter().collect();
        if cabeceras.len() > 1 {
            return Err(StatusCode::FORBIDDEN);
        }
        if let Some(valor) = cabeceras.first() {
            let valor = valor.to_str().map_err(|_| StatusCode::FORBIDDEN)?;
            let Ok(uri) = valor.parse::<hyper::Uri>() else {
                return Err(StatusCode::FORBIDDEN);
            };
            let valido = uri.scheme_str() == Some("https")
                && uri.authority().is_some_and(|a| a.as_str() == aqui)
                && if es_origen {
                    uri.path().is_empty() || uri.path() == "/"
                } else {
                    uri.path().starts_with('/')
                };
            if !valido {
                return Err(StatusCode::FORBIDDEN);
            }
        }
    }
    Ok(())
}

fn metodo(ruta: &str) -> Option<Method> {
    Some(match ruta {
        "/api/v2/auth/login"
        | "/api/v2/auth/logout"
        | "/api/v2/torrents/add"
        | "/api/v2/torrents/createCategory"
        | "/api/v2/torrents/setCategory"
        | "/api/v2/torrents/pause"
        | "/api/v2/torrents/stop"
        | "/api/v2/torrents/resume"
        | "/api/v2/torrents/start"
        | "/api/v2/torrents/delete"
        | "/api/v2/torrents/setShareLimits"
        | "/api/v2/torrents/topPrio" => Method::POST,
        "/api/v2/app/version"
        | "/api/v2/app/webapiVersion"
        | "/api/v2/app/preferences"
        | "/api/v2/torrents/info"
        | "/api/v2/torrents/properties"
        | "/api/v2/torrents/files"
        | "/api/v2/torrents/categories"
        | "/api/v2/transfer/info" => Method::GET,
        _ => return None,
    })
}

fn codigo(error: QbFallo) -> StatusCode {
    match error {
        QbFallo::NoEncontrado => StatusCode::NOT_FOUND,
        QbFallo::NoAdmitido => StatusCode::NOT_IMPLEMENTED,
        QbFallo::Invalido => StatusCode::BAD_REQUEST,
        QbFallo::Conflicto => StatusCode::CONFLICT,
    }
}

fn nombre_categoria_valido(nombre: &str) -> bool {
    !nombre.is_empty()
        && nombre.len() <= 80
        && nombre.trim() == nombre
        && nombre != "."
        && !nombre.contains("..")
        && !nombre.contains('/')
        && !nombre.contains('\\')
        && !nombre.chars().any(char::is_control)
}

fn ruta_de_casa(raiz: &str, destino: &str) -> bool {
    let raiz = Path::new(raiz);
    let destino = Path::new(destino);
    if !destino.is_absolute() || !sin_enlaces(destino) {
        return false;
    }
    let (Ok(raiz), Ok(destino)) = (std::fs::canonicalize(raiz), std::fs::canonicalize(destino))
    else {
        return false;
    };
    destino.starts_with(raiz)
}

fn sin_enlaces(ruta: &Path) -> bool {
    let mut parte = PathBuf::new();
    for componente in ruta.components() {
        if matches!(componente, std::path::Component::ParentDir) {
            return false;
        }
        parte.push(componente);
        let Ok(metadata) = std::fs::symlink_metadata(&parte) else {
            return false;
        };
        if metadata.file_type().is_symlink() {
            return false;
        }
    }
    true
}

fn url_admitida(url: &str) -> bool {
    undaload_engines::engine::magnet_infohash(url).is_some()
        || url.parse::<hyper::Uri>().ok().is_some_and(|u| {
            matches!(u.scheme_str(), Some("http" | "https")) && u.authority().is_some()
        })
}

fn limpio_agente(agente: &str) -> String {
    let limpio: String = agente
        .chars()
        .filter(|c| !c.is_control())
        .take(100)
        .collect();
    if limpio.is_empty() {
        "Cliente qBittorrent".to_owned()
    } else {
        limpio
    }
}

fn token_de(headers: &hyper::HeaderMap) -> Option<String> {
    let tokens: Vec<String> = headers
        .get_all(COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|cookie| cookie.split(';'))
        .filter_map(|par| par.trim().strip_prefix("SID=").map(str::to_owned))
        .collect();
    (tokens.len() == 1).then(|| tokens[0].clone())
}

fn categorias(sesion: &Sesion) -> Respuesta {
    let mut categorias = serde_json::Map::new();
    for (nombre, ruta) in &sesion.categorias {
        categorias.insert(nombre.clone(), json!({"name": nombre, "savePath": ruta}));
    }
    json_response(StatusCode::OK, Value::Object(categorias))
}

/// Lo que cabe en un trozo tiene un solo plazo para todo: letra a letra, quien no ha dado la clave ocuparía su sitio
/// durante horas.
async fn leer_corto<B>(cuerpo: B, limite: usize) -> Result<Bytes, StatusCode>
where
    B: Body<Data = Bytes> + Unpin,
{
    esperar_con_plazo(leer_cuerpo(cuerpo, limite), PLAZO_TROZO).await?
}

async fn leer_cuerpo<B>(mut cuerpo: B, limite: usize) -> Result<Bytes, StatusCode>
where
    B: Body<Data = Bytes> + Unpin,
{
    let mut todo = Vec::new();
    loop {
        let Some(frame) = esperar_con_plazo(cuerpo.frame(), PLAZO_TROZO).await? else {
            break;
        };
        let frame = frame.map_err(|_| StatusCode::BAD_REQUEST)?;
        if let Ok(bytes) = frame.into_data() {
            if todo.len().saturating_add(bytes.len()) > limite {
                return Err(StatusCode::PAYLOAD_TOO_LARGE);
            }
            todo.extend_from_slice(&bytes);
        }
    }
    Ok(Bytes::from(todo))
}

async fn esperar_con_plazo<F: Future>(futuro: F, plazo: Duration) -> Result<F::Output, StatusCode> {
    tokio::time::timeout(plazo, futuro)
        .await
        .map_err(|_| StatusCode::REQUEST_TIMEOUT)
}

#[derive(Default)]
struct Forma {
    campos: BTreeMap<String, String>,
    archivo: Option<(String, Vec<u8>)>,
}

impl Forma {
    fn valor(&self, nombre: &str) -> Option<&str> {
        self.campos.get(nombre).map(String::as_str)
    }
    fn campo(&self, nombre: &str) -> Option<&str> {
        self.valor(nombre)
    }
}

fn parsear_forma(bytes: &[u8]) -> Result<Forma, StatusCode> {
    let texto = std::str::from_utf8(bytes).map_err(|_| StatusCode::BAD_REQUEST)?;
    Ok(Forma {
        campos: decodificar_campos(texto)?,
        archivo: None,
    })
}

fn parsear_forma_add(bytes: &[u8], tipo: &str) -> Result<Forma, StatusCode> {
    if let Some(boundary) = tipo
        .split(';')
        .map(str::trim)
        .find_map(|parte| {
            parte
                .strip_prefix("boundary=")
                .or_else(|| parte.strip_prefix("Boundary="))
        })
        .map(|s| s.trim_matches('"'))
    {
        return multipart(bytes, boundary);
    }
    parsear_forma(bytes)
}

fn decodificar_campos(texto: &str) -> Result<BTreeMap<String, String>, StatusCode> {
    let mut valores = BTreeMap::new();
    for pieza in texto.split('&').filter(|p| !p.is_empty()) {
        let (clave, valor) = pieza.split_once('=').unwrap_or((pieza, ""));
        let clave = decodificar(clave)?;
        let valor = decodificar(valor)?;
        if valores.insert(clave, valor).is_some() {
            return Err(StatusCode::BAD_REQUEST);
        }
    }
    Ok(valores)
}

fn opcion_bool(forma: &Forma, nombre: &str) -> Result<Option<bool>, StatusCode> {
    forma
        .valor(nombre)
        .map(|valor| si_o_no(valor).ok_or(StatusCode::BAD_REQUEST))
        .transpose()
}

/// Sonarr y Radarr escriben «True» y «False», y qBittorrent lo entiende.
fn si_o_no(valor: &str) -> Option<bool> {
    match valor.to_ascii_lowercase().as_str() {
        "true" | "1" => Some(true),
        "false" | "0" => Some(false),
        _ => None,
    }
}

fn opcion_f64(forma: &Forma, nombre: &str) -> Result<Option<f64>, StatusCode> {
    forma
        .valor(nombre)
        .map(|valor| {
            valor
                .parse::<f64>()
                .ok()
                .filter(|numero| numero.is_finite() && *numero >= -2.0)
                .ok_or(StatusCode::BAD_REQUEST)
        })
        .transpose()
}

fn opcion_i64(forma: &Forma, nombre: &str) -> Result<Option<i64>, StatusCode> {
    forma
        .valor(nombre)
        .map(|valor| {
            valor
                .parse::<i64>()
                .ok()
                .filter(|numero| *numero >= -2)
                .ok_or(StatusCode::BAD_REQUEST)
        })
        .transpose()
}

fn opciones_alta(forma: &Forma) -> Result<QbOpcionesAlta, StatusCode> {
    let pausada = opcion_bool(forma, "paused")?;
    let detenida = opcion_bool(forma, "stopped")?;
    if pausada.is_some() && detenida.is_some() && pausada != detenida {
        return Err(StatusCode::BAD_REQUEST);
    }
    Ok(QbOpcionesAlta {
        pausada: detenida.or(pausada).unwrap_or(false),
        secuencial: opcion_bool(forma, "sequentialDownload")?.unwrap_or(false),
        guardar_en: forma.valor("savepath").map(str::to_owned),
        ratio: opcion_f64(forma, "ratioLimit")?,
        compartir_minutos: opcion_i64(forma, "seedingTimeLimit")?,
    })
}

fn opciones_admitidas(forma: &Forma) -> Result<bool, StatusCode> {
    let first_last = opcion_bool(forma, "firstLastPiecePrio")?.unwrap_or(false);
    let automatico = opcion_bool(forma, "autoTMM")?.unwrap_or(false);
    let inactivo = opcion_i64(forma, "inactiveSeedingTimeLimit")?;
    let layout = forma.valor("contentLayout");
    let accion = forma.valor("shareLimitAction");
    Ok(!first_last
        && !automatico
        && inactivo.is_none_or(|minutos| minutos == -2)
        && layout.is_none_or(|valor| valor == "Original")
        && accion.is_none_or(|valor| valor == "Default"))
}

fn decodificar(texto: &str) -> Result<String, StatusCode> {
    let entrada = texto.as_bytes();
    let mut salida = Vec::with_capacity(entrada.len());
    let mut i = 0;
    while i < entrada.len() {
        match entrada[i] {
            b'+' => {
                salida.push(b' ');
                i += 1;
            }
            b'%' if i + 2 < entrada.len() => {
                let hi = hexadecimal(entrada[i + 1]).ok_or(StatusCode::BAD_REQUEST)?;
                let lo = hexadecimal(entrada[i + 2]).ok_or(StatusCode::BAD_REQUEST)?;
                salida.push((hi << 4) | lo);
                i += 3;
            }
            b'%' => return Err(StatusCode::BAD_REQUEST),
            byte => {
                salida.push(byte);
                i += 1;
            }
        }
    }
    String::from_utf8(salida).map_err(|_| StatusCode::BAD_REQUEST)
}

fn hexadecimal(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

fn multipart(bytes: &[u8], boundary: &str) -> Result<Forma, StatusCode> {
    if boundary.is_empty() || boundary.len() > 200 {
        return Err(StatusCode::BAD_REQUEST);
    }
    let marca = format!("--{boundary}").into_bytes();
    let mut forma = Forma::default();
    let mut resto = bytes;
    let mut cerrada = false;
    while let Some(inicio) = resto.windows(marca.len()).position(|v| v == marca) {
        resto = &resto[inicio + marca.len()..];
        if resto.starts_with(b"--") {
            cerrada = true;
            break;
        }
        if !resto.starts_with(b"\r\n") {
            return Err(StatusCode::BAD_REQUEST);
        }
        resto = &resto[2..];
        let fin_cabeceras = resto
            .windows(4)
            .position(|v| v == b"\r\n\r\n")
            .ok_or(StatusCode::BAD_REQUEST)?;
        let cabeceras =
            std::str::from_utf8(&resto[..fin_cabeceras]).map_err(|_| StatusCode::BAD_REQUEST)?;
        let fin = resto[fin_cabeceras + 4..]
            .windows(marca.len() + 2)
            .position(|v| v.starts_with(b"\r\n") && v[2..] == marca)
            .ok_or(StatusCode::BAD_REQUEST)?;
        let dato = &resto[fin_cabeceras + 4..fin_cabeceras + 4 + fin];
        let disposition = cabeceras
            .lines()
            .find(|line| {
                line.to_ascii_lowercase()
                    .starts_with("content-disposition:")
            })
            .ok_or(StatusCode::BAD_REQUEST)?;
        let nombre = atributo(disposition, "name").ok_or(StatusCode::BAD_REQUEST)?;
        if let Some(archivo) = atributo(disposition, "filename") {
            if nombre != "torrents" || forma.archivo.is_some() {
                return Err(StatusCode::BAD_REQUEST);
            }
            forma.archivo = Some((archivo, dato.to_vec()));
        } else {
            let valor = std::str::from_utf8(dato).map_err(|_| StatusCode::BAD_REQUEST)?;
            if forma.campos.insert(nombre, valor.to_owned()).is_some() {
                return Err(StatusCode::BAD_REQUEST);
            }
        }
        resto = &resto[fin_cabeceras + 4 + fin..];
    }
    cerrada.then_some(forma).ok_or(StatusCode::BAD_REQUEST)
}

fn atributo(cabecera: &str, atributo: &str) -> Option<String> {
    cabecera.split(';').skip(1).find_map(|parte| {
        let (clave, valor) = parte.trim().split_once('=')?;
        (clave.trim() == atributo).then(|| valor.trim().trim_matches('"').to_owned())
    })
}

fn texto(estado: StatusCode, valor: &str) -> Respuesta {
    let mut respuesta = Response::new(lleno(valor.to_owned()));
    *respuesta.status_mut() = estado;
    respuesta.headers_mut().insert(
        CONTENT_TYPE,
        "text/plain; charset=UTF-8"
            .parse()
            .expect("cabecera constante"),
    );
    respuesta
}

fn json_response(estado: StatusCode, valor: Value) -> Respuesta {
    let mut respuesta = Response::new(lleno(valor.to_string()));
    *respuesta.status_mut() = estado;
    respuesta.headers_mut().insert(
        CONTENT_TYPE,
        "application/json".parse().expect("cabecera constante"),
    );
    respuesta
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn api() -> Api {
        Api::nueva(super::super::QbittorrentConfig {
            usuario: "u".to_owned(),
            clave: "p".to_owned(),
            base: Store::en_memoria().expect("base"),
        })
    }

    #[test]
    fn valida_categorias_como_nombres_de_carpeta() {
        for invalida in ["", ".", "..", "../fuera", "a/b", "a\\b", "  cine", "cine  "] {
            assert!(!nombre_categoria_valido(invalida), "{invalida:?}");
        }
        assert!(nombre_categoria_valido("series tv"));
    }

    #[test]
    fn decodifica_formularios_y_rechaza_duplicados_o_escape_roto() {
        let valores = decodificar_campos("username=Sonarr+4&category=series%20tv").unwrap();
        assert_eq!(valores["username"], "Sonarr 4");
        assert_eq!(valores["category"], "series tv");
        assert_eq!(
            decodificar_campos("hash=a&hash=b"),
            Err(StatusCode::BAD_REQUEST)
        );
        assert_eq!(decodificar_campos("hash=%q0"), Err(StatusCode::BAD_REQUEST));
    }

    /// Tal como lo manda Radarr 7.1.2, visto con el de verdad.
    #[test]
    fn el_alta_de_radarr_se_entiende() {
        let forma = parsear_forma_add(
            b"urls=magnet%3A%3Fxt%3Durn%3Abtih%3Aa&category=radarr&stopped=False&contentLayout=Original",
            "application/x-www-form-urlencoded",
        )
        .unwrap();
        assert_eq!(opciones_alta(&forma).map(|o| o.pausada), Ok(false));
        assert_eq!(opciones_admitidas(&forma), Ok(true));
        assert_eq!(
            ["True", "true", "1", "False", "0", "quizá"].map(si_o_no),
            [
                Some(true),
                Some(true),
                Some(true),
                Some(false),
                Some(false),
                None
            ]
        );
    }

    #[test]
    fn ruta_desconocida_no_se_anuncia_como_admitida() {
        assert!(metodo("/api/v2/torrents/info").is_some());
        assert!(metodo("/api/v2/torrents/rename").is_none());
        assert!(metodo("/api/v2/app/shutdown").is_none());
        assert!(es_ruta_api("/api/v2"));
        assert!(es_ruta_api("/api/v2/lo-que-sea"));
        assert!(!es_ruta_api("/api/v2otra"));
    }

    #[test]
    fn limite_de_intentos_bloquea_y_no_responde_si_se_agota() {
        let api = api();
        let ip = IpAddr::from([127, 0, 0, 1]);
        let ahora = Instant::now();
        for _ in 0..INTENTOS {
            assert!(api.puede_intentar(ip, ahora));
            api.fallo_login(ip, ahora);
        }
        assert!(!api.puede_intentar(ip, ahora));
        assert!(api.puede_intentar(ip, ahora + VENTANA_INTENTOS));
    }

    #[test]
    fn el_alcance_de_la_api_separa_este_mac_de_la_red_de_casa() {
        let api = api();
        let mac = IpAddr::from([127, 0, 0, 1]);
        let casa = IpAddr::from([192, 168, 1, 23]);
        let internet = IpAddr::from([1, 1, 1, 1]);
        let casa_ipv6 = "fd12:3456:789a::1".parse().expect("IPv6 de casa");
        let internet_ipv6 = "2606:4700:4700::1111".parse().expect("IPv6 de Internet");

        assert!(!api.encendida());
        api.configurar(true, false);
        assert!(api.permite_ip(mac));
        assert!(!api.permite_ip(casa));
        api.configurar(true, true);
        assert!(api.permite_ip(mac));
        assert!(api.permite_ip(casa));
        assert!(api.permite_ip(casa_ipv6));
        assert!(!api.permite_ip(internet));
        assert!(!api.permite_ip(internet_ipv6));
        api.configurar(false, false);
        assert!(!api.permite_ip(mac));
        assert!(!api.permite_ip(casa));
    }

    const HASH: &str = "0123456789abcdef0123456789abcdef01234567";
    const MAC: IpAddr = IpAddr::V4(std::net::Ipv4Addr::LOCALHOST);

    /// Al reiniciar se pierden las sesiones, no lo que consta: con la misma clave, el mismo programa sigue viendo lo suyo.
    #[test]
    fn lo_de_un_programa_vuelve_al_entrar_otra_vez_y_no_lo_ve_ni_otro_ni_otra_clave() {
        let antes = api();
        antes.registrar(
            "una".to_owned(),
            MAC,
            "Sonarr/4.0.1 (macos)".to_owned(),
            "p",
        );
        let sonarr = antes.sesion("una").expect("dentro");
        let base = antes.base.clone();
        base.crear_categoria_de_programa(&sonarr.de, "series", "/d/series")
            .expect("categoría");
        let sonarr = antes.sesion("una").expect("dentro");
        antes
            .apuntar(&sonarr, HASH, true, "series", None)
            .expect("apunta");

        let despues = Api::nueva(super::super::QbittorrentConfig {
            usuario: "u".to_owned(),
            clave: "p".to_owned(),
            base,
        });
        assert!(despues.sesion("una").is_err(), "hay que volver a entrar");
        for (llave, agente, clave, es_suya) in [
            ("a", "Sonarr/4.0.2 (macos)", "p", true),
            ("b", "Radarr/5", "p", false),
            ("c", "Sonarr/4.0.1 (macos)", "otra", false),
        ] {
            despues.registrar(llave.to_owned(), MAC, agente.to_owned(), clave);
            let sesion = despues.sesion(llave).expect("dentro");
            assert_eq!(sesion.propios.contains(HASH), es_suya, "{agente} {clave}");
            assert_eq!(sesion.categorias.contains_key("series"), es_suya);
            assert_eq!(sesion.rutas.contains_key(HASH), es_suya);
        }
    }

    #[test]
    fn quien_es_no_lleva_ni_la_clave_ni_el_nombre() {
        let de = quien_es("clave-larga", "Sonarr/4");
        assert_eq!(de.len(), 64);
        assert!(!de.contains("clave") && !de.to_lowercase().contains("sonarr"));
        assert_ne!(de, quien_es("clave-larga", "Radarr/4"));
        assert_ne!(de, quien_es("clave-larg", "aSonarr/4"));
    }

    #[test]
    fn cambiar_la_clave_no_deja_nada_apuntado() {
        let api = api();
        api.registrar("una".to_owned(), MAC, "Sonarr/4".to_owned(), "p");
        let sonarr = api.sesion("una").expect("dentro");
        api.apuntar(&sonarr, HASH, true, "", None).expect("apunta");
        api.cambiar_clave("otra".to_owned());
        api.registrar("dos".to_owned(), MAC, "Sonarr/4".to_owned(), "p");
        assert!(api.sesion("dos").expect("dentro").propios.is_empty());
    }

    #[test]
    fn guarda_la_ruta_personalizada_solo_para_quien_la_pidio() {
        let api = api();
        let ruta = "/datos/undaload/sonarr";
        let entra = |llave: &str, agente: &str| {
            api.registrar(llave.to_owned(), MAC, agente.to_owned(), "p");
        };
        entra("sonarr", "Sonarr/4");
        entra("radarr", "Radarr/5");
        let apunta = |llave: &str, ruta| {
            let sesion = api.sesion(llave).expect("dentro");
            api.apuntar(&sesion, HASH, true, "", ruta).expect("apunta");
            api.sesion(llave).expect("dentro")
        };
        let sonarr = apunta("sonarr", Some(ruta));
        assert_eq!(sonarr.rutas[HASH], ruta);
        // Ya es de Sonarr: Radarr solo sabe que la ha pedido.
        let radarr = apunta("radarr", None);
        assert!(radarr.propios.is_empty() && radarr.pendientes.contains(HASH));
        assert!(radarr.rutas.is_empty());
    }

    #[test]
    fn multipart_captura_el_archivo_sin_confiar_en_su_nombre() {
        let cuerpo = b"--x\r\nContent-Disposition: form-data; name=\"category\"\r\n\r\nseries\r\n--x\r\nContent-Disposition: form-data; name=\"torrents\"; filename=\"../../foo.torrent\"\r\nContent-Type: application/x-bittorrent\r\n\r\nabc\0xyz\r\n--x--\r\n";
        let forma = multipart(cuerpo, "x").unwrap();
        assert_eq!(forma.valor("category"), Some("series"));
        let (nombre, bytes) = forma.archivo.unwrap();
        assert_eq!(nombre, "../../foo.torrent");
        assert_eq!(bytes, b"abc\0xyz");
    }

    #[test]
    fn las_sesiones_caducan_y_el_acceso_renueva_su_plazo() {
        let api = api();
        let ip = IpAddr::from([127, 0, 0, 1]);
        let ahora = Instant::now();
        api.registrar_en("caduca".to_owned(), ip, "Sonarr/4".to_owned(), "p", ahora);
        assert!(
            api.sesion_en("caduca", ahora + CADUCA_SESION + Duration::from_secs(1))
                .is_err()
        );

        let empieza = ahora + CADUCA_SESION + Duration::from_secs(2);
        api.registrar_en("activa".to_owned(), ip, "Radarr/5".to_owned(), "p", empieza);
        assert!(
            api.sesion_en("activa", empieza + CADUCA_SESION - Duration::from_secs(1))
                .is_ok()
        );
        assert!(
            api.sesion_en(
                "activa",
                empieza + CADUCA_SESION * 2 - Duration::from_secs(2)
            )
            .is_ok()
        );
        assert!(
            api.sesion_en(
                "activa",
                empieza + CADUCA_SESION * 3 - Duration::from_secs(2)
            )
            .is_err()
        );
    }

    #[test]
    fn una_sesion_nueva_suelta_la_menos_usada() {
        let api = api();
        let ip = IpAddr::from([127, 0, 0, 1]);
        let ahora = Instant::now();
        for i in 0..MAX_SESIONES {
            api.registrar_en(
                format!("sesion-{i}"),
                ip,
                "Sonarr/4".to_owned(),
                "p",
                ahora + Duration::from_secs(i as u64),
            );
        }
        let _ = api.sesion_en(
            "sesion-0",
            ahora + Duration::from_secs(MAX_SESIONES as u64 + 1),
        );
        api.registrar_en(
            "nueva".to_owned(),
            ip,
            "Radarr/5".to_owned(),
            "p",
            ahora + Duration::from_secs(MAX_SESIONES as u64 + 2),
        );

        assert!(
            api.sesion_en(
                "sesion-0",
                ahora + Duration::from_secs(MAX_SESIONES as u64 + 3)
            )
            .is_ok()
        );
        assert!(
            api.sesion_en(
                "sesion-1",
                ahora + Duration::from_secs(MAX_SESIONES as u64 + 3)
            )
            .is_err()
        );
        assert!(
            api.sesion_en(
                "nueva",
                ahora + Duration::from_secs(MAX_SESIONES as u64 + 3)
            )
            .is_ok()
        );
        let estado = api.estado.lock().unwrap_or_else(PoisonError::into_inner);
        assert_eq!(estado.sesiones.len(), MAX_SESIONES);
        assert!(estado.sesiones.len() < MAX_SESIONES + 1);
    }

    #[test]
    fn cambiar_la_clave_invalida_todas_las_sesiones() {
        let api = api();
        let ip = IpAddr::from([127, 0, 0, 1]);
        api.registrar("sesion".to_owned(), ip, "Sonarr/4".to_owned(), "p");

        api.cambiar_clave("despues".to_owned());

        assert!(api.sesion("sesion").is_err());
        assert_eq!(
            api.credenciales
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .clave,
            "despues"
        );
    }

    #[tokio::test]
    async fn cada_trozo_tiene_un_plazo() {
        let resultado =
            esperar_con_plazo(std::future::pending::<()>(), Duration::from_millis(1)).await;
        assert_eq!(resultado, Err(StatusCode::REQUEST_TIMEOUT));
    }

    #[tokio::test(start_paused = true)]
    async fn quien_manda_letra_a_letra_no_se_queda_con_el_sitio() {
        let gotea = |cuantas: usize| {
            let letras = futures_util::stream::unfold(cuantas, |quedan| async move {
                if quedan == 0 {
                    return None;
                }
                tokio::time::sleep(PLAZO_TROZO / 2).await;
                let letra = hyper::body::Frame::data(Bytes::from_static(b"a"));
                Some((Ok::<_, std::io::Error>(letra), quedan - 1))
            });
            http_body_util::StreamBody::new(Box::pin(letras))
        };
        assert_eq!(
            leer_corto(gotea(1), MAX_CUERPO_NORMAL).await,
            Ok(Bytes::from_static(b"a"))
        );
        assert_eq!(
            leer_corto(gotea(100), MAX_CUERPO_NORMAL).await,
            Err(StatusCode::REQUEST_TIMEOUT)
        );
        // Un torrent grande por una red lenta sí puede tardar, mientras siga llegando.
        assert_eq!(
            leer_cuerpo(gotea(100), MAX_CUERPO_ALTA)
                .await
                .map(|c| c.len()),
            Ok(100)
        );
    }

    #[test]
    fn opciones_de_sonarr_se_validan_y_lo_que_no_se_puede_hacer_falla() {
        let aceptadas = parsear_forma(
            b"stopped=false&sequentialDownload=true&contentLayout=Original&ratioLimit=2.5&seedingTimeLimit=90",
        )
        .unwrap();
        let opciones = opciones_alta(&aceptadas).unwrap();
        assert!(!opciones.pausada);
        assert!(opciones.secuencial);
        assert_eq!(opciones.ratio, Some(2.5));
        assert_eq!(opciones.compartir_minutos, Some(90));
        assert!(opciones_admitidas(&aceptadas).unwrap());

        for campo in [
            "firstLastPiecePrio=true",
            "autoTMM=true",
            "contentLayout=Subfolder",
            "inactiveSeedingTimeLimit=90",
            "shareLimitAction=Remove",
        ] {
            let forma = parsear_forma(campo.as_bytes()).unwrap();
            assert!(!opciones_admitidas(&forma).unwrap(), "{campo}");
        }
        assert!(matches!(
            opciones_alta(&parsear_forma(b"paused=yes").unwrap()),
            Err(StatusCode::BAD_REQUEST)
        ));
    }

    #[test]
    fn una_categoria_no_puede_salir_de_la_raiz_por_un_enlace() {
        let marca = std::time::SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("reloj")
            .as_nanos();
        let base =
            std::env::temp_dir().join(format!("undaload-api-ruta-{}-{marca}", std::process::id()));
        let raiz = base.join("descargas");
        let fuera = base.join("privado");
        std::fs::create_dir_all(&raiz).expect("raíz");
        std::fs::create_dir_all(&fuera).expect("fuera");
        #[cfg(unix)]
        {
            let enlace = raiz.join("serie");
            std::os::unix::fs::symlink(&fuera, &enlace).expect("enlace simbólico");
            assert!(!ruta_de_casa(
                raiz.to_str().expect("UTF-8 de prueba"),
                enlace.to_str().expect("UTF-8 de prueba")
            ));
        }
        std::fs::remove_dir_all(base).expect("limpieza temporal");
    }
}
