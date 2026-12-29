//! Motores de descarga de Undaload: torrents con librqbit, eD2k con su propio `amuled`, descargas
//! directas y vídeos.
//!
//! # Vista general de los módulos
//!
//! - [`engine`]: kinds de motor, estado de transferencias y normalización de magnets.
//! - [`rqbit`]: motor BitTorrent embebido (librqbit, sin daemon).
//! - [`amule`]: cliente amuleapi REST (`:4713`) y enlaces ED2K.
//! - [`ed2k`]: los servidores eD2k, comprobados, y la búsqueda en todos a la vez.
//! - `direccion`: que el Mac conserve la dirección local para la que se abrieron los puertos.
//! - [`directa`]: archivos por HTTPS, con los alojamientos que resuelve [`enlaces`].
//! - [`busca`]: cómo va la búsqueda de quien comparte un magnet, sin dejarla a la mitad.
//! - [`camino`]: por donde sale el navegador: la VPN elegida o Tor.
//! - [`video`]: vídeos de páginas públicas con yt-dlp, Deno y ffmpeg.
//! - [`emision`]: servidor local con el que se ve una descarga mientras baja.
//! - [`incrustable`]: el mpv instalado, preparado para verlo dentro de la ventana.
//! - [`caja`]: la caja de arena para abrir lo que viene de Internet.
//! - [`para_tele`]: un archivo listo para que lo pida la tele.
//! - [`de_otras`]: por dónde se iba, lo visto, lo subrayado y los pódcast que se tenían en otras apps.
//! - [`taller`]: lee cómics, imágenes, PDF y comprimidos en un proceso aparte y encerrado.
//! - [`remontar`]: arreglar un vídeo que no se abre, en una copia.
//! - [`tele`]: encontrar las teles de casa y manejarlas.
//! - [`servidores`]: lo que hay en un Jellyfin o un Emby de casa.
//! - [`sueltos`]: los subtítulos que están junto a un vídeo.
//! - [`examen`]: analizar lo que la persona quiera, sin tocarlo.
//! - [`apps`]: quitar cualquier app con lo suyo, y lo que dejaron las que ya no están.
//! - [`arranque`]: qué arranca solo en el Mac y cómo está su seguridad; solo se mira.
//! - [`manager`]: altas, pausas y bajas en cualquier motor, y lo que se vigila y repara solo.
//! - [`musica`]: la biblioteca de música: etiquetas, listas y por dónde se iba.
//! - [`onda`]: cómo suena un audio de principio a fin.
//! - [`taller`]: lee cómics, imágenes, PDF, comprimidos y audios en un proceso aparte y encerrado.
//! - [`rastreadores`]: lista pública de rastreadores para torrents no privados.
//! - [`importar`]: trae torrents de qBittorrent, Transmission, Deluge, µTorrent y BitTorrent sin tocar sus datos.
//! - [`pais`]: resuelve el país de una IP con la base local que acompaña a la app.
//! - [`store`]: persistencia SQLite de descargas y veredictos (gate).
//!
//! Cada motor produce [`Transferencia`] normalizada; el [`manager`] las combina en
//! instantáneas para la UI y persiste en el [`store`].
//!
//! # Gate de verificación pre-instalación
//!
//! - [`cuarentena`]: dir de staging + xattr `com.apple.quarantine` (flags 0083).
//! - [`hash`]: SHA-256 de archivos (paso «hash primero» del gate).
//! - [`escaneo_local`]: clamscan (CLI one-shot) + reglas YARA-X y miembros de contenedores.
//! - [`politica`]: política de verificación por tipo de archivo.
//! - [`verificacion`]: recorre una descarga terminada, pasa cada archivo por el gate y aísla.
//! - [`gate`]: el gate en sí — cuarentena → hash → caché de veredictos → scan local →
//!   política por tipo → decisión (el modelo propone, el gate decide).

#[cfg(test)]
use undaload_encierro as _;

#[macro_use]
extern crate undaload_idioma;

pub mod a_mano;
pub mod abridor;
pub mod ajuste;
pub mod amule;
pub mod amuled;
pub mod apps;
pub mod apuntes;
pub mod arranque;
#[cfg(test)]
mod banco;
#[cfg(test)]
mod pruebas {
    pub(crate) mod proxy;
    pub(crate) mod tls;
}
mod bencode;
pub mod biblioteca;
pub mod busca;
pub mod cabecera;
pub mod camino;
pub mod claves;
pub mod coleccion;
pub mod compartir;
pub mod componentes;
/// Qué versión de cada programa ajeno se usa.
pub use undaload_piezas as piezas;
pub mod contenido;
pub mod control;
pub mod convertir;
pub mod corte;
pub mod crear;
pub mod credenciales;
mod cuaderno;
pub mod cuarentena;
pub mod de_otras;
pub mod de_paso;
pub mod de_rato;
mod del_mac;
mod dentro;
pub mod descomprimir;
pub mod desinstalar;
pub mod despedida;
pub mod despierto;
pub mod destinos;
pub mod detalle;
pub mod diagnostico;
mod direccion;
pub mod directa;
pub mod disco;
mod disfraz;
pub mod ed2k;
pub mod emision;
pub mod emule;
pub mod engine;
pub mod enlaces;
pub mod enteros;
pub mod escaneo_local;
pub mod escrito;
pub mod estadisticas;
pub mod examen;
pub mod explicacion;
pub mod fallos;
pub mod firma_pgp;
pub mod firmas;
pub mod formatos;
pub mod frases;
pub mod fsevents;
pub mod gate;
pub mod guardado;
pub mod hash;
#[path = "clonar.rs"]
pub mod herencia;
pub mod i2p;
pub mod iguales;
pub mod importar;
pub mod incrustable;
pub mod inspeccion;
pub mod instalar;
mod instantanea;
pub mod lengua;
pub mod libros;
pub mod linea;
pub mod manager;
pub mod metalink;
pub mod mios;
pub mod movido;
pub mod musica;
pub mod onda;
pub mod ordenar;
pub mod pais;
pub mod para_tele;
pub mod partidas;
mod pesos;
pub mod politica;
pub mod por_enlace;
pub mod por_tor;
mod presupuesto;
pub mod procesos;
pub mod programa;
mod propiedades;
pub mod puertos;
pub mod que_ocupa;
pub mod quien_reproduce;
pub mod rastreadores;
pub mod recibo;
pub mod recuerdos;
pub mod remendar;
pub mod remontar;
pub mod reparar;
pub mod rescate;
pub mod respaldo;
pub mod restos;
pub mod revision;
pub mod rqbit;
pub mod sacar;
pub mod salida;
pub mod salud;
pub mod servidores;
mod sin_hdr;
pub mod store;
pub mod strm;
pub mod sueltos;
pub mod taller;
pub mod tecnica;
pub mod tele;
pub mod textos;
pub mod tinta;
pub mod trozos;
mod tunel;
pub mod verificacion;
pub mod veto;
pub mod video;
pub mod volumenes;
pub mod webseeds;
pub mod windows;

pub use engine::{EngineKind, EstadoDescarga, Transferencia};
pub use revision::SinRespuesta;

/// Error común del crate: cada motor y el gestor propagan errores en esta caja única.
pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;

/// Cómo se llama un archivo o una carpeta, sin dónde está.
#[must_use]
pub fn nombre_de(ruta: &std::path::Path) -> String {
    ruta.file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}
