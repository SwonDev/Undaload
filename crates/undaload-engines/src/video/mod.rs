//! Vídeos de páginas públicas, con `yt-dlp`, Deno y ffmpeg.
//!
//! Completa a [`crate::directa`] cuando lo que se pega no es un archivo, sino la página de un vídeo.
//! El trabajo lo hacen los programas de [`crate::componentes`], que se instalan la primera vez que se
//! pide uno; aquí se decide qué se les pide y se vigila lo que hacen.
//!
//! - Solo `http(s)` hacia direcciones públicas, con la misma política que las descargas directas y
//!   comprobado antes de lanzar nada. El extractor genérico, que aceptaría cualquier página, está
//!   apagado.
//! - Lo protegido con DRM y lo bloqueado por país se cuenta y se deja estar: no se falsea la procedencia.
//! - Lo que pide una cuenta solo se baja con la de la persona, si ha entrado en esa web y le deja verlo.
//! - Los procesos corren con un entorno limpio, sin configuración ni complementos de la persona, y en
//!   su propio grupo, para poder pararlos con todos sus hijos.
//! - Con una VPN elegida no se baja nada: `yt-dlp` pregunta los nombres al DNS del sistema, así que
//!   atar solo sus conexiones no bastaría.
//! - Cada descarga trabaja en una carpeta oculta junto a su destino. El archivo solo sale de ahí
//!   terminado y con la marca de cuarentena de macOS.
//! - El estado se guarda en `videos.json` y lo pendiente se retoma al volver a abrir la app.

use std::collections::{HashMap, VecDeque};
use std::ffi::OsString;
use std::num::NonZeroU32;
use std::path::{Path, PathBuf};
use std::process::{ExitStatus, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, BufReader};
use tokio::process::{Child, Command};
use tokio::sync::{Semaphore, watch};
use undaload_sources::net::{HttpTransport, Request, ReqwestTransport, Response, TransportError};

use crate::por_tor::{Ahora, Tor};

use crate::Result;
use crate::componentes::{Componente, EstadoComponente, GestorComponentes, HerramientasVideo};
use crate::cuarentena::Cuarentena;
use crate::directa::{
    PoliticaRed, bloquear, condicion_recuperada, espera_reintento, lista_sin_guardar,
    mover_sin_pisar, nombre_de_obra, sanear_nombre, sigue_en_la_lista, validar_y_parsear_url,
};
use crate::engine::{EngineKind, EstadoDescarga, Transferencia};
use crate::guardado::{Disco, con_anterior, escribir_lista, leer_lista};
use crate::hash::sha256_bytes;
use crate::salud::{
    CausaFallo, ESPACIO_MINIMO_BYTES, Percance, carpeta_escribible, crear_carpeta_segura,
    espacio_libre_bytes, mover_a_papelera, se_movio_algo, volumen_ausente, volumen_de,
};
use undaload_sistema::caja::{Caja, Permisos};

mod argumentos;
mod calidad;
mod cuenta;
mod dentro;
mod descarga;
mod directo;
mod emisora;
mod entero;
mod errores;
mod estado;
mod formatos;
mod galerias;
mod lectura;
mod lejos;
mod listas;
mod manifiesto;
mod nombres;
mod opciones;
mod partes;
mod proceso;
mod tipos;
mod trozo;
mod variables;
mod ver;

#[cfg(test)]
mod pruebas;

pub use argumentos::{id_con, id_para};
pub use calidad::Calidad;
pub use cuenta::pide_cuenta;
pub use dentro::{Dentro, Origen, Subtitulo};
pub use directo::{Directo, Emision};
pub use emisora::{es_emision_suelta, es_un_archivo};
pub use errores::{YA_NO_ESTA, hay_que_ir_a_su_web, ya_no_esta};
pub use estado::Videos;
pub use formatos::{Formatos, Peso, Version};
pub use galerias::es_galeria;
pub(crate) use lejos::{Lejano, ListaLejana, ParteDeLista, Servida};
pub use listas::{DeLista, MAX_LISTA, PedidoVideo};
pub use manifiesto::Manifiesto;
pub(crate) use nombres::{en_el_disco, nombre_libre};
pub use nombres::{nombre_anunciado, nombre_de_archivo};
pub use opciones::{Opciones, Subtitulos};
pub use tipos::{Contenido, ElementoLista, Fase, Ficha, Lista};
pub use trozo::{Trozo, apellido};
pub use ver::EnLinea;
pub(crate) use ver::LISTA as LISTA_EN_LINEA;
pub(crate) use ver::segundos_listados;

use argumentos::*;
use cuenta::*;
use dentro::*;
use directo::*;
use entero::PorTrozos;
use errores::*;
use estado::*;
use formatos::*;
use lectura::*;
use listas::Recogida;
use manifiesto::*;
use proceso::*;
use tipos::*;
use trozo::*;

/// Los trozos que se piden a la vez en las plataformas que dan el vídeo a trozos. De uno en uno manda lo que
/// tarda cada petición; con cuatro va entre dos y tres veces más deprisa, y hasta un servidor que solo
/// admite una acaba dándolo todo. Con ocho, ese corta.
pub(super) const TROZOS_A_LA_VEZ: &str = "4";
/// YouTube da cada pista en un solo archivo: así se pide por trozos y también van varios a la vez. Con 66 MB,
/// 18 MB/s de mediana en vez de 13, y sin los bajones de una conexión suelta.
pub(super) const YOUTUBE_A_TROZOS: [&str; 2] = ["--extractor-args", "youtube:formats=dashy"];
/// Lo que vale la ficha ya leída: después, las direcciones de sus pistas caducan.
pub(super) const FICHA_FRESCA: Duration = Duration::from_secs(20 * 60);
/// Vídeos que se bajan a la vez.
pub const MAX_CONCURRENTES: usize = 2;
/// Y los que se admiten si se piden más: cada uno son varios programas a la vez.
const MAX_ELEGIDOS: usize = 8;
/// Lo más que ocupa lo que se baja desde un resultado de búsqueda, donde nadie ha elegido calidad.
/// Una película en 1080p cabe de sobra.
pub(super) const TOPE_PUBLICACION: u64 = 6 * 1024 * 1024 * 1024;
/// Lo que se dice al pasarlo.
pub(super) const FALLO_TOPE: &str =
    "Pesa más de 6 GB: pega su dirección para descargarlo de todos modos";
/// Webs enteras para adultos, por su dominio: las que se buscan y las que más se pegan.
const DOMINIOS_DE_ADULTOS: [&str; 20] = [
    "pornhub.com",
    "pornhub.net",
    "pornhub.org",
    "pornhubpremium.com",
    "pornhubpremium.net",
    "pornhubpremium.org",
    "pornhubvybmsymdol4iibwgwtkpwmeyd6luq2gxajgjzfjvotyt5zhyd.onion",
    "thumbzilla.com",
    "eporner.com",
    "xhamster.com",
    "xhamster.desi",
    "xhamster.one",
    "xvideos.com",
    "xvideos.es",
    "xnxx.com",
    "redtube.com",
    "youporn.com",
    "tube8.com",
    "spankbang.com",
    "beeg.com",
];

/// ¿Es la dirección de una web para adultos? Lo suyo va a su sitio aunque el título no lo diga.
#[must_use]
pub fn web_de_adultos(url: &str) -> bool {
    let Some(servidor) = reqwest::Url::parse(url.trim())
        .ok()
        .and_then(|u| u.host_str().map(str::to_owned))
    else {
        return false;
    };
    let servidor = servidor.trim_end_matches('.');
    DOMINIOS_DE_ADULTOS.iter().any(|d| {
        servidor
            .strip_suffix(d)
            .is_some_and(|antes| antes.is_empty() || antes.ends_with('.'))
    })
}

/// Elementos que se leen de una búsqueda.
pub(super) const MAX_BUSQUEDA: usize = 50;

/// Archivo donde se guarda el estado.
pub(super) const ARCHIVO_ESTADO: &str = "videos.json";
/// Carpeta oculta, dentro de la de destino, con lo que está a medias.
pub(crate) const CARPETA_TRABAJO: &str = ".undaload-video";
/// Cuánto puede tardar en leerse una página.
pub(super) const ESPERA_ANALISIS: Duration = Duration::from_secs(120);
/// Lo que se lee de una página para saber si su vídeo sigue ahí; una con todo ronda 200 KiB.
pub(super) const MAX_PAGINA: usize = 4 * 1024 * 1024;
/// Tope de lo que se lee de un análisis; una ficha con todos sus formatos ronda 1 MiB.
pub(super) const MAX_ANALISIS: u64 = 32 * 1024 * 1024;
/// Tiempo mínimo entre dos arranques de una descarga para cambiarle la velocidad: cada uno vuelve a
/// leer la página.
pub(super) const ENTRE_RELANZADOS: Duration = Duration::from_secs(30);
/// Cuántas veces más se espera para bajar un límite ya puesto. El modo tranquilo lo recalcula sobre la
/// velocidad que él mismo ha frenado, y sin esto cada vuelta volvería a leer la página.
pub(super) const ESPERA_AL_BAJAR: u32 = 10;
/// Líneas de error que se conservan de cada proceso.
pub(super) const LINEAS_ERROR: usize = 40;
/// Lo que se guarda de una línea de error: la escribe un programa con lo que dice una página.
const MAX_LINEA_ERROR: u64 = 64 * 1024;

/// Prefijos con los que `yt-dlp` escribe lo que interesa.
pub(super) const LINEA_ANTES: &str = "CZA ";
pub(super) const LINEA_PROGRESO: &str = "CZP ";
pub(super) const LINEA_PROCESO: &str = "CZU ";
pub(super) const LINEA_TERMINADO: &str = "CZT ";

/// Lo mismo, de una galería de imágenes.
pub(super) const AVISO_VPN_GALERIAS: &str = "Las galerías no se pueden leer con una VPN o un proxy elegidos en Ajustes: no hay forma de garantizar que todo pase por ahí";
/// Lo que se dice cuando hay una VPN elegida.
pub(super) const AVISO_VPN: &str = "Los vídeos no se pueden descargar con una VPN o un proxy elegidos en Ajustes: no hay forma de garantizar que todo pase por ahí";
/// Así empiezan este y los de versiones anteriores, que pueden estar guardados.
pub(super) const AVISO_VPN_EMPIEZA: [&str; 2] = [
    "Los vídeos no se pueden descargar con una VPN",
    "Los vídeos no se pueden bajar con una VPN",
];
