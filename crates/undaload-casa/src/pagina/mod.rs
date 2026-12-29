//! La página para el móvil, y para quien no tiene nada instalado.
//!
//! Está apagada de fábrica y solo se ve en casa. Va por HTTPS con un certificado de este Mac: el navegador avisa
//! la primera vez de que no lo conoce, y la app enseña su huella y pide compararla antes de seguir.
//!
//! Hay dos maneras de entrar. Un **móvil emparejado** maneja la app: trae un código de un solo uso que
//! caduca, no ve nada hasta que se le acepta en el Mac, se le puede quitar y se olvida si no viene en un mes. Un **invitado** solo ve lo que se le ofrece o deja algo, mientras dura el
//! enlace. Ni uno ni otro ven rutas del disco, y ninguno borra nada.

#[cfg(test)]
mod ataques;
mod bajadas;
mod qbittorrent;

/// Genera una clave aleatoria de 256 bits para usar como credencial aparte del certificado de casa.
#[must_use]
pub fn secreto_aleatorio() -> String {
    crate::escucha::al_azar()
}
mod llaves;
mod opds;
pub(crate) mod servir;
mod trozos;
mod web;

use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr};
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicU16, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use hyper::body::Incoming;
use hyper::header::{
    CACHE_CONTROL, CONTENT_SECURITY_POLICY, COOKIE, HOST, HeaderName, HeaderValue, ORIGIN,
    REFERRER_POLICY, SET_COOKIE, X_CONTENT_TYPE_OPTIONS,
};
use hyper::{Method, Request, StatusCode};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::net::TcpListener;
use tokio::sync::watch;
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;

use undaload_engines::store::Store;

use crate::escucha::{
    DE_LEJOS, Quien, Respuesta, SinContestar, dato, estado, json, leer_entero, leer_json, no,
};
use crate::portero::Portero;
use crate::vecindad::{Vecindad, cogido};
use crate::{Fallo, Huella, Identidad, Red, tls};
pub use llaves::{Enlace, Espera, Movil};
use llaves::{Entrada, Llave, Llaves, Pase};
pub use opds::tipo_de_libro;
pub(crate) use web::ICONO;

const TOPE: usize = 64 * 1024;
/// Uno con cientos de miles de trozos no pasa de aquí.
const TOPE_TORRENT: usize = 16 * 1024 * 1024;
/// La lista de lo que se va a subir: como la de los aparatos.
const TOPE_LISTA: usize = 8 * 1024 * 1024;
/// Lo que se espera un cambio antes de contestar que todo sigue igual.
const ESPERA_CAMBIO: Duration = Duration::from_secs(if cfg!(test) { 2 } else { 25 });
/// Cada cuánto se mira si ya ha terminado quien seguía bajando con un enlace caducado.
const MIRA_REZAGADOS: Duration = Duration::from_secs(60);
/// Cada cuánto se mira si un móvil sigue dentro.
const REPASO: Duration = Duration::from_secs(20);
/// Cada cuánto se cuenta, como mucho, lo que se lleva un navegador.
const RITMO_DE_LLEVADO: Duration = Duration::from_millis(500);
/// El puerto que se intenta primero. Siempre el mismo: así vale el enlace guardado en el móvil.
pub const PUERTO: u16 = 53_380;
/// Cuántos seguidos se prueban si ese lo tiene otro. Después, el que dé el sistema.
const SEGUIDOS: u16 = 9;
/// Lo que se espera a que quede libre antes de cambiar: al actualizarse la app, el de antes tarda en soltarlo.
const PACIENCIA: Duration = Duration::from_secs(if cfg!(test) { 1 } else { 4 });

/// Lo que tarda en saberse.
pub type Futuro<T> = Pin<Box<dyn Future<Output = T> + Send>>;

/// Lo que se ve de las descargas desde el móvil.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Vista {
    /// Lo que baja y lo que acaba de bajar, en el orden de la app.
    pub descargas: Vec<Descarga>,
    /// Bytes por segundo que entran.
    pub baja: u64,
    /// Sitio que queda, ya dicho.
    pub libre: String,
    /// Hay alguna que se puede pausar.
    pub alguna_en_marcha: bool,
    /// Hay alguna que puede seguir.
    pub alguna_parada: bool,
    /// El asistente ha preguntado algo y espera.
    pub pregunta: bool,
    /// Lo que hace Undine, con el nombre con el que se pide su dibujo. Nada, si la persona la ha quitado.
    pub undine: Option<String>,
    /// Lo que se ve o se oye en el Mac o en una tele. Va aparte: cambia a su ritmo.
    #[serde(skip)]
    pub viendo: Option<Viendo>,
    /// La conversación con el asistente, ya en JSON. También aparte, y solo a quien la tenga delante.
    #[serde(skip)]
    pub charla: Option<Arc<str>>,
}

/// Lo que se está viendo o escuchando, y con qué se maneja.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Viendo {
    /// Cuál es: una orden para otra cosa no vale.
    pub n: String,
    /// Cómo se llama.
    pub titulo: String,
    /// «En la tele del salón», «En el Mac».
    pub donde: String,
    /// Lo que hay que contar: que se está preparando, que la tele se ha ido. Vacío, si va bien.
    pub dicho: String,
    /// Solo suena.
    pub audio: bool,
    /// Avanza.
    pub va: bool,
    /// Segundo por el que iba al medirlo.
    pub segundo: f64,
    /// Cuánto dura, si se sabe.
    pub dura: Option<f64>,
    /// A cuántas veces su velocidad.
    pub velocidad: f64,
    /// De 0 a 100. Nada si desde aquí no se puede mover.
    pub volumen: Option<u8>,
    /// Sin sonido.
    pub callado: bool,
    /// Hay algo detrás, y algo delante.
    pub siguiente: bool,
    pub anterior: bool,
    /// Los subtítulos que trae.
    pub subtitulos: Vec<Opcion>,
    /// Se ve en una tele.
    pub en_tele: bool,
    /// Se puede mandar a una.
    pub a_la_tele: bool,
    /// Se está mirando qué teles hay.
    pub buscando: bool,
    /// Las que han salido.
    pub teles: Vec<Opcion>,
    /// Cuándo se midió.
    #[serde(skip)]
    pub medido: Instant,
}

/// Una de las que se pueden elegir.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Opcion {
    /// Con el que se elige.
    pub id: String,
    /// Cómo se llama.
    pub nombre: String,
    /// Es la de ahora.
    pub puesta: bool,
}

/// Lo que se le manda a lo que se está viendo.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(tag = "hace", rename_all = "snake_case")]
pub enum DelMando {
    /// Se para. Repetida no cambia nada.
    Pausar,
    /// Sigue. Repetida tampoco.
    Seguir,
    /// Adelanta, o retrocede con un número negativo.
    Saltar {
        /// Cuántos segundos.
        segundos: f64,
    },
    /// Va a un sitio.
    Ir {
        /// A qué segundo.
        segundo: f64,
    },
    /// Cambia el volumen.
    Volumen {
        /// De 0 a 100.
        a: u8,
    },
    /// Quita el sonido o lo devuelve.
    Callar,
    /// Pasa a lo siguiente.
    Siguiente,
    /// Vuelve a lo anterior.
    Anterior,
    /// Pone unos subtítulos, o ninguno.
    Subtitulos {
        /// Cuáles.
        #[serde(default)]
        id: Option<String>,
    },
    /// Mira qué teles hay.
    BuscarTeles,
    /// Lo lleva a una.
    Tele {
        /// A cuál.
        id: String,
    },
    /// Lo trae de vuelta al Mac.
    Aqui,
}

/// Una descarga, con sus palabras.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Descarga {
    /// Con el que se pausa.
    pub id: String,
    /// Cómo se llama.
    pub titulo: String,
    /// «3,2 MB/s · quedan 4 min».
    pub detalle: String,
    /// De 0 a 1. Nada si no se sabe.
    pub avance: Option<f64>,
    /// Qué se puede hacer: `pausar`, `seguir` o nada.
    pub accion: Option<&'static str>,
    /// `bien`, `mal`, `atencion` o nada.
    pub tono: Option<&'static str>,
    /// Con qué se ve o se oye en el móvil, si ya se puede.
    pub ver: Option<i64>,
    /// `video` o `audio`, si se puede ver.
    pub forma: Option<&'static str>,
}

/// Configuración de acceso compatible con qBittorrent. Las claves las lee y guarda la app en su Llavero.
#[derive(Clone)]
pub struct QbittorrentConfig {
    /// Nombre de usuario aleatorio.
    pub usuario: String,
    /// Contraseña aleatoria.
    pub clave: String,
    /// Donde consta qué ha pedido cada programa. La clave no se guarda en ella.
    pub base: Store,
}

/// Un programa que ha iniciado sesión en la API.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct VisitaApi {
    /// Nombre enviado por el programa, saneado y acotado.
    pub programa: String,
    /// Dirección de este Mac desde la que se conectó.
    pub ip: String,
    /// Segundos desde 1970, UTC.
    pub cuando: u64,
}

/// Petición de la API de descarga hacia el hilo de la app.
#[derive(Clone, Debug)]
pub enum QbPide {
    Info {
        hashes: Vec<String>,
    },
    Properties {
        hash: String,
        save_path: Option<String>,
    },
    Files {
        hash: String,
    },
    AddUrl {
        url: String,
        categoria: String,
        opciones: QbOpcionesAlta,
    },
    AddFile {
        nombre: String,
        bytes: Vec<u8>,
        categoria: String,
        opciones: QbOpcionesAlta,
    },
    Pause {
        hashes: Vec<String>,
    },
    Resume {
        hashes: Vec<String>,
    },
    Delete {
        hashes: Vec<String>,
        papelera: bool,
    },
    /// ¿Vale esa categoría? Cuál tiene cada una lo lleva la API.
    SetCategory {
        categoria: String,
    },
    ShareLimits {
        hashes: Vec<String>,
        ratio: Option<f64>,
        seed_minutos: Option<i64>,
        inactivo_minutos: Option<i64>,
    },
    TopPrio {
        hashes: Vec<String>,
    },
    TransferInfo {
        hashes: Vec<String>,
    },
    Preferences,
    CreateCategory {
        categoria: String,
    },
}

/// Opciones de alta que Sonarr y Radarr envían con un torrent.
#[derive(Clone, Debug, Default)]
pub struct QbOpcionesAlta {
    /// La descarga se crea en pausa.
    pub pausada: bool,
    /// Las piezas se piden de la primera a la última.
    pub secuencial: bool,
    /// Carpeta enviada por qBittorrent, comprobada contra la categoría en la app.
    pub guardar_en: Option<String>,
    /// Valores qBittorrent: `-2` usa Ajustes; `-1` deja el límite abierto.
    pub ratio: Option<f64>,
    /// Minutos; `-2` usa Ajustes y `-1` deja el límite abierto.
    pub compartir_minutos: Option<i64>,
}

/// Error de una operación qBittorrent, convertido a su estado HTTP compatible.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QbFallo {
    /// La descarga o el dato no existe para esta sesión.
    NoEncontrado,
    /// El dato no cumple el formato de la API.
    Invalido,
    /// El cambio no se puede hacer con la configuración actual.
    Conflicto,
    /// La operación no está disponible en Undaload.
    NoAdmitido,
}

/// Lo que pide un móvil emparejado.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(tag = "que", rename_all = "lowercase")]
pub enum Pide {
    /// Pausa una descarga.
    Pausar {
        /// La de la lista.
        id: String,
    },
    /// Sigue con ella.
    Seguir {
        /// La de la lista.
        id: String,
    },
    /// Pausa todas o sigue con todas.
    Todas {
        /// Pausarlas.
        pausar: bool,
    },
    /// Añade un enlace, como si se pegara en la app.
    Enlace {
        /// Lo pegado.
        texto: String,
    },
    /// Busca en las fuentes de la app.
    Buscar {
        /// Qué.
        texto: String,
    },
    /// Descarga un resultado de la última búsqueda.
    Bajar {
        /// El suyo.
        id: String,
    },
    /// Lo que hay en la Biblioteca.
    Biblioteca {
        /// Solo de una clase.
        #[serde(default)]
        clase: Option<String>,
        /// Solo lo que se llame así.
        #[serde(default)]
        texto: String,
        /// Desde cuál se sigue.
        #[serde(default)]
        desde: usize,
    },
    /// Le dice algo al asistente, con las palabras de la persona.
    Decir {
        /// Lo escrito.
        texto: String,
    },
    /// Pulsa algo de la conversación.
    Pulsar {
        /// Lo que lleva el botón que se ha visto: con otra cosa delante, ya no vale.
        clave: String,
    },
    /// Maneja lo que se está viendo.
    Viendo {
        /// Cuál.
        n: String,
        /// Qué.
        orden: DelMando,
    },
    /// Abre en el Mac un vídeo de la Biblioteca, por donde se iba.
    Abrir {
        /// El suyo.
        id: i64,
    },
    /// Por dónde se va de algo.
    Visto {
        /// El suyo.
        id: i64,
        /// Segundo en el que se está.
        segundo: f64,
        /// Lo que dura.
        dura: f64,
    },
}

/// Algo de la Biblioteca que se puede dar a un móvil. La app ya ha mirado que esté analizado y a la vista.
#[derive(Clone, Debug)]
pub struct Servible {
    /// Dónde está.
    pub ruta: PathBuf,
    /// Cómo se llama al bajarlo.
    pub nombre: String,
}

/// Un libro de la Biblioteca, para el catálogo.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Libro {
    /// El suyo, para pedirlo.
    pub id: i64,
    pub titulo: String,
    pub autor: Option<String>,
    pub año: Option<u16>,
    /// «EPUB · 1,1 MB».
    pub pie: String,
    /// El de su archivo: por él se sabe lo que es.
    pub nombre: String,
    /// Lo que ocupa.
    pub mide: u64,
    /// Cuándo llegó, en segundos Unix.
    pub cuando: i64,
    /// Tiene una que enseñar.
    pub portada: bool,
}

/// Una hoja del catálogo.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Libros {
    pub libros: Vec<Libro>,
    /// Cuántos hay en total.
    pub total: usize,
}

/// Un vídeo que el navegador no abre tal cual y se le va dando convertido.
pub struct Preparado {
    /// Dónde lo ofrece la app, solo a este Mac: `http://127.0.0.1:…/clave/lista`.
    pub url: String,
    /// Segundo del vídeo en el que empieza lo que se da.
    pub empieza: f64,
    /// Lo que dura el vídeo entero, si se sabe.
    pub dura: Option<f64>,
    /// Mientras viva, se sigue convirtiendo.
    pub sigue: Box<dyn std::any::Any + Send + Sync>,
}

/// De qué es una miniatura.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Miniatura {
    /// De algo de la Biblioteca.
    Ficha(i64),
    /// De lo que se enseña junto, por el primero de los suyos: una serie, un disco.
    Grupo(i64),
    /// De una descarga de la lista.
    Descarga(String),
}

/// Lo que la app hace por la página.
pub trait Mando: Send + Sync + 'static {
    /// Lo que se ve, y sus cambios.
    fn vista(&self) -> watch::Receiver<Vista>;
    /// Hace lo que pide un móvil. El error ya está dicho para enseñarlo.
    fn pedir(&self, pide: Pide) -> Futuro<Result<Value, String>>;
    /// Añade a las descargas un `.torrent` elegido en un móvil. Lo que contesta ya está dicho para enseñarlo.
    fn torrent(&self, _datos: Vec<u8>) -> Futuro<Result<Value, String>> {
        Box::pin(async { Err("Ese torrent no se puede leer".to_owned()) })
    }
    /// Un archivo de la Biblioteca. Nada si no hay que darlo.
    fn archivo(&self, id: i64) -> Futuro<Option<Servible>>;
    /// Lo mismo, convertido desde ese segundo para un navegador que no lo abre tal cual.
    fn preparar(&self, id: i64, desde: f64) -> Futuro<Result<Preparado, String>>;
    /// Los libros que se pueden dar, desde uno y como mucho tantos: los que se llamen así, o todos.
    fn libros(&self, texto: String, desde: usize, cuantos: usize) -> Futuro<Libros>;
    /// Uno de esos libros. Nada si no lo es o no hay que darlo.
    fn libro(&self, id: i64) -> Futuro<Option<Servible>>;
    /// Su carátula, ya pequeña.
    fn caratula(&self, id: i64) -> Futuro<Option<(Vec<u8>, &'static str)>>;
    /// Su miniatura de puntos, la misma que en la app, para el móvil en claro o en oscuro.
    fn miniatura(&self, de: Miniatura, oscuro: bool) -> Futuro<Option<(Vec<u8>, &'static str)>>;
    /// Unos segundos de Undine en ese gesto: su rejilla de puntos, comprimida. Nada si no hay tal gesto.
    fn undine(&self, _gesto: String) -> Futuro<Option<Vec<u8>>> {
        Box::pin(async { None })
    }
    /// Lo que pueden ver las teles de casa. Nada si la app no contesta.
    fn estanteria(&self) -> Futuro<Option<crate::teles::Estanteria>> {
        Box::pin(async { None })
    }
    /// Los colores del tema de la app, en CSS.
    fn colores(&self) -> String;
    /// Ejecuta el subconjunto de qBittorrent, después de limitarlo a la sesión que lo pidió.
    fn qbittorrent(&self, _pide: QbPide) -> Futuro<Result<Value, QbFallo>> {
        Box::pin(async { Err(QbFallo::NoAdmitido) })
    }
}

/// Lo que hace falta para la página.
pub struct Opciones {
    /// Quién hace las cosas.
    pub mando: Arc<dyn Mando>,
    /// Quien recibe lo que se sube desde un navegador.
    pub vecindad: Vecindad,
    /// Los móviles que ya se emparejaron.
    pub moviles: Vec<Movil>,
    /// Se llama cuando cambian, para guardarlos.
    pub guardar: Box<dyn Fn(Vec<Movil>) + Send + Sync>,
    /// Con qué se presenta: siempre el mismo, para que el aviso del navegador salga una vez.
    pub identidad: Identidad,
    /// El que se quedó la última vez, que es el que se intenta primero; `None`, el de fábrica.
    pub puerto: Option<u16>,
    /// Cómo se llama este Mac en su red: «mac-de-ana.local». Se mira cada vez que se enciende o cambia la red.
    pub nombre: fn() -> Option<String>,
    /// Si está presente, prepara la API compatible, inicialmente apagada.
    pub qbittorrent: Option<QbittorrentConfig>,
}

/// Un sitio en el que se ve la página.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Donde {
    pub ip: Ipv4Addr,
    pub puerto: u16,
    /// Cómo se llama esa red en este Mac: «Wi-Fi».
    pub nombre: String,
    /// Con qué se reconoce esa red otro día.
    pub red: Option<String>,
}

impl Donde {
    /// Lo que se escribe en el navegador.
    #[must_use]
    pub fn a_mano(&self) -> String {
        format!("https://{}:{}", self.ip, self.puerto)
    }
}

/// Las que se enseñan de aquellas en las que se escucha, y en ese orden. Un cable a otro Mac solo si no hay más:
/// ahí no hay ningún móvil.
fn ofrecer(escuchan: &[(Red, u16)]) -> Vec<Donde> {
    let alguna = escuchan.iter().any(|(r, _)| !r.de_dos());
    escuchan
        .iter()
        .filter(|(r, _)| !(alguna && r.de_dos()))
        .map(|(r, puerto)| Donde {
            ip: r.ip(),
            puerto: *puerto,
            nombre: r.nombre().to_owned(),
            red: r.cual().map(str::to_owned),
        })
        .collect()
}

/// Cómo está la página.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Foto {
    /// Dónde se ve; vacío si no se ve en ningún sitio.
    pub direcciones: Vec<(Ipv4Addr, u16)>,
    /// De ellas, las que sirven para enseñarlas. La primera es la que lleva el código.
    pub ofrecidas: Vec<Donde>,
    /// Lo mismo por el nombre del Mac, que no cambia con la dirección. Nada si no tiene.
    pub por_nombre: Option<String>,
    /// Desde fuera de casa, por Tor: `http://….onion`. Nada si no se puede.
    pub lejos: Option<String>,
    /// Los emparejados.
    pub moviles: Vec<Movil>,
    /// Los que la tienen abierta ahora, por su número.
    pub dentro: Vec<String>,
    /// El código que está a la vista.
    pub codigo: Option<Enlace>,
    /// El que lo ha traído y espera un sí en el Mac.
    pub esperando: Option<Espera>,
    /// El enlace para invitados que está a la vista.
    pub invitacion: Option<Enlace>,
    /// Cuántos han entrado con él.
    pub invitados: usize,
    /// De los que han empezado a llevarse lo que se da, qué parte tiene cada uno. De cien, y cien es todo.
    pub llevan: Vec<u8>,
    /// Cuántos terminan de bajar algo con un enlace que ya ha caducado.
    pub rezagados: usize,
    /// Por qué no se ha podido.
    pub fallo: Option<String>,
    /// Últimos programas que entraron por la API qBittorrent.
    pub api_visitas: Vec<VisitaApi>,
}

/// La página. Clonarla es barato: es la misma.
#[derive(Clone)]
pub struct Pagina(Arc<Yo>);

struct Yo {
    mando: Arc<dyn Mando>,
    vecindad: Vecindad,
    guardar: Box<dyn Fn(Vec<Movil>) + Send + Sync>,
    identidad: Identidad,
    /// El que se intenta primero: el último que valió.
    puerto: AtomicU16,
    portero: Arc<Portero>,
    /// Aparte: a los de casa no los deja fuera quien llame sin parar por Tor.
    portero_de_lejos: Arc<Portero>,
    lejos: Mutex<Option<Fuera>>,
    llaves: Mutex<Llaves>,
    /// Lo que se está convirtiendo para cada móvil: uno solo, el último que ha pedido.
    trozos: Mutex<HashMap<Huella, trozos::Trozos>>,
    marcha: Mutex<Marcha>,
    nombrar: fn() -> Option<String>,
    nombre: Mutex<Option<String>>,
    /// Hay quien repasa si los móviles que están dentro siguen ahí.
    repasando: AtomicBool,
    /// Las que escuchan, también las que se acaban de cortar: hasta que acaban, el puerto sigue cogido.
    oyentes: Mutex<Vec<JoinHandle<()>>>,
    /// De uno en uno: quien enciende espera a que se suelte lo de antes.
    turno: tokio::sync::Mutex<()>,
    /// La última vez que se pidió encender o apagar: lo que llegue de una anterior ya no vale.
    vez: AtomicU64,
    /// La página del móvil puede estar apagada mientras la API de descargas sigue abierta.
    pagina_encendida: AtomicBool,
    foto: watch::Sender<Foto>,
    qbittorrent: Option<qbittorrent::Api>,
}

/// La página, vista desde fuera de casa.
struct Fuera {
    /// Sin `http://`: es lo que tiene que decir quien llama.
    direccion: String,
    corte: CancellationToken,
}

#[derive(Default)]
struct Marcha {
    corte: CancellationToken,
    escuchan: Vec<(Red, u16)>,
    fallo: Option<String>,
}

impl Pagina {
    /// Preparada, sin que nadie la vea todavía.
    #[must_use]
    pub fn nueva(o: Opciones) -> Self {
        let qbittorrent = o.qbittorrent.map(qbittorrent::Api::nueva);
        let yo = Yo {
            mando: o.mando,
            vecindad: o.vecindad,
            guardar: o.guardar,
            identidad: o.identidad,
            puerto: AtomicU16::new(o.puerto.unwrap_or(PUERTO)),
            portero: Arc::default(),
            portero_de_lejos: Arc::default(),
            lejos: Mutex::default(),
            llaves: Mutex::new(Llaves::con(o.moviles)),
            trozos: Mutex::default(),
            marcha: Mutex::default(),
            nombre: Mutex::new((o.nombre)()),
            nombrar: o.nombre,
            repasando: AtomicBool::new(false),
            oyentes: Mutex::default(),
            turno: tokio::sync::Mutex::default(),
            vez: AtomicU64::new(0),
            pagina_encendida: AtomicBool::new(false),
            foto: watch::Sender::new(Foto::default()),
            qbittorrent,
        };
        yo.publicar();
        Self(Arc::new(yo))
    }

    /// Para enterarse de los cambios.
    #[must_use]
    pub fn mirar(&self) -> watch::Receiver<Foto> {
        self.0.foto.subscribe()
    }

    /// Enciende o apaga la API y elige si sus direcciones pueden verse desde la red de casa.
    pub fn api_qbittorrent(&self, encendida: bool, red_de_casa: bool) {
        if let Some(api) = &self.0.qbittorrent {
            api.configurar(encendida, red_de_casa);
        }
    }

    /// Cambia la clave de acceso y deja fuera a todas las sesiones abiertas.
    pub fn api_qbittorrent_cambiar_clave(&self, clave: String) {
        if let Some(api) = &self.0.qbittorrent {
            api.cambiar_clave(clave);
            self.0.publicar();
        }
    }

    /// Enciende el único servidor de casa en los ámbitos que estén activos.
    pub fn encender_casa(&self, pagina: bool, api_local: bool, api_casa: bool) {
        self.configurar_pagina(pagina);
        let vez = self.0.vez.fetch_add(1, Ordering::AcqRel) + 1;
        let suya = self.clone();
        tokio::spawn(async move {
            for espera in crate::vecindad::VUELTAS {
                tokio::time::sleep(espera).await;
                let mut redes = if pagina || api_casa {
                    undaload_engines::tele::redes().await
                } else {
                    Vec::new()
                };
                if api_local {
                    redes.push(Red::propia());
                }
                let _turno = suya.0.turno.lock().await;
                let otra = || suya.0.vez.load(Ordering::Acquire) != vez;
                if otra() {
                    return;
                }
                let antes = cogido(&suya.0.marcha).escuchan.clone();
                let igual = !antes.is_empty()
                    && antes.len() == redes.len()
                    && redes
                        .iter()
                        .all(|r| antes.iter().any(|(a, _)| a.ip() == r.ip()));
                if igual {
                    suya.reordenar(&redes);
                    continue;
                }
                suya.soltar().await;
                if espera.is_zero() {
                    suya.esperar_al_suyo(&redes, otra).await;
                }
                if otra() {
                    return;
                }
                suya.encender_en_con_pagina(redes, pagina);
            }
        });
    }

    /// La huella del certificado que enseña el navegador.
    #[must_use]
    pub fn huella(&self) -> Huella {
        self.0.identidad.huella()
    }

    /// La pone en las redes de casa, en cuanto se sepa cuáles son. También al cambiar de red: si se sigue en las
    /// mismas, a quien esté dentro no se le corta nada.
    ///
    /// Hay que llamarla dentro del motor de tareas.
    pub fn encender(&self) {
        self.encender_casa(true, false, false);
    }

    /// Las mismas, pero ahora se sale por otra: se enseña esa, sin cortar a nadie.
    fn reordenar(&self, redes: &[Red]) {
        self.0.nombrarse();
        {
            let mut marcha = cogido(&self.0.marcha);
            let nuevas = redes.iter().filter_map(|r| {
                let (_, puerto) = marcha.escuchan.iter().find(|(a, _)| a.ip() == r.ip())?;
                Some((r.clone(), *puerto))
            });
            marcha.escuchan = nuevas.collect();
        }
        self.0.publicar();
    }

    /// Lo mismo, diciendo en cuáles. La primera es la que se enseña.
    pub fn encender_en(&self, redes: Vec<Red>) {
        self.configurar_pagina(true);
        self.escuchar_en_redes(redes);
    }

    /// Enciende el servidor con el estado independiente de la página del móvil.
    pub fn encender_en_con_pagina(&self, redes: Vec<Red>, pagina: bool) {
        self.configurar_pagina(pagina);
        self.escuchar_en_redes(redes);
    }

    /// Si los móviles emparejados pueden entrar. Con un no, se corta lo que tengan a medias.
    pub fn dejar_moviles(&self, si: bool) {
        let corta = cogido(&self.0.llaves).dejar_moviles(si);
        if corta {
            cogido(&self.0.trozos).clear();
            self.0.publicar();
        }
    }

    fn configurar_pagina(&self, encendida: bool) {
        let antes = self.0.pagina_encendida.swap(encendida, Ordering::AcqRel);
        if antes && !encendida {
            cogido(&self.0.llaves).fuera_todos();
            cogido(&self.0.trozos).clear();
            self.0.publicar();
        }
    }

    fn escuchar_en_redes(&self, redes: Vec<Red>) {
        self.0.nombrarse();
        let corte = CancellationToken::new();
        let mut marcha = Marcha {
            corte: corte.clone(),
            ..Marcha::default()
        };
        // Primero se sueltan los puertos de antes: el enlace guardado en el móvil lleva uno.
        std::mem::take(&mut *cogido(&self.0.marcha)).corte.cancel();
        match self.coger_puerto(&redes) {
            Ok(oyentes) => {
                for (red, oyente) in oyentes {
                    match self.escuchar_en_red(oyente, &red, &corte) {
                        Ok(puerto) => marcha.escuchan.push((red, puerto)),
                        Err(e) => marcha.fallo = Some(e.to_string()),
                    }
                }
            }
            Err(e) => marcha.fallo = Some(e.to_string()),
        }
        if redes.is_empty() {
            marcha.fallo = Some(Fallo::SinRed.to_string());
        } else if !marcha.escuchan.is_empty() {
            marcha.fallo = None;
        }
        *cogido(&self.0.marcha) = marcha;
        self.0.publicar();
    }

    /// Corta lo que escucha y espera a que suelte su puerto: si no, el mismo parecería de otro.
    async fn soltar(&self) {
        std::mem::take(&mut *cogido(&self.0.marcha)).corte.cancel();
        let acaban = std::mem::take(&mut *cogido(&self.0.oyentes));
        for oyente in acaban {
            // Que una se haya roto no cambia nada: ya no lo tiene.
            let _ = oyente.await;
        }
    }

    /// Un rato para que quede libre el de siempre, que es el que tienen apuntado los demás.
    async fn esperar_al_suyo(&self, redes: &[Red], ya_no: impl Fn() -> bool) {
        let suyo = self.0.puerto.load(Ordering::Acquire);
        let hasta = Instant::now() + PACIENCIA;
        while !ya_no() && Instant::now() < hasta && matches!(en_todas(redes, suyo), Cogida::Ocupado)
        {
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
    }

    /// El mismo puerto en todas las redes: el de siempre o, si lo tiene otro programa, el primero que esté libre. Con
    /// él se queda desde entonces.
    fn coger_puerto(&self, redes: &[Red]) -> Result<Oyentes, Fallo> {
        let suyo = self.0.puerto.load(Ordering::Acquire);
        // Los del sistema se piden más de una vez: el que da libre en una red puede no estarlo en otra.
        let candidatos = (suyo..=suyo.saturating_add(SEGUIDOS)).chain([0, 0, 0]);
        for puerto in candidatos {
            match en_todas(redes, puerto) {
                Cogida::Ocupado => {}
                Cogida::Ninguna => return Err(fallo_al_escuchar(false)),
                Cogida::Puerto(puerto, oyentes) => {
                    self.0.puerto.store(puerto, Ordering::Release);
                    return Ok(oyentes);
                }
            }
        }
        Err(fallo_al_escuchar(true))
    }

    fn escuchar_en_red(
        &self,
        oyente: TcpListener,
        red: &Red,
        corte: &CancellationToken,
    ) -> Result<u16, Fallo> {
        let puerto = oyente.local_addr()?.port();
        let yo = self.0.clone();
        let aqui = format!("{}:{puerto}", red.ip());
        let atiende = tokio::spawn(crate::escucha::atender(
            oyente,
            red.clone(),
            Some(tls::para_navegadores(&self.0.identidad)?),
            self.0.portero.clone(),
            corte.clone(),
            move |peticion, quien| {
                let (yo, aqui) = (yo.clone(), aqui.clone());
                async move {
                    let aqui = yo.con_que_la_llaman(&peticion, aqui, puerto);
                    let sigue = sigue_una_bajada(&peticion);
                    let mut r = yo.atender(peticion, quien, &aqui).await;
                    if sigue && !r.status().is_success() {
                        r.extensions_mut().insert(SinContestar);
                    }
                    con_cuidado(r)
                }
            },
        ));
        let mut oyentes = cogido(&self.0.oyentes);
        oyentes.retain(|o| !o.is_finished());
        oyentes.push(atiende);
        Ok(puerto)
    }

    /// Deja de verse, y se corta lo que hubiera abierto. Los emparejados lo siguen estando.
    pub fn apagar(&self) {
        self.0.vez.fetch_add(1, Ordering::AcqRel);
        self.configurar_pagina(false);
        std::mem::take(&mut *cogido(&self.0.marcha)).corte.cancel();
        cogido(&self.0.llaves).fuera_todos();
        cogido(&self.0.trozos).clear();
        self.0.publicar();
    }

    /// Un código para emparejar un móvil. El de antes deja de valer.
    #[must_use]
    pub fn emparejar(&self) -> Option<Enlace> {
        let donde = self.0.donde()?;
        let enlace = cogido(&self.0.llaves).nuevo_codigo(&donde);
        self.0.publicar();
        self.0.caduca_en(llaves::VALE_CODIGO);
        Some(enlace)
    }

    /// Desde qué dirección de Tor se entra, sin `http://`, o que ya no se entra. Los emparejados lo
    /// siguen estando.
    pub fn desde_fuera(&self, direccion: Option<String>) {
        let antes = {
            let mut lejos = cogido(&self.0.lejos);
            if lejos.as_ref().map(|f| &f.direccion) == direccion.as_ref() {
                return;
            }
            let nueva = direccion.map(|direccion| Fuera {
                direccion,
                corte: CancellationToken::new(),
            });
            std::mem::replace(&mut *lejos, nueva)
        };
        if let Some(antes) = antes {
            antes.corte.cancel();
        }
        cogido(&self.0.llaves).fuera_los_de_lejos();
        self.0.publicar();
    }

    /// Un código para emparejar desde fuera. Nada si no se puede entrar por ahí.
    #[must_use]
    pub fn emparejar_desde_fuera(&self) -> Option<Enlace> {
        let donde = cogido(&self.0.lejos)
            .as_ref()
            .map(|f| format!("http://{}", f.direccion))?;
        let enlace = cogido(&self.0.llaves).nuevo_codigo(&donde);
        self.0.publicar();
        self.0.caduca_en(llaves::VALE_CODIGO);
        Some(enlace)
    }

    /// Atiende una conexión que ha llegado por el servicio de Tor de la página. No se sabe de quién es.
    pub async fn atender_desde_fuera<T>(&self, conexion: T)
    where
        T: AsyncRead + AsyncWrite + Unpin + Send + 'static,
    {
        let suya = cogido(&self.0.lejos)
            .as_ref()
            .map(|f| (f.direccion.clone(), f.corte.clone()));
        let (Some((aqui, corte)), Some(_pase)) =
            (suya, self.0.portero_de_lejos.dejar_pasar(DE_LEJOS))
        else {
            return;
        };
        let quien = Quien {
            ip: DE_LEJOS,
            huella: None,
        };
        let yo = self.0.clone();
        let servicio = move |peticion: Request<Incoming>, quien| {
            let (yo, aqui) = (yo.clone(), aqui.clone());
            async move {
                let sigue = sigue_una_bajada(&peticion);
                let mut r = yo.atender(peticion, quien, &aqui).await;
                if sigue && !r.status().is_success() {
                    r.extensions_mut().insert(SinContestar);
                }
                con_cuidado(r)
            }
        };
        tokio::select! {
            () = corte.cancelled() => {}
            () = crate::escucha::servir(conexion, quien, servicio) => {}
        }
    }

    /// Un enlace para quien no tiene nada: se lleva `rutas` o, si no hay, deja algo.
    #[must_use]
    pub fn invitar(&self, rutas: Vec<PathBuf>) -> Option<Enlace> {
        let donde = self.0.donde()?;
        let ofrece = servir::ofrecer(&rutas);
        let enlace = cogido(&self.0.llaves).nueva_invitacion(&donde, ofrece);
        self.0.publicar();
        self.0.caduca_la_invitacion();
        self.0.cuenta_lo_que_se_llevan();
        Some(enlace)
    }

    /// Contesta al móvil que espera. Hasta que no se le dice que sí, no ve nada.
    pub fn contestar(&self, id: &str, si: bool) {
        let quedan = cogido(&self.0.llaves).contestar(id, si);
        if let Some(quedan) = quedan {
            (self.0.guardar)(quedan);
        }
        self.0.publicar();
    }

    /// El código de emparejar deja de valer, y a quien esperaba con él se le dice que no.
    pub fn retirar_codigo(&self) {
        cogido(&self.0.llaves).retirar_codigo();
        self.0.publicar();
    }

    /// El código y la invitación que hubiera a la vista dejan de valer. Quien estaba dentro con ella, sale.
    pub fn dejar_de_ensenar(&self) {
        cogido(&self.0.llaves).retirar_enlaces();
        self.0.publicar();
    }

    /// Corta a quien estuviera terminando de bajar algo con un enlace ya caducado.
    pub fn cortar_rezagados(&self) {
        cogido(&self.0.llaves).cortar_rezagadas();
        self.0.publicar();
    }

    /// Vuelve a mirar quién sigue dentro: quien cierra la página no se despide.
    pub fn repasar(&self) {
        cogido(&self.0.trozos).retain(|_, t| t.se_usa());
        self.0.publicar();
    }

    /// Quita un móvil. Lo que tenga abierto se corta en el momento.
    pub fn quitar(&self, movil: &str) {
        let quedan = cogido(&self.0.llaves).quitar(movil);
        (self.0.guardar)(quedan);
        self.0.publicar();
    }
}

/// Lo que ha dicho la app, para enseñarlo en el móvil.
fn contestar(dicho: Result<Value, String>) -> Respuesta {
    match dicho {
        Ok(dicho) => json(&dicho),
        Err(motivo) => no(StatusCode::CONFLICT, &motivo),
    }
}

/// El que escucha en cada red.
type Oyentes = Vec<(Red, TcpListener)>;

/// Qué pasa al pedir un puerto en varias redes.
enum Cogida {
    /// En alguna lo tiene otro programa: no vale para ninguna.
    Ocupado,
    /// Ninguna deja escuchar, sea en el puerto que sea.
    Ninguna,
    Puerto(u16, Oyentes),
}

/// Pide `puerto` en todas; con un cero, el que dé el sistema en la primera.
fn en_todas(redes: &[Red], mut puerto: u16) -> Cogida {
    let mut oyentes = Vec::new();
    for red in redes {
        let cogido = red
            .escuchar(puerto)
            .and_then(|o| Ok((o.local_addr()?.port(), o)));
        match cogido {
            Ok((suyo, oyente)) => {
                puerto = suyo;
                oyentes.push((red.clone(), oyente));
            }
            Err(e) if e.kind() == std::io::ErrorKind::AddrInUse => return Cogida::Ocupado,
            // Esa red se ha ido: las demás siguen.
            Err(_) => {}
        }
    }
    if oyentes.is_empty() {
        return Cogida::Ninguna;
    }
    Cogida::Puerto(puerto, oyentes)
}

fn fallo_al_escuchar(puerto_ocupado: bool) -> Fallo {
    let motivo = if puerto_ocupado {
        "Ahora no hay ningún puerto libre en este Mac"
    } else {
        "No se pudo abrir la página en la red de casa"
    };
    Fallo::Otro(motivo.to_owned())
}

impl Yo {
    fn donde(&self) -> Option<String> {
        let marcha = cogido(&self.marcha);
        Some(ofrecer(&marcha.escuchan).first()?.a_mano())
    }

    /// El nombre puede cambiar: lo cambia la persona, o macOS si otro de la red ya lo usa.
    fn nombrarse(&self) {
        *cogido(&self.nombre) = (self.nombrar)();
    }

    fn por_nombre(&self, puerto: u16) -> Option<String> {
        cogido(&self.nombre)
            .as_ref()
            .map(|n| format!("{n}:{puerto}"))
    }

    /// Con qué dirección se llama a la página: la de la red por la que llega o el nombre de este Mac. Con ninguna otra,
    /// que sería la web de otro que apunta aquí.
    fn con_que_la_llaman(&self, peticion: &Request<Incoming>, aqui: String, puerto: u16) -> String {
        if qbittorrent::es_ruta_api(peticion.uri().path()) {
            return aqui;
        }
        let dice = peticion.headers().get(HOST).and_then(|h| h.to_str().ok());
        self.por_nombre(puerto)
            .filter(|suyo| dice == Some(suyo))
            .unwrap_or(aqui)
    }

    /// Lo que necesita un móvil emparejado para entrar por el nombre del Mac sin emparejarse otra vez.
    fn mudar(&self, peticion: &Request<Incoming>, ip: IpAddr) -> Respuesta {
        let base = self.foto.borrow().por_nombre.clone();
        let (Some(base), Some(llave)) = (base, galleta(peticion, llaves::GALLETA)) else {
            return no(StatusCode::CONFLICT, "Este Mac no tiene nombre en la red");
        };
        let codigo = cogido(&self.llaves).nueva_mudanza(&llave, ip);
        json(&serde_json::json!({
            "url": format!("{base}/#m={codigo}"),
            "huella": self.identidad.huella().a_la_vista(),
        }))
    }

    /// El enlace con el que un móvil emparejado desde fuera entra sin emparejarse otra vez. Los navegadores de Tor lo olvidan
    /// todo al cerrarse, menos los marcadores.
    fn mi_enlace(&self, peticion: &Request<Incoming>) -> Respuesta {
        let donde = self.foto.borrow().lejos.clone();
        let (Some(donde), Some(llave)) = (donde, galleta(peticion, llaves::GALLETA_DE_LEJOS))
        else {
            return estado(StatusCode::NOT_FOUND);
        };
        json(&serde_json::json!({"url": format!("{donde}/#l={llave}")}))
    }

    fn publicar(&self) {
        let (direcciones, ofrecidas, por_nombre, fallo) = {
            let m = cogido(&self.marcha);
            let direcciones = m.escuchan.iter().map(|(r, p)| (r.ip(), *p)).collect();
            let puerto = m.escuchan.first().map(|(_, p)| *p);
            let por_nombre = puerto.and_then(|p| self.por_nombre(p));
            (
                direcciones,
                ofrecer(&m.escuchan),
                por_nombre.map(|n| format!("https://{n}")),
                m.fallo.clone(),
            )
        };
        let lejos = cogido(&self.lejos)
            .as_ref()
            .map(|f| format!("http://{}", f.direccion));
        let mut quedan = None;
        let foto = {
            let mut ll = cogido(&self.llaves);
            ll.caducar();
            if ll.echar_a_los_que_no_vienen() {
                quedan = Some(ll.moviles());
            }
            Foto {
                direcciones,
                ofrecidas,
                por_nombre,
                fallo,
                lejos,
                api_visitas: self
                    .qbittorrent
                    .as_ref()
                    .map_or_else(Vec::new, qbittorrent::Api::visitas),
                moviles: ll.moviles(),
                dentro: ll.dentro(),
                codigo: ll.codigo(),
                esperando: ll.esperando(),
                invitacion: ll.invitacion(),
                invitados: ll.invitados(),
                llevan: ll.llevan(),
                rezagados: ll.rezagados(),
            }
        };
        if let Some(quedan) = quedan {
            (self.guardar)(quedan);
        }
        self.foto.send_if_modified(|antes| {
            let cambia = *antes != foto;
            *antes = foto;
            cambia
        });
    }

    /// Al caducar el enlace, y mientras alguien termine lo que se estaba llevando.
    fn caduca_la_invitacion(self: &Arc<Self>) {
        let yo = Arc::downgrade(self);
        tokio::spawn(async move {
            tokio::time::sleep(llaves::VALE_INVITACION + Duration::from_millis(50)).await;
            while let Some(yo) = yo.upgrade() {
                yo.publicar();
                if cogido(&yo.llaves).rezagados() == 0 {
                    return;
                }
                drop(yo);
                tokio::time::sleep(MIRA_REZAGADOS).await;
            }
        });
    }

    /// Mientras haya un móvil dentro, mira si sigue. Con la ventana cerrada nadie más lo mira.
    fn repasa_quien_sigue(self: &Arc<Self>) {
        if self.repasando.swap(true, Ordering::AcqRel) {
            return;
        }
        let yo = Arc::downgrade(self);
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(REPASO).await;
                let Some(yo) = yo.upgrade() else { return };
                yo.publicar();
                if !yo.foto.borrow().dentro.is_empty() {
                    continue;
                }
                yo.repasando.store(false, Ordering::Release);
                // Uno que entre justo ahora ha podido creer que ya se estaba repasando.
                let entra = !cogido(&yo.llaves).dentro().is_empty();
                if !entra || yo.repasando.swap(true, Ordering::AcqRel) {
                    return;
                }
            }
        });
    }

    /// Mientras alguien se lleva lo que se da, enseña cuánto tiene ya. Con nadie, ni mira.
    fn cuenta_lo_que_se_llevan(self: &Arc<Self>) {
        let Some(ofrece) = cogido(&self.llaves).ofrecido() else {
            return;
        };
        let mueve = ofrece.bajadas.al_moverse();
        // Al soltarse la invitación, `mueve` avisa una última vez y esto acaba.
        let (yo, ofrece) = (Arc::downgrade(self), Arc::downgrade(&ofrece));
        tokio::spawn(async move {
            loop {
                mueve.notified().await;
                tokio::time::sleep(RITMO_DE_LLEVADO).await;
                let (Some(yo), Some(_)) = (yo.upgrade(), ofrece.upgrade()) else {
                    return;
                };
                yo.publicar();
            }
        });
    }

    /// Para que lo caducado desaparezca de la vista sin que nadie toque nada.
    fn caduca_en(self: &Arc<Self>, dura: Duration) {
        let yo = Arc::downgrade(self);
        tokio::spawn(async move {
            tokio::time::sleep(dura + Duration::from_millis(50)).await;
            if let Some(yo) = yo.upgrade() {
                yo.publicar();
            }
        });
    }

    async fn atender(
        self: &Arc<Self>,
        peticion: Request<Incoming>,
        quien: Quien,
        aqui: &str,
    ) -> Respuesta {
        let lejos = quien.de_lejos();
        if lejos {
            // Desde fuera, solo la página y para un móvil emparejado: ni programas ni lectores.
            let camino = peticion.uri().path();
            if qbittorrent::es_ruta_api(camino) || opds::es_suya(camino) {
                return estado(StatusCode::NOT_FOUND);
            }
        }
        if qbittorrent::es_ruta_api(peticion.uri().path()) {
            return match &self.qbittorrent {
                Some(api) => qbittorrent::atender(self, api, peticion, quien, aqui).await,
                None => estado(StatusCode::NOT_FOUND),
            };
        }
        if !self.pagina_encendida.load(Ordering::Acquire) {
            return estado(StatusCode::NOT_FOUND);
        }
        if let Err(r) = es_de_aqui(&peticion, aqui, if lejos { "http" } else { "https" }) {
            return r;
        }
        let camino = peticion.uri().path().to_owned();
        if opds::es_suya(&camino) {
            return opds::atender(self, peticion, quien).await;
        }
        let leer = matches!(*peticion.method(), Method::GET | Method::HEAD);
        if leer && let Some(r) = web::dar(&camino, &*self.mando) {
            return r;
        }
        if peticion.method() == Method::POST && camino == "/api/entrar" {
            return self.entrar(peticion, quien.ip).await;
        }
        let cual = if lejos {
            llaves::GALLETA_DE_LEJOS
        } else {
            llaves::GALLETA
        };
        let llave = galleta(&peticion, cual);
        let (antes, mut pase, espera) = {
            let mut llaves = cogido(&self.llaves);
            let antes = llaves.dentro().len();
            let pase = llave.as_ref().and_then(|ll| llaves.abre_desde(ll, lejos));
            let espera = llave.and_then(|ll| llaves.espera_con(&ll));
            (antes, pase, espera)
        };
        if pase.is_some() && cogido(&self.llaves).dentro().len() != antes {
            self.publicar();
            self.repasa_quien_sigue();
        }
        if let Some(cifras) = espera.filter(|_| camino == "/api/yo") {
            return json(&serde_json::json!({"espera": cifras}));
        }
        let renueva = pase.as_mut().and_then(|p| p.renueva.take());
        let Some(pase) = pase else {
            return no(StatusCode::UNAUTHORIZED, "Vuelve a escanear el código");
        };
        if renueva.is_some() {
            let moviles = cogido(&self.llaves).moviles();
            (self.guardar)(moviles);
        }
        // En cuanto se le quita, se le corta lo que tenga a medias.
        let corte = pase.corte.clone();
        let mut r = tokio::select! {
            () = corte.cancelled() => no(StatusCode::UNAUTHORIZED, "Este móvil ya no está emparejado"),
            r = self.con_pase(peticion, quien, pase, &camino, leer) => r,
        };
        if let Some(galleta) = renueva.and_then(|g| HeaderValue::from_str(&g).ok()) {
            r.headers_mut().insert(SET_COOKIE, galleta);
        }
        r
    }

    async fn con_pase(
        self: &Arc<Self>,
        peticion: Request<Incoming>,
        quien: Quien,
        pase: Pase,
        camino: &str,
        leer: bool,
    ) -> Respuesta {
        let trozos: Vec<&str> = camino.trim_matches('/').split('/').collect();
        match (leer, trozos.as_slice(), &pase.llave) {
            (true, ["api", "yo"], _) => json(&self.quien_eres(&pase, quien)),
            (false, ["api", "mi-enlace"], Llave::Movil(_)) if quien.de_lejos() => {
                self.mi_enlace(&peticion)
            }
            // Fuera de casa el nombre del Mac no lleva a ningún sitio.
            (_, ["api", "mudanza"], _) if quien.de_lejos() => estado(StatusCode::NOT_FOUND),
            (true, ["api", "cambios"], Llave::Movil(_)) => self.cambios(&peticion).await,
            (false, ["api", "pedir"], Llave::Movil(_)) => self.pedir(peticion).await,
            (false, ["api", "preparar"], Llave::Movil(_)) => self.preparar(peticion, &pase).await,
            (false, ["api", "mudanza"], Llave::Movil(_)) => self.mudar(&peticion, quien.ip),
            (false, ["api", "torrent"], Llave::Movil(_)) => {
                match leer_entero(peticion.into_body(), TOPE_TORRENT).await {
                    Ok(datos) => contestar(self.mando.torrent(datos.into()).await),
                    Err(r) => r,
                }
            }
            (true, ["trozos", clave, cual], Llave::Movil(_)) => {
                let de = pase.como_aparato().huella;
                let donde = cogido(&self.trozos)
                    .get_mut(&de)
                    .and_then(|t| t.donde(clave, cual));
                match donde {
                    Some(donde) => trozos::traer(&donde, pase.corte).await,
                    None => estado(StatusCode::NOT_FOUND),
                }
            }
            (true, ["ver" | "bajar", id], Llave::Movil(_)) => {
                let Some(id) = id.parse().ok() else {
                    return estado(StatusCode::NOT_FOUND);
                };
                let Some(que) = self.mando.archivo(id).await else {
                    return no(StatusCode::NOT_FOUND, "Ya no está en la Biblioteca");
                };
                let como = if trozos[0] == "ver" {
                    servir::Como::Verlo
                } else {
                    servir::Como::Llevarselo
                };
                servir::archivo(&peticion, &que, como, pase.corte).await
            }
            (true, ["caratula", id], Llave::Movil(_)) => {
                let Some(id) = id.parse().ok() else {
                    return estado(StatusCode::NOT_FOUND);
                };
                self.mando
                    .caratula(id)
                    .await
                    .map_or_else(|| estado(StatusCode::NOT_FOUND), servir::imagen)
            }
            (true, ["puntos", de, tema @ ("claro" | "oscuro")], Llave::Movil(_)) => {
                let de = dato(&peticion, "id").and_then(|id| match *de {
                    "ficha" => id.parse().ok().map(Miniatura::Ficha),
                    "grupo" => id.parse().ok().map(Miniatura::Grupo),
                    "descarga" => Some(Miniatura::Descarga(id)),
                    _ => None,
                });
                let Some(de) = de else {
                    return estado(StatusCode::NOT_FOUND);
                };
                self.mando
                    .miniatura(de, *tema == "oscuro")
                    .await
                    .map_or_else(|| estado(StatusCode::NOT_FOUND), servir::imagen)
            }
            (true, ["undine", gesto], Llave::Movil(_)) if es_un_nombre(gesto) => self
                .mando
                .undine((*gesto).to_owned())
                .await
                .map_or_else(|| estado(StatusCode::NOT_FOUND), servir::comprimido),
            (true, ["llevar", cual], Llave::Invitado(ofrece) | Llave::Rezagado(ofrece)) => {
                let para = servir::Invitado {
                    ofrece: ofrece.clone(),
                    quien: pase.como_aparato().huella,
                    caducado: matches!(pase.llave, Llave::Rezagado(_)),
                };
                servir::de_lo_ofrecido(&peticion, para, cual, pase.corte).await
            }
            // El navegador solo sabe que una bajada ha fallado; por aquí se entera la página de por qué.
            (true, ["api", "llevar"], Llave::Invitado(ofrece) | Llave::Rezagado(ofrece)) => {
                let quien = pase.como_aparato().huella;
                let caducado = matches!(pase.llave, Llave::Rezagado(_));
                // Que ha caducado se dice cuanto antes, y una vez.
                let nuevo = caducado && dato(&peticion, "caducado").is_none();
                let espera = if nuevo { Duration::ZERO } else { ESPERA_CAMBIO };
                let archivo = ofrece.que_se_corto(quien, espera).await;
                let mut dicho = serde_json::json!({ "archivo": archivo });
                if caducado {
                    dicho["caducado"] = true.into();
                }
                json(&dicho)
            }
            // Dejar algo en el Mac: los emparejados, siempre; los invitados, si es para eso.
            (false, ["api", "subir"], quien_es) if quien_es.puede_dejar() => {
                self.empezar_a_subir(peticion, quien, &pase).await
            }
            (false, ["subir"], quien_es) if quien_es.puede_dejar() => {
                crate::servidor::subir(
                    &self.vecindad.0,
                    peticion,
                    quien,
                    pase.como_aparato().huella,
                )
                .await
            }
            _ => estado(StatusCode::NOT_FOUND),
        }
    }

    fn quien_eres(&self, pase: &Pase, quien: Quien) -> Value {
        let mac = self.vecindad.0.presentacion().alias;
        match &pase.llave {
            // Un lector no abre la página: su llave solo vale en el catálogo.
            Llave::Movil(nombre) if quien.de_lejos() => {
                serde_json::json!({"mac": mac, "movil": nombre, "lejos": true})
            }
            Llave::Movil(nombre) | Llave::Lector(nombre) => {
                let por_nombre = self.foto.borrow().por_nombre.clone();
                serde_json::json!({"mac": mac, "movil": nombre, "por_nombre": por_nombre})
            }
            Llave::Rezagado(_) => serde_json::json!({
                "mac": mac,
                "invitado": true,
                "caducado": true,
            }),
            Llave::Invitado(ofrece) => serde_json::json!({
                "mac": mac,
                "invitado": true,
                "deja": ofrece.archivos.is_empty(),
                "archivos": ofrece.a_la_vista(),
                "total": ofrece.total(),
            }),
        }
    }

    async fn entrar(self: &Arc<Self>, peticion: Request<Incoming>, ip: IpAddr) -> Respuesta {
        #[derive(Deserialize)]
        struct Entra {
            codigo: String,
        }
        let navegador = peticion
            .headers()
            .get(hyper::header::USER_AGENT)
            .and_then(|v| v.to_str().ok())
            .map_or_else(|| "Un móvil".to_owned(), llaves::nombre_del_navegador);
        let entra: Entra = match leer_json(peticion.into_body(), 1024).await {
            Ok(entra) => entra,
            Err(r) => return r,
        };
        let abre = cogido(&self.llaves).entrar(&entra.codigo, &navegador, ip, Instant::now());
        let r = match abre {
            Ok((galleta, entrada)) => {
                let mut r = json(&match entrada {
                    Entrada::Dentro => serde_json::json!({"dentro": true}),
                    Entrada::Espera(cifras) => {
                        self.caduca_en(llaves::VALE_ESPERA);
                        serde_json::json!({"espera": cifras})
                    }
                });
                if let Ok(galleta) = HeaderValue::from_str(&galleta) {
                    r.headers_mut().insert(SET_COOKIE, galleta);
                }
                r
            }
            Err(motivo) => no(StatusCode::FORBIDDEN, motivo),
        };
        self.publicar();
        r
    }

    /// Espera a que cambie algo desde lo que ya tiene el móvil. Así no pregunta cada segundo. Las descargas, lo que se
    /// está viendo y la conversación llevan cada una su sello, y solo se manda lo que haya cambiado.
    async fn cambios(&self, peticion: &Request<Incoming>) -> Respuesta {
        let mut vista = self.mando.vista();
        let tiene = dato(peticion, "tengo").unwrap_or_default();
        // De lo que no se dice cuál se tiene es que no se está mirando.
        let ve = dato(peticion, "viendo");
        let lee = dato(peticion, "charla");
        let espera = tokio::time::timeout(ESPERA_CAMBIO, async {
            loop {
                let ahora = vista.borrow_and_update().clone();
                let mut dice = serde_json::Map::new();
                let suyo = sello(&ahora);
                if suyo != tiene {
                    dice.insert("sello".to_owned(), suyo.into());
                    dice.insert("vista".to_owned(), serde_json::json!(ahora));
                }
                let suyo = sello(&ahora.viendo);
                if ve.as_ref().is_some_and(|ve| *ve != suyo) {
                    let mut que = serde_json::json!(ahora.viendo);
                    if let (Some(v), Some(que)) = (&ahora.viendo, que.as_object_mut()) {
                        // Lo que ha corrido desde que se midió: quien llega tarde no empieza de atrás.
                        let hace = v.medido.elapsed().as_secs_f64();
                        que.insert("hace".to_owned(), hace.into());
                    }
                    dice.insert("viendo".to_owned(), que);
                    dice.insert("sello_viendo".to_owned(), suyo.into());
                }
                if let (Some(lee), Some(charla)) = (&lee, &ahora.charla) {
                    let suyo = sello(&**charla);
                    if suyo != *lee {
                        let que: Value = serde_json::from_str(charla).unwrap_or_default();
                        dice.insert("charla".to_owned(), que);
                        dice.insert("sello_charla".to_owned(), suyo.into());
                    }
                }
                if !dice.is_empty() {
                    return Some(Value::Object(dice));
                }
                vista.changed().await.ok()?;
            }
        });
        match espera.await {
            Ok(Some(dice)) => json(&dice),
            // La app se está cerrando.
            Ok(None) => estado(StatusCode::SERVICE_UNAVAILABLE),
            Err(_) => estado(StatusCode::NO_CONTENT),
        }
    }

    async fn pedir(&self, peticion: Request<Incoming>) -> Respuesta {
        let pide: Pide = match leer_json(peticion.into_body(), TOPE).await {
            Ok(pide) => pide,
            Err(r) => return r,
        };
        contestar(self.mando.pedir(pide).await)
    }

    async fn preparar(&self, peticion: Request<Incoming>, pase: &Pase) -> Respuesta {
        #[derive(Deserialize)]
        struct Cual {
            id: i64,
            desde: f64,
        }
        let cual: Cual = match leer_json(peticion.into_body(), 1024).await {
            Ok(cual) => cual,
            Err(r) => return r,
        };
        let de = pase.como_aparato().huella;
        // El que hubiera ya no se mira: que no siga gastando mientras se prepara el otro.
        cogido(&self.trozos).remove(&de);
        let desde = if cual.desde.is_finite() {
            cual.desde.max(0.0)
        } else {
            0.0
        };
        match self.mando.preparar(cual.id, desde).await {
            Ok(preparado) => {
                let (trozos, dicho) = trozos::Trozos::de(preparado);
                cogido(&self.trozos).insert(de, trozos);
                json(&dicho)
            }
            Err(motivo) => no(StatusCode::CONFLICT, &motivo),
        }
    }

    async fn empezar_a_subir(
        &self,
        peticion: Request<Incoming>,
        quien: Quien,
        pase: &Pase,
    ) -> Respuesta {
        #[derive(Deserialize)]
        struct Archivo {
            nombre: String,
            mide: u64,
        }
        let lista: Vec<Archivo> = match leer_json(peticion.into_body(), TOPE_LISTA).await {
            Ok(lista) => lista,
            Err(r) => return r,
        };
        let fichas = lista.into_iter().enumerate().map(|(i, a)| {
            let ficha = crate::mensajes::Ficha {
                id: i.to_string(),
                file_name: a.nombre,
                size: a.mide,
                file_type: String::new(),
                sha256: None,
                preview: None,
                metadata: None,
            };
            (i.to_string(), ficha)
        });
        let fichas: HashMap<_, _> = fichas.collect();
        let (yo, de) = (&self.vecindad.0, pase.como_aparato());
        match &pase.llave {
            Llave::Movil(_) => crate::servidor::aceptar(yo, &fichas, de, quien.ip),
            // El enlace deja llamar a la puerta. Lo que entra lo decide la persona, cada vez.
            Llave::Invitado(_) | Llave::Rezagado(_) | Llave::Lector(_) => {
                crate::servidor::ofrecer_de_paso(yo, &fichas, de, quien.ip).await
            }
        }
    }
}

/// Letras, cifras y guiones, y no muchos: lo demás ni se pregunta.
fn es_un_nombre(que: &str) -> bool {
    (1..=40).contains(&que.len()) && que.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

fn sello(que: &(impl Serialize + ?Sized)) -> String {
    use sha2::Digest as _;
    let suma = sha2::Sha256::digest(serde_json::to_vec(que).unwrap_or_default());
    suma[..8].iter().map(|b| format!("{b:02x}")).collect()
}

const DESDE: HeaderName = HeaderName::from_static("sec-fetch-site");

/// Que la petición sea de esta página y no de otra.
///
/// `Host` tiene que ser la dirección tal cual: con un nombre que apunte aquí (*DNS rebinding*), otra web podría
/// hablar con esta como si fuera suya. Lo que cambia algo tiene que decir además que sale de esta página.
fn es_de_aqui(peticion: &Request<Incoming>, aqui: &str, esquema: &str) -> Result<(), Respuesta> {
    let cabecera = |cual: HeaderName| {
        let mut suyas = peticion.headers().get_all(cual).iter();
        let una = suyas.next().and_then(|v| v.to_str().ok());
        // Dos veces la misma no la manda ningún navegador.
        (una, suyas.next().is_some())
    };
    let (host, repetido) = cabecera(HOST);
    if host != Some(aqui) || repetido || peticion.uri().authority().is_some() {
        return Err(estado(StatusCode::MISDIRECTED_REQUEST));
    }
    let (desde, _) = cabecera(DESDE);
    let de_fuera = matches!(desde, Some("cross-site" | "same-site"));
    let camino = peticion.uri().path();
    let portada = camino == "/" && peticion.method() == Method::GET;
    // Llegar a la portada desde un enlace de otra app es lo normal. A lo demás, no.
    if de_fuera && !portada {
        return Err(estado(StatusCode::FORBIDDEN));
    }
    let suyo = format!("{esquema}://{aqui}");
    let (origen, _) = cabecera(ORIGIN);
    let origen_malo = match *peticion.method() {
        Method::GET | Method::HEAD => origen.is_some_and(|o| o != suyo),
        Method::POST => origen != Some(&suyo),
        _ => return Err(estado(StatusCode::METHOD_NOT_ALLOWED)),
    };
    if origen_malo {
        return Err(estado(StatusCode::FORBIDDEN));
    }
    Ok(())
}

fn galleta(peticion: &Request<Incoming>, cual: &str) -> Option<String> {
    let todas = peticion.headers().get_all(COOKIE).iter();
    todas
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(';'))
        .find_map(|una| una.trim().strip_prefix(cual)?.strip_prefix('='))
        .map(str::to_owned)
}

/// ¿Pide lo que le falta de algo que ya tenía a medias? Si no puede ser, no se le contesta: Safari guarda la respuesta que
/// sea en el sitio de lo que llevaba, aunque sea un error, y la da por terminada. Si se le cierra, lo conserva.
fn sigue_una_bajada(peticion: &Request<Incoming>) -> bool {
    let camino = peticion.uri().path();
    let baja = camino.starts_with("/llevar/") || camino.starts_with("/bajar/");
    let rango = peticion.headers().get(hyper::header::RANGE);
    let desde = rango
        .and_then(|r| r.to_str().ok()?.strip_prefix("bytes=")?.split_once('-'))
        .and_then(|(desde, _)| desde.trim().parse::<u64>().ok());
    baja && peticion.method() == Method::GET && desde.is_some_and(|n| n > 0)
}

/// Lo que va en todas las respuestas: que el navegador no ejecute nada que no sea de esta página, no la meta en
/// otra ni guarde lo que ha visto.
fn con_cuidado(mut r: Respuesta) -> Respuesta {
    const NORMAS: &str = "default-src 'none'; script-src 'self'; style-src 'self'; \
        img-src 'self' data:; media-src 'self'; connect-src 'self'; manifest-src 'self'; \
        base-uri 'none'; form-action 'none'; frame-ancestors 'none'";
    let h = r.headers_mut();
    let fijas = [
        (CONTENT_SECURITY_POLICY, NORMAS),
        (X_CONTENT_TYPE_OPTIONS, "nosniff"),
        (REFERRER_POLICY, "no-referrer"),
        (
            HeaderName::from_static("cross-origin-resource-policy"),
            "same-origin",
        ),
        (
            HeaderName::from_static("cross-origin-opener-policy"),
            "same-origin",
        ),
        (
            HeaderName::from_static("permissions-policy"),
            "camera=(), microphone=(), geolocation=()",
        ),
    ];
    for (clave, valor) in fijas {
        h.insert(clave, HeaderValue::from_static(valor));
    }
    h.entry(CACHE_CONTROL)
        .or_insert(HeaderValue::from_static("no-store"));
    r
}
