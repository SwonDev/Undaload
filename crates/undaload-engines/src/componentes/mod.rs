//! Gestor único de componentes externos que Undaload descarga, instala, configura, comprueba,
//! actualiza y repara por sí mismo dentro de su propia carpeta de datos.
//!
//! Nunca instala en `/Applications` ni invoca Homebrew, nunca pide privilegios de administrador y
//! aprovecha en solo lectura lo que ya exista y funcione en el equipo (salvo que se active
//! [`GestorComponentes::solo_en_carpeta`]).
//!
//! - [`Componente::Amule`]: bundle oficial de aMule 3.2.0 (DMG universal fijado por SHA-256).
//! - [`Componente::Antivirus`]: paquete oficial de ClamAV 1.5.5 de Cisco-Talos (`.pkg` universal
//!   verificado con SHA-256 y `pkgutil --check-signature`, extraído con `pkgutil --expand-full`).
//!   Con él va 7-Zip, que ve lo que llevan las imágenes de disco.
//! - [`Componente::Firmas`]: base propia de firmas ClamAV (`freshclam` en la carpeta de la app).
//! - [`Componente::Reproductor`]: compilación oficial de mpv v0.42.0 de `mpv-player/mpv`
//!   (GitHub Releases, `.zip` nativo para macOS arm64/intel fijado por SHA-256).
//! - [`Componente::Extractor`], [`Componente::Javascript`] y [`Componente::Conversor`]: yt-dlp, Deno
//!   y ffmpeg. No se instalan al arrancar, sino la primera vez que se pide un vídeo, sin preguntar
//!   ([`GestorComponentes::asegurar_video`]).
//! - [`Componente::Galerias`]: gallery-dl con un Python suyo. Igual, con la primera galería de imágenes
//!   ([`GestorComponentes::asegurar_galerias`]).
//! - [`GestorComponentes::ronda`]: cada pieza pasa sola a la versión nueva, probada antes y con vuelta atrás durante un día.
//!   Después se borra la de antes, con lo que quedara a medias o roto.
//! - [`Componente::Manos`]: cua-driver. Solo se instala si la persona deja que el asistente maneje otras apps
//!   ([`GestorComponentes::asegurar_manos`]).
//! - [`Componente::Apuntes`]: Engram. Se instala la primera vez que Undine apunta algo.
//! - [`Componente::I2p`]: i2pd. Se instala cuando la persona enciende I2P.
//! - [`Componente::Ojos`]: Blood Browser, con el que el asistente lee una web por su cuenta. Viene solo
//!   detrás de lo primero ([`Componente::DE_FONDO`])
//!   ([`GestorComponentes::asegurar_ojos`]). No hay para Mac con Intel.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use sha2::{Digest, Sha256};
use tokio::io::{AsyncReadExt, AsyncSeekExt, AsyncWriteExt};
use tokio::process::Command;

use crate::Result;
use undaload_piezas::{Entrega, Estante, Pieza};
use undaload_sistema::{Arquitectura, SistemaMac, VersionMac};

use crate::amuled::{self, AvanceAmule};
use crate::firma_pgp;
use crate::firmas::{self, EstadoFirmas, Firmas};
use crate::incrustable;
use crate::revision::Revision;
use crate::salida::Salida;

/// Componente gestionado por Undaload.
mod al_dia;
mod app;
mod apuntes;
mod archivos;
mod clamav;
mod descarga;
mod ejecutar;
mod entorno;
mod estreno;
mod galerias;
mod gestor;
pub(crate) mod i2pd;
mod instalacion;
mod limpieza;
mod manos;
mod muestras;
pub(crate) use muestras::interpretes;
mod oficiales;
mod ojos;
mod tipos;
mod tropiezos;
mod vigilar;
mod ytdlp;

#[cfg(test)]
pub(crate) mod pruebas;

pub use al_dia::{OrigenLista, Pide};
pub(crate) use descarga::bajar;
pub use descarga::descargar_con_sha256;
pub use entorno::{Energia, leer_condiciones_entorno, leer_energia};
pub use estreno::Ocupa;
pub use galerias::{HerramientasGalerias, bytes_de_galerias, piezas_de_galerias};
pub use gestor::GestorComponentes;
pub use manos::{HerramientasManos, bytes_de_manos};
pub use oficiales::{
    MIN_CLAMAV, MIN_MPV_ARM64, MIN_MPV_INTEL, artefacto_amule_oficial, artefacto_clamav_oficial,
    artefacto_deno_oficial, artefacto_ffmpeg_oficial, artefacto_ffprobe_oficial,
    artefacto_mpv_oficial, artefacto_ytdlp_oficial, bytes_de_video, motivo_incompatible,
    seleccionar_7zz, seleccionar_clamav, seleccionar_deno, seleccionar_ffmpeg, seleccionar_ffprobe,
    seleccionar_mpv,
};
pub use tipos::{
    ArtefactoOficial, Componente, CondicionesEntorno, EstadoComponente, HerramientasVideo,
    InfoComponente,
};
pub use vigilar::Arreglado;

use archivos::*;
use clamav::*;
use descarga::*;
use ejecutar::*;
use entorno::*;
use oficiales::*;
use ytdlp::*;

/// Versión de yt-dlp que se instala la primera vez; después se renueva sola si deja de funcionar.
pub(super) const YTDLP_VERSION: &str = "2026.12.12";
/// Publicaciones oficiales de yt-dlp.
pub(super) const YTDLP_PUBLICACIONES: &str = "https://github.com/yt-dlp/yt-dlp/releases";
/// Nombre del paquete para macOS en cada publicación.
pub(super) const YTDLP_PAQUETE: &str = "yt-dlp_macos.zip";
/// Archivo que dice qué versión de yt-dlp se usa.
pub(super) const YTDLP_PUNTERO: &str = "actual";
/// Cada cuánto se vuelve a mirar, como mucho, si hay otra versión de yt-dlp.
pub(super) const YTDLP_ENTRE_CONSULTAS: Duration = Duration::from_secs(6 * 60 * 60);
/// Tope de las huellas y la firma de una publicación, que ocupan un par de KiB.
pub(super) const YTDLP_MAX_HUELLAS: usize = 256 * 1024;

/// Espera inicial tras un fallo antes de reintentar.
pub(super) const REINTENTO_BASE: Duration = Duration::from_secs(30);
/// Tope máximo para la espera creciente de reintentos (1 hora).
pub(super) const REINTENTO_MAX: Duration = Duration::from_secs(3600);
/// Intervalo de comprobación y autorreparación periódica (24 horas).
pub(super) const INTERVALO_DIARIO: Duration = Duration::from_secs(24 * 60 * 60);
/// Número de reintentos durante una descarga reanudable.
pub(super) const INTENTOS_DESCARGA: u32 = 4;
/// Lo que tiene que traer un intento para que se vea que avanza.
pub(crate) const AVANZA: u64 = 1 << 20;
/// Lo que se le deja libre al disco: lo que no corre prisa no se descarga si no queda más.
pub(super) const LIBRE_DE_FONDO: u64 = 5 << 30;
/// Lo más que se baja de algo cuyo tamaño no se publica.
pub(super) const MAXIMO_SIN_TAMANO: u64 = 512 * 1024 * 1024;

/// Cada cuánto se mira si ya hay batería o una red sin límite.
pub(super) const ESPERA_CONDICIONES: Duration = Duration::from_secs(600);
