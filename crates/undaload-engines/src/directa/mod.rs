//! Gestor autónomo de descargas directas por HTTPS.
//!
//! Complementa a los motores BitTorrent y eD2k cuando una fuente abierta ofrece un archivo por
//! descarga directa.
//!
//! Garantías de seguridad y fiabilidad:
//! - Solo `https://`; las redirecciones (máximo 5) deben mantenerse en `https://`.
//! - Protección SSRF con IP públicas y DNS fijado por cada conexión.
//! - Reanudación con `Range` e `If-Range` fuerte (`ETag` o `Last-Modified`).
//! - Descarga por partes: si el servidor admite rangos y el archivo pasa de 32 MiB, empieza con
//!   4 conexiones y sube hasta 16 si se nota. La que acaba se queda con la mitad de lo que le falta a la
//!   más atrasada, así que un tramo lento no retrasa el final. Se escribe con `write_at`, y
//!   `directas.json` solo dice que algo está bajado cuando ya consta en el disco.
//!   Si `Content-Range`, `ETag` o `Last-Modified` no cuadran, vuelve a una sola conexión.
//! - Un 403 a un trozo no es un 403 al archivo: se piden trozos más pequeños y, si tampoco, el
//!   archivo entero, comparando con lo que ya se tenía antes de escribir nada.
//! - Espejos: si se conocen varias direcciones del mismo archivo, uno grande se baja de todas a la vez
//!   —de las que consta que tienen lo mismo—, y si una falla se sigue con las demás. La huella
//!   SHA-256 manda.
//! - Un enlace que deja de valer (401, 403, 404, 410 o una página en vez del archivo) no se
//!   reintenta ni toca lo bajado. Se pide otro a la página de la que salió o se le pone uno a mano,
//!   y solo sigue si demuestra ser el mismo archivo ([`relevo`]).
//! - Un servidor que pide usuario y contraseña (401 con `Basic`) no da el enlace por perdido: se le preguntan a
//!   la persona y solo se le enseñan a él ([`acceso`]).
//! - Persiste el estado en `directas.json` compatible con el formato anterior y retoma lo
//!   pendiente al reiniciar.

mod acceso;
mod carpeta;
mod conocidos;
mod descarga;
mod emisora;
mod escritura;
mod estado;
mod ftp;
mod mega;
mod partes;
#[cfg(test)]
mod pruebas_de_acceso;
#[cfg(test)]
mod pruebas_de_cuentas;
mod red;
mod relevo;
mod respuesta;
mod ritmo;
mod rutas;
#[cfg(test)]
mod se_porta_mal;
mod servidores;
mod sftp;

#[cfg(test)]
pub(crate) mod pruebas;

use estado::*;
pub(crate) use estado::{bloquear, condicion_recuperada, espera_reintento};
pub use estado::{id_con_huella, id_para_url};
pub(crate) use estado::{lista_sin_guardar, sigue_en_la_lista};

use std::collections::{HashMap, HashSet};
use std::num::NonZeroU32;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use reqwest::{StatusCode, Url};
use serde_json::{Value, json};
use tokio::io::AsyncWriteExt;
use tokio::sync::Notify;
use tokio::task::JoinHandle;
use undaload_sources::cuentas::{Cuentas, Falta};
use undaload_sources::net::ReqwestTransport;

use crate::Result;
use crate::credenciales::sin_credenciales;
use crate::cuarentena::Cuarentena;
use crate::engine::{EngineKind, EstadoDescarga, Transferencia};
use crate::enlaces::{self, FalloEnlace, Resuelto};
use crate::fallos::HaFallado as _;
use crate::guardado::{Disco, con_anterior, leer_lista};
use crate::hash::sha256_bytes;
use crate::linea::Linea;
use crate::por_tor::{Ahora, Tor};
use crate::rqbit::RED_POR_ELEGIR;
use crate::salud::{
    CausaFallo, ESPACIO_MINIMO_BYTES, Percance, carpeta_escribible, crear_carpeta_segura, es_exfat,
    espacio_libre_bytes, mover_a_papelera, se_arregla_esperando, se_movio_algo, volumen_ausente,
};

use partes::{
    APUNTAR_CADA, ContextoPartes, ParteDirecta, ResultadoPartes, TROZO_MINIMO, dividir_en_partes,
    validar_partes_cargadas,
};
use red::{
    Clientes, ESPERA_CIFRADA, TIMEOUT_CONEXION, certificado_que_no_vale, direccion_cifrada,
    error_http_transitorio, es_lo_mismo, validar_url_inicial,
};
use relevo::Anterior;
pub use relevo::{Origen, Relevo, Renovador};
use respuesta::{
    MetadatosRespuesta, enlace_perdido, es_otra_version, es_pagina_y_no_archivo,
    respuesta_completa_valida, validadores_coherentes,
};
use rutas::{dividir_extension, reservar_ruta};
use servidores::{Servidores, servidor_de};

pub use acceso::{Accesos, Credencial, Pega, Puerta, servidor_de as servidor_del_origen};
pub(crate) use descarga::espera_a_su_proxy;
pub(crate) use emisora::Suena;
pub use emisora::{DeEmisora, Emisora};
pub use ftp::{EnFtp, SinLista};

/// ¿Es de un servidor de archivos, y no de una web?
fn de_archivos(url: &str) -> bool {
    ftp::es_ftp(url) || sftp::es_sftp(url) || carpeta::es_de_carpeta(url)
}
pub use mega::ClaveMega;

/// Guarda las claves públicas de MEGA mientras la descarga siga pendiente.
///
/// La app conecta este almacén con su Llavero. Los métodos pueden bloquear y se llaman desde
/// trabajo de fondo; `clave` borra sus bytes al destruirse y nunca debe registrarse.
pub trait AlmacenClavesMega: Send + Sync {
    /// Guarda o sustituye la clave de `id`.
    fn guardar(&self, id: &str, clave: &ClaveMega) -> std::result::Result<(), String>;

    /// Lee la clave de `id`, si sigue guardada.
    fn leer(&self, id: &str) -> std::result::Result<Option<ClaveMega>, String>;

    /// Borra la clave de `id`. Borrar una que ya no existe también cuenta como éxito.
    fn borrar(&self, id: &str) -> std::result::Result<(), String>;
}

pub(crate) use red::{LimitadorBajada, PoliticaRed, esperar_turno, validar_y_parsear_url};
pub use red::{PorDonde, SIN_CIFRAR, va_en_claro};
pub(crate) use rutas::{
    cambiar_nombre, es_otro, mover_a_libre, mover_sin_pisar, nombre_desde_url, ruta_parcial_de,
};
pub use rutas::{nombre_de_obra, nombre_elegido, sanear_nombre};
pub use undaload_sources::magnet::decodificar as decodificar_porcentaje;

/// Las que van a la vez, si son grandes o aún no se sabe lo que miden.
pub const MAX_CONCURRENTES: usize = 3;
/// Las que van a la vez en un servidor contando las pequeñas, que usan una sola conexión. Es con lo que
/// se empieza: después manda lo que admita cada uno ([`servidores`]).
pub const MAX_CON_PEQUENAS: usize = 6;
/// Las que van a la vez entre todos los servidores.
const MAX_EN_TOTAL: usize = 64;
const TOPE_AVISO_DRIVE: usize = 512 * 1024;

/// Se están quitando unas cuantas.
pub(crate) struct EnTanda(Directas);

impl Drop for EnTanda {
    fn drop(&mut self) {
        if self.0.inner.en_tanda.fetch_sub(1, Ordering::AcqRel) == 1 {
            // Si falla, queda pendiente y se repite en la siguiente vuelta.
            self.0
                .apuntar(&serializar_estado(&bloquear(&self.0.inner.estado)));
        }
    }
}

/// La hora, en segundos desde 1970.
fn segundos_de_reloj() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |desde| desde.as_secs())
}

/// ¿Es, o parece que será, de las que usan una sola conexión?
fn es_pequena(e: &EntradaDirecta, servidores: &Servidores) -> bool {
    e.tamano.map_or_else(
        || servidores.suelen_ser_pequenas(servidor_de(&e.url)),
        |t| t < UMBRAL_PARTES_BYTES,
    )
}

/// La primera de la cola que puede empezar ya. A la que no le toca por su tamaño o por su servidor no
/// espera la siguiente. Las de MEGA, cuando ya se han leído sus claves: preguntar al Llavero puede tardar lo que tarde la
/// persona, y las demás no tienen por qué esperar.
fn siguiente(
    st: &EstadoCompartido,
    servidores: &mut Servidores,
    ahora: Instant,
    hay_claves: bool,
) -> Option<usize> {
    if st.activas.len() >= MAX_EN_TOTAL {
        return None;
    }
    let mut en_cada_uno: HashMap<&str, usize> = HashMap::new();
    let mut grandes = 0;
    let a_la_vez = st.grandes.unwrap_or(MAX_CONCURRENTES);
    for e in st.entradas.iter().filter(|e| st.activas.contains(&e.id)) {
        *en_cada_uno.entry(servidor_de(&e.url)).or_default() += 1;
        grandes += usize::from(!es_pequena(e, servidores));
    }
    // De cada servidor se pregunta una vez: la cola puede tener miles del mismo.
    let mut llenos: HashSet<&str> = HashSet::new();
    st.entradas.iter().position(|e| {
        let servidor = servidor_de(&e.url);
        if e.estado != EstadoDescarga::EnCola
            || llenos.contains(servidor)
            || !hay_claves && mega::leer_enlace(&e.url).is_some()
            || grandes >= a_la_vez && !es_pequena(e, servidores)
        {
            return false;
        }
        let abiertas = en_cada_uno.get(servidor).copied().unwrap_or(0);
        // Los alojamientos cuentan las conexiones de cada uno.
        let crecer = enlaces::reconocer(&e.url).is_none();
        let cabe = servidores.cabe(servidor, abiertas, crecer, ahora);
        if !cabe {
            llenos.insert(servidor);
        }
        cabe
    })
}

/// Tamaño máximo permitido por archivo descargado (200 GiB).
pub const MAX_TAMANO_BYTES: u64 = 200 * 1024 * 1024 * 1024;

/// El tope, en las unidades en las que se enseñan los tamaños.
fn demasiado_grande() -> String {
    format!(
        "Ese archivo pasa de {} GB, lo máximo que se puede descargar",
        MAX_TAMANO_BYTES / 1_000_000_000
    )
}

const SIN_LO_BAJADO: &str = "Lo que llevaba descargado ya no está en su sitio. Si lo devuelves, Reintentar sigue por \
                             donde iba; si no, empieza de cero";
const FALLO_CLAVE_MEGA: &str =
    "Falta la clave de ese enlace de MEGA. Vuelve a pegar el enlace completo para continuar";

/// Ya se tiene la clave de una en pausa: deja de decirse que falta.
fn sin_clave_de_menos(st: &mut EstadoCompartido, id: &str) {
    let parada = |e: &&mut EntradaDirecta| e.id == id && e.estado == EstadoDescarga::Pausada;
    if let Some(e) = st.entradas.iter_mut().find(parada)
        && e.fallo.as_deref() == Some(FALLO_CLAVE_MEGA)
    {
        e.fallo = None;
    }
}

/// Tamaño a partir del cual se divide la descarga en partes si el servidor admite rangos (32 MiB).
pub const UMBRAL_PARTES_BYTES: u64 = 32 * 1024 * 1024;

/// Número máximo de conexiones simultáneas por archivo cuando se descarga por partes.
pub const MAX_PARTES: usize = 4;

/// Número máximo de redirecciones HTTPS seguidas por petición.
pub const MAX_REDIRECCIONES: usize = 5;

/// Longitud máxima del nombre de archivo saneado (en bytes UTF-8).
pub const MAX_BYTES_NOMBRE: usize = 200;

/// Intentos adicionales con espera exponencial ante fallos transitorios de red o `5xx`/`429`.
const MAX_REINTENTOS: u32 = 3;

/// Espera base del backoff exponencial (1 s → 2 s → 4 s).
const BACKOFF_BASE: Duration = Duration::from_secs(1);

/// Tiempo máximo sin recibir bytes antes de dar por muerta una conexión (p. ej. cambio de wifi o
/// despertar tras reposo).
pub(super) const TIMEOUT_LECTURA: Duration = Duration::from_secs(30);

/// Espera máxima entre comprobaciones automáticas de una descarga detenida por disco o red.
const BACKOFF_ESPERA_MAX: Duration = Duration::from_secs(30);
/// Lo mismo con un servidor que falla o pide ir más despacio.
const BACKOFF_SERVIDOR_MAX: Duration = Duration::from_secs(300);
/// Lo más que se hace caso a un servidor que pide esperar.
const ESPERA_PEDIDA_MAX: Duration = Duration::from_secs(3_600);

/// Lo que se espera al cerrar a que las que bajan apunten por dónde van.
const PLAZO_CIERRE: Duration = Duration::from_millis(1_500);

/// Lo que se espera a que cambie algo más antes de escribir la lista por algo que ha cambiado solo.
const APUNTAR_JUNTO: Duration = Duration::from_millis(100);

/// Nombre del archivo JSON atómico donde se persiste el estado.
const ARCHIVO_ESTADO: &str = "directas.json";

/// Longitud en caracteres hex del SHA-256 corto usado en `directa:<hash>`.
const LEN_HASH_ID: usize = 16;

/// Extensiones que en una dirección son de páginas o de emisiones, no de archivos.
const PAGINAS: [&str; 10] = [
    "html", "htm", "xhtml", "php", "asp", "aspx", "jsp", "cgi", "m3u8", "mpd",
];

/// Tipos de las listas de trozos con las que se emite un vídeo: no son el vídeo.
const DE_EMISION: [&str; 2] = ["mpegurl", "dash+xml"];

/// Estado persistido y en memoria de una descarga directa.
#[derive(Clone, Debug)]
struct EntradaDirecta {
    id: String,
    url: String,
    /// Direcciones alternativas (espejos) aportadas al añadir la descarga.
    espejos: Vec<String>,
    nombre_solicitado: Option<String>,
    nombre: String,
    carpeta: PathBuf,
    /// Nombre reservado del archivo final (sin `.parcial`) mientras está en curso o terminada.
    ruta_final: Option<PathBuf>,
    estado: EstadoDescarga,
    tamano: Option<u64>,
    descargado: u64,
    velocidad: Option<u64>,
    restante: Option<u64>,
    etag: Option<String>,
    last_modified: Option<String>,
    fallo: Option<String>,
    /// Causa de entorno por la que espera sola a que vuelva la condición.
    espera_auto: Option<CausaFallo>,
    /// MEGA u otro alojamiento pidió esperar; un cambio de red no reduce este plazo.
    espera_del_sitio: bool,
    /// Cuándo toca volver a comprobar si ya se recuperó la condición.
    proximo_reintento: Option<Instant>,
    /// Número de vueltas en espera automática (para espaciar los reintentos).
    reintentos_espera: u32,
    /// Espera en segundos que indicó un alojamiento y se conserva al volver a abrir.
    reintentar_despues: Option<u64>,
    /// La huella que publica el autor, en hexadecimal: SHA-256, o MD5 o SHA-512 según su largo.
    /// En la lista guardada se llama `sha256`, como cuando solo se admitía esa.
    huella_publicada: Option<String>,
    /// Estado por partes cuando la descarga se divide; vacío en conexión única.
    partes: Vec<ParteDirecta>,
    /// La página de la que salió el enlace, para pedirle otro cuando deje de valer.
    origen: Option<Origen>,
    /// Paró porque su enlace ya no vale.
    perdido: bool,
    /// Paró porque el sitio pide algo de la cuenta de la persona.
    cuenta: Option<Falta>,
    /// Paró porque su servidor pide usuario y contraseña.
    puerta: Option<Puerta>,
    /// Lo que había bajado con un enlace anterior. Si el de ahora no sigue con lo mismo, se para sin
    /// tocarlo o se vuelve a ello.
    relevado: Option<Anterior>,
    /// La huella la dio quien la añadió, y no el sitio donde estaba alojada.
    huella_pedida: bool,
    /// El servidor la manda comprimida sin que se le pida: al acabar se deja como es.
    comprimida: bool,
    /// Lo que puede bajar como mucho ella sola.
    limite: Option<NonZeroU32>,
    /// La persona ha aceptado que esta vaya sin cifrar.
    sin_cifrar: bool,
    /// Su servidor ha dicho que deja seguir por donde iba.
    continua: bool,
    /// Nació en el navegador con Tor puesto: va por él o espera. No cambia nunca.
    por_tor: bool,
}

impl EntradaDirecta {
    /// Una recién pedida, en la cola.
    fn nueva(id: String, url: &str, nombre: String, carpeta: PathBuf) -> Self {
        Self {
            id,
            url: url.to_owned(),
            espejos: Vec::new(),
            nombre_solicitado: None,
            nombre,
            carpeta,
            ruta_final: None,
            estado: EstadoDescarga::EnCola,
            tamano: None,
            descargado: 0,
            velocidad: None,
            restante: None,
            etag: None,
            last_modified: None,
            fallo: None,
            espera_auto: None,
            espera_del_sitio: false,
            proximo_reintento: None,
            reintentos_espera: 0,
            reintentar_despues: None,
            huella_publicada: None,
            partes: Vec::new(),
            origen: None,
            perdido: false,
            cuenta: None,
            puerta: None,
            relevado: None,
            huella_pedida: false,
            comprimida: false,
            limite: None,
            sin_cifrar: false,
            continua: false,
            por_tor: false,
        }
    }

    /// Lo que llevaba ya no está: se ha movido su carpeta. Seguir sin decirlo sería bajarlo otra vez desde el principio.
    /// Si vuelve, al reintentar sigue por donde iba.
    fn parar_si_falta_lo_bajado(&mut self) {
        let Some(parcial) = self.ruta_parcial() else {
            return;
        };
        let falta = |ruta: &Path| matches!(ruta.symlink_metadata(), Err(e) if e.kind() == std::io::ErrorKind::NotFound);
        let entera = self.ruta_final.as_deref().is_some_and(|r| !falta(r));
        if self.estado == EstadoDescarga::EnCola
            && self.descargado > 0
            && !entera
            && crate::salud::volumen_ausente(&parcial).is_none()
            && falta(&parcial)
        {
            self.estado = EstadoDescarga::Error;
            self.fallo = Some(SIN_LO_BAJADO.to_owned());
        }
    }

    fn ruta_parcial(&self) -> Option<PathBuf> {
        self.ruta_final.as_ref().map(|r| ruta_parcial_de(r))
    }

    fn a_transferencia(&self) -> Transferencia {
        let progreso = if self.estado == EstadoDescarga::Completada {
            100.0
        } else if let Some(total) = self.tamano {
            if total > 0 {
                ((self.descargado as f64 / total as f64) * 100.0).clamp(0.0, 100.0)
            } else {
                0.0
            }
        } else {
            0.0
        };
        let ruta = match self.estado {
            EstadoDescarga::Completada => self.ruta_final.clone(),
            _ => self.ruta_parcial().or_else(|| self.ruta_final.clone()),
        };
        Transferencia {
            infohash: self.id.clone(),
            nombre: self.nombre.clone(),
            progreso,
            estado: self.estado,
            tamano: self.tamano,
            motor: EngineKind::Directa,
            velocidad: if self.estado == EstadoDescarga::Descargando {
                self.velocidad
            } else {
                None
            },
            restante: if self.estado == EstadoDescarga::Descargando {
                self.restante
            } else {
                None
            },
            ruta,
            subida: None,
            subido: None,
            pares: None,
            comprobando: false,
        }
    }

    fn a_json(&self) -> Value {
        let mut obj = json!({
            "id": self.id,
            "url": self.url,
            "nombre_solicitado": self.nombre_solicitado,
            "nombre": self.nombre,
            "carpeta": self.carpeta.to_string_lossy(),
            "ruta_final": self.ruta_final.as_ref().map(|p| p.to_string_lossy().into_owned()),
            "estado": self.estado.id(),
            "tamano": self.tamano,
            "descargado": self.descargado,
            "etag": self.etag,
            "last_modified": self.last_modified,
            "fallo": self.fallo,
            "sha256": self.huella_publicada,
        });
        if let Some(mapa) = obj.as_object_mut() {
            if let Some(limite) = self.limite {
                mapa.insert("limite".to_owned(), json!(limite));
            }
            if !self.espejos.is_empty() {
                mapa.insert("espejos".to_owned(), json!(self.espejos));
            }
            if let Some(causa) = self.espera_auto {
                mapa.insert("esperando".to_owned(), json!(causa.clave()));
            }
            if self.espera_del_sitio {
                mapa.insert("espera_del_sitio".to_owned(), json!(true));
            }
            if let Some(segundos) = self.reintentar_despues {
                mapa.insert("reintentar_despues".to_owned(), json!(segundos));
                if let Some(cuando) = self.proximo_reintento {
                    let falta = cuando.saturating_duration_since(Instant::now());
                    let hora = segundos_de_reloj().saturating_add(falta.as_secs());
                    mapa.insert("reintentar_a_las".to_owned(), json!(hora));
                }
            }
            if let Some(origen) = &self.origen {
                mapa.insert("origen".to_owned(), origen.a_json());
            }
            if let Some(falta) = self.cuenta {
                mapa.insert("cuenta".to_owned(), json!(falta.clave()));
            }
            if let Some(puerta) = &self.puerta {
                mapa.insert("puerta".to_owned(), puerta.a_json());
            }
            if let Some(anterior) = &self.relevado {
                mapa.insert("relevado".to_owned(), anterior.a_json());
            }
            for (clave, puesto) in [
                ("perdido", self.perdido),
                ("huella_pedida", self.huella_pedida),
                ("comprimida", self.comprimida),
                ("sin_cifrar", self.sin_cifrar),
                ("por_tor", self.por_tor),
            ] {
                if puesto {
                    mapa.insert(clave.to_owned(), json!(true));
                }
            }
            if !self.partes.is_empty() {
                mapa.insert(
                    "partes".to_owned(),
                    Value::Array(self.partes.iter().map(ParteDirecta::a_json).collect()),
                );
            }
        }
        obj
    }

    fn desde_json(v: &Value) -> Option<Self> {
        let id = v.get("id")?.as_str()?.to_owned();
        let url = v.get("url")?.as_str()?.to_owned();
        let nombre = v.get("nombre")?.as_str()?.to_owned();
        let carpeta = PathBuf::from(v.get("carpeta")?.as_str()?);
        let espejos = v
            .get("espejos")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default();
        let nombre_solicitado = v
            .get("nombre_solicitado")
            .and_then(Value::as_str)
            .map(str::to_owned);
        let ruta_final = v
            .get("ruta_final")
            .and_then(Value::as_str)
            .map(PathBuf::from);
        let estado_leido = v
            .get("estado")
            .and_then(Value::as_str)
            .map(EstadoDescarga::de_id)
            .unwrap_or(EstadoDescarga::Pausada);
        let estado = match estado_leido {
            EstadoDescarga::Descargando | EstadoDescarga::EnCola => EstadoDescarga::EnCola,
            otro => otro,
        };
        let tamano = v.get("tamano").and_then(Value::as_u64);
        let descargado_guardado = v.get("descargado").and_then(Value::as_u64).unwrap_or(0);
        let etag = v.get("etag").and_then(Value::as_str).map(str::to_owned);
        let last_modified = v
            .get("last_modified")
            .and_then(Value::as_str)
            .map(str::to_owned);
        let fallo = v
            .get("fallo")
            .and_then(Value::as_str)
            .map(crate::fallos::guardado);
        let espera_auto = v
            .get("esperando")
            .and_then(Value::as_str)
            .and_then(CausaFallo::desde_clave)
            .filter(|c| c.es_reintentable_solo());
        let espera_del_sitio = v
            .get("espera_del_sitio")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let reintentar_despues = v
            .get("reintentar_despues")
            .and_then(Value::as_u64)
            .filter(|segundos| *segundos <= 24 * 60 * 60);
        // Con la app cerrada el plazo también corre. Si el reloj ha cambiado, nunca más de lo que se pidió.
        let falta_para_reintentar = v
            .get("reintentar_a_las")
            .and_then(Value::as_u64)
            .map(|hora| hora.saturating_sub(segundos_de_reloj()))
            .into_iter()
            .chain(reintentar_despues)
            .min();
        let sha256 = v.get("sha256").and_then(Value::as_str).map(str::to_owned);
        let partes = v
            .get("partes")
            .and_then(Value::as_array)
            .and_then(|arr| validar_partes_cargadas(arr, tamano))
            .unwrap_or_default();
        let descargado = if partes.is_empty() {
            descargado_guardado
        } else {
            partes.iter().map(|p| p.descargado).sum()
        };
        let consta = |clave: &str| v.get(clave).and_then(Value::as_bool).unwrap_or(false);
        // Las de una versión anterior no lo dicen, pero su identificador sí.
        let huella_pedida = consta("huella_pedida")
            || sha256.is_some() && id == id_con_huella(&url, sha256.as_deref());
        let proximo_reintento = (espera_del_sitio
            || estado == EstadoDescarga::Error && espera_auto.is_some())
        .then(|| Instant::now() + Duration::from_secs(falta_para_reintentar.unwrap_or(2)));
        Some(Self {
            id,
            url,
            espejos,
            nombre_solicitado,
            nombre,
            carpeta,
            ruta_final,
            estado,
            tamano,
            descargado,
            velocidad: None,
            restante: None,
            etag,
            last_modified,
            fallo,
            espera_auto,
            espera_del_sitio,
            proximo_reintento,
            reintentos_espera: 0,
            reintentar_despues,
            huella_publicada: sha256,
            partes,
            origen: v.get("origen").and_then(Origen::desde_json),
            perdido: estado == EstadoDescarga::Error && consta("perdido"),
            cuenta: v
                .get("cuenta")
                .and_then(Value::as_str)
                .and_then(Falta::de_clave)
                .filter(|_| estado == EstadoDescarga::Error),
            puerta: v
                .get("puerta")
                .and_then(Puerta::desde_json)
                .filter(|_| estado == EstadoDescarga::Error),
            relevado: v
                .get("relevado")
                .and_then(|a| Anterior::desde_json(a, tamano)),
            huella_pedida,
            comprimida: consta("comprimida"),
            sin_cifrar: consta("sin_cifrar"),
            por_tor: consta("por_tor"),
            continua: false,
            limite: v
                .get("limite")
                .and_then(Value::as_u64)
                .and_then(|l| NonZeroU32::new(u32::try_from(l).ok()?)),
        })
    }
}

struct EstadoCompartido {
    entradas: Vec<EntradaDirecta>,
    /// Las que guardó otra versión y esta no entiende.
    ajenas: Vec<Value>,
    activas: HashSet<String>,
    tareas: HashMap<String, JoinHandle<()>>,
    limite_bajada: Option<NonZeroU32>,
    /// Las grandes que van a la vez, si se ha elegido.
    grandes: Option<usize>,
    interfaz: Option<String>,
    /// Las que se han cortado y aún pueden tener su archivo cogido.
    soltando: HashMap<String, JoinHandle<()>>,
}

impl EstadoCompartido {
    /// Corta la tarea de `id`, si la hay. La que venga detrás espera a que suelte el archivo.
    fn cortar(&mut self, id: &str) -> bool {
        self.activas.remove(id);
        let Some(tarea) = self.tareas.remove(id) else {
            return false;
        };
        tarea.abort();
        self.soltando.insert(id.to_owned(), tarea);
        true
    }

    /// ¿Se ha cortado ya la tarea desde la que se llama? Aún puede dar un paso más después de eso.
    fn cortada(&self, id: &str) -> bool {
        let esta = tokio::task::try_id();
        let es = |t: &JoinHandle<()>| Some(t.id()) == esta;
        self.soltando.get(id).is_some_and(es) || self.tareas.get(id).is_some_and(|t| !es(t))
    }
}

struct DirectasInner {
    ruta_estado: PathBuf,
    politica: PoliticaRed,
    resolutor: ReqwestTransport,
    /// Con qué se sale por Tor; nada mientras la app no lo diga.
    tor: Mutex<Option<Tor>>,
    /// El paso que lleva a él; se abre con el primer uso.
    tunel_de_tor: tokio::sync::OnceCell<crate::tunel::Tunel>,
    paso_de_tor: Arc<crate::tunel::Paso>,
    estado: Mutex<EstadoCompartido>,
    despertar: Notify,
    limitador: Mutex<LimitadorBajada>,
    /// Los de las que tienen su propio límite.
    propios: Mutex<HashMap<String, Arc<Mutex<LimitadorBajada>>>>,
    /// Quien mira que no se llene la línea.
    linea: OnceLock<Linea>,
    /// Turno de la última lista que se escribió.
    ultima_guardada: Mutex<u64>,
    /// La última vez no se pudo escribir la lista.
    pendiente: AtomicBool,
    /// Ya hay quien va a escribir la lista con lo que haya cambiado.
    por_apuntar: AtomicBool,
    /// Se están quitando unas cuantas juntas: la lista se escribe de vez en cuando y no por cada una.
    en_tanda: AtomicUsize,
    /// Hay altas escritas que el disco puede no tener aún.
    sin_vaciar: AtomicBool,
    /// La app se está cerrando.
    cerrando: AtomicBool,
    planificador_activo: Mutex<bool>,
    clientes: Clientes,
    /// Ritmo y memoria común con búsquedas, fichas, autoría y carátulas.
    turnos: Arc<undaload_sources::net::Turnos>,
    /// Lo que admite cada servidor.
    servidores: Mutex<Servidores>,
    /// Cuenta las veces que se ha elegido otra red.
    cambios_de_red: tokio::sync::watch::Sender<u64>,
    /// Quien sabe pedir otro enlace a la página de la que salió una descarga.
    renovador: Mutex<Option<Renovador>>,
    /// Por qué byte va quien está viendo cada una mientras baja, y desde cuándo lo espera.
    mirando: Mutex<HashMap<String, (u64, Instant)>>,
    /// Las cuentas que ha conectado la persona.
    cuentas: Cuentas,
    /// Los usuarios y contraseñas de los servidores que los piden.
    accesos: Accesos,
    /// En qué se le va el tiempo a cada una de las que bajan.
    escrituras: Mutex<HashMap<String, escritura::Escritura>>,
    /// Los enlaces que no se dan sin ella: a esos se les enseña desde el principio.
    piden_clave: Mutex<HashSet<String>>,
    /// Claves de enlaces públicos de MEGA. Nunca forman parte de `EntradaDirecta` ni del JSON.
    mega_claves: Mutex<HashMap<String, mega::ClaveMegaGuardada>>,
    /// Llavero de la app; se instala antes de que las descargas pendientes puedan arrancar.
    almacen_claves_mega: Option<Arc<dyn AlmacenClavesMega>>,
    /// Ya se han leído del Llavero las claves de las que estaban pendientes al abrir la app.
    mega_claves_restauradas: AtomicBool,
    /// Serializa escrituras y borrados de claves de un mismo gestor.
    turno_almacen_mega: Mutex<()>,
    /// La API local simulada existe únicamente en pruebas.
    #[cfg(test)]
    api_mega_prueba: Mutex<Option<String>>,
}

/// Decisiones distintas en el bucle de espejos y reintentos:
/// - `Transitorio`: reintenta con backoff y prueba el siguiente espejo.
/// - `EnEspera`: fallo de entorno (disco lleno, volumen desconectado, solo lectura, red caída)
///   que conserva lo bajado y reintenta solo cuando vuelva la condición.
/// - `FalloEspejo`: no reintenta esa URL, pero prueba el siguiente espejo (400, SSRF).
/// - `Perdido`: como `FalloEspejo`, pero otro enlace al mismo archivo sí lo arregla (404, 403, una
///   página en lugar del archivo). No toca lo bajado.
/// - `Cuenta`: el sitio pide la cuenta de la persona o que acepte algo. No toca lo bajado.
/// - `Puerta`: su servidor pide usuario y contraseña. No toca lo bajado.
/// - `HuellaDistinta`: descarta parcial/validadores y prueba el siguiente espejo (la huella manda).
/// - `Cede`: le toca a otra, porque su servidor no admite tantas o porque es grande y ya hay bastantes.
///   Vuelve a su sitio en la cola y no cuenta como fallo.
/// - `NoRecuperable`: ni reintento ni otro espejo lo arreglan (pausa, tope de tamaño).
#[derive(Debug)]
enum ErrorIntento {
    Transitorio {
        motivo: String,
        espera_sugerida: Option<Duration>,
    },
    /// El alojamiento agotó su cupo y dio una espera concreta antes de volver a probar.
    Cuota {
        motivo: String,
        espera: Duration,
    },
    EnEspera {
        causa: CausaFallo,
        motivo: String,
    },
    FalloEspejo(String),
    Perdido(String),
    Cuenta(Falta),
    Puerta(Puerta),
    HuellaDistinta(String),
    Cede,
    NoRecuperable(String),
}

impl ErrorIntento {
    fn into_motivo(self) -> String {
        match self {
            Self::Transitorio { motivo, .. }
            | Self::Cuota { motivo, .. }
            | Self::EnEspera { motivo, .. }
            | Self::FalloEspejo(motivo)
            | Self::Perdido(motivo)
            | Self::HuellaDistinta(motivo)
            | Self::NoRecuperable(motivo) => motivo,
            Self::Cuenta(falta) => falta.frase(),
            Self::Puerta(puerta) => puerta.frase(),
            Self::Cede => "está esperando su turno".to_owned(),
        }
    }
}

/// ¿Admite ese disco un archivo así de grande? Se mira antes que el sitio que queda: hacer sitio no lo arregla.
fn lo_admite(carpeta: &Path, total: Option<u64>) -> std::result::Result<(), ErrorIntento> {
    if total.is_none_or(|total| crate::salud::admite(carpeta, total)) {
        return Ok(());
    }
    Err(ErrorIntento::NoRecuperable(
        undaload_sistema::diario::NO_LO_ADMITE.to_owned(),
    ))
}

fn error_io_directa(err: &std::io::Error, carpeta: &Path) -> ErrorIntento {
    let causa = CausaFallo::clasificar_io(err, Some(carpeta));
    if causa.es_reintentable_solo() {
        ErrorIntento::EnEspera {
            causa,
            motivo: causa.mensaje_usuario(Some(carpeta)),
        }
    } else {
        ErrorIntento::NoRecuperable(format!(
            "no se pudo escribir en {}: {}",
            carpeta.display(),
            crate::fallos::causa(err)
        ))
    }
}

struct IntentoArchivo<'a> {
    id: &'a str,
    url_inicial: &'a str,
    url_archivo: &'a str,
    resuelto: Option<&'a Resuelto>,
    nombre_solicitado: Option<&'a str>,
    carpeta: &'a Path,
    ruta_final_prev: Option<PathBuf>,
    etag_prev: Option<String>,
    lm_prev: Option<String>,
    tamano_prev: Option<u64>,
    partes_prev: Vec<ParteDirecta>,
    es_espejo_alternativo: bool,
    /// Las demás direcciones del mismo archivo, para bajar de todas a la vez.
    otras: Vec<String>,
    /// Nada puede borrar ni recortar lo bajado.
    relevado: bool,
}

/// Archivo que hay detrás de una dirección.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Archivo {
    /// Nombre con el que se guardaría.
    pub nombre: Option<String>,
    /// Tamaño en bytes, si el servidor lo dice.
    pub tamano: Option<u64>,
}

/// Lo que contesta un servidor cuando se le pregunta por una dirección.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Sondeo {
    /// Hay un archivo que se baja tal cual.
    Archivo(Archivo),
    /// Es una página: habrá que mirar qué lleva.
    Pagina,
    /// Google ofrece su archivo, pero muestra el aviso de que no lo ha podido analizar.
    GoogleDriveSinAnalizar(Archivo),
    /// Su servidor pide usuario y contraseña: se puede añadir, y se preguntan en su fila.
    ConPuerta,
    /// Contesta, pero con este error a la pregunta: hay webs que rechazan a quien no es un
    /// navegador y dejan leer la página a otros programas.
    Rechazo(u16),
    /// Una emisora de radio: suena y no se acaba.
    Emisora(DeEmisora),
}

/// Gestor clonable de descargas directas HTTPS con estado compartido y persistencia atómica.
#[derive(Clone)]
pub struct Directas {
    inner: Arc<DirectasInner>,
    /// Lo que se añada con este espera parado.
    parada: bool,
    /// Lo que se mire o se añada con este puede ir sin cifrar: la persona lo ha aceptado.
    en_claro: bool,
    /// Con qué se entra en un servidor solo al pedir con este: se está probando si vale.
    a_prueba: Option<(String, Credencial)>,
    /// Se piden los títulos de lo que suena: es una emisora.
    con_titulos: bool,
    /// Lo que se mire, se añada o se baje con este va por Tor o no va: ver [`crate::por_tor`].
    por_tor: bool,
}

impl Directas {
    /// Crea un gestor de descargas directas persistido en `carpeta_estado/directas.json`.
    #[must_use]
    pub fn nueva(carpeta_estado: &Path) -> Self {
        Self::con_politica(carpeta_estado, PoliticaRed::de_la_app())
    }

    /// Crea un gestor que conserva las claves de MEGA en el almacén secreto de la app.
    #[must_use]
    pub fn nueva_con_almacen_mega(
        carpeta_estado: &Path,
        almacen: Arc<dyn AlmacenClavesMega>,
    ) -> Self {
        Self::con_politica_y_almacen(carpeta_estado, PoliticaRed::de_la_app(), Some(almacen))
    }

    #[cfg(test)]
    pub(crate) fn nueva_para_pruebas(carpeta_estado: &Path) -> Self {
        Self::con_politica(carpeta_estado, PoliticaRed::PRUEBAS_LOCAL)
    }

    pub(crate) fn con_politica(carpeta_estado: &Path, politica: PoliticaRed) -> Self {
        Self::con_politica_y_almacen(carpeta_estado, politica, None)
    }

    fn con_politica_y_almacen(
        carpeta_estado: &Path,
        politica: PoliticaRed,
        almacen_claves_mega: Option<Arc<dyn AlmacenClavesMega>>,
    ) -> Self {
        let ruta_estado = carpeta_estado.join(ARCHIVO_ESTADO);
        let (mut entradas, ajenas) = leer_lista(&ruta_estado, EntradaDirecta::desde_json);
        entradas
            .iter_mut()
            .for_each(EntradaDirecta::parar_si_falta_lo_bajado);
        let tiene_pendientes = entradas.iter().any(|e| {
            e.estado == EstadoDescarga::EnCola
                || (e.estado == EstadoDescarga::Error
                    && (e.espera_auto.is_some() || e.espera_del_sitio))
        });
        let gestor = Self {
            parada: false,
            en_claro: false,
            a_prueba: None,
            con_titulos: false,
            por_tor: false,
            inner: Arc::new(DirectasInner {
                ruta_estado,
                politica,
                resolutor: ReqwestTransport::new(TIMEOUT_CONEXION, None),
                tor: Mutex::default(),
                tunel_de_tor: tokio::sync::OnceCell::new(),
                paso_de_tor: Arc::new(crate::tunel::Paso::nuevo(true)),
                estado: Mutex::new(EstadoCompartido {
                    entradas,
                    ajenas,
                    activas: HashSet::new(),
                    tareas: HashMap::new(),
                    limite_bajada: None,
                    grandes: None,
                    interfaz: None,
                    soltando: HashMap::new(),
                }),
                despertar: Notify::new(),
                limitador: Mutex::new(LimitadorBajada::nuevo()),
                propios: Mutex::default(),
                linea: OnceLock::new(),
                ultima_guardada: Mutex::default(),
                pendiente: AtomicBool::new(false),
                por_apuntar: AtomicBool::new(false),
                en_tanda: AtomicUsize::new(0),
                sin_vaciar: AtomicBool::new(false),
                cerrando: AtomicBool::new(false),
                planificador_activo: Mutex::new(false),
                clientes: Clientes::comunes(),
                turnos: if cfg!(test) {
                    Arc::default()
                } else {
                    undaload_sources::net::Turnos::compartidos()
                },
                servidores: Mutex::default(),
                cambios_de_red: tokio::sync::watch::Sender::new(0),
                renovador: Mutex::default(),
                mirando: Mutex::default(),
                cuentas: Cuentas::default(),
                accesos: Accesos::default(),
                escrituras: Mutex::default(),
                piden_clave: Mutex::default(),
                mega_claves: Mutex::default(),
                mega_claves_restauradas: AtomicBool::new(almacen_claves_mega.is_none()),
                almacen_claves_mega,
                turno_almacen_mega: Mutex::default(),
                #[cfg(test)]
                api_mega_prueba: Mutex::default(),
            }),
        };
        if tiene_pendientes {
            gestor.asegurar_planificador();
            gestor.inner.despertar.notify_one();
        }
        gestor
    }

    /// Lee del Llavero las claves de las descargas de MEGA, que no siguen hasta entonces.
    ///
    /// El llamador debe ejecutarlo en un hilo de trabajo porque el Llavero del sistema puede bloquear.
    pub(crate) fn restaurar_claves_mega(&self) {
        let Some(almacen) = &self.inner.almacen_claves_mega else {
            return;
        };
        let _turno = bloquear(&self.inner.turno_almacen_mega);
        let entradas = {
            let st = bloquear(&self.inner.estado);
            st.entradas
                .iter()
                .filter(|entrada| mega::leer_enlace(&entrada.url).is_some())
                .map(|entrada| (entrada.id.clone(), entrada.url.clone(), entrada.estado))
                .collect::<Vec<_>>()
        };
        for (id, url, estado) in entradas {
            if estado == EstadoDescarga::Completada {
                let _ = almacen.borrar(&id).ha_fallado("motor");
                continue;
            }
            match almacen.leer(&id) {
                Ok(Some(clave)) => {
                    if let Some(enlace) = mega::leer_enlace(&url) {
                        self.guardar_clave_mega(&enlace.canonica, clave, false);
                    }
                    let mut st = bloquear(&self.inner.estado);
                    sin_clave_de_menos(&mut st, &id);
                    if let Some(entrada) = st.entradas.iter_mut().find(|entrada| {
                        entrada.id == id
                            && entrada.estado == EstadoDescarga::Error
                            && entrada.fallo.as_deref() == Some(FALLO_CLAVE_MEGA)
                    }) {
                        entrada.estado = EstadoDescarga::EnCola;
                        entrada.fallo = None;
                        entrada.espera_auto = None;
                        entrada.espera_del_sitio = false;
                        entrada.proximo_reintento = None;
                        entrada.reintentar_despues = None;
                    }
                }
                Ok(None) | Err(_) => {
                    let mut st = bloquear(&self.inner.estado);
                    if let Some(entrada) = st.entradas.iter_mut().find(|entrada| entrada.id == id) {
                        if entrada.estado == EstadoDescarga::Pausada {
                            // La paró la persona: se dice, pero sigue parada. Al retomarla se vuelve a leer.
                            entrada.fallo = Some(FALLO_CLAVE_MEGA.to_owned());
                            continue;
                        }
                        entrada.estado = EstadoDescarga::Error;
                        entrada.velocidad = None;
                        entrada.restante = None;
                        entrada.fallo = Some(FALLO_CLAVE_MEGA.to_owned());
                        entrada.espera_auto = None;
                        entrada.espera_del_sitio = false;
                        entrada.proximo_reintento = None;
                    }
                }
            }
        }
        let lista = serializar_estado(&bloquear(&self.inner.estado));
        if self.guardar(&lista).is_err() {
            self.apuntar(&lista);
        }
        self.inner
            .mega_claves_restauradas
            .store(true, Ordering::Release);
        self.asegurar_planificador();
        self.lanzar();
        self.inner.despertar.notify_one();
    }

    /// El mismo gestor, con el que lo que se añade espera parado hasta que se retome.
    pub(crate) fn que_no_empiece(&self, si: bool) -> Self {
        Self {
            parada: si,
            ..self.clone()
        }
    }

    /// El mismo gestor, con el que lo que se mira o se añade puede ir sin cifrar.
    #[must_use]
    pub fn en_claro(&self, si: bool) -> Self {
        Self {
            en_claro: si,
            ..self.clone()
        }
    }

    /// El mismo gestor, con el que lo que se mira, se añade o se baja va por Tor o no va.
    #[must_use]
    pub fn por_tor(&self, si: bool) -> Self {
        Self {
            por_tor: si,
            ..self.clone()
        }
    }

    /// El que le toca a esa descarga: si nació por Tor, por Tor.
    pub(super) fn para(&self, id: &str) -> Self {
        self.por_tor(self.nacio_por_tor(id))
    }

    /// El que toca para esa dirección: a lo de casa de la persona no se llega por Tor, ni hace falta.
    pub(super) fn hacia(&self, url: &str) -> std::borrow::Cow<'_, Self> {
        let url = url.trim();
        let de_casa = || {
            self.inner.accesos.en_casa(url)
                || self.inner.accesos.es_de_una_carpeta(url)
                || undaload_sources::net::url_es_local(url)
        };
        if self.por_tor && de_casa() {
            std::borrow::Cow::Owned(self.por_tor(false))
        } else {
            std::borrow::Cow::Borrowed(self)
        }
    }

    /// Desde ahora, por la conexión de la persona. Sigue por donde iba.
    pub(crate) fn pasar_a_la_normal(&self, id: &str) -> Result<()> {
        let lista = {
            let mut st = bloquear(&self.inner.estado);
            let Some(e) = st
                .entradas
                .iter_mut()
                .find(|e| e.id == id && e.por_tor && e.estado != EstadoDescarga::Completada)
            else {
                return Ok(());
            };
            e.por_tor = false;
            let esperaba = e.estado == EstadoDescarga::Error
                && e.espera_auto.is_some_and(CausaFallo::es_de_red);
            if esperaba {
                (e.fallo, e.espera_auto, e.proximo_reintento) = (None, None, None);
            }
            if esperaba || e.estado == EstadoDescarga::Descargando {
                e.estado = EstadoDescarga::EnCola;
                (e.velocidad, e.restante) = (None, None);
            }
            st.cortar(id);
            serializar_estado(&st)
        };
        self.guardar(&lista)?;
        self.hay_otra();
        Ok(())
    }

    /// ¿Nació por Tor?
    #[must_use]
    pub fn nacio_por_tor(&self, id: &str) -> bool {
        let st = bloquear(&self.inner.estado);
        st.entradas.iter().any(|e| e.id == id && e.por_tor)
    }

    #[cfg(test)]
    pub(crate) fn paso_de_tor_abierto(&self) -> bool {
        self.inner.tunel_de_tor.initialized()
    }

    /// Las que nacieron así y no han acabado.
    pub(crate) fn las_que_van_por_tor(&self) -> Vec<String> {
        let st = bloquear(&self.inner.estado);
        let suyas = st.entradas.iter();
        let suyas = suyas.filter(|e| e.por_tor && e.estado != EstadoDescarga::Completada);
        suyas.map(|e| e.id.clone()).collect()
    }

    /// Con qué se sale por Tor.
    pub(crate) fn con_tor(&self, tor: Tor) {
        *bloquear(&self.inner.tor) = Some(tor);
    }

    /// Ha cambiado por dónde puede ir lo que nació por Tor. Si por ningún sitio, se corta; si vuelve a haberlo, sigue lo que
    /// lo esperaba. Al volver Tor regresa a él lo que iba por la normal, menos lo que tendría que empezar de cero.
    pub(crate) fn tor_va(&self, ahora: Ahora, vuelve: bool) {
        let va = !matches!(ahora, Ahora::No(_));
        self.inner.paso_de_tor.abrir(va);
        if !va {
            return;
        }
        let mut st = bloquear(&self.inner.estado);
        let regresan: Vec<String> = st
            .entradas
            .iter()
            .filter(|e| {
                let entero = e.descargado > 0 && e.partes.is_empty() && !e.continua;
                vuelve && e.por_tor && e.estado == EstadoDescarga::Descargando && !entero
            })
            .map(|e| e.id.clone())
            .collect();
        for id in &regresan {
            st.cortar(id);
        }
        for e in st.entradas.iter_mut().filter(|e| e.por_tor) {
            let esperaba = e.estado == EstadoDescarga::Error
                && e.espera_auto.is_some_and(CausaFallo::es_de_red)
                && !e.espera_del_sitio;
            if esperaba {
                (e.fallo, e.espera_auto, e.proximo_reintento) = (None, None, None);
            }
            if esperaba || regresan.contains(&e.id) {
                e.estado = EstadoDescarga::EnCola;
                (e.velocidad, e.restante) = (None, None);
            }
        }
        self.apuntar(&serializar_estado(&st));
        drop(st);
        if vuelve {
            // Los que hay abiertos van por la otra.
            self.inner.clientes.olvidar();
        }
        self.hay_otra();
    }

    /// Por qué no puede ir ahora lo que va por Tor.
    fn espera_a_tor(&self) -> Option<ErrorIntento> {
        let tor = bloquear(&self.inner.tor).clone();
        let motivo = crate::por_tor::falta(tor.as_ref()).filter(|_| self.por_tor)?;
        Some(ErrorIntento::EnEspera {
            causa: CausaFallo::RedCaida,
            motivo,
        })
    }

    /// Cómo entra una nueva.
    fn al_entrar(&self) -> EstadoDescarga {
        if self.parada {
            EstadoDescarga::Pausada
        } else {
            EstadoDescarga::EnCola
        }
    }

    /// Con quien mira que no se llene la línea. Solo cuenta el primero.
    pub(crate) fn con_linea(&self, linea: Linea) {
        let _ = self.inner.linea.set(linea);
    }

    /// Cuántas grandes bajan a la vez; sin decirlo, las que convienen.
    pub(crate) fn a_la_vez(&self, grandes: Option<usize>) {
        bloquear(&self.inner.estado).grandes = grandes;
        self.inner.despertar.notify_one();
    }

    /// Lo que puede bajar como mucho una de ellas, si se le ha puesto límite.
    #[must_use]
    pub fn limite_de(&self, id: &str) -> Option<NonZeroU32> {
        let st = bloquear(&self.inner.estado);
        st.entradas.iter().find(|e| e.id == id)?.limite
    }

    /// ¿Se perdería lo bajado si se parase ahora, porque su servidor solo da el archivo desde el principio?
    pub(crate) fn se_perderia(&self, id: &str) -> bool {
        let st = bloquear(&self.inner.estado);
        st.entradas.iter().find(|e| e.id == id).is_some_and(|e| {
            e.descargado > 0 && e.partes.is_empty() && !e.continua && !de_archivos(&e.url)
        })
    }

    /// Pone límite a una sola. Vale desde ya y se recuerda.
    ///
    /// # Errors
    /// Si no está o no se puede guardar.
    pub fn limitar(&self, id: &str, bajada: Option<NonZeroU32>) -> Result<()> {
        let mut st = bloquear(&self.inner.estado);
        let entrada = st.entradas.iter_mut().find(|e| e.id == id);
        entrada.ok_or("esa descarga ya no está")?.limite = bajada;
        self.guardar(&serializar_estado(&st))
    }

    /// Encola una descarga directa por HTTPS y devuelve su identificador estable.
    pub fn agregar(&self, url: &str, nombre: Option<&str>, carpeta: PathBuf) -> Result<String> {
        self.agregar_con_huella(url, nombre, carpeta, None)
    }

    /// Como [`Self::agregar`]; si se da la huella que publica el autor (SHA-256, SHA-512 o MD5), al
    /// terminar tiene que coincidir o el archivo se descarta.
    pub fn agregar_con_huella(
        &self,
        url: &str,
        nombre: Option<&str>,
        carpeta: PathBuf,
        sha256: Option<&str>,
    ) -> Result<String> {
        self.agregar_con_espejos(url, &[], nombre, carpeta, sha256)
    }

    /// Como [`Self::agregar_con_huella`], aceptando además espejos del mismo archivo.
    pub fn agregar_con_espejos(
        &self,
        url: &str,
        espejos: &[String],
        nombre: Option<&str>,
        carpeta: PathBuf,
        sha256: Option<&str>,
    ) -> Result<String> {
        self.dar_de_alta(url, espejos, nombre, carpeta, sha256, None)
    }

    /// Como [`Self::agregar_con_huella`], apuntando la página de la que salió el enlace.
    pub fn agregar_de(
        &self,
        url: &str,
        nombre: Option<&str>,
        carpeta: PathBuf,
        huella: Option<&str>,
        origen: Option<Origen>,
    ) -> Result<String> {
        self.dar_de_alta(url, &[], nombre, carpeta, huella, origen)
    }

    fn dar_de_alta(
        &self,
        url: &str,
        espejos: &[String],
        nombre: Option<&str>,
        carpeta: PathBuf,
        sha256: Option<&str>,
        origen: Option<Origen>,
    ) -> Result<String> {
        if let std::borrow::Cow::Owned(suyo) = self.hacia(url) {
            return suyo.dar_de_alta(url, espejos, nombre, carpeta, sha256, origen);
        }
        let url_procesada = self
            .preparar_url_mega(url.trim())
            .unwrap_or_else(|| url.trim().to_owned());
        let url_limpia = url_procesada.as_str();
        let politica = if self.en_claro && !self.por_tor {
            self.inner.politica.en_claro()
        } else {
            self.politica_para(url_limpia)
        };
        validar_url_inicial(url_limpia, politica)?;
        crate::veto::admitir_enlace(url_limpia, nombre)?;
        let mut espejos_validos = Vec::new();
        for espejo in espejos {
            let limpia = espejo.trim();
            if limpia.is_empty() || limpia == url_limpia {
                continue;
            }
            validar_url_inicial(limpia, politica)?;
            crate::veto::admitir_enlace(limpia, None)?;
            if !espejos_validos.iter().any(|e: &String| e == limpia) {
                espejos_validos.push(limpia.to_owned());
            }
        }
        let sha256 = sha256.map(|h| h.trim().to_ascii_lowercase());
        if let Some(huella) = &sha256
            && !(matches!(huella.len(), 32 | 40 | 64 | 128)
                && huella.bytes().all(|b| b.is_ascii_hexdigit()))
        {
            return Err("Esa huella no es válida".into());
        }
        let id = id_con_huella(url_limpia, sha256.as_deref());
        let nombre_inicial = nombre
            .map(sanear_nombre)
            .or_else(|| nombre_desde_url(url_limpia).map(|n| sanear_nombre(&n)))
            .unwrap_or_else(|| "descarga".to_owned());

        let _turno_mega = mega::leer_enlace(url_limpia)
            .and(self.inner.almacen_claves_mega.as_ref())
            .map(|_| bloquear(&self.inner.turno_almacen_mega));
        let existente = {
            let st = bloquear(&self.inner.estado);
            let misma = sin_credenciales(url_limpia);
            st.entradas
                .iter()
                .find(|e| {
                    e.id == id
                        || sin_credenciales(&e.url) == misma
                            && (sha256.is_none() || e.huella_publicada == sha256)
                })
                .map(|e| (e.id.clone(), e.estado))
        };
        if let Some((existente, estado)) = existente {
            if estado != EstadoDescarga::Completada {
                self.pasar_a_tor(&existente);
                self.persistir_clave_mega(&existente, url_limpia)?;
                self.seguir_si_faltaba_la_clave(&existente)?;
            }
            return Ok(existente);
        }
        let es_mega = mega::leer_enlace(url_limpia).is_some();
        let clave_guardada = self.persistir_clave_mega(&id, url_limpia)?;
        if es_mega && self.inner.almacen_claves_mega.is_some() && !clave_guardada {
            let _ = self.limpiar_clave_mega_con_url(&id, Some(url_limpia));
            return Err(
                "Vuelve a pegar el enlace completo de MEGA para conservar la clave mientras se descarga"
                    .into(),
            );
        }
        {
            let mut st = bloquear(&self.inner.estado);
            // Una alta concurrente sin clave pudo entrar mientras el Llavero guardaba.
            if let Some(e) = st.entradas.iter().find(|e| e.id == id) {
                return Ok(e.id.clone());
            }
            st.entradas.push(EntradaDirecta {
                espejos: espejos_validos,
                nombre_solicitado: nombre.map(str::to_owned),
                sin_cifrar: self.en_claro && !self.por_tor,
                por_tor: self.por_tor,
                estado: self.al_entrar(),
                huella_pedida: sha256.is_some(),
                comprimida: false,
                huella_publicada: sha256,
                origen,
                ..EntradaDirecta::nueva(id.clone(), url_limpia, nombre_inicial, carpeta)
            });
            // Con el estado cogido: si no se puede guardar, nadie llega a verla.
            if let Err(e) = self.guardar_en_orden(&serializar_estado(&st)) {
                st.entradas.retain(|e| e.id != id);
                drop(st);
                if clave_guardada {
                    let _ = self.limpiar_clave_mega_con_url(&id, Some(url_limpia));
                }
                return Err(e);
            }
        }
        self.hay_otra();
        Ok(id)
    }

    /// Una que ya bajaba por la conexión de siempre se ha pedido también en privado: desde ahora, por Tor.
    fn pasar_a_tor(&self, id: &str) {
        if !self.por_tor {
            return;
        }
        let mut st = bloquear(&self.inner.estado);
        let Some(e) = st.entradas.iter_mut().find(|e| e.id == id && !e.por_tor) else {
            return;
        };
        (e.por_tor, e.sin_cifrar) = (true, false);
        if e.estado == EstadoDescarga::Descargando {
            e.estado = EstadoDescarga::EnCola;
            (e.velocidad, e.restante) = (None, None);
        }
        st.cortar(id);
        self.apuntar(&serializar_estado(&st));
        self.inner.despertar.notify_one();
    }

    /// La que se paró por no tener su clave sigue en cuanto se vuelve a pegar el enlace entero.
    fn seguir_si_faltaba_la_clave(&self, id: &str) -> Result<()> {
        let faltaba = bloquear(&self.inner.estado).entradas.iter().any(|e| {
            e.id == id
                && e.estado == EstadoDescarga::Error
                && e.fallo.as_deref() == Some(FALLO_CLAVE_MEGA)
        });
        if faltaba && matches!(self.clave_mega_para_id(id), Ok(Some(_))) {
            self.retomar(id)?;
        }
        if self.le_falta_la_clave(id) && matches!(self.clave_mega_para_id(id), Ok(Some(_))) {
            // Una en pausa sigue en pausa.
            let lista = {
                let mut st = bloquear(&self.inner.estado);
                sin_clave_de_menos(&mut st, id);
                serializar_estado(&st)
            };
            self.guardar(&lista)?;
        }
        Ok(())
    }

    /// Está en pausa y, al abrir la app, no se pudo leer la clave con la que se descifra.
    pub(crate) fn le_falta_la_clave(&self, id: &str) -> bool {
        let st = bloquear(&self.inner.estado);
        st.entradas.iter().any(|e| {
            e.id == id
                && e.estado == EstadoDescarga::Pausada
                && e.fallo.as_deref() == Some(FALLO_CLAVE_MEGA)
        })
    }

    /// Da de alta de una vez varios archivos, cada uno con su nombre, en la misma carpeta. Devuelve el
    /// identificador de cada uno, por orden, o por qué no.
    ///
    /// # Errors
    /// Si no se puede guardar: entonces no entra ninguno.
    pub(crate) fn agregar_lote(
        &self,
        pedidos: &[(String, String)],
        carpeta: &Path,
        en_pausa: bool,
    ) -> Result<Vec<Result<String>>> {
        let politica = if self.por_tor {
            self.inner.politica.por_tor()
        } else if self.en_claro {
            self.inner.politica.en_claro()
        } else {
            self.inner.politica
        };
        let pedidos: Vec<(String, String)> = pedidos
            .iter()
            .map(|(url, nombre)| {
                (
                    self.preparar_url_mega(url.trim())
                        .unwrap_or_else(|| url.trim().to_owned()),
                    nombre.clone(),
                )
            })
            .collect();
        let _turno_mega = self
            .inner
            .almacen_claves_mega
            .as_ref()
            .filter(|_| {
                pedidos
                    .iter()
                    .any(|(url, _)| mega::leer_enlace(url).is_some())
            })
            .map(|_| bloquear(&self.inner.turno_almacen_mega));
        let entradas_existentes: HashMap<String, (String, EstadoDescarga)> =
            bloquear(&self.inner.estado)
                .entradas
                .iter()
                .map(|entrada| (entrada.url.clone(), (entrada.id.clone(), entrada.estado)))
                .collect();
        let mut ids_por_url: HashMap<String, String> = entradas_existentes
            .iter()
            .map(|(url, (id, _))| (url.clone(), id.clone()))
            .collect();
        let mut errores = vec![None; pedidos.len()];
        let mut megas_nuevas = HashMap::new();
        let mut ids_con_clave = HashSet::new();
        for (i, (url, nombre)) in pedidos.iter().enumerate() {
            let admitida = validar_url_inicial(url, politica)
                .and_then(|_| crate::veto::admitir_enlace(url, Some(nombre)));
            if let Err(error) = admitida {
                errores[i] = Some(error.to_string());
                continue;
            }
            if mega::leer_enlace(url).is_none() {
                continue;
            }
            let id = ids_por_url
                .entry(url.clone())
                .or_insert_with(|| id_con_huella(url, None))
                .clone();
            if entradas_existentes
                .get(url)
                .is_some_and(|(_, estado)| *estado == EstadoDescarga::Completada)
            {
                continue;
            }
            if !entradas_existentes.contains_key(url) {
                megas_nuevas.insert(id.clone(), url.clone());
            }
            match self.persistir_clave_mega(&id, url) {
                Ok(true) => {
                    ids_con_clave.insert(id);
                }
                Ok(false) if self.inner.almacen_claves_mega.is_some() => {
                    if !entradas_existentes.contains_key(url) && !ids_con_clave.contains(&id) {
                        let _ = self.limpiar_clave_mega_con_url(&id, Some(url));
                    }
                    errores[i] = Some(
                        "Vuelve a pegar el enlace completo de MEGA para conservar la clave mientras se descarga"
                            .to_owned(),
                    );
                }
                Ok(false) => {}
                Err(error) => {
                    if !entradas_existentes.contains_key(url) && !ids_con_clave.contains(&id) {
                        let _ = self.limpiar_clave_mega_con_url(&id, Some(url));
                    }
                    errores[i] = Some(error);
                }
            }
        }
        let mut hechos = Vec::with_capacity(pedidos.len());
        let mut repetidas = Vec::new();
        {
            let mut st = bloquear(&self.inner.estado);
            let habia = st.entradas.len();
            let mut ya: HashMap<String, String> = st
                .entradas
                .iter()
                .map(|e| (e.url.clone(), e.id.clone()))
                .collect();
            for (i, (url, nombre)) in pedidos.into_iter().enumerate() {
                let url = url.trim();
                if let Some(error) = &errores[i] {
                    hechos.push(Err(error.clone().into()));
                    continue;
                }
                if let Some(id) = ya.get(url) {
                    repetidas.push(id.clone());
                    hechos.push(Ok(id.clone()));
                    continue;
                }
                let id = id_con_huella(url, None);
                ya.insert(url.to_owned(), id.clone());
                st.entradas.push(EntradaDirecta {
                    nombre_solicitado: Some(nombre.clone()),
                    sin_cifrar: self.en_claro && !self.por_tor && va_en_claro(url),
                    por_tor: self.por_tor,
                    estado: if en_pausa {
                        EstadoDescarga::Pausada
                    } else {
                        EstadoDescarga::EnCola
                    },
                    ..EntradaDirecta::nueva(
                        id.clone(),
                        url,
                        sanear_nombre(&nombre),
                        carpeta.to_path_buf(),
                    )
                });
                hechos.push(Ok(id));
            }
            if let Err(e) = self.guardar(&serializar_estado(&st)) {
                st.entradas.truncate(habia);
                drop(st);
                for (id, url) in megas_nuevas {
                    let _ = self.limpiar_clave_mega_con_url(&id, Some(&url));
                }
                return Err(e);
            }
        }
        self.hay_otra();
        Ok(hechos)
    }

    /// Si `url` trae la contraseña de una que ya está, se la pone y la sigue: al reabrir la app no la tiene, que no
    /// se guarda. Dice si era eso.
    ///
    /// # Errors
    /// Si no se puede seguir.
    pub(crate) fn poner_credenciales(&self, id: &str, url: &str) -> Result<bool> {
        let url = url.trim();
        if !crate::credenciales::lleva(url) {
            return Ok(false);
        }
        {
            let mut st = bloquear(&self.inner.estado);
            let suya = st
                .entradas
                .iter_mut()
                .find(|e| e.id == id && e.estado != EstadoDescarga::Completada);
            let Some(e) = suya else { return Ok(false) };
            e.url = url.to_owned();
            e.sin_cifrar |= self.en_claro;
        }
        self.retomar(id)?;
        Ok(true)
    }

    /// Por dónde pedir lo que hay en `url` sin que se vea por el camino. Si no cifra, se prueba antes la misma
    /// dirección cifrada: es lo único que sale del Mac mientras la persona no diga que sí.
    pub async fn por_donde(&self, url: &str) -> PorDonde {
        self.hacia(url).por_donde_ir(url.trim()).await
    }

    async fn por_donde_ir(&self, url: &str) -> PorDonde {
        if !va_en_claro(url) || validar_url_inicial(url, self.politica_para(url)).is_ok() {
            return PorDonde::TalCual;
        }
        let (en_claro, espera) = if self.por_tor {
            (false, crate::por_tor::PLAZO)
        } else {
            (self.en_claro, ESPERA_CIFRADA)
        };
        let Some(cifrada) = direccion_cifrada(url) else {
            return if en_claro {
                PorDonde::TalCual
            } else {
                PorDonde::HayQuePreguntar
            };
        };
        let mirada = self.mirar_archivo(&cifrada);
        match tokio::time::timeout(espera, mirada).await {
            Ok(Ok(sondeo)) if es_lo_mismo(url, &sondeo) => PorDonde::Cifrada(cifrada),
            _ if en_claro => PorDonde::TalCual,
            _ => PorDonde::HayQuePreguntar,
        }
    }

    /// De dónde se pide `id` y la huella con la que se comprueba.
    #[must_use]
    pub fn pedido(&self, id: &str) -> Option<(String, Option<String>)> {
        let st = bloquear(&self.inner.estado);
        st.entradas.iter().find(|e| e.id == id).map(|e| {
            let url = sin_credenciales(&e.url).into_owned();
            (url, e.huella_publicada.clone())
        })
    }

    /// Devuelve la instantánea actual de todas las descargas directas como [`Transferencia`].
    #[must_use]
    pub fn transferencias(&self) -> Vec<Transferencia> {
        self.asegurar_planificador();
        if self.inner.pendiente.load(Ordering::Relaxed) {
            let instantanea = serializar_estado(&bloquear(&self.inner.estado));
            self.apuntar(&instantanea);
        }
        let st = bloquear(&self.inner.estado);
        st.entradas
            .iter()
            .map(EntradaDirecta::a_transferencia)
            .collect()
    }

    /// Pausa una descarga conservando su archivo `.parcial` y metadatos de reanudación.
    ///
    /// # Errors
    /// Si no se puede guardar. Se para igualmente.
    pub fn pausar(&self, id: &str) -> Result<()> {
        let snapshot = {
            let mut st = bloquear(&self.inner.estado);
            let mut encontrada = false;
            for entrada in &mut st.entradas {
                if entrada.id == id {
                    if matches!(
                        entrada.estado,
                        EstadoDescarga::Descargando | EstadoDescarga::EnCola
                    ) {
                        entrada.estado = EstadoDescarga::Pausada;
                        entrada.velocidad = None;
                        entrada.restante = None;
                        entrada.espera_auto = None;
                        entrada.proximo_reintento = None;
                        entrada.reintentos_espera = 0;
                        encontrada = true;
                    } else if entrada.estado == EstadoDescarga::Error
                        && (entrada.espera_auto.is_some() || entrada.espera_del_sitio)
                    {
                        entrada.estado = EstadoDescarga::Pausada;
                        entrada.espera_auto = None;
                        // El plazo que puso el sitio sigue corriendo: al retomarla cuenta lo que quede.
                        if !entrada.espera_del_sitio {
                            entrada.proximo_reintento = None;
                        }
                        entrada.reintentos_espera = 0;
                        encontrada = true;
                    }
                    break;
                }
            }
            if !encontrada {
                return Ok(());
            }
            st.cortar(id);
            serializar_estado(&st)
        };
        let guardada = self.guardar(&snapshot);
        self.inner.despertar.notify_one();
        guardada
    }

    /// Deja de bajar porque la app se cierra, y espera a que conste en el disco por dónde iba cada una.
    /// Al abrir de nuevo siguen solas.
    pub(crate) async fn cerrar(&self) {
        self.inner.cerrando.store(true, Ordering::Release);
        let limite = Instant::now() + PLAZO_CIERRE;
        while Instant::now() < limite && !bloquear(&self.inner.estado).activas.is_empty() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        // Las que esperan a un servidor que no contesta no tienen nada nuevo que apuntar.
        for (_, tarea) in bloquear(&self.inner.estado).tareas.drain() {
            tarea.abort();
        }
        // Lo que iba a escribirse junto con lo siguiente ya no puede esperar.
        self.apuntar(&serializar_estado(&bloquear(&self.inner.estado)));
    }

    /// Vuelve a encolar una descarga pausada o fallida para reanudarla.
    ///
    /// # Errors
    /// Si no se puede guardar. Sigue igualmente.
    pub fn retomar(&self, id: &str) -> Result<()> {
        let snapshot = {
            let mut st = bloquear(&self.inner.estado);
            let parada = |e: &EntradaDirecta| {
                e.id == id && matches!(e.estado, EstadoDescarga::Pausada | EstadoDescarga::Error)
            };
            let Some(i) = st.entradas.iter().position(parada) else {
                return Ok(());
            };
            if st.entradas[i].espera_del_sitio
                && st.entradas[i]
                    .proximo_reintento
                    .is_some_and(|hasta| hasta > Instant::now())
            {
                // Un botón de reintento no puede saltarse el cupo que impuso el alojamiento: espera, y sigue sola.
                if st.entradas[i].estado == EstadoDescarga::Error {
                    return Ok(());
                }
                st.entradas[i].estado = EstadoDescarga::Error;
                let snapshot = serializar_estado(&st);
                drop(st);
                let guardada = self.guardar(&snapshot);
                self.asegurar_planificador();
                self.inner.despertar.notify_one();
                return guardada;
            }
            // Detrás de las que ya esperan: el turno es el de llegada a la cola, no el de alta.
            let mut entrada = st.entradas.remove(i);
            entrada.estado = EstadoDescarga::EnCola;
            entrada.fallo = None;
            entrada.perdido = false;
            entrada.cuenta = None;
            entrada.puerta = None;
            entrada.espera_auto = None;
            entrada.espera_del_sitio = false;
            entrada.reintentar_despues = None;
            entrada.proximo_reintento = None;
            entrada.reintentos_espera = 0;
            entrada.velocidad = None;
            entrada.restante = None;
            st.entradas.push(entrada);
            serializar_estado(&st)
        };
        let guardada = self.guardar(&snapshot);
        self.hay_otra();
        guardada
    }

    /// Baja otra vez una terminada cuyo archivo ya no está, desde el principio y con el mismo nombre.
    ///
    /// # Errors
    /// Si no ha terminado o no se puede guardar.
    pub fn repetir(&self, id: &str) -> Result<()> {
        {
            let mut st = bloquear(&self.inner.estado);
            let entrada = st
                .entradas
                .iter_mut()
                .find(|e| e.id == id && e.estado == EstadoDescarga::Completada)
                .ok_or("esa descarga aún no ha terminado")?;
            entrada.estado = EstadoDescarga::Pausada;
            entrada.descargado = 0;
            entrada.partes.clear();
            (entrada.etag, entrada.last_modified) = (None, None);
        }
        self.retomar(id)
    }

    /// Quita una descarga de la lista. Con `borrar_archivos`, antes van a la Papelera el archivo y lo
    /// que hubiera a medias; devuelve lo que se ha movido.
    ///
    /// # Errors
    /// Si algo no se puede mover a la Papelera o la lista no se puede guardar. La descarga sigue
    /// entonces en la lista: en pausa si se movió algo y, si no, como estaba.
    pub async fn quitar(&self, id: &str, borrar_archivos: bool) -> Result<Vec<PathBuf>> {
        let (tareas, activa) = {
            let mut st = bloquear(&self.inner.estado);
            let Some(entrada) = st.entradas.iter().find(|e| e.id == id) else {
                return Ok(Vec::new());
            };
            let activa = matches!(
                entrada.estado,
                EstadoDescarga::Descargando | EstadoDescarga::EnCola
            );
            // También la que se cortó hace nada: puede tener aún el archivo cogido.
            ([st.tareas.remove(id), st.soltando.remove(id)], activa)
        };
        // Si no se guarda aquí, se ve justo debajo.
        let sin_guardar = self.pausar(id).is_err();
        for tarea in tareas.into_iter().flatten() {
            tarea.abort();
            // Nada se mueve hasta que haya soltado el archivo.
            let _ = tarea.await;
        }
        // Que conste parada antes de tocar sus archivos: si no, al reabrir los volvería a bajar.
        // Una que ya no bajaba consta así desde que paró.
        if activa || sin_guardar {
            let parada = serializar_estado(&bloquear(&self.inner.estado));
            if let Err(e) = self.guardar(&parada) {
                if activa {
                    // Sigue como estaba, que es como sigue guardada.
                    let _ = self.retomar(id);
                }
                return Err(e);
            }
        }
        let entrada = {
            let st = bloquear(&self.inner.estado);
            st.entradas
                .iter()
                .find(|e| e.id == id)
                .map(|e| (e.carpeta.clone(), e.ruta_final.clone()))
        };
        if let Some((_, Some(ruta))) = &entrada {
            let _ = mega::quitar_lo_descifrado(&ruta_parcial_de(ruta));
        }
        let movidas = match entrada {
            Some((carpeta, Some(ruta))) if borrar_archivos => {
                let parcial = ruta_parcial_de(&ruta);
                mover_a_papelera(&[ruta, parcial], &carpeta).inspect_err(|e| {
                    if activa && !se_movio_algo(e.as_ref()) {
                        // El motivo que se cuenta es el de la Papelera.
                        let _ = self.retomar(id);
                    }
                })?
            }
            _ => Vec::new(),
        };
        let url_previa = bloquear(&self.inner.estado)
            .entradas
            .iter()
            .find(|entrada| entrada.id == id)
            .map(|entrada| entrada.url.clone());
        let _turno_mega = url_previa
            .as_deref()
            .filter(|url| mega::leer_enlace(url).is_some())
            .and(self.inner.almacen_claves_mega.as_ref())
            .map(|_| bloquear(&self.inner.turno_almacen_mega));
        let quitada = {
            let mut st = bloquear(&self.inner.estado);
            if let Some(i) = st.entradas.iter().position(|e| e.id == id) {
                let quitada = st.entradas.remove(i);
                st.activas.remove(id);
                bloquear(&self.inner.propios).remove(id);
                if self.inner.en_tanda.load(Ordering::Acquire) > 0 {
                    self.apuntar_pronto();
                } else if let Err(e) = self.guardar_en_orden(&serializar_estado(&st)) {
                    st.entradas.insert(i, quitada);
                    return Err(sigue_en_la_lista(e, &movidas));
                }
                Some((i, quitada))
            } else {
                None
            }
        };
        if let Some((i, quitada)) = quitada
            && mega::leer_enlace(&quitada.url).is_some()
            && let Err(error) = self.limpiar_clave_mega_con_url(id, Some(quitada.url.as_str()))
        {
            let mut st = bloquear(&self.inner.estado);
            st.entradas.insert(i, quitada);
            let lista = serializar_estado(&st);
            if self.guardar(&lista).is_err() {
                self.apuntar(&lista);
            }
            return Err(error.into());
        }
        self.inner.despertar.notify_one();
        Ok(movidas)
    }

    /// Mientras no se suelte, quitar una no espera a que se escriba la lista: con cientos, escribirla entera por cada una
    /// tardaba mucho más que moverlas. Al soltarlo queda escrita.
    #[must_use]
    pub(crate) fn quitar_en_tanda(&self) -> EnTanda {
        self.inner.en_tanda.fetch_add(1, Ordering::AcqRel);
        EnTanda(self.clone())
    }

    /// Cambia el nombre del archivo de una descarga terminada, sin pisar otro. Devuelve dónde queda.
    ///
    /// # Errors
    /// Si no ha terminado, su archivo ya no está o el disco no deja.
    pub fn renombrar(&self, id: &str, nombre: &str) -> Result<PathBuf> {
        let mut st = bloquear(&self.inner.estado);
        let entrada = st
            .entradas
            .iter_mut()
            .find(|e| e.id == id && e.estado == EstadoDescarga::Completada)
            .ok_or("esa descarga aún no ha terminado")?;
        let antes = entrada.ruta_final.clone().ok_or("no tiene archivo")?;
        let ruta = cambiar_nombre(&antes, nombre)?;
        let nuevo = ruta
            .file_name()
            .map_or_else(|| nombre.to_owned(), |n| n.to_string_lossy().into_owned());
        let anterior = std::mem::replace(&mut entrada.nombre, nuevo);
        entrada.ruta_final = Some(ruta.clone());
        if let Err(e) = self.guardar(&serializar_estado(&st)) {
            // Sin apuntarlo se perdería de vista al reabrir: vuelve a llamarse como antes.
            if std::fs::rename(&ruta, &antes).is_ok()
                && let Some(entrada) = st.entradas.iter_mut().find(|e| e.id == id)
            {
                entrada.nombre = anterior;
                entrada.ruta_final = Some(antes);
            }
            return Err(e);
        }
        Ok(ruta)
    }

    /// El archivo de una descarga terminada está ahora en `ruta`: lo ha movido la app.
    ///
    /// # Errors
    /// Si no ha terminado o no se puede guardar. Entonces consta donde estaba.
    pub(crate) fn situar(&self, id: &str, ruta: &Path) -> Result<()> {
        let mut st = bloquear(&self.inner.estado);
        let i = st
            .entradas
            .iter()
            .position(|e| e.id == id && e.estado == EstadoDescarga::Completada)
            .ok_or("esa descarga aún no ha terminado")?;
        let antes = st.entradas[i].clone();
        let entrada = &mut st.entradas[i];
        if let (Some(carpeta), Some(nombre)) = (ruta.parent(), ruta.file_name()) {
            entrada.carpeta = carpeta.to_path_buf();
            entrada.nombre = nombre.to_string_lossy().into_owned();
        }
        entrada.ruta_final = Some(ruta.to_path_buf());
        self.guardar(&serializar_estado(&st)).inspect_err(|_| {
            st.entradas[i] = antes;
        })
    }

    /// Fija el límite global de velocidad de bajada en bytes por segundo (`None` = sin límite).
    pub fn limites(&self, bajada: Option<NonZeroU32>) {
        let mut st = bloquear(&self.inner.estado);
        st.limite_bajada = bajada;
    }

    /// Ata los sockets HTTP de descarga a una interfaz de red concreta (p. ej. una VPN). Si no es la que
    /// había, lo que esté bajando por la otra se corta ya y sigue por esta donde iba.
    pub fn con_interfaz(&self, interfaz: Option<String>) {
        let limpia = interfaz
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty());
        {
            let mut st = bloquear(&self.inner.estado);
            if st.interfaz == limpia {
                return;
            }
            self.inner.resolutor.set_interface(limpia.clone());
            self.inner.clientes.olvidar();
            st.interfaz = limpia;
            let en_marcha: Vec<_> = st.tareas.keys().cloned().collect();
            for id in en_marcha {
                st.cortar(&id);
            }
            st.activas.clear();
            for e in &mut st.entradas {
                if e.estado == EstadoDescarga::Descargando {
                    e.estado = EstadoDescarga::EnCola;
                    e.velocidad = None;
                    e.restante = None;
                } else if e.espera_auto.is_some_and(CausaFallo::es_de_red) {
                    // Quizá solo le fallaba la otra.
                    e.proximo_reintento = None;
                }
            }
            self.apuntar(&serializar_estado(&st));
        }
        self.inner.cambios_de_red.send_modify(|n| *n += 1);
        self.inner.despertar.notify_one();
    }

    /// Lo que dé `tarea`, que habla con la red por su cuenta, salvo que antes se elija otra.
    pub(super) async fn por_esta_red<T>(
        &self,
        tarea: impl Future<Output = Result<T>>,
    ) -> Result<T> {
        let mut cambios = self.inner.cambios_de_red.subscribe();
        tokio::select! {
            biased;
            Ok(()) = cambios.changed() => {
                Err("Se ha cambiado la red mientras se preguntaba: prueba otra vez".into())
            }
            hecho = tarea => hecho,
        }
    }

    /// Hasta qué byte de una se puede leer sin saltos desde `desde`.
    pub(crate) fn hay_desde(&self, id: &str, desde: u64) -> u64 {
        let st = bloquear(&self.inner.estado);
        let Some(e) = st.entradas.iter().find(|e| e.id == id) else {
            return desde;
        };
        if e.estado == EstadoDescarga::Completada {
            return e.tamano.unwrap_or(desde);
        }
        if e.partes.is_empty() {
            return e.descargado.max(desde);
        }
        let mut hasta = desde;
        // Van seguidas y en orden.
        for p in &e.partes {
            if p.inicio <= hasta && hasta < p.siguiente_byte() {
                hasta = p.siguiente_byte();
            }
        }
        hasta
    }

    /// Qué partes de una que se baja por varios sitios a la vez han llegado.
    pub(crate) fn tira(&self, id: &str) -> Vec<crate::detalle::Tramo> {
        /// En cuántos se mira el archivo.
        const MIRADAS: usize = 512;
        let st = bloquear(&self.inner.estado);
        let suya = st.entradas.iter().find(|e| e.id == id);
        let Some((e, total)) = suya.and_then(|e| Some((e, e.tamano.filter(|t| *t > 0)?))) else {
            return Vec::new();
        };
        let entera = e.estado == EstadoDescarga::Completada;
        let miradas = MIRADAS.min(usize::try_from(total).unwrap_or(MIRADAS));
        let corte = |n: usize| (u128::from(total) * n as u128 / miradas as u128) as u64;
        crate::detalle::resumir(miradas, |i| {
            let (desde, hasta) = (corte(i), corte(i + 1));
            let suyo = |inicio: u64, llega: u64| llega.min(hasta).saturating_sub(inicio.max(desde));
            let hay: u64 = match () {
                () if entera => hasta - desde,
                () if e.partes.is_empty() => suyo(0, e.descargado),
                () => e
                    .partes
                    .iter()
                    .map(|p| suyo(p.inicio, p.siguiente_byte()))
                    .sum(),
            };
            (hay as f32 / (hasta - desde).max(1) as f32, None)
        })
    }

    /// Alguien que está viendo `id` espera por ese byte: se baja antes que lo demás.
    pub(crate) fn quiere_ver(&self, id: &str, desde: u64) {
        bloquear(&self.inner.mirando).insert(id.to_owned(), (desde, Instant::now()));
    }

    /// Lo que hace falta para ver una que está bajando: dónde está y cuánto medirá.
    ///
    /// # Errors
    /// Si ya no está, aún no se sabe lo que mide o no ha llegado nada.
    pub(crate) fn para_ver(&self, id: &str) -> Result<(PathBuf, u64, String)> {
        let st = bloquear(&self.inner.estado);
        let e = st.entradas.iter().find(|e| e.id == id);
        let e = e.ok_or("esa descarga ya no está en la lista")?;
        let ruta = match e.estado {
            EstadoDescarga::Completada => e.ruta_final.clone(),
            _ => e.ruta_parcial(),
        };
        match (ruta, e.tamano) {
            (Some(ruta), Some(tamano)) if tamano > 0 && ruta.is_file() => {
                Ok((ruta, tamano, e.nombre.clone()))
            }
            _ => Err("Aún no ha llegado nada: prueba dentro de un momento".into()),
        }
    }

    /// Interfaz de red a la que están atadas las descargas directas, si se fijó.
    #[must_use]
    pub fn interfaz(&self) -> Option<String> {
        bloquear(&self.inner.estado).interfaz.clone()
    }

    /// Devuelve el motivo en español del último fallo de `id`, si está disponible.
    #[must_use]
    pub fn fallo(&self, id: &str) -> Option<String> {
        let st = bloquear(&self.inner.estado);
        st.entradas
            .iter()
            .find(|e| e.id == id)
            .and_then(|e| e.fallo.clone())
    }

    /// Causa de entorno por la que `id` está esperando a recuperarse sola.
    #[must_use]
    pub fn causa(&self, id: &str) -> Option<CausaFallo> {
        bloquear(&self.inner.estado)
            .entradas
            .iter()
            .find(|e| e.id == id)
            .and_then(|e| e.espera_auto)
    }

    /// Ha vuelto la red: lo que esperaba por ella se reintenta ya, sin agotar su espera.
    pub fn hay_red(&self) {
        for e in &mut bloquear(&self.inner.estado).entradas {
            // Lo que ha pedido un servidor se respeta aunque cambie la red.
            if e.espera_auto.is_some_and(CausaFallo::es_de_red) && !e.espera_del_sitio {
                e.proximo_reintento = None;
            }
        }
        self.reanudar_en_espera();
    }

    /// Reencola las descargas cuya condición de espera ya se haya recuperado (o les toque reintentar
    /// la red). Devuelve cuántas se han puesto en marcha.
    pub fn reanudar_en_espera(&self) -> usize {
        let ahora = Instant::now();
        let (cuantas, snapshot) = {
            let mut st = bloquear(&self.inner.estado);
            let mut reencoladas = 0usize;
            for e in &mut st.entradas {
                if e.estado != EstadoDescarga::Error {
                    continue;
                }
                if e.espera_del_sitio {
                    if e.proximo_reintento.is_some_and(|t| ahora < t) {
                        continue;
                    }
                    e.estado = EstadoDescarga::EnCola;
                    e.velocidad = None;
                    e.restante = None;
                    e.espera_del_sitio = false;
                    e.reintentar_despues = None;
                    e.proximo_reintento = None;
                    reencoladas += 1;
                    continue;
                }
                let Some(causa) = e.espera_auto else {
                    continue;
                };
                if !condicion_recuperada(causa, &e.carpeta, e.tamano, e.descargado) {
                    continue;
                }
                if e.proximo_reintento.is_some_and(|t| ahora < t) && causa.es_de_red() {
                    continue;
                }
                e.estado = EstadoDescarga::EnCola;
                e.velocidad = None;
                e.restante = None;
                e.proximo_reintento = None;
                reencoladas += 1;
            }
            if reencoladas == 0 {
                return 0;
            }
            (reencoladas, serializar_estado(&st))
        };
        self.apuntar(&snapshot);
        self.hay_otra();
        cuantas
    }

    /// Detiene temporalmente las descargas directas que escriben en el mismo volumen que `raiz`
    /// por falta de espacio, conservando el `.parcial` y marcándolas para seguir solas.
    pub fn pausar_por_disco(&self, raiz: &Path) -> usize {
        let vol_raiz = crate::salud::volumen_de(raiz);
        let (n, snapshot) = {
            let mut st = bloquear(&self.inner.estado);
            let mut ids = Vec::new();
            let motivo = CausaFallo::DiscoLleno.mensaje_usuario(Some(raiz));
            for e in &mut st.entradas {
                if !matches!(
                    e.estado,
                    EstadoDescarga::Descargando | EstadoDescarga::EnCola
                ) {
                    continue;
                }
                let mismo_disco = match &vol_raiz {
                    Some(v) => crate::salud::volumen_de(&e.carpeta).as_ref() == Some(v),
                    None => {
                        e.carpeta.starts_with(raiz)
                            || crate::salud::volumen_de(&e.carpeta).is_none()
                    }
                };
                if !mismo_disco {
                    continue;
                }
                e.estado = EstadoDescarga::Error;
                e.velocidad = None;
                e.restante = None;
                e.espera_auto = Some(CausaFallo::DiscoLleno);
                e.fallo = Some(motivo.clone());
                e.proximo_reintento = Some(Instant::now() + Duration::from_secs(5));
                ids.push(e.id.clone());
            }
            if ids.is_empty() {
                return 0;
            }
            let cortadas = ids.iter().filter(|id| st.cortar(id)).count();
            (cortadas, serializar_estado(&st))
        };
        self.apuntar(&snapshot);
        self.inner.despertar.notify_one();
        n
    }

    /// Pregunta a un alojamiento conocido qué archivo hay detrás de un enlace público, sin bajarlo.
    pub async fn mirar_enlace(&self, url: &str) -> Result<Resuelto> {
        self.por_esta_red(async {
            self.resolver_enlace(url.trim()).await.map_err(|e| {
                match e {
                    ErrorIntento::Transitorio { motivo, .. } => {
                        Percance::de(&motivo).para_ahora_de(&motivo)
                    }
                    otro => otro.into_motivo(),
                }
                .into()
            })
        })
        .await
    }

    /// Trae a memoria un archivo pequeño, con la cuenta de la persona si la pide.
    pub async fn traer(&self, url: &str, tope: usize) -> Result<Vec<u8>> {
        let suyo = self.hacia(url);
        self.por_esta_red(async {
            match suyo.en_memoria(url.trim().to_owned(), tope).await {
                Ok((200, cuerpo)) => Ok(cuerpo),
                Ok((codigo, _)) => {
                    Err(format!("el servidor ha contestado con un error {codigo}").into())
                }
                Err(FalloEnlace::Pasajero(motivo)) => {
                    Err(Percance::de(&motivo).para_ahora_de(&motivo).into())
                }
                Err(FalloEnlace::Definitivo(motivo) | FalloEnlace::Perdido(motivo)) => {
                    Err(motivo.into())
                }
                Err(FalloEnlace::Cuenta(falta)) => Err(falta.frase().into()),
            }
        })
        .await
    }

    /// Pregunta al servidor si detrás de una dirección hay un archivo, sin bajarlo.
    pub async fn mirar_archivo(&self, url: &str) -> Result<Sondeo> {
        self.por_esta_red(self.hacia(url).sondear(url)).await
    }

    async fn sondear(&self, url: &str) -> Result<Sondeo> {
        if self.por_tor {
            validar_url_inicial(url.trim(), self.politica_para(url))?;
        }
        if ftp::es_ftp(url.trim()) {
            return self.sondear_ftp(url.trim()).await;
        }
        if sftp::es_sftp(url.trim()) {
            return self.sondear_sftp(url.trim()).await;
        }
        if carpeta::es_de_carpeta(url.trim()) {
            return self.sondear_carpeta(url.trim()).await;
        }
        let resp = match self
            .abrir_respuesta_segura(url.trim(), 0, None, None, None)
            .await
        {
            Err(ErrorIntento::Puerta(_)) => return Ok(Sondeo::ConPuerta),
            Err(ErrorIntento::EnEspera { motivo, .. }) => return Err(motivo.into()),
            otra => otra,
        };
        let resp = resp.map_err(|e| match e {
            // El detalle de la red no le dice nada a quien ha pegado una dirección.
            ErrorIntento::Transitorio { .. } | ErrorIntento::FalloEspejo(_) => {
                "Esa dirección no contesta: mira que esté bien escrita o prueba más tarde"
                    .to_owned()
            }
            otro => otro.into_motivo(),
        })?;
        let codigo = resp.status();
        let meta = MetadatosRespuesta::desde(&resp);
        if matches!(codigo.as_u16(), 404 | 410) {
            return Err(format!("Esa dirección no existe (error {})", codigo.as_u16()).into());
        }
        if !codigo.is_success() {
            return Ok(Sondeo::Rechazo(codigo.as_u16()));
        }
        if let Some(emisora) = emisora::reconocer(resp.headers(), &meta) {
            return Ok(Sondeo::Emisora(emisora));
        }
        let nombre = meta
            .nombre_disposicion
            .clone()
            .or_else(|| nombre_desde_url(resp.url().as_str()));
        let es_pagina = if meta.tipo.is_empty() {
            !nombre
                .as_deref()
                .and_then(|n| dividir_extension(n).1)
                .is_some_and(|e| !PAGINAS.contains(&e.to_ascii_lowercase().as_str()))
        } else {
            meta.tipo.contains("html") || DE_EMISION.iter().any(|t| meta.tipo.contains(t))
        };
        if es_pagina && !meta.es_adjunto {
            if resp.url().host_str() == Some("drive.usercontent.google.com") {
                let html = self.leer_inicio_html(resp).await?;
                if parece_aviso_de_drive(&html) {
                    let texto = String::from_utf8_lossy(&html);
                    let (nombre_pagina, tamano_pagina) = datos_del_aviso_drive(&texto);
                    return Ok(Sondeo::GoogleDriveSinAnalizar(Archivo {
                        nombre: nombre.or(nombre_pagina),
                        tamano: tamano_pagina,
                    }));
                }
            }
            return Ok(Sondeo::Pagina);
        }
        Ok(Sondeo::Archivo(Archivo {
            nombre,
            tamano: meta.total_estimado,
        }))
    }

    async fn leer_inicio_html(&self, mut respuesta: reqwest::Response) -> Result<Vec<u8>> {
        let mut html = Vec::new();
        while html.len() < TOPE_AVISO_DRIVE {
            let trozo = tokio::time::timeout(TIMEOUT_CONEXION, respuesta.chunk())
                .await
                .map_err(|_| "Google Drive tardó demasiado al mostrar el aviso")??;
            let Some(trozo) = trozo else { break };
            let copiar = (TOPE_AVISO_DRIVE - html.len()).min(trozo.len());
            html.extend_from_slice(&trozo[..copiar]);
            if copiar < trozo.len() {
                break;
            }
        }
        Ok(html)
    }

    /// Pone en marcha las que caben, por orden. En cuanto vuelve constan bajando: quien reparte los turnos no
    /// suelta otra creyendo que la anterior no ha empezado.
    fn lanzar(&self) {
        let Ok(handle) = tokio::runtime::Handle::try_current() else {
            return;
        };
        let mut guardia = bloquear(&self.inner.estado);
        let st = &mut *guardia;
        if [RED_POR_ELEGIR, undaload_sources::net::proxy::SIN_LISTO]
            .iter()
            .any(|no| st.interfaz.as_deref() == Some(no))
            || self.inner.cerrando.load(Ordering::Acquire)
        {
            return;
        }
        let mut servidores = bloquear(&self.inner.servidores);
        let mut alguna = false;
        let hay_claves = self.inner.mega_claves_restauradas.load(Ordering::Acquire);
        while let Some(i) = siguiente(st, &mut servidores, Instant::now(), hay_claves) {
            let entrada = &mut st.entradas[i];
            entrada.estado = EstadoDescarga::Descargando;
            entrada.fallo = None;
            let id = entrada.id.clone();
            st.activas.insert(id.clone());
            let anterior = st.soltando.remove(&id);
            // Lo dice la descarga, y no el asa con la que se ha despertado a quien reparte.
            let (gestor, suya) = (self.por_tor(entrada.por_tor), id.clone());
            let tarea = handle.spawn(async move {
                if let Some(anterior) = anterior {
                    let _ = anterior.await;
                }
                gestor.ejecutar_descarga(&suya).await;
            });
            st.tareas.insert(id, tarea);
            alguna = true;
        }
        drop(servidores);
        drop(guardia);
        if alguna {
            self.apuntar_pronto();
        }
    }

    /// Hay una nueva que puede empezar: empieza ya si cabe, y si no, cuando quepa.
    fn hay_otra(&self) {
        self.asegurar_planificador();
        self.lanzar();
        self.inner.despertar.notify_one();
    }

    fn asegurar_planificador(&self) {
        let Ok(handle) = tokio::runtime::Handle::try_current() else {
            return;
        };
        let mut activo = bloquear(&self.inner.planificador_activo);
        if *activo {
            return;
        }
        *activo = true;
        drop(activo);

        let clon = self.clone();
        handle.spawn(async move {
            loop {
                let proxima_espera = {
                    let mut st = bloquear(&clon.inner.estado);
                    let ahora = Instant::now();
                    let mut reencoladas = false;
                    for e in &mut st.entradas {
                        if e.estado != EstadoDescarga::Error {
                            continue;
                        }
                        if e.espera_del_sitio {
                            if e.proximo_reintento.is_some_and(|t| ahora < t) {
                                continue;
                            }
                            e.estado = EstadoDescarga::EnCola;
                            e.velocidad = None;
                            e.restante = None;
                            e.espera_del_sitio = false;
                            e.reintentar_despues = None;
                            e.proximo_reintento = None;
                            reencoladas = true;
                            continue;
                        }
                        let Some(causa) = e.espera_auto else {
                            continue;
                        };
                        if e.proximo_reintento.is_some_and(|t| ahora < t) {
                            continue;
                        }
                        if condicion_recuperada(causa, &e.carpeta, e.tamano, e.descargado) {
                            e.estado = EstadoDescarga::EnCola;
                            e.velocidad = None;
                            e.restante = None;
                            e.proximo_reintento = None;
                            e.reintentar_despues = None;
                            reencoladas = true;
                        } else {
                            e.proximo_reintento =
                                Some(ahora + espera_reintento(e.espera_auto, e.reintentos_espera));
                        }
                    }
                    if reencoladas {
                        clon.apuntar_pronto();
                    }
                    let callados = bloquear(&clon.inner.servidores).proximo(ahora);
                    st.entradas
                        .iter()
                        .filter(|e| {
                            e.estado == EstadoDescarga::Error
                                && (e.espera_auto.is_some() || e.espera_del_sitio)
                        })
                        .filter_map(|e| e.proximo_reintento)
                        .chain(callados)
                        .min()
                };

                clon.lanzar();

                match proxima_espera {
                    Some(hasta) => {
                        let demora = hasta.saturating_duration_since(Instant::now());
                        if !demora.is_zero() {
                            let _ =
                                tokio::time::timeout(demora, clon.inner.despertar.notified()).await;
                        }
                    }
                    None => clon.inner.despertar.notified().await,
                }
            }
        });
    }
}

fn parece_aviso_de_drive(html: &[u8]) -> bool {
    let html = String::from_utf8_lossy(html).to_ascii_lowercase();
    html.contains("uc-warning-caption")
        || html.contains("can't scan this file")
        || html.contains("no se puede analizar este archivo")
        || html.contains("demasiado grande para analizar")
}

/// El nombre y el tamaño que pone Google en su aviso: `<a>nombre</a> (4.4G)`, con el tamaño fuera del enlace o dentro.
fn datos_del_aviso_drive(html: &str) -> (Option<String>, Option<u64>) {
    let Some(resto) = html
        .split_once("uc-name-size")
        .and_then(|(_, resto)| resto.split_once('>'))
        .map(|(_, resto)| resto)
    else {
        return (None, None);
    };
    let mut texto = String::new();
    for trozo in resto.split_inclusive('<') {
        let (etiqueta, dicho) = trozo.split_once('>').unwrap_or(("", trozo));
        if etiqueta.starts_with("/span") || etiqueta.starts_with("/div") || texto.len() > 2_000 {
            break;
        }
        texto.push_str(dicho.trim_end_matches('<'));
    }
    let texto = texto
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&");
    let texto = texto.trim();
    let (nombre, tamano) = texto
        .strip_suffix(')')
        .and_then(|texto| texto.rsplit_once('('))
        .and_then(|(nombre, tamano)| Some((nombre.trim(), tamano_en_bytes(tamano)?)))
        .map_or((texto, None), |(nombre, tamano)| (nombre, Some(tamano)));
    let nombre = sanear_nombre(nombre);
    ((!nombre.is_empty()).then_some(nombre), tamano)
}

fn tamano_en_bytes(texto: &str) -> Option<u64> {
    let texto = texto.trim();
    let corte = texto.find(|c: char| !c.is_ascii_digit() && !matches!(c, '.' | ','))?;
    let (numero, unidad) = texto.split_at(corte);
    let numero = numero.replace(',', ".").parse::<f64>().ok()?;
    if !numero.is_finite() || numero < 0.0 {
        return None;
    }
    let factor = match unidad.trim().to_ascii_lowercase().as_str() {
        "b" => 1.0,
        "kb" | "kib" | "k" => 1024.0,
        "mb" | "mib" | "m" => 1024.0 * 1024.0,
        "gb" | "gib" | "g" => 1024.0 * 1024.0 * 1024.0,
        "tb" | "tib" | "t" => 1024.0 * 1024.0 * 1024.0 * 1024.0,
        _ => return None,
    };
    let bytes = numero * factor;
    (bytes <= MAX_TAMANO_BYTES as f64).then_some(bytes.round() as u64)
}
