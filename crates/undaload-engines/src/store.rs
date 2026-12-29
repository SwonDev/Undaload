//! Persistencia SQLite (rusqlite bundled) de descargas, veredictos de verificación y caché de
//! veredictos.
//!
//! Tabla `downloads`: una fila por descarga registrada (infohash canónico como clave, nombre,
//! motor, estado normalizado, progreso 0-100, tamaño y ruta de destino). Tabla `veredictos`:
//! veredictos de verificación (gate, cuarentena → hash → scan → veredicto) por
//! `(infohash, archivo)` con su escáner y marca temporal. Tabla `cache_veredictos`: caché de
//! veredictos del gate keyed por SHA-256 (TTL 30 días; hit = cero llamadas a scan/nube).
//!
//! Aperturas: [`Store::en_memoria`](Store::en_memoria) (pruebas y UI efímera) y
//! [`Store::abrir`](Store::abrir) (fichero del gestor). El esquema se crea con
//! `CREATE TABLE IF NOT EXISTS`, por lo que abrir un fichero existente no migra ni rompe.

use std::collections::{HashMap, HashSet};
use std::num::NonZeroU32;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, SystemTime};

use rusqlite::{Connection, ErrorCode, OptionalExtension as _, params};

use crate::Result;
use crate::engine::{EngineKind, EstadoDescarga, Transferencia};
use crate::estadisticas::{self, Paso, Punto, Totales};
use crate::recibo::Recibo;
use crate::rescate::{self, Rescate};
use crate::rqbit::LimitesTorrent;
use crate::rqbit::{AMedias, Quedan, Renombres, Vuelve};

mod biblioteca;
pub mod carpetas;
mod claves;
mod encontrada;
mod iguales;
mod lo_suyo;
mod mios;
mod mirados;
mod musica;
mod obras;
pub mod programas;
mod recuerdos;
mod reservadas;
mod salidas;
mod seguir;
mod servidores;
mod vistos;
pub use biblioteca::{Ambito, Coleccion, Elemento, Raiz, numero_tras};
pub use claves::{DE_CIVITAI, SUYO, clave_movida, ruta_de as ruta_de_clave, ruta_movida};
pub use iguales::Carpeta as CarpetaIgual;
pub use lo_suyo::{
    Aparecido, Apunte, Archivo, Audio, Como, DeMusica, Dicha, Grupo, Leida, LoSuyo, Sumado,
    clave_de_lectura,
};
pub use mios::Contado;
pub use musica::Cuenta;
pub use obras::Apuntada;
pub use recuerdos::{Instalada, Marca, Mirada};
pub use salidas::De;
pub use vistos::Visto;

/// Almacén de descargas, veredictos, caché de veredictos y estadísticas de tráfico.
///
/// Clonarlo comparte la misma conexión: el gestor, el gate y la UI leen y escriben el mismo
/// fichero sin un `Mutex` exterior que se quede cogido durante una espera de red.
#[derive(Clone)]
pub struct Store {
    db: Arc<Mutex<Connection>>,
    ruta: Option<PathBuf>,
    /// Número del último apunte de [`Self::guardar_vista`].
    orden: Arc<AtomicI64>,
    /// Cuántas veces se ha quitado cada descarga en esta sesión. Se cambia con la conexión cogida.
    quitadas: Arc<Mutex<HashMap<String, u64>>>,
    /// Quien quiere saber qué cambia de sitio: [`Self::mudanzas`].
    mudanzas: tokio::sync::broadcast::Sender<(PathBuf, PathBuf)>,
    /// Quien quiere saber qué se esperaba y ya está: [`Self::aparecidos`].
    aparecidos: tokio::sync::broadcast::Sender<Vec<Aparecido>>,
}

/// Las que se guardan para quien aún no las ha leído. Leerlas es solo pasarlas a otra cola.
const MUDANZAS_SIN_LEER: usize = 4096;

/// Descarga registrada en el almacén.
#[derive(Debug, Clone, PartialEq)]
pub struct Descarga {
    /// Infohash canónico (40 hex BTv1 o 32 hex ED2K).
    pub infohash: String,
    /// Nombre del torrent o del archivo.
    pub nombre: String,
    /// Motor que la gestiona.
    pub motor: EngineKind,
    /// Estado normalizado.
    pub estado: EstadoDescarga,
    /// Progreso 0.0–100.0.
    pub progreso: f64,
    /// Tamaño total en bytes cuando se conoce.
    pub tamano: Option<u64>,
    /// Ruta de destino (carpeta o archivo) cuando se conoce.
    pub ruta: Option<String>,
}

impl Descarga {
    /// ¿Está entera?
    #[must_use]
    pub fn terminada(&self) -> bool {
        // Lo que se revisa del disco no se apunta como progreso.
        crate::engine::terminada(self.motor, self.estado, self.progreso, false)
    }
}

/// Veredicto de verificación (gate) de un archivo de una descarga.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Veredicto {
    /// Infohash canónico de la descarga.
    pub infohash: String,
    /// Nombre del archivo evaluado.
    pub archivo: String,
    /// Veredicto del escáner.
    pub resultado: VeredictoMalware,
    /// Identificador del escáner o de la nube que emitió el veredicto.
    pub escaner: String,
}

/// Veredicto de malware de un archivo (gate).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum VeredictoMalware {
    /// Sin malware detectado.
    Limpio,
    /// Malware detectado.
    Malware,
    /// Sin veredicto concluyente (desconocido o pendiente de triaje).
    Desconocido,
}

/// Veredicto cacheado por el gate (hit de la caché de veredictos por SHA-256).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VeredictoCacheado {
    /// Veredicto guardado.
    pub veredicto: VeredictoMalware,
    /// Motores/nubes que contribuyeron al veredicto (`yara`, `clamscan`, `malwarebazaar`, …).
    pub fuentes: Vec<String>,
    /// Con qué [`REGLAS`] se miró.
    pub reglas: i64,
    /// Cuándo, en segundos Unix.
    pub creado: i64,
}

/// Estado persistido del análisis de malware de una descarga.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EstadoAnalisis {
    /// Infohash canónico de la descarga.
    pub infohash: String,
    /// `true` si el análisis terminó con todos los archivos previstos y sin errores pendientes.
    pub terminado: bool,
    /// Cuántos archivos se esperaba analizar.
    pub esperados: usize,
    /// Cuántos archivos se miraron (incluye aciertos de caché).
    pub mirados: usize,
    /// Errores registrados durante el análisis (archivos sin analizar o sin aislar).
    pub errores: Vec<String>,
}

impl EstadoAnalisis {
    /// Cómo empieza, entre los errores, el de un archivo con malware que sigue en su sitio.
    pub(crate) const SIN_AISLAR: &str = "sin aislar ";

    /// El principio del error de `archivo`, si no se pudo apartar.
    pub(crate) fn sin_aislar(archivo: &str) -> String {
        format!("{}{archivo}: ", Self::SIN_AISLAR)
    }

    /// El error de `archivo`, si tiene malware y no se pudo apartar.
    pub(crate) fn no_se_aislo(&self, archivo: &str) -> Option<&str> {
        let principio = Self::sin_aislar(archivo);
        let suyo = self.errores.iter().find(|e| e.starts_with(&principio));
        suyo.map(String::as_str)
    }
}

/// Un archivo que se acaba de apartar.
pub(crate) struct NuevoApartado<'a> {
    pub(crate) infohash: &'a str,
    /// Su nombre dentro de la descarga.
    pub(crate) archivo: &'a str,
    pub(crate) origen: &'a Path,
    pub(crate) sitio: &'a Path,
    pub(crate) motivo: &'a str,
    pub(crate) sha256: &'a str,
    /// Cuándo se apartó, en segundos Unix.
    pub(crate) fecha: i64,
}

/// Lo que se apuntó al apartarlo.
#[derive(Clone, Debug)]
pub(crate) struct FichaApartado {
    pub(crate) id: i64,
    pub(crate) infohash: String,
    pub(crate) titulo: String,
    pub(crate) archivo: String,
    pub(crate) origen: PathBuf,
    pub(crate) sitio: PathBuf,
    pub(crate) motivo: String,
    pub(crate) sha256: String,
    pub(crate) fecha: i64,
}

/// Qué análisis es: lo que descubra uno de una descarga que se ha quitado ya no vale, aunque se haya
/// vuelto a añadir.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Vez(u64);

/// Entrada persistida de prioridad temporal de archivo: `(infohash, indice, seleccion_previa)`.
pub type PrioridadGuardada = (String, Vec<usize>, Option<Vec<usize>>);

/// Archivos que van primero y la selección que había antes (`None` = todos).
pub type PrioridadDe = (Vec<usize>, Option<Vec<usize>>);

/// Cuándo deja de compartirse una descarga terminada.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub enum ReglaCompartir {
    /// Lo elegido en Ajustes.
    #[default]
    General,
    /// No se para sola.
    Siempre,
    /// Con su propio tope de ratio, de tiempo o de ambos (lo primero que llegue).
    Propia {
        ratio: Option<f64>,
        tiempo: Option<Duration>,
    },
}

/// Lo que la persona ha cambiado en un torrent, más lo que ha subido en total.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct AjustesTorrent {
    pub regla: ReglaCompartir,
    pub limites: LimitesTorrent,
    /// Rastreadores públicos que le ha añadido la app, para poder retirarlos.
    pub publicos: Vec<String>,
    /// Bytes subidos sumando todos los arranques; el motor los cuenta desde cero cada vez.
    pub subido: u64,
    /// Nombre que la persona le puso al añadirlo, si no es el suyo.
    pub nombre: Option<String>,
    /// Los de dentro, por número de archivo: lo que hace falta para recuperarlo sin la sesión.
    pub renombres: Renombres,
    /// Las piezas se piden de la primera a la última.
    pub en_orden: bool,
    /// Rastreadores que la persona ha quitado: la lista pública no los devuelve.
    pub quitados: Vec<String>,
}

/// De lo apuntado a medias, lo que es un alta que no ha llegado al motor y no un cambio de nombres.
const ES_UN_ALTA: &str = "COALESCE(json_extract(cambios_a_medias.vuelta_json, '$.por_dar'),
     json_extract(cambios_a_medias.vuelta_json, '$.ed2k')) IS NOT NULL";

/// Con qué clave se apunta el cambio de carpeta, que no es de ninguna descarga.
const DE_LA_CARPETA: &str = "carpeta";

/// Con cuál se apunta que un archivo apartado está volviendo.
fn de_un_apartado(ficha: i64) -> String {
    format!("apartado:{ficha}")
}

const CAMBIO_ANTERIOR: &str =
    "un cambio anterior se quedó a medias: cierra Undaload y vuelve a abrirla, y se recoloca solo";

const COLUMNAS_AJUSTES: &str = "infohash, regla, ratio, tiempo, bajada, subida, publicos, subido, nombre, renombres, \
     en_orden, quitados";

fn leer_ajustes(fila: &rusqlite::Row<'_>) -> rusqlite::Result<(String, AjustesTorrent)> {
    let regla: String = fila.get(1)?;
    let ratio: Option<f64> = fila.get(2)?;
    let tiempo = fila
        .get::<_, Option<i64>>(3)?
        .map(|s| Duration::from_secs(s.max(0) as u64));
    let limite = |v: Option<i64>| {
        v.and_then(|v| u32::try_from(v).ok())
            .and_then(NonZeroU32::new)
    };
    let publicos: String = fila.get(6)?;
    Ok((
        fila.get(0)?,
        AjustesTorrent {
            regla: match regla.as_str() {
                "siempre" => ReglaCompartir::Siempre,
                "propia" => ReglaCompartir::Propia { ratio, tiempo },
                _ => ReglaCompartir::General,
            },
            limites: LimitesTorrent {
                bajada: limite(fila.get(4)?),
                subida: limite(fila.get(5)?),
            },
            publicos: serde_json::from_str(&publicos).unwrap_or_default(),
            subido: fila.get::<_, i64>(7)?.max(0) as u64,
            nombre: fila.get(8)?,
            renombres: fila
                .get::<_, Option<String>>(9)?
                .and_then(|texto| serde_json::from_str(&texto).ok())
                .unwrap_or_default(),
            en_orden: fila.get::<_, Option<String>>(10)?.is_some(),
            quitados: fila
                .get::<_, Option<String>>(11)?
                .and_then(|texto| serde_json::from_str(&texto).ok())
                .unwrap_or_default(),
        },
    ))
}

/// Un torrent que se trae con lo suyo de otro programa o de otro Mac.
#[derive(Clone, Copy, Debug)]
pub struct AltaEntera<'a> {
    pub ficha: &'a Descarga,
    pub ajustes: &'a AjustesTorrent,
    /// Archivos elegidos; `None` es todos.
    pub elegidos: Option<&'a [usize]>,
    /// Bytes que ya hay en el disco y no cuentan como bajados aquí.
    pub en_disco: Option<u64>,
}

/// Por dónde se dejó un archivo y cómo se veía.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Vista {
    /// Segundo en el que se dejó; cero si se vio entero.
    pub segundo: f64,
    /// Lo que se retrasan sus subtítulos, en segundos; negativo si se adelantan.
    pub retraso: f64,
}

/// Cómo estaba la base al abrirla.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Apertura {
    /// Bien, o era la primera vez.
    Sana,
    /// Dañada, y rehecha con lo que se ha podido leer.
    Reparada(Rescate),
    /// Dañada sin nada legible: se empieza de cero. La dañada queda en esa ruta, si no faltaba.
    DeCero(Option<PathBuf>),
}

impl From<Rescate> for Apertura {
    fn from(rescate: Rescate) -> Self {
        if rescate.filas == 0 {
            Self::DeCero(rescate.copia)
        } else {
            Self::Reparada(rescate)
        }
    }
}

/// Cada cuánto se guarda una copia de la base sana.
const ENTRE_COPIAS: Duration = Duration::from_secs(24 * 60 * 60);

/// TTL de la caché de veredictos: 30 días (hashes inmutables → TTL largo).
pub(crate) const TTL_CACHE_VEREDICTOS: i64 = 30 * 24 * 60 * 60;
/// Lo que sabe ver el análisis. Sube cuando aprende a mirar algo que antes daba por limpio sin verlo.
pub(crate) const REGLAS: i64 = 3;
/// Lo que puede ir adelantado un reloj sin que se dude de la fecha.
const MARGEN_RELOJ: i64 = 24 * 60 * 60;

/// Tamaño y fecha de un archivo cuando se comprobó su huella.
pub(crate) type Sello = (u64, i64);

/// Dónde se vio un archivo de eD2k y cómo era, si se comprobó.
pub(crate) type Pista = (PathBuf, Option<Sello>);

impl Store {
    /// Almacén en memoria (`:memory:`): pruebas y UI efímera.
    pub fn en_memoria() -> Result<Self> {
        Self::conectar(None)
    }

    /// Almacén en el fichero `ruta` (crea el esquema si es la primera apertura).
    pub fn abrir(ruta: &Path) -> Result<Self> {
        Self::conectar(Some(ruta))
    }

    /// Como [`Self::abrir`], y si la base está dañada la rehace antes con lo que se pueda leer de ella.
    ///
    /// # Errors
    /// Si no se puede abrir por algo que no es un daño (permisos, disco lleno, otra app usándola) o no
    /// se puede guardar una copia de la dañada. Entonces no se ha tocado nada.
    pub fn abrir_reparando(ruta: &Path) -> Result<(Self, Apertura)> {
        Self::abrir_diciendo(ruta, || {})
    }

    /// Como [`Self::abrir_reparando`], y llama a `al_rehacer` si la va a rehacer: con una grande, tarda.
    ///
    /// # Errors
    /// Los mismos.
    pub fn abrir_diciendo(ruta: &Path, al_rehacer: impl FnOnce()) -> Result<(Self, Apertura)> {
        let falta = match std::fs::metadata(ruta) {
            // SQLite daría por buena una base vacía, y sería empezar de cero sin decirlo.
            Ok(m) => m.len() == 0,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                rescate::copia_sana(ruta).exists()
            }
            Err(e) => return Err(e.into()),
        };
        // Ni dañada: rehecha aquí perdería lo que esta versión no conoce.
        if !falta && Self::es_de_otra_posterior(ruta) {
            return Err(DePosterior.into());
        }
        let previa = rescate::copia_previa(ruta);
        if !falta && !esta_danada(ruta)? {
            if let Some(previa) = previa {
                rescate::sobra(previa);
            }
            return Ok((Self::abrir(ruta)?, Apertura::Sana));
        }
        al_rehacer();
        let rescate = rescate::rehacer(ruta, previa)?;
        Ok((Self::abrir(ruta)?, rescate.into()))
    }

    /// ¿La ha dejado una versión posterior a esta? Entonces no se abre.
    #[must_use]
    pub fn es_de_otra_posterior(ruta: &Path) -> bool {
        // Sin crearla si no está.
        let solo_leer = rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY;
        Connection::open_with_flags(ruta, solo_leer).is_ok_and(|db| es_posterior(&db))
    }

    fn conectar(ruta: Option<&Path>) -> Result<Self> {
        let destino = match ruta {
            Some(ruta) => Connection::open(ruta)?,
            None => Connection::open(":memory:")?,
        };
        if es_posterior(&destino) {
            return Err(DePosterior.into());
        }
        // Las de cada vuelta, que se hacen una vez por descarga, no se vuelven a compilar.
        destino.set_prepared_statement_cache_capacity(64);
        crear_esquema(&destino)?;
        let orden = ultimo_orden(&destino)?;
        let store = Self {
            orden: Arc::new(AtomicI64::new(orden)),
            quitadas: Arc::default(),
            mudanzas: tokio::sync::broadcast::Sender::new(MUDANZAS_SIN_LEER),
            aparecidos: tokio::sync::broadcast::Sender::new(MUDANZAS_SIN_LEER),
            db: Arc::new(Mutex::new(destino)),
            ruta: ruta.map(Path::to_path_buf),
        };
        if let Err(e) = store.limpiar_recibos() {
            // Se repite la próxima vez: no es motivo para quedarse sin lista.
            undaload_sistema::diario::anotar("credenciales", e);
        }
        Ok(store)
    }

    /// Qué daño tiene la base; nada si está sana.
    ///
    /// # Errors
    /// Si no se puede comprobar por algo que no es un daño.
    pub fn dano(&self) -> Result<Option<String>> {
        dano_en(&self.db())
    }

    /// Copia la base en `destino`, entera aunque se esté usando.
    ///
    /// # Errors
    /// Si no se puede copiar, o si solo está en memoria.
    pub fn copiar_en(&self, destino: &Path) -> Result<()> {
        let ruta = self.ruta.as_ref().ok_or("la base no está en el disco")?;
        // Con la conexión cogida nadie está escribiendo.
        let _db = self.db();
        std::fs::copy(ruta, destino)?;
        Ok(())
    }

    /// Guarda una vez al día una copia de la base sana. Es de donde sale lo que un daño deje ilegible.
    ///
    /// # Errors
    /// Si no se puede copiar; la copia anterior sigue en su sitio.
    pub fn copiar_si_toca(&self) -> Result<()> {
        let Some(ruta) = &self.ruta else {
            return Ok(());
        };
        let copia = rescate::copia_sana(ruta);
        let reciente = std::fs::metadata(&copia)
            .and_then(|m| m.modified())
            .is_ok_and(|m| m.elapsed().is_ok_and(|hace| hace < ENTRE_COPIAS));
        if reciente {
            return Ok(());
        }
        let _turno = rescate::COPIANDO
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let nueva = copia.with_extension("nueva");
        {
            // Con la conexión cogida nadie está escribiendo.
            let _db = self.db();
            std::fs::copy(ruta, &nueva)?;
        }
        let sana = std::fs::File::open(&nueva)
            .and_then(|f| {
                f.sync_all()
                    .and_then(|()| f.set_modified(SystemTime::now()))
            })
            .map_err(Into::into)
            .and_then(|()| esta_danada(&nueva));
        if !matches!(sana, Ok(false)) {
            let _ = std::fs::remove_file(&nueva);
            return sana.map(drop);
        }
        std::fs::rename(nueva, copia)?;
        Ok(())
    }

    /// Rehace la base, dañada con la app abierta. Nada si está en memoria.
    ///
    /// # Errors
    /// Si no se pudo; sigue en uso la de antes, sin tocar.
    pub fn recuperar_base(&self) -> Result<Option<Apertura>> {
        let Some(ruta) = &self.ruta else {
            return Ok(None);
        };
        let mut db = self.db();
        // Mientras tanto, una sin tablas: escribir en ella falla en vez de perderse.
        *db = Connection::open_in_memory()?;
        let hecho = rescate::rehacer(ruta, None);
        *db = Connection::open(ruta)?;
        let rescate = hecho?;
        crear_esquema(&db)?;
        // Los apuntes que vienen siguen yendo detrás de los guardados.
        self.orden.fetch_max(ultimo_orden(&db)?, Ordering::AcqRel);
        Ok(Some(rescate.into()))
    }

    /// Conexión; un hilo que entró en pánico no invalida SQLite, así que se recupera el candado.
    /// Para probar qué pasa cuando no se puede guardar: desde ahora falla `que` (por ejemplo,
    /// `"UPDATE ON downloads"`).
    #[cfg(test)]
    pub(crate) fn sin_dejar(&self, que: &str) {
        self.db()
            .execute_batch(&format!(
                "CREATE TRIGGER sin_dejar BEFORE {que} BEGIN SELECT RAISE(ABORT, 'no'); END"
            ))
            .expect("disparador");
    }

    /// Lo contrario de [`Self::sin_dejar`].
    #[cfg(test)]
    pub(crate) fn dejar(&self) {
        self.db()
            .execute_batch("DROP TRIGGER sin_dejar")
            .expect("quitar el disparador");
    }

    /// Para probar qué pasa cuando no se puede leer `tabla`.
    #[cfg(test)]
    pub(crate) fn sin_tabla(&self, tabla: &str) {
        self.db()
            .execute_batch(&format!("ALTER TABLE {tabla} RENAME TO {tabla}_fuera"))
            .expect("apartar");
    }

    fn db(&self) -> MutexGuard<'_, Connection> {
        self.db.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Registra (o re-registra) una descarga.
    pub fn alta(&self, descarga: &Descarga) -> Result<()> {
        registrar(&self.db(), descarga)
    }

    /// Registra un torrent con sus ajustes, su selección y sus contadores: todo o nada.
    ///
    /// # Errors
    /// Si no se puede guardar.
    pub fn alta_entera(&self, alta: &AltaEntera<'_>) -> Result<()> {
        self.escribir_alta(alta, None)
    }

    /// Como [`Self::alta_entera`], y con ella `apunte`: lo que hace falta para acabarla si la app se
    /// cierra antes de que llegue al motor. Repetirla cambia el suyo.
    ///
    /// # Errors
    /// Si no se puede guardar o el torrent tiene un cambio sin deshacer.
    pub(crate) fn alta_por_acabar(&self, alta: &AltaEntera<'_>, apunte: &str) -> Result<()> {
        self.escribir_alta(alta, Some(apunte))
    }

    fn escribir_alta(&self, alta: &AltaEntera<'_>, apunte: Option<&str>) -> Result<()> {
        let infohash = &alta.ficha.infohash;
        let a = alta.ajustes;
        let mut db = self.db();
        let cambios = db.transaction()?;
        registrar(&cambios, alta.ficha)?;
        if *a != AjustesTorrent::default() {
            let (regla, ratio, tiempo) = columnas_de(a.regla);
            cambios.execute(
                &format!(
                    "INSERT OR REPLACE INTO ajustes_torrent ({COLUMNAS_AJUSTES})
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)"
                ),
                params![
                    infohash,
                    regla,
                    ratio,
                    tiempo,
                    a.limites.bajada.map(|v| i64::from(v.get())),
                    a.limites.subida.map(|v| i64::from(v.get())),
                    serde_json::to_string(&a.publicos)?,
                    a.subido as i64,
                    a.nombre,
                    serde_json::to_string(&a.renombres)?,
                    a.en_orden.then_some("si"),
                    serde_json::to_string(&a.quitados)?,
                ],
            )?;
        }
        if let Some(elegidos) = alta.elegidos {
            cambios.execute(
                "INSERT OR REPLACE INTO selecciones (infohash, indices_json) VALUES (?1, ?2)",
                params![infohash, serde_json::to_string(elegidos)?],
            )?;
        }
        if let Some(en_disco) = alta.en_disco {
            cambios.execute(
                "INSERT OR REPLACE INTO trafico_cursores (clave, bajado, subido) VALUES (?1, ?2, 0)",
                params![format!("rqbit:{infohash}"), en_disco as i64],
            )?;
        }
        if let Some(apunte) = apunte {
            let hecho = cambios.execute(
                &format!(
                    "INSERT INTO cambios_a_medias (infohash, vuelta_json) VALUES (?1, ?2)
                     ON CONFLICT (infohash) DO UPDATE SET vuelta_json = excluded.vuelta_json
                     WHERE {ES_UN_ALTA}"
                ),
                params![infohash, apunte],
            )?;
            if hecho == 0 {
                return Err(CAMBIO_ANTERIOR.into());
            }
            if let Ok(AMedias::Ed2k { ed2k }) = serde_json::from_str(apunte) {
                cambios.execute(
                    "UPDATE downloads SET enlace = ?2 WHERE infohash = ?1",
                    params![infohash, ed2k],
                )?;
            }
        }
        cambios.commit()?;
        Ok(())
    }

    /// El enlace con el que se pidió una de eD2k, entero: lleva a veces de quién bajarla.
    ///
    /// # Errors
    /// Si no se puede leer.
    pub(crate) fn enlace_de_ed2k(&self, infohash: &str) -> Result<Option<String>> {
        Ok(self
            .db()
            .query_row(
                "SELECT enlace FROM downloads WHERE infohash = ?1",
                params![infohash],
                |f| f.get(0),
            )
            .optional()?
            .flatten())
    }

    /// Borra lo que escribió [`Self::alta_entera`]. Por dónde iba cada archivo se queda: no lo puso ella.
    ///
    /// # Errors
    /// Si no se puede; entonces sigue todo.
    pub fn deshacer_alta(&self, infohash: &str) -> Result<()> {
        let mut db = self.db();
        let cambios = db.transaction()?;
        for tabla in ["downloads", "ajustes_torrent", "selecciones"] {
            cambios.execute(
                &format!("DELETE FROM {tabla} WHERE infohash = ?1"),
                params![infohash],
            )?;
        }
        cambios.execute(
            "DELETE FROM trafico_cursores WHERE clave = 'rqbit:' || ?1",
            params![infohash],
        )?;
        cambios.execute(
            &format!("DELETE FROM cambios_a_medias WHERE infohash = ?1 AND {ES_UN_ALTA}"),
            params![infohash],
        )?;
        cambios.commit()?;
        Ok(())
    }

    /// Lee una descarga por infohash.
    pub fn obtener(&self, infohash: &str) -> Result<Option<Descarga>> {
        let db = self.db();
        let mut filas = db.prepare_cached(
            "SELECT infohash, nombre, motor, estado, progreso, tamano, ruta
             FROM downloads WHERE infohash = ?1",
        )?;
        let fila = filas
            .query_row(params![infohash], |fila| {
                Ok((
                    fila.get::<_, String>(0)?,
                    fila.get::<_, String>(1)?,
                    fila.get::<_, String>(2)?,
                    fila.get::<_, String>(3)?,
                    fila.get::<_, f64>(4)?,
                    fila.get::<_, Option<i64>>(5)?.map(|tamano| tamano as u64),
                    fila.get::<_, Option<String>>(6)?,
                ))
            })
            .ok();
        Ok(fila.map(
            |(infohash, nombre, motor, estado, progreso, tamano, ruta)| Descarga {
                infohash,
                nombre,
                motor: motor_de_str(&motor),
                estado: EstadoDescarga::de_id(&estado),
                progreso,
                tamano,
                ruta,
            },
        ))
    }

    /// Apunta si una descarga la paró la app por falta de sitio.
    pub(crate) fn espera_sitio(&self, infohash: &str, espera: bool) -> Result<()> {
        let orden = if espera {
            "INSERT OR IGNORE INTO sin_sitio (infohash) VALUES (?1)"
        } else {
            "DELETE FROM sin_sitio WHERE infohash = ?1"
        };
        self.db().execute(orden, params![infohash])?;
        Ok(())
    }

    /// Las que apuntó [`Self::espera_sitio`].
    pub(crate) fn los_que_esperan_sitio(&self) -> Result<HashSet<String>> {
        let db = self.db();
        let mut filas = db.prepare("SELECT infohash FROM sin_sitio")?;
        let leidas = filas.query_map([], |fila| fila.get(0))?;
        Ok(leidas.collect::<rusqlite::Result<_>>()?)
    }

    /// Los torrents terminados que esperan su turno para compartirse, en su orden.
    pub(crate) fn los_que_esperan_para_compartirse(&self) -> Result<Vec<String>> {
        let db = self.db();
        let mut filas = db.prepare("SELECT infohash FROM esperan_turno ORDER BY puesto")?;
        let leidas = filas.query_map([], |fila| fila.get(0))?;
        Ok(leidas.collect::<rusqlite::Result<_>>()?)
    }

    /// Guarda cuáles son, de una vez.
    pub(crate) fn guardar_los_que_esperan(&self, esperan: &[String]) -> Result<()> {
        let mut db = self.db();
        let cambio = db.transaction()?;
        cambio.execute("DELETE FROM esperan_turno", [])?;
        {
            let mut poner = cambio.prepare(
                "INSERT OR REPLACE INTO esperan_turno (infohash, puesto) VALUES (?1, ?2)",
            )?;
            for (puesto, id) in esperan.iter().enumerate() {
                poner.execute(params![id, puesto as i64])?;
            }
        }
        Ok(cambio.commit()?)
    }

    /// Cambia el estado de unas cuantas de una vez.
    pub(crate) fn anotar_estados(&self, ids: &[String], estado: EstadoDescarga) -> Result<()> {
        let mut db = self.db();
        let cambio = db.transaction()?;
        {
            let mut poner =
                cambio.prepare("UPDATE downloads SET estado = ?2 WHERE infohash = ?1")?;
            for id in ids {
                poner.execute(params![id, estado.id()])?;
            }
        }
        Ok(cambio.commit()?)
    }

    /// Las que esperaban turno, en su orden.
    pub(crate) fn turnos(&self) -> Result<Vec<String>> {
        let db = self.db();
        let mut filas = db.prepare("SELECT infohash FROM turnos ORDER BY puesto")?;
        let leidas = filas.query_map([], |fila| fila.get(0))?;
        Ok(leidas.collect::<rusqlite::Result<_>>()?)
    }

    /// Guarda el orden en que esperan, de una vez.
    pub(crate) fn guardar_turnos(&self, orden: &[String]) -> Result<()> {
        let mut db = self.db();
        let cambio = db.transaction()?;
        cambio.execute("DELETE FROM turnos", [])?;
        {
            let mut poner = cambio
                .prepare("INSERT OR REPLACE INTO turnos (infohash, puesto) VALUES (?1, ?2)")?;
            for (puesto, id) in orden.iter().enumerate() {
                poner.execute(params![id, puesto as i64])?;
            }
        }
        Ok(cambio.commit()?)
    }

    /// Cuenta cuántas descargas están en estado `descargando` sin cargar toda la tabla.
    pub fn contar_descargando(&self) -> Result<u32> {
        let n: i64 = self.db().query_row(
            "SELECT COUNT(*) FROM downloads WHERE estado = 'descargando'",
            [],
            |fila| fila.get(0),
        )?;
        Ok(n.max(0) as u32)
    }

    /// Todas las descargas registradas.
    pub fn listar(&self) -> Result<Vec<Descarga>> {
        let db = self.db();
        let mut filas = db.prepare(
            "SELECT infohash, nombre, motor, estado, progreso, tamano, ruta FROM downloads ORDER BY rowid",
        )?;
        let leidas = filas
            .query_map([], |fila| {
                Ok((
                    fila.get::<_, String>(0)?,
                    fila.get::<_, String>(1)?,
                    fila.get::<_, String>(2)?,
                    fila.get::<_, String>(3)?,
                    fila.get::<_, f64>(4)?,
                    fila.get::<_, Option<i64>>(5)?.map(|tamano| tamano as u64),
                    fila.get::<_, Option<String>>(6)?,
                ))
            })?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        Ok(leidas
            .into_iter()
            .map(
                |(infohash, nombre, motor, estado, progreso, tamano, ruta)| Descarga {
                    infohash,
                    nombre,
                    motor: motor_de_str(&motor),
                    estado: EstadoDescarga::de_id(&estado),
                    progreso,
                    tamano,
                    ruta,
                },
            )
            .collect())
    }

    /// Actualiza estado y progreso de una descarga.
    pub fn actualizar(&self, infohash: &str, estado: EstadoDescarga, progreso: f64) -> Result<()> {
        let db = self.db();
        db.execute(
            "UPDATE downloads SET estado = ?1, progreso = ?2 WHERE infohash = ?3",
            params![estado.id(), progreso, infohash],
        )?;
        if estado == EstadoDescarga::Completada {
            let _ = db.execute(COMPLETADA, params![infohash, ahora_unix()]);
        }
        Ok(())
    }

    /// Vuelca una instantánea de los motores sobre las descargas registradas: estado, progreso y,
    /// cuando el motor ya los conoce, nombre, tamaño y ruta. No registra descargas nuevas, y de la que sigue igual no
    /// escribe nada.
    pub fn sincronizar(&self, filas: &[Transferencia]) -> Result<()> {
        let mut db = self.db();
        let ahora = ahora_unix();
        let cambios = db.transaction()?;
        for fila in filas {
            // De la que se está comprobando no se sabe aún cómo va: vale lo de antes.
            cambios
                .prepare_cached(
                    "UPDATE downloads SET
                        estado = CASE WHEN ?7 THEN estado ELSE ?1 END,
                        progreso = CASE WHEN ?7 THEN progreso ELSE ?2 END,
                        nombre = CASE WHEN ?3 = '' THEN nombre ELSE ?3 END,
                        tamano = COALESCE(?4, tamano), ruta = COALESCE(?5, ruta)
                     WHERE infohash = ?6 AND (
                        NOT ?7 AND (estado IS NOT ?1 OR progreso IS NOT ?2)
                        OR ?3 <> '' AND nombre IS NOT ?3
                        OR ?4 IS NOT NULL AND tamano IS NOT ?4
                        OR ?5 IS NOT NULL AND ruta IS NOT ?5)",
                )?
                .execute(params![
                    fila.estado.id(),
                    fila.progreso,
                    fila.nombre,
                    fila.tamano.map(|tamano| tamano as i64),
                    fila.ruta.as_ref().map(|ruta| ruta.to_string_lossy()),
                    fila.infohash,
                    fila.comprobando,
                ])?;
            if fila.estado == EstadoDescarga::Completada {
                cambios
                    .prepare_cached(COMPLETADA)?
                    .execute(params![fila.infohash, ahora])?;
            }
        }
        cambios.commit()?;
        Ok(())
    }

    /// Suma bytes directamente a una cubeta horaria de la tabla `trafico`.
    #[cfg(test)]
    pub fn sumar_trafico(&self, hora_unix: i64, bajado: u64, subido: u64) -> Result<()> {
        let hora = estadisticas::inicio_hora(hora_unix);
        self.db().execute(
            SUMAR_TRAFICO,
            params![
                hora,
                bajado as i64,
                subido as i64,
                estadisticas::dia_de_aqui(hora_unix)
            ],
        )?;
        Ok(())
    }

    /// Acumula en `trafico` únicamente el incremento desde la última lectura de `clave`,
    /// evitando contar dos veces tras un reinicio o restablecimiento de contadores del motor.
    ///
    /// Si no se sabe lo subido, su cuenta se queda donde estaba: con un cero se sumaría otra vez entero.
    ///
    /// Devuelve `(delta_bajado, delta_subido)` sumado.
    pub fn registrar_trafico(
        &self,
        hora_unix: i64,
        clave: &str,
        bajado_actual: u64,
        subido_actual: Option<u64>,
    ) -> Result<(u64, u64)> {
        let mut db = self.db();
        let tx = db.transaction()?;
        let sumado = apuntar_trafico(&tx, hora_unix, clave, bajado_actual, subido_actual)?;
        tx.commit()?;
        Ok(sumado)
    }

    /// Lo mismo con muchas a la vez: su clave y lo que llevan bajado y subido. Se guardan todas o ninguna.
    ///
    /// # Errors
    /// Si no se puede guardar.
    pub(crate) fn registrar_traficos(
        &self,
        hora_unix: i64,
        muestras: impl IntoIterator<Item = (String, u64, Option<u64>)>,
    ) -> Result<()> {
        let mut db = self.db();
        let tx = db.transaction()?;
        for (clave, bajado, subido) in muestras {
            apuntar_trafico(&tx, hora_unix, &clave, bajado, subido)?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Serie de tráfico entre `desde` y `hasta` (inclusive, en segundos UNIX) agrupada por
    /// [`Paso`].
    pub fn estadisticas(&self, desde: i64, hasta: i64, paso: Paso) -> Result<Vec<Punto>> {
        if hasta < desde {
            return Ok(Vec::new());
        }
        let h_desde = estadisticas::inicio_hora(desde);
        let h_hasta = estadisticas::inicio_hora(hasta);
        let db = self.db();
        let mut stmt = db.prepare(
            "SELECT hora_unix, bajado, subido, dia FROM trafico
             WHERE hora_unix >= ?1 AND hora_unix <= ?2
             ORDER BY hora_unix ASC",
        )?;
        let filas = stmt
            .query_map(params![h_desde, h_hasta], |fila| {
                Ok((
                    fila.get::<_, i64>(0)?,
                    fila.get::<_, i64>(1)?.max(0) as u64,
                    fila.get::<_, i64>(2)?.max(0) as u64,
                    fila.get::<_, Option<i64>>(3)?,
                ))
            })?
            .collect::<std::result::Result<Vec<_>, _>>()?;

        let mut agrupado: HashMap<i64, (u64, u64)> = HashMap::new();
        for (hora, baj, sub, dia) in filas {
            // Sin día es de antes de apuntarlo, y contaba en hora universal: no se mueve de donde estaba.
            let cubeta = estadisticas::inicio_cubeta(hora, dia.unwrap_or(hora), paso);
            let entrada = agrupado.entry(cubeta).or_insert((0, 0));
            entrada.0 = entrada.0.saturating_add(baj);
            entrada.1 = entrada.1.saturating_add(sub);
        }
        let mut puntos: Vec<Punto> = agrupado
            .into_iter()
            .map(|(inicio, (bajado, subido))| Punto {
                inicio,
                bajado,
                subido,
            })
            .collect();
        puntos.sort_by_key(|p| p.inicio);
        Ok(puntos)
    }

    /// Totales históricos acumulados (bajada, subida, ratio, terminadas y racha de días).
    pub fn totales(&self) -> Result<Totales> {
        let db = self.db();
        let (bajado, subido): (i64, i64) = db.query_row(
            "SELECT COALESCE(SUM(bajado), 0), COALESCE(SUM(subido), 0) FROM trafico",
            [],
            |fila| Ok((fila.get(0)?, fila.get(1)?)),
        )?;
        let bajado_u = bajado.max(0) as u64;
        let subido_u = subido.max(0) as u64;
        let ratio = if bajado_u > 0 {
            subido_u as f64 / bajado_u as f64
        } else {
            0.0
        };
        let terminadas: i64 = db.query_row(
            "SELECT COUNT(*) FROM (
                SELECT infohash FROM completadas
                UNION
                SELECT infohash FROM downloads WHERE estado = 'completada'
            ) WHERE infohash NOT IN (SELECT infohash FROM compartidos_propios)",
            [],
            |fila| fila.get(0),
        )?;

        Ok(Totales {
            bajado: bajado_u,
            subido: subido_u,
            ratio,
            terminadas: terminadas.max(0) as u64,
        })
    }

    /// Registra (o re-registra) el veredicto de verificación de un archivo.
    pub fn alta_veredicto(&self, veredicto: &Veredicto) -> Result<()> {
        poner_veredicto(&self.db(), veredicto, None)
    }

    /// Qué vez es esta de la descarga `infohash`: cambia al quitarla o al saberse que su archivo es otro.
    #[must_use]
    pub fn vez(&self, infohash: &str) -> Vez {
        Vez(self.quitadas().get(infohash).copied().unwrap_or(0))
    }

    /// Deja sin efecto el análisis que esté en marcha. Con la conexión cogida, para que no se cuele nada.
    fn otra_vez(&self, infohash: &str) {
        *self.quitadas().entry(infohash.to_owned()).or_insert(0) += 1;
    }

    fn quitadas(&self) -> MutexGuard<'_, HashMap<String, u64>> {
        self.quitadas.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// La conexión, si la descarga no se ha quitado desde `vez`. Mientras se tenga cogida, no se quita.
    fn db_si_sigue(&self, infohash: &str, vez: Vez) -> Result<MutexGuard<'_, Connection>> {
        let db = self.db();
        if self.vez(infohash) == vez {
            Ok(db)
        } else {
            Err("se ha quitado de la lista mientras se analizaba".into())
        }
    }

    /// Apunta lo que dice un análisis en marcha de un archivo. `marca` es cómo era al mirarlo, para no
    /// repetirlo mientras siga igual.
    ///
    /// # Errors
    /// Si la descarga se ha quitado mientras tanto o no se puede guardar.
    pub(crate) fn apuntar_veredicto(
        &self,
        vez: Vez,
        veredicto: &Veredicto,
        marca: Option<&str>,
    ) -> Result<()> {
        poner_veredicto(
            &*self.db_si_sigue(&veredicto.infohash, vez)?,
            veredicto,
            marca,
        )
    }

    /// Cómo era cada archivo de una descarga cuando se miró.
    pub(crate) fn marcas(&self, infohash: &str) -> Result<HashMap<String, String>> {
        let db = self.db();
        let mut filas = db.prepare(
            "SELECT archivo, marca FROM veredictos WHERE infohash = ?1 AND marca IS NOT NULL",
        )?;
        Ok(filas
            .query_map(params![infohash], |fila| Ok((fila.get(0)?, fila.get(1)?)))?
            .collect::<std::result::Result<_, _>>()?)
    }

    /// Descargas en las que el análisis encontró malware.
    pub fn con_malware(&self) -> Result<HashSet<String>> {
        let db = self.db();
        let mut filas =
            db.prepare("SELECT DISTINCT infohash FROM veredictos WHERE veredicto = 'malware'")?;
        Ok(filas
            .query_map([], |fila| fila.get(0))?
            .collect::<std::result::Result<_, _>>()?)
    }

    /// Olvida un archivo que ya no está y no se llegó a apartar.
    pub(crate) fn olvidar_veredicto(&self, infohash: &str, archivo: &str) -> Result<()> {
        self.db().execute(
            "DELETE FROM veredictos WHERE infohash = ?1 AND archivo = ?2",
            params![infohash, archivo],
        )?;
        Ok(())
    }

    /// Las descargas en las que el análisis encontró algo malo.
    pub fn con_virus(&self) -> Result<HashSet<String>> {
        let db = self.db();
        let mut filas =
            db.prepare("SELECT DISTINCT infohash FROM veredictos WHERE veredicto = 'malware'")?;
        let hay = filas
            .query_map([], |fila| fila.get::<_, String>(0))?
            .collect::<std::result::Result<_, _>>()?;
        Ok(hay)
    }

    /// Veredictos de verificación de una descarga (más recientes primero).
    pub fn veredictos(&self, infohash: &str) -> Result<Vec<Veredicto>> {
        let db = self.db();
        let mut filas = db.prepare(
            "SELECT infohash, archivo, veredicto, escaner FROM veredictos
             WHERE infohash = ?1 ORDER BY creado_at DESC",
        )?;
        let leidos = filas
            .query_map(params![infohash], |fila| {
                Ok(Veredicto {
                    infohash: fila.get::<_, String>(0)?,
                    archivo: fila.get::<_, String>(1)?,
                    resultado: veredicto_de_str(&fila.get::<_, String>(2)?),
                    escaner: fila.get::<_, String>(3)?,
                })
            })?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        Ok(leidos)
    }

    /// Guarda qué archivos van primero y la selección anterior (`None` = todos).
    pub fn guardar_prioridad_archivo(
        &self,
        infohash: &str,
        indices: &[usize],
        seleccion_previa: Option<&[usize]>,
    ) -> Result<()> {
        let primero = *indices.first().ok_or("falta el archivo que va primero")?;
        let previa = seleccion_previa.map(serde_json::to_string).transpose()?;
        self.db().execute(
            "INSERT INTO prioridad_archivo (infohash, indice, seleccion_previa_json, indices_json)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(infohash) DO UPDATE SET
                indice = excluded.indice,
                seleccion_previa_json = excluded.seleccion_previa_json,
                indices_json = excluded.indices_json",
            params![
                infohash,
                primero as i64,
                previa,
                serde_json::to_string(indices)?
            ],
        )?;
        Ok(())
    }

    /// Lee los archivos que van primero en una descarga.
    pub fn prioridad_archivo(&self, infohash: &str) -> Result<Option<PrioridadDe>> {
        Ok(self
            .todas_prioridades_archivo()?
            .into_iter()
            .find(|(h, _, _)| h == infohash)
            .map(|(_, indices, previa)| (indices, previa)))
    }

    /// Lista todas las prioridades de archivo guardadas para restaurarlas tras un reinicio.
    pub fn todas_prioridades_archivo(&self) -> Result<Vec<PrioridadGuardada>> {
        let lista = |json: Option<String>| -> Option<Vec<usize>> {
            json.and_then(|j| serde_json::from_str(&j).ok())
        };
        let db = self.db();
        let mut stmt = db.prepare(
            "SELECT infohash, indice, seleccion_previa_json, indices_json FROM prioridad_archivo",
        )?;
        let filas = stmt
            .query_map([], |fila| {
                let indice: i64 = fila.get(1)?;
                Ok((
                    fila.get(0)?,
                    // Lo guardado antes de poder elegir varios solo trae uno.
                    lista(fila.get(3)?).unwrap_or_else(|| vec![indice.max(0) as usize]),
                    lista(fila.get(2)?),
                ))
            })?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        Ok(filas)
    }

    /// Elimina la prioridad de archivo guardada para `infohash`.
    pub fn quitar_prioridad_archivo(&self, infohash: &str) -> Result<()> {
        self.db().execute(
            "DELETE FROM prioridad_archivo WHERE infohash = ?1",
            params![infohash],
        )?;
        Ok(())
    }

    /// Los archivos que se dejan para cuando esté lo demás. Sin ninguno, se olvida.
    pub fn dejar_al_final(&self, infohash: &str, indices: &[usize]) -> Result<()> {
        if indices.is_empty() {
            self.db().execute(
                "DELETE FROM archivos_al_final WHERE infohash = ?1",
                params![infohash],
            )?;
        } else {
            self.db().execute(
                "INSERT OR REPLACE INTO archivos_al_final (infohash, indices_json) VALUES (?1, ?2)",
                params![infohash, serde_json::to_string(indices)?],
            )?;
        }
        Ok(())
    }

    /// De cada torrent que tenga alguno, los que se dejan para el final.
    pub fn todos_al_final(&self) -> Result<Vec<(String, Vec<usize>)>> {
        let db = self.db();
        let mut stmt = db.prepare("SELECT infohash, indices_json FROM archivos_al_final")?;
        let filas = stmt
            .query_map([], |fila| Ok((fila.get(0)?, fila.get::<_, String>(1)?)))?
            .collect::<std::result::Result<Vec<(String, String)>, _>>()?;
        let leida = |(id, j): (String, String)| Some((id, serde_json::from_str(&j).ok()?));
        Ok(filas.into_iter().filter_map(leida).collect())
    }

    /// Los de uno; vacía si no hay.
    pub fn al_final(&self, infohash: &str) -> Result<Vec<usize>> {
        let suyos = self.todos_al_final()?.into_iter();
        Ok(suyos
            .filter(|(id, _)| id == infohash)
            .flat_map(|(_, suyos)| suyos)
            .collect())
    }

    /// Marca un infohash como compartido propio del usuario (para no ponerle cuarentena ni
    /// quitarle permisos de ejecución a sus archivos originales) y guarda su carpeta/enlace eD2k
    /// si también se publicó allí.
    pub fn registrar_compartido_propio(
        &self,
        infohash: &str,
        carpeta_ed2k: Option<&Path>,
        enlace_ed2k: Option<&str>,
    ) -> Result<()> {
        self.db().execute(
            "INSERT INTO compartidos_propios (infohash, carpeta_ed2k, enlace_ed2k)
             VALUES (?1, ?2, ?3)
             ON CONFLICT(infohash) DO UPDATE SET
                carpeta_ed2k = excluded.carpeta_ed2k,
                enlace_ed2k = excluded.enlace_ed2k",
            params![
                infohash,
                carpeta_ed2k.map(|p| p.to_string_lossy().into_owned()),
                enlace_ed2k,
            ],
        )?;
        Ok(())
    }

    /// Indica si `infohash` es una compartición propia iniciada por la persona.
    pub fn es_compartido_propio(&self, infohash: &str) -> Result<bool> {
        let existe: Option<i64> = self
            .db()
            .prepare_cached("SELECT 1 FROM compartidos_propios WHERE infohash = ?1")?
            .query_row(params![infohash], |fila| fila.get(0))
            .optional()?;
        Ok(existe.is_some())
    }

    /// Todo lo que la persona comparte suyo.
    pub fn compartidos_propios(&self) -> Result<HashSet<String>> {
        let db = self.db();
        let mut filas = db.prepare("SELECT infohash FROM compartidos_propios")?;
        Ok(filas
            .query_map([], |fila| fila.get(0))?
            .collect::<std::result::Result<_, _>>()?)
    }

    /// Devuelve `(carpeta_ed2k, enlace_ed2k)` asociados a una compartición propia.
    pub fn compartido_propio(
        &self,
        infohash: &str,
    ) -> Result<Option<(Option<PathBuf>, Option<String>)>> {
        let fila: Option<(Option<String>, Option<String>)> = self
            .db()
            .query_row(
                "SELECT carpeta_ed2k, enlace_ed2k FROM compartidos_propios WHERE infohash = ?1",
                params![infohash],
                |fila| Ok((fila.get(0)?, fila.get(1)?)),
            )
            .ok();
        Ok(fila.map(|(carpeta, enlace)| {
            (
                carpeta.filter(|s| !s.is_empty()).map(PathBuf::from),
                enlace.filter(|s| !s.is_empty()),
            )
        }))
    }

    /// Olvida una compartición propia del store.
    pub fn quitar_compartido_propio(&self, infohash: &str) -> Result<()> {
        self.db().execute(
            "DELETE FROM compartidos_propios WHERE infohash = ?1",
            params![infohash],
        )?;
        Ok(())
    }

    /// Apunta el infohash v2 entero de un torrent. La clave de uno solo v2 es el suyo recortado, con la
    /// misma forma que un v1: esto dice cuál es cuál, y con qué torrent va el v2 de uno híbrido.
    pub fn guardar_v2(&self, infohash: &str, v2: &str) -> Result<()> {
        self.db().execute(
            "INSERT OR REPLACE INTO identidades_v2 (infohash, v2) VALUES (?1, ?2)",
            params![infohash, v2],
        )?;
        Ok(())
    }

    /// Infohash v2 entero de un torrent, si lo tiene.
    pub fn v2_de(&self, infohash: &str) -> Result<Option<String>> {
        self.identidad(
            "SELECT v2 FROM identidades_v2 WHERE infohash = ?1",
            infohash,
        )
    }

    /// Con qué infohash está guardado el torrent que tiene este v2.
    pub fn con_v2(&self, v2: &str) -> Result<Option<String>> {
        self.identidad("SELECT infohash FROM identidades_v2 WHERE v2 = ?1", v2)
    }

    fn identidad(&self, consulta: &str, valor: &str) -> Result<Option<String>> {
        match self.db().query_row(consulta, params![valor], |f| f.get(0)) {
            Ok(hallado) => Ok(Some(hallado)),
            Err(rusqlite::Error::QueryReturnedNoRows) => Ok(None),
            Err(error) => Err(error.into()),
        }
    }

    /// Semillas web de los torrents que se añadieron cuando el motor no las guardaba.
    pub fn webseeds(&self) -> Result<Vec<(String, Vec<String>)>> {
        let db = self.db();
        let mut consulta = db.prepare("SELECT infohash, urls_json FROM webseeds")?;
        let filas = consulta.query_map([], |fila| {
            Ok((fila.get::<_, String>(0)?, fila.get::<_, String>(1)?))
        })?;
        let mut semillas = Vec::new();
        for fila in filas {
            let (infohash, json) = fila?;
            if let Ok(urls) = serde_json::from_str(&json) {
                semillas.push((infohash, urls));
            }
        }
        Ok(semillas)
    }

    /// Marca explícitamente una descarga como completada en la tabla histórica `completadas`.
    pub fn marcar_completada(&self, infohash: &str) -> Result<()> {
        self.marcar_completadas([infohash])
    }

    /// Lo mismo con muchas a la vez.
    ///
    /// # Errors
    /// Si no se puede guardar.
    pub(crate) fn marcar_completadas<'a>(
        &self,
        cuales: impl IntoIterator<Item = &'a str>,
    ) -> Result<()> {
        let mut db = self.db();
        let cambios = db.transaction()?;
        let ahora = ahora_unix();
        for infohash in cuales {
            cambios
                .prepare_cached(COMPLETADA)?
                .execute(params![infohash, ahora])?;
        }
        cambios.commit()?;
        Ok(())
    }

    /// Cuándo terminó cada una de las que hay en la lista, en segundos Unix. Lo que la persona comparte suyo no se
    /// ha bajado: cuenta desde que se comparte.
    ///
    /// # Errors
    /// Si no se puede leer.
    pub fn cuando_terminaron(&self) -> Result<std::collections::HashMap<String, i64>> {
        let db = self.db();
        let mut filas = db.prepare(
            "SELECT d.infohash, COALESCE(NULLIF(c.fecha_unix, 0), s.desde_unix) AS cuando
             FROM downloads d
             LEFT JOIN completadas c ON c.infohash = d.infohash
             LEFT JOIN compartidas s ON s.infohash = d.infohash
             WHERE cuando IS NOT NULL",
        )?;
        let leidas = filas.query_map([], |f| Ok((f.get(0)?, f.get(1)?)))?;
        Ok(leidas.collect::<rusqlite::Result<_>>()?)
    }

    /// Desde cuándo se comparte esta descarga, en segundos Unix; la primera vez empieza a contar. No
    /// sirve la fecha del historial: ese sobrevive a quitarla y volverla a bajar.
    pub fn compartida_desde(&self, infohash: &str) -> Result<i64> {
        let db = self.db();
        db.execute(
            "INSERT OR IGNORE INTO compartidas (infohash, desde_unix) VALUES (?1, ?2)",
            params![infohash, ahora_unix()],
        )?;
        Ok(db.query_row(
            "SELECT desde_unix FROM compartidas WHERE infohash = ?1",
            params![infohash],
            |fila| fila.get(0),
        )?)
    }

    /// Recuerda los archivos elegidos de un torrent, para no perderlos si hay que rehacer la sesión. Con
    /// ellos ya no hay nada que vaya primero.
    ///
    /// # Errors
    /// Si no se puede guardar; entonces no cambia nada.
    pub fn elegir(&self, infohash: &str, indices: &[usize]) -> Result<()> {
        let mut db = self.db();
        let cambios = db.transaction()?;
        cambios.execute(
            "INSERT OR REPLACE INTO selecciones (infohash, indices_json) VALUES (?1, ?2)",
            params![infohash, serde_json::to_string(indices)?],
        )?;
        cambios.execute(
            "DELETE FROM prioridad_archivo WHERE infohash = ?1",
            params![infohash],
        )?;
        cambios.commit()?;
        Ok(())
    }

    /// Archivos elegidos de un torrent (`None` = todos).
    pub fn seleccion(&self, infohash: &str) -> Result<Option<Vec<usize>>> {
        Ok(self
            .db()
            .query_row(
                "SELECT indices_json FROM selecciones WHERE infohash = ?1",
                params![infohash],
                |fila| fila.get::<_, String>(0),
            )
            .ok()
            .and_then(|j| serde_json::from_str(&j).ok()))
    }

    /// Olvida una descarga, sus veredictos y el estado de su análisis.
    pub fn quitar(&self, infohash: &str) -> Result<()> {
        let mut db = self.db();
        let cambios = db.transaction()?;
        // Las versiones anteriores contaban como bajado lo que la persona compartía suyo.
        cambios.execute(
            "DELETE FROM completadas WHERE infohash = ?1
             AND infohash IN (SELECT infohash FROM compartidos_propios)",
            params![infohash],
        )?;
        // `compartidas`: si se vuelve a bajar, vuelve a contar.
        for tabla in [
            "downloads",
            "veredictos",
            "analisis",
            "resultados",
            "webseeds",
            "identidades_v2",
            "prioridad_archivo",
            "archivos_al_final",
            "compartidos_propios",
            "compartidas",
            "selecciones",
            "ajustes_torrent",
            "vistas",
            "cambios_a_medias",
            "enteras",
            "ed2k_en_disco",
            "sin_sitio",
            "esperan_turno",
            "recibos",
            "programas_pedidas",
            "programas_mirados",
        ] {
            cambios.execute(
                &format!("DELETE FROM {tabla} WHERE infohash = ?1"),
                params![infohash],
            )?;
        }
        cambios.execute(
            "DELETE FROM trafico_cursores WHERE substr(clave, -length(?1) - 1) = ':' || ?1",
            params![infohash],
        )?;
        recuerdos::soltar(&cambios, infohash)?;
        biblioteca::soltar(&cambios, infohash)?;
        cambios.commit()?;
        // Aún con la conexión cogida: lo que descubra el análisis que hubiera en marcha ya no se apunta.
        self.otra_vez(infohash);
        Ok(())
    }

    /// Lo cambiado en un torrent; sin fila, todo como viene.
    pub fn ajustes_torrent(&self, infohash: &str) -> Result<AjustesTorrent> {
        let db = self.db();
        let mut consulta = db.prepare(&format!(
            "SELECT {COLUMNAS_AJUSTES} FROM ajustes_torrent WHERE infohash = ?1"
        ))?;
        let mut filas = consulta.query_map(params![infohash], leer_ajustes)?;
        Ok(filas
            .next()
            .transpose()?
            .map(|(_, a)| a)
            .unwrap_or_default())
    }

    /// Lo cambiado en todos los torrents, por infohash.
    pub fn todos_ajustes(&self) -> Result<HashMap<String, AjustesTorrent>> {
        let db = self.db();
        let mut consulta =
            db.prepare(&format!("SELECT {COLUMNAS_AJUSTES} FROM ajustes_torrent"))?;
        Ok(consulta
            .query_map([], leer_ajustes)?
            .collect::<std::result::Result<_, _>>()?)
    }

    /// Guarda cuándo deja de compartirse.
    pub fn guardar_regla(&self, infohash: &str, regla: ReglaCompartir) -> Result<()> {
        let (nombre, ratio, tiempo) = columnas_de(regla);
        self.db().execute(
            "INSERT INTO ajustes_torrent (infohash, regla, ratio, tiempo) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(infohash) DO UPDATE SET
                regla = excluded.regla, ratio = excluded.ratio, tiempo = excluded.tiempo",
            params![infohash, nombre, ratio, tiempo],
        )?;
        Ok(())
    }

    /// Guarda los límites de velocidad propios.
    pub fn guardar_limites(&self, infohash: &str, limites: LimitesTorrent) -> Result<()> {
        self.db().execute(
            "INSERT INTO ajustes_torrent (infohash, bajada, subida) VALUES (?1, ?2, ?3)
             ON CONFLICT(infohash) DO UPDATE SET
                bajada = excluded.bajada, subida = excluded.subida",
            params![
                infohash,
                limites.bajada.map(|v| i64::from(v.get())),
                limites.subida.map(|v| i64::from(v.get()))
            ],
        )?;
        Ok(())
    }

    /// Guarda si sus piezas se piden de la primera a la última.
    pub fn guardar_en_orden(&self, infohash: &str, si: bool) -> Result<()> {
        self.db().execute(
            "INSERT INTO ajustes_torrent (infohash, en_orden) VALUES (?1, ?2)
             ON CONFLICT(infohash) DO UPDATE SET en_orden = excluded.en_orden",
            params![infohash, si.then_some("si")],
        )?;
        Ok(())
    }

    /// Los que piden sus piezas de la primera a la última.
    pub fn los_que_van_en_orden(&self) -> Result<HashSet<String>> {
        let db = self.db();
        let mut consulta =
            db.prepare("SELECT infohash FROM ajustes_torrent WHERE en_orden IS NOT NULL")?;
        Ok(consulta
            .query_map([], |f| f.get(0))?
            .collect::<std::result::Result<_, _>>()?)
    }

    /// Guarda los rastreadores que la persona le ha quitado.
    pub fn guardar_quitados(&self, infohash: &str, quitados: &[String]) -> Result<()> {
        self.db().execute(
            "INSERT INTO ajustes_torrent (infohash, quitados) VALUES (?1, ?2)
             ON CONFLICT(infohash) DO UPDATE SET quitados = excluded.quitados",
            params![infohash, serde_json::to_string(quitados)?],
        )?;
        Ok(())
    }

    /// Guarda los rastreadores públicos añadidos a un torrent.
    pub fn guardar_publicos(&self, infohash: &str, publicos: &[String]) -> Result<()> {
        self.db().execute(
            "INSERT INTO ajustes_torrent (infohash, publicos) VALUES (?1, ?2)
             ON CONFLICT(infohash) DO UPDATE SET publicos = excluded.publicos",
            params![infohash, serde_json::to_string(publicos)?],
        )?;
        Ok(())
    }

    /// Apunta qué torrents están enteros y cuáles están bajando algo. Solo escribe lo que cambia.
    pub(crate) fn apuntar_enteras(&self, si: &[&str], no: &[&str]) -> Result<()> {
        let mut db = self.db();
        let constan: HashSet<String> = {
            let mut filas = db.prepare("SELECT infohash FROM enteras")?;
            filas
                .query_map([], |fila| fila.get(0))?
                .collect::<std::result::Result<_, _>>()?
        };
        let cambios = db.transaction()?;
        for infohash in si.iter().filter(|i| !constan.contains(**i)) {
            cambios.execute(
                "INSERT OR IGNORE INTO enteras (infohash) VALUES (?1)",
                params![infohash],
            )?;
        }
        for infohash in no.iter().filter(|i| constan.contains(**i)) {
            cambios.execute("DELETE FROM enteras WHERE infohash = ?1", params![infohash])?;
        }
        cambios.commit()?;
        Ok(())
    }

    /// ¿Estuvo entero ese torrent, y nadie ha pedido desde entonces bajar algo más de él?
    pub(crate) fn estuvo_entera(&self, infohash: &str) -> Result<bool> {
        let hay: Option<i64> = self
            .db()
            .query_row(
                "SELECT 1 FROM enteras WHERE infohash = ?1",
                params![infohash],
                |fila| fila.get(0),
            )
            .optional()?;
        Ok(hay.is_some())
    }

    /// Apunta cómo está un torrent antes de cambiarlo de nombres o de carpeta.
    ///
    /// # Errors
    /// Si no se puede guardar o tiene otro cambio sin deshacer.
    pub fn empezar_cambio(&self, infohash: &str, vuelta: &str) -> Result<()> {
        let nuevos = self.db().execute(
            "INSERT OR IGNORE INTO cambios_a_medias (infohash, vuelta_json) VALUES (?1, ?2)",
            params![infohash, vuelta],
        )?;
        if nuevos == 0 {
            return Err(CAMBIO_ANTERIOR.into());
        }
        Ok(())
    }

    /// Pone otra cosa en el apunte de un cambio que sigue a medias. Si no se puede, vale el de antes.
    pub(crate) fn cambiar_apunte(&self, infohash: &str, vuelta: &str) -> Result<()> {
        self.db().execute(
            "UPDATE cambios_a_medias SET vuelta_json = ?2 WHERE infohash = ?1",
            params![infohash, vuelta],
        )?;
        Ok(())
    }

    /// Lo apuntado de un torrent que tiene algo a medias.
    pub(crate) fn a_medias(&self, infohash: &str) -> Result<Option<String>> {
        Ok(self
            .db()
            .query_row(
                "SELECT vuelta_json FROM cambios_a_medias WHERE infohash = ?1",
                params![infohash],
                |f| f.get(0),
            )
            .optional()?)
    }

    /// Guarda cómo queda y olvida cómo estaba, todo a la vez.
    ///
    /// # Errors
    /// Si no se puede; entonces no cambia nada.
    pub fn terminar_cambio(&self, infohash: &str, quedan: &Quedan) -> Result<()> {
        let mut db = self.db();
        let cambios = db.transaction()?;
        if let Some(renombres) = &quedan.renombres {
            cambios.execute(
                "INSERT INTO ajustes_torrent (infohash, renombres) VALUES (?1, ?2)
                 ON CONFLICT(infohash) DO UPDATE SET renombres = excluded.renombres",
                params![infohash, serde_json::to_string(renombres)?],
            )?;
        }
        if let Some(nombre) = &quedan.nombre {
            cambios.execute(
                "INSERT INTO ajustes_torrent (infohash, nombre) VALUES (?1, ?2)
                 ON CONFLICT(infohash) DO UPDATE SET nombre = excluded.nombre",
                params![infohash, nombre],
            )?;
        }
        let ruta = quedan.ruta.as_ref().map(|r| r.to_string_lossy());
        let se_mueve = cambios
            .query_row(
                "SELECT 1 FROM downloads WHERE infohash = ?1 AND ?2 IS NOT NULL AND ruta IS NOT ?2",
                params![infohash, ruta],
                |_| Ok(()),
            )
            .optional()?
            .is_some();
        cambios.execute(
            "UPDATE downloads SET nombre = COALESCE(?2, nombre), ruta = COALESCE(?3, ruta)
             WHERE infohash = ?1",
            params![infohash, quedan.nombre, ruta],
        )?;
        cambios.execute(
            "DELETE FROM cambios_a_medias WHERE infohash = ?1",
            params![infohash],
        )?;
        cambios.commit()?;
        if se_mueve {
            self.se_ha_movido(&db, infohash)?;
        }
        Ok(())
    }

    /// Un torrent está otra vez como antes de un cambio.
    pub fn olvidar_cambio(&self, infohash: &str) -> Result<()> {
        self.db().execute(
            "DELETE FROM cambios_a_medias WHERE infohash = ?1",
            params![infohash],
        )?;
        Ok(())
    }

    /// Un alta de eD2k ha llegado a aMule. Lo demás que tenga a medias, sigue.
    pub(crate) fn olvidar_alta_de_ed2k(&self, infohash: &str) -> Result<()> {
        self.db().execute(
            &format!("DELETE FROM cambios_a_medias WHERE infohash = ?1 AND {ES_UN_ALTA}"),
            params![infohash],
        )?;
        Ok(())
    }

    /// Los cambios que no llegaron al final: de qué torrent y cómo estaba.
    pub fn cambios_a_medias(&self) -> Result<Vec<(String, String)>> {
        let db = self.db();
        let mut consulta = db.prepare("SELECT infohash, vuelta_json FROM cambios_a_medias")?;
        Ok(consulta
            .query_map([], |f| Ok((f.get(0)?, f.get(1)?)))?
            .collect::<std::result::Result<_, _>>()?)
    }

    /// Guarda el nombre que la persona le ha puesto a un torrent.
    pub fn guardar_nombre(&self, infohash: &str, nombre: &str) -> Result<()> {
        crate::veto::admitir([nombre])?;
        self.db().execute(
            "INSERT INTO ajustes_torrent (infohash, nombre) VALUES (?1, ?2)
             ON CONFLICT(infohash) DO UPDATE SET nombre = excluded.nombre",
            params![infohash, nombre],
        )?;
        Ok(())
    }

    /// Guarda (o actualiza) el estado del análisis de malware de una descarga.
    pub fn guardar_analisis(&self, estado: &EstadoAnalisis) -> Result<()> {
        self.apuntar_analisis(self.vez(&estado.infohash), estado)
    }

    /// Como [`Self::guardar_analisis`], para uno en marcha.
    ///
    /// # Errors
    /// Si la descarga se ha quitado mientras tanto o no se puede guardar.
    pub(crate) fn apuntar_analisis(&self, vez: Vez, estado: &EstadoAnalisis) -> Result<()> {
        let ahora = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);
        let errores = serde_json::to_string(&estado.errores)?;
        self.db_si_sigue(&estado.infohash, vez)?.execute(
            "INSERT INTO analisis (infohash, terminado, esperados, mirados, errores, actualizado_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(infohash) DO UPDATE SET
                terminado = excluded.terminado,
                esperados = excluded.esperados,
                mirados = excluded.mirados,
                errores = excluded.errores,
                actualizado_at = excluded.actualizado_at",
            params![
                estado.infohash,
                i64::from(estado.terminado),
                estado.esperados as i64,
                estado.mirados as i64,
                errores,
                ahora,
            ],
        )?;
        Ok(())
    }

    /// Por dónde se dejó un archivo de una descarga, si se ha visto.
    pub fn vista(&self, infohash: &str, indice: usize) -> Result<Option<Vista>> {
        let db = self.db();
        let mut consulta =
            db.prepare("SELECT segundo, retraso FROM vistas WHERE infohash = ?1 AND indice = ?2")?;
        let mut filas = consulta.query_map(params![infohash, indice as i64], |fila| {
            Ok(Vista {
                segundo: fila.get(0)?,
                retraso: fila.get(1)?,
            })
        })?;
        Ok(filas.next().transpose()?)
    }

    /// El último archivo que se vio de una descarga y por dónde se dejó.
    pub fn ultima_vista(&self, infohash: &str) -> Result<Option<(usize, Vista)>> {
        let db = self.db();
        let mut consulta = db.prepare(
            "SELECT indice, segundo, retraso FROM vistas WHERE infohash = ?1
             ORDER BY orden DESC LIMIT 1",
        )?;
        let mut filas = consulta.query_map(params![infohash], |fila| {
            Ok((
                fila.get::<_, i64>(0)? as usize,
                Vista {
                    segundo: fila.get(1)?,
                    retraso: fila.get(2)?,
                },
            ))
        })?;
        Ok(filas.next().transpose()?)
    }

    /// Orden para el siguiente apunte de [`Self::guardar_vista`]. No sale del reloj: si se atrasa, lo
    /// de ahora parecería anterior a lo guardado y se perdería.
    #[must_use]
    pub fn siguiente_orden(&self) -> i64 {
        self.orden.fetch_add(1, Ordering::AcqRel) + 1
    }

    /// Apunta por dónde va un archivo. `orden` crece con cada apunte: si dos llegan cruzados, manda
    /// el último que se hizo.
    pub fn guardar_vista(
        &self,
        infohash: &str,
        indice: usize,
        vista: Vista,
        orden: i64,
    ) -> Result<()> {
        self.db().execute(
            "INSERT INTO vistas (infohash, indice, segundo, retraso, orden)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(infohash, indice) DO UPDATE SET
                segundo = excluded.segundo,
                retraso = excluded.retraso,
                orden = excluded.orden
             WHERE excluded.orden >= vistas.orden",
            params![infohash, indice as i64, vista.segundo, vista.retraso, orden],
        )?;
        Ok(())
    }

    /// Por dónde iba cada archivo visto, de lo más antiguo a lo más reciente.
    pub fn vistas_todas(&self) -> Result<Vec<(String, usize, Vista)>> {
        let db = self.db();
        let mut consulta = db.prepare(
            "SELECT infohash, indice, segundo, retraso FROM vistas ORDER BY orden, rowid",
        )?;
        Ok(consulta
            .query_map([], |fila| {
                let indice: i64 = fila.get(1)?;
                Ok((
                    fila.get(0)?,
                    usize::try_from(indice).unwrap_or_default(),
                    Vista {
                        segundo: fila.get(2)?,
                        retraso: fila.get(3)?,
                    },
                ))
            })?
            .collect::<std::result::Result<_, _>>()?)
    }

    /// Apunta, todas o ninguna, las posiciones de archivos que aquí no tienen; las que ya hay se
    /// quedan como están. Devuelve cuántas se han apuntado.
    pub fn poner_vistas_que_faltan(&self, vistas: &[(String, usize, Vista)]) -> Result<usize> {
        let mut db = self.db();
        let cambios = db.transaction()?;
        let mut puestas = 0;
        for (infohash, indice, vista) in vistas {
            let orden = self.siguiente_orden();
            puestas += cambios.execute(
                "INSERT OR IGNORE INTO vistas (infohash, indice, segundo, retraso, orden)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                params![
                    infohash,
                    *indice as i64,
                    vista.segundo,
                    vista.retraso,
                    orden
                ],
            )?;
        }
        cambios.commit()?;
        Ok(puestas)
    }

    /// Olvida lo que se sabía del análisis de una descarga, para volver a mirarla entera. Lo que se apartó
    /// por malware consta siempre: ya no está para volver a mirarlo.
    pub fn olvidar_analisis(&self, infohash: &str) -> Result<()> {
        let siguen: Vec<String> = match self.analisis(infohash)? {
            Some(analisis) => self
                .veredictos(infohash)?
                .into_iter()
                .filter(|v| analisis.no_se_aislo(&v.archivo).is_some())
                .map(|v| v.archivo)
                .collect(),
            None => Vec::new(),
        };
        let mut db = self.db();
        let cambios = db.transaction()?;
        cambios.execute(
            "DELETE FROM veredictos WHERE infohash = ?1 AND veredicto <> 'malware'",
            params![infohash],
        )?;
        for archivo in siguen {
            cambios.execute(
                "DELETE FROM veredictos WHERE infohash = ?1 AND archivo = ?2",
                params![infohash, archivo],
            )?;
        }
        for tabla in ["analisis", "resultados"] {
            cambios.execute(
                &format!("DELETE FROM {tabla} WHERE infohash = ?1"),
                params![infohash],
            )?;
        }
        cambios.commit()?;
        Ok(())
    }

    /// Apunta el recibo de una descarga, o lo sustituye.
    ///
    /// # Errors
    /// Si no se puede guardar.
    pub fn guardar_recibo(&self, infohash: &str, recibo: &Recibo) -> Result<()> {
        let mut datos = serde_json::to_value(recibo)?;
        crate::credenciales::limpiar(&mut datos);
        self.db().execute(
            "INSERT OR REPLACE INTO recibos (infohash, datos) VALUES (?1, ?2)",
            params![infohash, datos.to_string()],
        )?;
        Ok(())
    }

    /// Quita de los recibos las contraseñas que otra versión dejó en sus direcciones, también del texto que va al
    /// lado de lo bajado.
    fn limpiar_recibos(&self) -> Result<()> {
        let sospechosos: Vec<(String, String)> = {
            let db = self.db();
            let mut filas =
                db.prepare("SELECT infohash, datos FROM recibos WHERE datos LIKE '%://%@%'")?;
            let leidos = filas.query_map([], |f| Ok((f.get(0)?, f.get(1)?)))?;
            leidos.collect::<std::result::Result<_, _>>()?
        };
        for (id, datos) in sospechosos {
            let Ok(mut v) = serde_json::from_str::<serde_json::Value>(&datos) else {
                continue;
            };
            if !crate::credenciales::limpiar(&mut v) {
                continue;
            }
            self.db().execute(
                "UPDATE recibos SET datos = ?2 WHERE infohash = ?1",
                params![id, v.to_string()],
            )?;
            let escrito = v["escrito"].as_str().map(Path::new);
            if let Some(ruta) = escrito
                && let Ok(texto) = std::fs::read_to_string(ruta)
                && crate::credenciales::lleva(&texto)
            {
                let limpio = crate::credenciales::sin_credenciales(&texto);
                crate::guardado::guardar(ruta, limpio.as_bytes())?;
            }
        }
        Ok(())
    }

    /// El recibo de una descarga, si lo tiene.
    ///
    /// # Errors
    /// Si no se puede leer.
    pub fn recibo(&self, infohash: &str) -> Result<Option<Recibo>> {
        let db = self.db();
        let mut filas = db.prepare("SELECT datos FROM recibos WHERE infohash = ?1")?;
        let mut leidas = filas.query_map(params![infohash], |f| f.get::<_, String>(0))?;
        Ok(leidas
            .next()
            .transpose()?
            .and_then(|datos| serde_json::from_str(&datos).ok()))
    }

    /// Cómo se llamaba cada descarga en la tarjeta de la que salió.
    ///
    /// # Errors
    /// Si no se puede leer.
    pub fn nombres_de_tarjeta(&self) -> Result<HashMap<String, String>> {
        #[derive(serde::Deserialize)]
        struct Suyo {
            tarjeta: Option<String>,
        }
        let db = self.db();
        let mut filas = db.prepare("SELECT infohash, datos FROM recibos")?;
        let leidas =
            filas.query_map([], |f| Ok((f.get::<_, String>(0)?, f.get::<_, String>(1)?)))?;
        let mut nombres = HashMap::new();
        for fila in leidas {
            let (id, datos) = fila?;
            let suyo = serde_json::from_str::<Suyo>(&datos).ok();
            if let Some(tarjeta) = suyo.and_then(|s| s.tarjeta) {
                nombres.insert(id, tarjeta);
            }
        }
        Ok(nombres)
    }

    /// La descarga cuyo recibo cuenta `pieza` entre sus archivos.
    ///
    /// # Errors
    /// Si no se puede leer.
    pub fn recibo_con_pieza(&self, pieza: &str) -> Result<Option<String>> {
        let db = self.db();
        let mut filas = db.prepare("SELECT infohash, datos FROM recibos")?;
        let leidas =
            filas.query_map([], |f| Ok((f.get::<_, String>(0)?, f.get::<_, String>(1)?)))?;
        for fila in leidas {
            let (id, datos) = fila?;
            let suya = serde_json::from_str::<Recibo>(&datos)
                .is_ok_and(|r| r.piezas.iter().any(|p| p.id == pieza));
            if suya {
                return Ok(Some(id));
            }
        }
        Ok(None)
    }

    /// El archivo es el mismo, en otro sitio: lo que se sabe de él sigue valiendo.
    pub(crate) fn cambiar_ruta(&self, infohash: &str, ruta: &Path) -> Result<()> {
        let db = self.db();
        let cambia = db.execute(
            "UPDATE downloads SET ruta = ?1 WHERE infohash = ?2 AND ruta IS NOT ?1",
            params![ruta.to_string_lossy(), infohash],
        )? > 0;
        if cambia {
            self.se_ha_movido(&db, infohash)?;
        }
        Ok(())
    }

    /// Si aún no se había acabado de mirar, lo que esté leyendo ahora un análisis ya no está ahí: no se
    /// apunta, y hay que mirarlo en su sitio nuevo.
    fn se_ha_movido(&self, db: &Connection, infohash: &str) -> Result<()> {
        let terminado: Option<bool> = db
            .query_row(
                "SELECT terminado FROM analisis WHERE infohash = ?1",
                params![infohash],
                |f| f.get(0),
            )
            .optional()?;
        if terminado != Some(true) {
            self.otra_vez(infohash);
        }
        Ok(())
    }

    /// La carpeta de descargas pasa a ser `nueva`: las de `bajando` acabarán en `alli`, y queda apuntada
    /// hasta que lo digan también los ajustes de la app. Todo o nada.
    ///
    /// # Errors
    /// Si no se puede guardar; entonces no cambia nada.
    pub(crate) fn cambiar_carpeta(
        &self,
        nueva: &Path,
        bajando: &[String],
        alli: &Path,
    ) -> Result<()> {
        let apunte = serde_json::to_string(&AMedias::Carpeta {
            carpeta_nueva: nueva.to_path_buf(),
        })?;
        let mut db = self.db();
        let cambios = db.transaction()?;
        for infohash in bajando {
            cambios.execute(
                "UPDATE downloads SET ruta = ?1 WHERE infohash = ?2",
                params![alli.to_string_lossy(), infohash],
            )?;
        }
        cambios.execute(
            "INSERT OR REPLACE INTO cambios_a_medias (infohash, vuelta_json) VALUES (?1, ?2)",
            params![DE_LA_CARPETA, apunte],
        )?;
        cambios.commit()?;
        Ok(())
    }

    /// La carpeta de descargas que se eligió y aún no consta en los ajustes: la app se cerró antes de
    /// guardarlos, o no se pudo.
    ///
    /// # Errors
    /// Si no se puede leer.
    pub fn carpeta_por_asentar(&self) -> Result<Option<PathBuf>> {
        let apunte = self.a_medias(DE_LA_CARPETA)?;
        Ok(apunte.and_then(|a| match serde_json::from_str(&a) {
            Ok(AMedias::Carpeta { carpeta_nueva }) => Some(carpeta_nueva),
            _ => None,
        }))
    }

    /// Ya consta en los ajustes.
    ///
    /// # Errors
    /// Si no se puede borrar el apunte; se repetirá al abrir otra vez, sin cambiar nada.
    pub fn carpeta_asentada(&self) -> Result<()> {
        self.olvidar_cambio(DE_LA_CARPETA)
    }

    /// Dónde se vio por última vez el archivo de una de eD2k y, si se comprobó, su tamaño y su fecha.
    pub(crate) fn pista(&self, infohash: &str) -> Result<Option<Pista>> {
        let db = self.db();
        let mut filas =
            db.prepare("SELECT ruta, tamano, fecha FROM ed2k_en_disco WHERE infohash = ?1")?;
        let mut leidas = filas.query_map(params![infohash], |f| {
            let sello = f.get::<_, Option<i64>>(1)?.zip(f.get(2)?);
            Ok((
                PathBuf::from(f.get::<_, String>(0)?),
                sello.map(|(t, fecha)| (t as u64, fecha)),
            ))
        })?;
        Ok(leidas.next().transpose()?)
    }

    /// La huella dice que el archivo de esa descarga es `ruta`.
    pub(crate) fn comprobado(&self, infohash: &str, ruta: &Path, sello: Sello) -> Result<()> {
        self.db().execute(
            "INSERT OR REPLACE INTO ed2k_en_disco (infohash, ruta, tamano, fecha)
             VALUES (?1, ?2, ?3, ?4)",
            params![infohash, ruta.to_string_lossy(), sello.0 as i64, sello.1],
        )?;
        Ok(())
    }

    /// Lo que hay en `ruta` puede no ser lo suyo: deja de constar y queda como pista.
    pub(crate) fn poner_en_duda(&self, infohash: &str, ruta: &Path) -> Result<()> {
        let mut db = self.db();
        // Lo que esté mirando un análisis en marcha ya no es lo suyo.
        self.otra_vez(infohash);
        let cambios = db.transaction()?;
        cambios.execute(
            "INSERT INTO ed2k_en_disco (infohash, ruta) VALUES (?1, ?2)
             ON CONFLICT(infohash) DO UPDATE
             SET ruta = excluded.ruta, tamano = NULL, fecha = NULL WHERE ruta <> excluded.ruta",
            params![infohash, ruta.to_string_lossy()],
        )?;
        cambios.execute(
            "UPDATE downloads SET ruta = NULL WHERE infohash = ?1",
            params![infohash],
        )?;
        cambios.commit()?;
        Ok(())
    }

    /// Apunta qué archivo es una descarga, o que no se sabe, y olvida lo que se analizó en su lugar.
    pub(crate) fn situar(&self, infohash: &str, ruta: Option<&Path>) -> Result<()> {
        let mut db = self.db();
        self.otra_vez(infohash);
        let cambios = db.transaction()?;
        cambios.execute(
            "UPDATE downloads SET ruta = ?1 WHERE infohash = ?2",
            params![ruta.map(|r| r.to_string_lossy()), infohash],
        )?;
        for tabla in ["veredictos", "analisis", "resultados"] {
            cambios.execute(
                &format!("DELETE FROM {tabla} WHERE infohash = ?1"),
                params![infohash],
            )?;
        }
        cambios.commit()?;
        Ok(())
    }

    /// Guarda el resultado de un análisis para decirlo al volver a abrir, o lo olvida.
    ///
    /// # Errors
    /// Si la descarga se ha quitado mientras tanto o no se puede guardar.
    pub(crate) fn guardar_resultado(
        &self,
        vez: Vez,
        infohash: &str,
        resumen: Option<&str>,
    ) -> Result<()> {
        let db = self.db_si_sigue(infohash, vez)?;
        match resumen {
            Some(resumen) => db.execute(
                "INSERT OR REPLACE INTO resultados (infohash, resumen_json) VALUES (?1, ?2)",
                params![infohash, resumen],
            )?,
            None => db.execute(
                "DELETE FROM resultados WHERE infohash = ?1",
                params![infohash],
            )?,
        };
        Ok(())
    }

    /// Lo que guardó [`Self::guardar_resultado`].
    pub(crate) fn resultado(&self, infohash: &str) -> Result<Option<String>> {
        let db = self.db();
        let mut filas = db.prepare("SELECT resumen_json FROM resultados WHERE infohash = ?1")?;
        let mut leidas = filas.query_map(params![infohash], |fila| fila.get(0))?;
        Ok(leidas.next().transpose()?)
    }

    /// Apunta un archivo que se ha apartado y de dónde salió. Sobrevive a quitar su descarga.
    pub(crate) fn apuntar_apartado(&self, a: &NuevoApartado<'_>) -> Result<()> {
        let mut db = self.db();
        let cambios = db.transaction()?;
        // En un sitio solo hay uno: el de antes ya no está.
        cambios.execute(
            "DELETE FROM cuarentena WHERE sitio = ?1",
            params![a.sitio.to_string_lossy()],
        )?;
        cambios.execute(
            "INSERT INTO cuarentena
                (infohash, titulo, archivo, origen, sitio, motivo, sha256, fecha)
             VALUES (?1, COALESCE((SELECT nombre FROM downloads WHERE infohash = ?1), ?2),
                ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                a.infohash,
                a.archivo,
                a.origen.to_string_lossy(),
                a.sitio.to_string_lossy(),
                a.motivo,
                a.sha256,
                a.fecha,
            ],
        )?;
        cambios.commit()?;
        Ok(())
    }

    /// Lo que se ha ido apartando, lo último primero.
    pub(crate) fn apartados(&self) -> Result<Vec<FichaApartado>> {
        let db = self.db();
        let mut filas = db.prepare(
            "SELECT id, infohash, titulo, archivo, origen, sitio, motivo, sha256, fecha
             FROM cuarentena WHERE sitio <> '' ORDER BY fecha DESC, id DESC",
        )?;
        let texto = |fila: &rusqlite::Row<'_>, i| fila.get::<_, String>(i);
        Ok(filas
            .query_map([], |fila| {
                Ok(FichaApartado {
                    id: fila.get(0)?,
                    infohash: texto(fila, 1)?,
                    titulo: texto(fila, 2)?,
                    archivo: texto(fila, 3)?,
                    origen: texto(fila, 4)?.into(),
                    sitio: texto(fila, 5)?.into(),
                    motivo: texto(fila, 6)?,
                    sha256: texto(fila, 7)?,
                    fecha: fila.get(8)?,
                })
            })?
            .collect::<std::result::Result<_, _>>()?)
    }

    /// Un apartado se ha tirado. Mientras su descarga conste con malware se recuerda que era suyo: si no,
    /// se le daría otro que se llame igual.
    pub(crate) fn apartado_tirado(&self, id: i64) -> Result<()> {
        let mut db = self.db();
        let cambios = db.transaction()?;
        cambios.execute(
            "UPDATE cuarentena SET sitio = '' WHERE id = ?1",
            params![id],
        )?;
        cambios.execute(
            "DELETE FROM cuarentena WHERE sitio = '' AND NOT EXISTS (
                SELECT 1 FROM veredictos v WHERE v.infohash = cuarentena.infohash
                AND v.archivo = cuarentena.archivo AND v.veredicto = 'malware')",
            [],
        )?;
        cambios.commit()?;
        Ok(())
    }

    /// Olvida la ficha de un apartado, como si la hubiera dejado una versión que no las tenía.
    #[cfg(test)]
    pub(crate) fn olvidar_apartado(&self, id: i64) -> Result<()> {
        self.db()
            .execute("DELETE FROM cuarentena WHERE id = ?1", params![id])?;
        Ok(())
    }

    /// La persona recupera un archivo: no se volverá a apartar uno igual. Con `ficha`, apunta además a
    /// dónde vuelve, por si la app se cierra a mitad. Devuelve si no constaba ya.
    pub(crate) fn admitir(
        &self,
        sha256: &str,
        ficha: Option<i64>,
        carpeta: &Path,
        nombre: &str,
    ) -> Result<bool> {
        let mut db = self.db();
        let cambios = db.transaction()?;
        let nuevo = cambios.execute(
            "INSERT OR IGNORE INTO recuperados (sha256) VALUES (?1)",
            params![sha256],
        )? > 0;
        if let Some(ficha) = ficha {
            let apunte = serde_json::to_string(&AMedias::Vuelve(Vuelve {
                vuelve_a: carpeta.to_path_buf(),
                con_nombre: nombre.to_owned(),
                recien_admitido: nuevo,
            }))?;
            cambios.execute(
                "INSERT OR REPLACE INTO cambios_a_medias (infohash, vuelta_json) VALUES (?1, ?2)",
                params![de_un_apartado(ficha), apunte],
            )?;
        }
        cambios.commit()?;
        Ok(nuevo)
    }

    /// A dónde estaba volviendo un apartado, si la app se cerró a mitad.
    pub(crate) fn volviendo(&self, ficha: i64) -> Result<Option<Vuelve>> {
        let apunte = self.a_medias(&de_un_apartado(ficha))?;
        Ok(apunte.and_then(|a| match serde_json::from_str(&a) {
            Ok(AMedias::Vuelve(vuelve)) => Some(vuelve),
            _ => None,
        }))
    }

    /// Lo contrario de [`Self::admitir`]: el archivo sigue apartado. `nuevo` es lo que dijo ella.
    pub(crate) fn no_vuelve(&self, sha256: &str, ficha: Option<i64>, nuevo: bool) -> Result<()> {
        let mut db = self.db();
        let cambios = db.transaction()?;
        if nuevo {
            cambios.execute("DELETE FROM recuperados WHERE sha256 = ?1", params![sha256])?;
        }
        if let Some(ficha) = ficha {
            cambios.execute(
                "DELETE FROM cambios_a_medias WHERE infohash = ?1",
                params![de_un_apartado(ficha)],
            )?;
        }
        cambios.commit()?;
        Ok(())
    }

    /// Un apartado ha vuelto: se olvida su ficha, y su descarga ya no consta con malware por él. Su
    /// análisis se repite. Todo o nada.
    pub(crate) fn recuperado(&self, ficha: i64, infohash: &str, archivo: &str) -> Result<()> {
        let mut db = self.db();
        let cambios = db.transaction()?;
        cambios.execute("DELETE FROM cuarentena WHERE id = ?1", params![ficha])?;
        cambios.execute(
            "DELETE FROM cambios_a_medias WHERE infohash = ?1",
            params![de_un_apartado(ficha)],
        )?;
        cambios.execute(
            "DELETE FROM veredictos WHERE infohash = ?1 AND archivo = ?2",
            params![infohash, archivo],
        )?;
        for tabla in ["analisis", "resultados"] {
            cambios.execute(
                &format!("DELETE FROM {tabla} WHERE infohash = ?1"),
                params![infohash],
            )?;
        }
        cambios.commit()?;
        Ok(())
    }

    /// Lo que consta con malware sin que se apuntara al apartarlo: de qué descarga, su nombre dentro de
    /// ella y dónde se guarda.
    pub(crate) fn malware_sin_apuntar(&self) -> Result<Vec<(String, String, PathBuf)>> {
        let db = self.db();
        let mut filas = db.prepare(
            "SELECT v.infohash, v.archivo, d.ruta
             FROM veredictos v JOIN downloads d ON d.infohash = v.infohash
             WHERE v.veredicto = 'malware' AND d.ruta IS NOT NULL AND NOT EXISTS (
                SELECT 1 FROM cuarentena c
                WHERE c.infohash = v.infohash AND c.archivo = v.archivo)",
        )?;
        Ok(filas
            .query_map([], |fila| {
                let ruta: String = fila.get(2)?;
                Ok((fila.get(0)?, fila.get(1)?, ruta.into()))
            })?
            .collect::<std::result::Result<_, _>>()?)
    }

    /// Hace que lo dado por limpio de una descarga se mire otra vez por detrás. Dice si había algo.
    pub fn volver_a_repasar(&self, infohash: &str) -> Result<bool> {
        let tocados = self.db().execute(
            "UPDATE veredictos SET escaner = '' WHERE infohash = ?1 AND veredicto = 'limpio'",
            params![infohash],
        )?;
        Ok(tocados > 0)
    }

    /// Las que se miraron con una lista de virus de más de un día, si la que hay llegó después.
    pub fn con_lista_vieja(&self, llegada: u64) -> Result<HashSet<String>> {
        let db = self.db();
        let mut filas = db.prepare(
            "SELECT infohash FROM resultados WHERE json_valid(resumen_json)
             AND json_extract(resumen_json, '$.mirado') - json_extract(resumen_json, '$.firmas') >= ?1
             AND json_extract(resumen_json, '$.firmas') < ?2",
        )?;
        let edad = crate::firmas::EDAD_MAX_FIRMAS.cast_signed();
        let llegada = i64::try_from(llegada).unwrap_or(i64::MAX);
        let leidas = filas
            .query_map(params![edad, llegada], |fila| fila.get(0))?
            .collect::<std::result::Result<_, _>>()?;
        Ok(leidas)
    }

    /// Apunta un torrent que hay que quitar de la sesión en cuanto se pueda abrir.
    pub(crate) fn quitar_al_abrir(&self, infohash: &str) -> Result<()> {
        self.db().execute(
            "INSERT OR IGNORE INTO por_quitar (infohash) VALUES (?1)",
            params![infohash],
        )?;
        Ok(())
    }

    pub(crate) fn por_quitar(&self) -> Result<Vec<String>> {
        let db = self.db();
        let mut filas = db.prepare("SELECT infohash FROM por_quitar")?;
        Ok(filas
            .query_map([], |fila| fila.get(0))?
            .collect::<std::result::Result<_, _>>()?)
    }

    pub(crate) fn ya_quitada(&self, infohash: &str) -> Result<()> {
        self.db().execute(
            "DELETE FROM por_quitar WHERE infohash = ?1",
            params![infohash],
        )?;
        Ok(())
    }

    /// ¿Decidió la persona quedarse con este archivo aunque parezca malware?
    pub(crate) fn se_recupero(&self, sha256: &str) -> Result<bool> {
        let hay: Option<i64> = self
            .db()
            .query_row(
                "SELECT 1 FROM recuperados WHERE sha256 = ?1",
                params![sha256],
                |fila| fila.get(0),
            )
            .optional()?;
        Ok(hay.is_some())
    }

    /// Descargas que se dieron por limpias sin mirarlas enteras y siguen sin repasar.
    pub fn por_repasar(&self) -> Result<HashSet<String>> {
        let db = self.db();
        let mut filas = db.prepare(
            "SELECT DISTINCT infohash FROM veredictos WHERE veredicto = 'limpio' AND escaner = ''",
        )?;
        let leidas = filas
            .query_map([], |fila| fila.get(0))?
            .collect::<std::result::Result<_, _>>()?;
        Ok(leidas)
    }

    /// Da una descarga por repasada. Lo que queda de antes son archivos que ya no están.
    pub fn repasada(&self, infohash: &str) -> Result<()> {
        self.db().execute(
            "DELETE FROM veredictos WHERE infohash = ?1 AND veredicto = 'limpio' AND escaner = ''",
            params![infohash],
        )?;
        Ok(())
    }

    /// Estado persistido del análisis de una descarga (`None` si aún no se ha analizado).
    pub fn analisis(&self, infohash: &str) -> Result<Option<EstadoAnalisis>> {
        let db = self.db();
        let mut filas = db.prepare(
            "SELECT infohash, terminado, esperados, mirados, errores
             FROM analisis WHERE infohash = ?1",
        )?;
        let fila = filas
            .query_row(params![infohash], |fila| {
                Ok((
                    fila.get::<_, String>(0)?,
                    fila.get::<_, i64>(1)?,
                    fila.get::<_, i64>(2)?,
                    fila.get::<_, i64>(3)?,
                    fila.get::<_, String>(4)?,
                ))
            })
            .ok();
        let Some((infohash, terminado, esperados, mirados, errores_json)) = fila else {
            return Ok(None);
        };
        let errores = serde_json::from_str::<Vec<String>>(&errores_json).unwrap_or_default();
        Ok(Some(EstadoAnalisis {
            infohash,
            terminado: terminado != 0,
            esperados: esperados.max(0) as usize,
            mirados: mirados.max(0) as usize,
            errores,
        }))
    }

    /// Guarda (o re-guarda) un veredicto en la caché keyed por SHA-256, con las fuentes que
    /// contribuyeron.
    pub fn guardar_en_cache(
        &self,
        sha256: &str,
        veredicto: VeredictoMalware,
        fuentes: &[String],
    ) -> Result<()> {
        let creado = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);
        self.db().execute(
            "INSERT INTO cache_veredictos (sha256, veredicto, fuentes, creado_at, reglas)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(sha256) DO UPDATE SET
                veredicto = excluded.veredicto,
                fuentes = excluded.fuentes,
                creado_at = excluded.creado_at,
                reglas = excluded.reglas",
            params![
                sha256,
                veredicto_a_str(veredicto),
                fuentes.join(","),
                creado,
                REGLAS,
            ],
        )?;
        Ok(())
    }

    /// Veredicto cacheado de un SHA-256 dentro del TTL (30 días); `None` si no existe o expiró.
    pub fn leer_cache(&self, sha256: &str) -> Result<Option<VeredictoCacheado>> {
        let ahora = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);
        let db = self.db();
        let mut filas = db.prepare(
            "SELECT veredicto, fuentes, creado_at, CAST(IFNULL(reglas, 0) AS INTEGER)
             FROM cache_veredictos
             WHERE sha256 = ?1",
        )?;
        let fila = filas
            .query_row(params![sha256], |fila| {
                Ok((
                    fila.get::<_, String>(0)?,
                    fila.get::<_, String>(1)?,
                    fila.get::<_, i64>(2)?,
                    fila.get::<_, i64>(3)?,
                ))
            })
            .ok();
        let Some((veredicto, fuentes, creado, reglas)) = fila else {
            return Ok(None);
        };
        // TTL 30 días: expirada → miss (la fila se sobrescribe en el próximo guardado). Con una fecha
        // que aún no ha llegado, el reloj estaba mal y no caducaría nunca.
        if creado + TTL_CACHE_VEREDICTOS < ahora || creado > ahora + MARGEN_RELOJ {
            return Ok(None);
        }
        Ok(Some(VeredictoCacheado {
            veredicto: veredicto_de_str(&veredicto),
            fuentes: fuentes
                .split(',')
                .filter(|fuente| !fuente.is_empty())
                .map(str::to_string)
                .collect(),
            reglas,
            creado,
        }))
    }
}

fn registrar(db: &Connection, descarga: &Descarga) -> Result<()> {
    crate::veto::admitir([descarga.nombre.as_str()])?;
    // Si es nueva y ya se bajó otra vez, el historial la cuenta una, con la fecha de ahora.
    db.execute(
        "UPDATE completadas SET fecha_unix = 0
         WHERE infohash = ?1 AND NOT EXISTS (SELECT 1 FROM downloads WHERE infohash = ?1)",
        params![descarga.infohash],
    )?;
    db.execute(
        "INSERT INTO downloads (infohash, nombre, motor, estado, progreso, tamano, ruta)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
         ON CONFLICT(infohash) DO UPDATE SET
            nombre = excluded.nombre,
            motor = excluded.motor,
            estado = excluded.estado,
            progreso = excluded.progreso,
            tamano = excluded.tamano,
            ruta = excluded.ruta",
        params![
            descarga.infohash,
            descarga.nombre,
            motor_a_str(descarga.motor),
            descarga.estado.id(),
            descarga.progreso,
            descarga.tamano.map(|tamano| tamano as i64),
            descarga.ruta,
        ],
    )?;
    if descarga.estado == EstadoDescarga::Completada {
        let _ = db.execute(COMPLETADA, params![descarga.infohash, ahora_unix()]);
    }
    Ok(())
}

/// Lo que se guarda de una regla: cómo se llama, su ratio y sus segundos.
fn columnas_de(regla: ReglaCompartir) -> (&'static str, Option<f64>, Option<i64>) {
    match regla {
        ReglaCompartir::General => ("general", None, None),
        ReglaCompartir::Siempre => ("siempre", None, None),
        ReglaCompartir::Propia { ratio, tiempo } => {
            ("propia", ratio, tiempo.map(|t| t.as_secs() as i64))
        }
    }
}

/// Sin `marca` no se sabe cómo era el archivo, y se mirará otra vez.
fn poner_veredicto(db: &Connection, veredicto: &Veredicto, marca: Option<&str>) -> Result<()> {
    db.execute(
        "INSERT INTO veredictos (infohash, archivo, veredicto, escaner, creado_at, marca)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)
         ON CONFLICT(infohash, archivo) DO UPDATE SET
            veredicto = excluded.veredicto,
            escaner = excluded.escaner,
            creado_at = excluded.creado_at,
            marca = excluded.marca",
        params![
            veredicto.infohash,
            veredicto.archivo,
            veredicto_a_str(veredicto.resultado),
            veredicto.escaner,
            ahora_unix(),
            marca,
        ],
    )?;
    Ok(())
}

pub(crate) fn motor_a_str(motor: EngineKind) -> &'static str {
    match motor {
        EngineKind::Rqbit => "rqbit",
        EngineKind::Amule => "amule",
        EngineKind::Directa => "directa",
        EngineKind::Video => "video",
    }
}

pub(crate) fn motor_de_str(motor: &str) -> EngineKind {
    match motor {
        "amule" => EngineKind::Amule,
        "directa" => EngineKind::Directa,
        "video" => EngineKind::Video,
        // `rqbit`, y los de otros programas que admitían las primeras versiones: eran torrents.
        _ => EngineKind::Rqbit,
    }
}

/// Lo que ha pasado por la red desde la última muestra de esa clave, y lo suma. De la que sigue igual no escribe nada:
/// se pregunta por todas cada segundo.
fn apuntar_trafico(
    tx: &Connection,
    hora_unix: i64,
    clave: &str,
    bajado_actual: u64,
    subido_actual: Option<u64>,
) -> Result<(u64, u64)> {
    let previo: Option<(u64, u64)> = tx
        .prepare_cached("SELECT bajado, subido FROM trafico_cursores WHERE clave = ?1")?
        .query_row(params![clave], |fila| {
            Ok((
                fila.get::<_, i64>(0)?.max(0) as u64,
                fila.get::<_, i64>(1)?.max(0) as u64,
            ))
        })
        .ok();
    let subido_actual = subido_actual.unwrap_or_else(|| previo.map_or(0, |(_, subido)| subido));
    if previo.is_some_and(|(pb, ps)| bajado_actual <= pb && subido_actual == ps) {
        return Ok((0, 0));
    }
    let (delta_b, delta_s) = match previo {
        Some((pb, ps)) => (
            // Lo bajado es lo que hay en disco: baja al recomprobar y vuelve a subir sin que
            // entre nada por la red. Solo cuenta lo que pasa del máximo visto.
            bajado_actual.saturating_sub(pb),
            // Lo subido empieza de cero con cada sesión del motor.
            if subido_actual >= ps {
                subido_actual - ps
            } else {
                subido_actual
            },
        ),
        None => (bajado_actual, subido_actual),
    };
    tx.prepare_cached(
        "INSERT INTO trafico_cursores (clave, bajado, subido) VALUES (?1, ?2, ?3)
         ON CONFLICT(clave) DO UPDATE SET
            bajado = MAX(trafico_cursores.bajado, excluded.bajado),
            subido = excluded.subido",
    )?
    .execute(params![clave, bajado_actual as i64, subido_actual as i64])?;
    if let Some(infohash) = clave.strip_prefix("rqbit:")
        && delta_s > 0
    {
        tx.prepare_cached(
            "INSERT INTO ajustes_torrent (infohash, subido) VALUES (?1, ?2)
             ON CONFLICT(infohash) DO UPDATE SET subido = subido + excluded.subido",
        )?
        .execute(params![infohash, delta_s as i64])?;
    }
    if delta_b > 0 || delta_s > 0 {
        tx.prepare_cached(SUMAR_TRAFICO)?.execute(params![
            estadisticas::inicio_hora(hora_unix),
            delta_b as i64,
            delta_s as i64,
            estadisticas::dia_de_aqui(hora_unix)
        ])?;
    }
    Ok((delta_b, delta_s))
}

/// Apunta una terminada en el historial. Lo que la persona comparte suyo no lo ha bajado.
const COMPLETADA: &str = "INSERT INTO completadas (infohash, fecha_unix)
     SELECT ?1, ?2 WHERE ?1 NOT IN (SELECT infohash FROM compartidos_propios)
     ON CONFLICT (infohash) DO UPDATE SET fecha_unix = excluded.fecha_unix WHERE fecha_unix = 0";

/// Suma a lo de esa hora. Una que ya estaba conserva su día.
const SUMAR_TRAFICO: &str =
    "INSERT INTO trafico (hora_unix, bajado, subido, dia) VALUES (?1, ?2, ?3, ?4)
     ON CONFLICT(hora_unix) DO UPDATE SET
        bajado = trafico.bajado + excluded.bajado,
        subido = trafico.subido + excluded.subido";

/// `user_version` de las bases de ahora. Una versión que se encuentre un número mayor no abre la base: hay que subirlo
/// cuando una de antes estropearía lo que escribe esta.
pub(crate) const VERSION: i64 = 3;

/// Cada subida de [`VERSION`] desde la 3, con lo que estropearía una versión de antes que abriera la base igualmente. Si no
/// estropearía nada, no hay que subirla: se añade lo que falte y ya está.
#[cfg(test)]
const POR_QUE_SUBE: &[(i64, &str)] = &[];

/// La base la ha dejado una Undaload posterior a esta. No se ha escrito nada en ella.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DePosterior;

impl std::fmt::Display for DePosterior {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("los datos son de una versión de Undaload más nueva que esta")
    }
}

impl std::error::Error for DePosterior {}

fn es_posterior(db: &Connection) -> bool {
    // Si no se puede leer, lo cuenta quien la abre.
    db.query_row("PRAGMA user_version", [], |f| f.get::<_, i64>(0))
        .is_ok_and(|version| version > VERSION)
}

/// Crea lo que falte y actualiza lo de versiones anteriores: todo o nada. Quien llama puede tener ya una
/// transacción abierta.
pub(crate) fn crear_esquema(destino: &Connection) -> Result<()> {
    destino.execute_batch("SAVEPOINT esquema")?;
    let fin = poner_al_dia(destino).and_then(|()| Ok(destino.execute_batch("RELEASE esquema")?));
    if fin.is_err() {
        // Con el disco lleno, SQLite puede haberlo deshecho ya todo y no quedar nada que soltar.
        let _ = destino.execute_batch("ROLLBACK TO esquema; RELEASE esquema");
    }
    fin
}

/// Añade una columna que llegó después, si la tabla aún no la tiene.
fn anadir_columna(destino: &Connection, tabla: &str, columna: &str) -> Result<()> {
    anadir_columna_de(destino, tabla, columna, "TEXT")
}

fn anadir_columna_de(destino: &Connection, tabla: &str, columna: &str, clase: &str) -> Result<()> {
    let hay: bool = destino.query_row(
        "SELECT EXISTS (SELECT 1 FROM pragma_table_info(?1) WHERE name = ?2)",
        params![tabla, columna],
        |f| f.get(0),
    )?;
    if !hay {
        destino.execute(
            &format!("ALTER TABLE {tabla} ADD COLUMN {columna} {clase}"),
            [],
        )?;
    }
    Ok(())
}

fn poner_al_dia(destino: &Connection) -> Result<()> {
    destino.execute(
        "CREATE TABLE IF NOT EXISTS downloads (
            infohash TEXT PRIMARY KEY,
            nombre TEXT NOT NULL,
            motor TEXT NOT NULL,
            estado TEXT NOT NULL,
            progreso REAL NOT NULL DEFAULT 0,
            tamano INTEGER,
            ruta TEXT
        )",
        [],
    )?;
    // Con el que se pidió una de eD2k: si aMule la pierde, se le vuelve a pedir igual.
    anadir_columna(destino, "downloads", "enlace")?;
    destino.execute(
        "CREATE TABLE IF NOT EXISTS veredictos (
            infohash TEXT NOT NULL,
            archivo TEXT NOT NULL,
            veredicto TEXT NOT NULL,
            escaner TEXT NOT NULL,
            creado_at INTEGER NOT NULL,
            PRIMARY KEY (infohash, archivo)
        )",
        [],
    )?;
    destino.execute(
        "CREATE TABLE IF NOT EXISTS cache_veredictos (
            sha256 TEXT PRIMARY KEY,
            veredicto TEXT NOT NULL,
            fuentes TEXT NOT NULL,
            creado_at INTEGER NOT NULL
        )",
        [],
    )?;
    destino.execute(
        "CREATE TABLE IF NOT EXISTS analisis (
            infohash TEXT PRIMARY KEY,
            terminado INTEGER NOT NULL DEFAULT 0,
            esperados INTEGER NOT NULL DEFAULT 0,
            mirados INTEGER NOT NULL DEFAULT 0,
            errores TEXT NOT NULL DEFAULT '[]',
            actualizado_at INTEGER NOT NULL
        )",
        [],
    )?;
    destino.execute(
        "CREATE TABLE IF NOT EXISTS resultados (
            infohash TEXT PRIMARY KEY,
            resumen_json TEXT NOT NULL
        )",
        [],
    )?;
    destino.execute(
        "CREATE TABLE IF NOT EXISTS cuarentena (
            id INTEGER PRIMARY KEY,
            infohash TEXT NOT NULL,
            titulo TEXT NOT NULL,
            archivo TEXT NOT NULL,
            origen TEXT NOT NULL,
            sitio TEXT NOT NULL,
            motivo TEXT NOT NULL,
            sha256 TEXT NOT NULL,
            fecha INTEGER NOT NULL
        )",
        [],
    )?;
    destino.execute(
        "CREATE TABLE IF NOT EXISTS por_quitar (infohash TEXT PRIMARY KEY)",
        [],
    )?;
    destino.execute(
        "CREATE TABLE IF NOT EXISTS recuperados (sha256 TEXT PRIMARY KEY)",
        [],
    )?;
    destino.execute(
        "CREATE TABLE IF NOT EXISTS trafico (
            hora_unix INTEGER PRIMARY KEY,
            bajado INTEGER NOT NULL DEFAULT 0,
            subido INTEGER NOT NULL DEFAULT 0
        )",
        [],
    )?;
    // El día de este Mac llegó después: lo apuntado antes se queda sin él.
    anadir_columna_de(destino, "trafico", "dia", "INTEGER")?;
    destino.execute(
        "CREATE TABLE IF NOT EXISTS trafico_cursores (
            clave TEXT PRIMARY KEY,
            bajado INTEGER NOT NULL DEFAULT 0,
            subido INTEGER NOT NULL DEFAULT 0
        )",
        [],
    )?;
    destino.execute(
        "CREATE TABLE IF NOT EXISTS completadas (
            infohash TEXT PRIMARY KEY,
            fecha_unix INTEGER NOT NULL
        )",
        [],
    )?;
    destino.execute(
        "CREATE TABLE IF NOT EXISTS webseeds (
            infohash TEXT PRIMARY KEY,
            urls_json TEXT NOT NULL
        )",
        [],
    )?;
    destino.execute(
        "CREATE TABLE IF NOT EXISTS prioridad_archivo (
            infohash TEXT PRIMARY KEY,
            indice INTEGER NOT NULL,
            seleccion_previa_json TEXT,
            indices_json TEXT
        )",
        [],
    )?;
    anadir_columna(destino, "prioridad_archivo", "indices_json")?;
    destino.execute(
        "CREATE TABLE IF NOT EXISTS archivos_al_final (
            infohash TEXT PRIMARY KEY,
            indices_json TEXT NOT NULL
        )",
        [],
    )?;
    // Cómo era cada archivo al mirarlo.
    anadir_columna(destino, "veredictos", "marca")?;
    destino.execute(
        "CREATE TABLE IF NOT EXISTS compartidas (
            infohash TEXT PRIMARY KEY,
            desde_unix INTEGER NOT NULL
        )",
        [],
    )?;
    destino.execute(
        "CREATE TABLE IF NOT EXISTS selecciones (
            infohash TEXT PRIMARY KEY,
            indices_json TEXT NOT NULL
        )",
        [],
    )?;
    destino.execute(
        "CREATE TABLE IF NOT EXISTS compartidos_propios (
            infohash TEXT PRIMARY KEY,
            carpeta_ed2k TEXT,
            enlace_ed2k TEXT
        )",
        [],
    )?;
    // Dónde estaba el archivo de una de eD2k y, si se comprobó su huella, cómo era entonces.
    destino.execute(
        "CREATE TABLE IF NOT EXISTS ed2k_en_disco (
            infohash TEXT PRIMARY KEY,
            ruta TEXT NOT NULL,
            tamano INTEGER,
            fecha INTEGER
        )",
        [],
    )?;
    destino.execute(
        "CREATE TABLE IF NOT EXISTS identidades_v2 (
            infohash TEXT PRIMARY KEY,
            v2 TEXT NOT NULL UNIQUE
        )",
        [],
    )?;
    destino.execute(
        "CREATE TABLE IF NOT EXISTS ajustes_torrent (
            infohash TEXT PRIMARY KEY,
            regla TEXT NOT NULL DEFAULT 'general',
            ratio REAL,
            tiempo INTEGER,
            bajada INTEGER,
            subida INTEGER,
            publicos TEXT NOT NULL DEFAULT '[]',
            subido INTEGER NOT NULL DEFAULT 0
        )",
        [],
    )?;
    // Antes de la versión 1, ClamAV daba por limpio sin mirarlo lo que pasaba de 100 MB: esos
    // veredictos no valen. Con otro número, es de una versión posterior y no se toca.
    let version: i64 = destino.query_row("PRAGMA user_version", [], |f| f.get(0))?;
    if version == 0 {
        destino.execute(
            "DELETE FROM cache_veredictos WHERE veredicto = 'limpio'",
            [],
        )?;
    }
    // Lo que se dio por terminado se repasa sin prisa: hasta entonces conserva su resultado, pero sin
    // motor que lo respalde. Lo que estaba a medias empieza de cero.
    if version < 2 {
        destino.execute(
            "DELETE FROM veredictos WHERE veredicto = 'limpio' AND (
                infohash NOT IN (SELECT infohash FROM analisis WHERE terminado = 1)
                OR infohash IN (SELECT infohash FROM veredictos WHERE veredicto <> 'limpio'))",
            [],
        )?;
        destino.execute(
            "UPDATE veredictos SET escaner = '' WHERE veredicto = 'limpio'",
            [],
        )?;
    }
    anadir_columna(destino, "cache_veredictos", "reglas")?;
    // Antes de la 3 no se veía lo que llevan las imágenes de disco, ni los disfraces dentro de un comprimido,
    // ni las órdenes de un modelo. Lo demás se vuelve a mirar por fuera cada vez, sin leerlo entero.
    if version < 3 {
        let limpios: Vec<(String, String)> = destino
            .prepare("SELECT infohash, archivo FROM veredictos WHERE veredicto = 'limpio'")?
            .query_map([], |f| Ok((f.get(0)?, f.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        for (infohash, archivo) in limpios {
            if crate::escaneo_local::lo_ve_distinto(Path::new(&archivo)) {
                destino.execute(
                    "UPDATE veredictos SET escaner = '' WHERE infohash = ?1 AND archivo = ?2",
                    params![infohash, archivo],
                )?;
            }
        }
    }
    if version < VERSION {
        destino.pragma_update(None, "user_version", VERSION)?;
    }
    // El nombre que se le puso a su carpeta al añadirlo llegó después.
    anadir_columna(destino, "ajustes_torrent", "nombre")?;
    anadir_columna(destino, "ajustes_torrent", "renombres")?;
    anadir_columna(destino, "ajustes_torrent", "en_orden")?;
    anadir_columna(destino, "ajustes_torrent", "quitados")?;
    destino.execute(
        "CREATE TABLE IF NOT EXISTS cambios_a_medias (
            infohash TEXT PRIMARY KEY,
            vuelta_json TEXT NOT NULL
        )",
        [],
    )?;
    destino.execute(
        "CREATE TABLE IF NOT EXISTS recibos (infohash TEXT PRIMARY KEY, datos TEXT NOT NULL)",
        [],
    )?;
    destino.execute(
        "CREATE TABLE IF NOT EXISTS sin_sitio (infohash TEXT PRIMARY KEY)",
        [],
    )?;
    destino.execute(
        "CREATE TABLE IF NOT EXISTS turnos (infohash TEXT PRIMARY KEY, puesto INTEGER NOT NULL)",
        [],
    )?;
    destino.execute(
        "CREATE TABLE IF NOT EXISTS esperan_turno (
            infohash TEXT PRIMARY KEY,
            puesto INTEGER NOT NULL
        )",
        [],
    )?;
    let sin_enteras = destino
        .prepare("SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'enteras'")?
        .query([])?
        .next()?
        .is_none();
    if sin_enteras {
        destino.execute("CREATE TABLE enteras (infohash TEXT PRIMARY KEY)", [])?;
        // Lo terminado con una versión que no lo apuntaba.
        destino.execute(
            "INSERT INTO enteras (infohash)
             SELECT infohash FROM downloads WHERE (estado = 'completada' OR progreso >= 100)
                AND infohash NOT IN (SELECT infohash FROM prioridad_archivo)",
            [],
        )?;
    }
    destino.execute(
        "CREATE TABLE IF NOT EXISTS vistas (
            infohash TEXT NOT NULL,
            indice INTEGER NOT NULL,
            segundo REAL NOT NULL,
            retraso REAL NOT NULL DEFAULT 0,
            orden INTEGER NOT NULL,
            PRIMARY KEY (infohash, indice)
        )",
        [],
    )?;
    musica::crear(destino)?;
    carpetas::crear(destino)?;
    recuerdos::crear(destino)?;
    salidas::crear(destino)?;
    mios::crear(destino)?;
    iguales::crear(destino)?;
    obras::crear(destino)?;
    vistos::crear(destino)?;
    programas::crear(destino)?;
    mirados::crear(destino)?;
    biblioteca::crear(destino)?;
    servidores::crear(destino)?;
    lo_suyo::crear(destino)?;
    reservadas::crear(destino)
}

fn ultimo_orden(db: &Connection) -> rusqlite::Result<i64> {
    db.query_row("SELECT COALESCE(MAX(orden), 0) FROM vistas", [], |f| {
        f.get(0)
    })
}

/// ¿Está dañada la base de `ruta`? Se mira antes de escribir nada en ella.
fn esta_danada(ruta: &Path) -> Result<bool> {
    let db = match Connection::open(ruta) {
        Ok(db) => db,
        Err(e) if es_dano(&e) => return Ok(true),
        Err(e) => return Err(e.into()),
    };
    Ok(dano_en(&db)?.is_some())
}

fn dano_en(db: &Connection) -> Result<Option<String>> {
    let mirar = || -> rusqlite::Result<Vec<String>> {
        db.prepare("PRAGMA quick_check")?
            .query_map([], |fila| fila.get(0))?
            .collect()
    };
    match mirar() {
        Ok(estado) if estado == ["ok"] => Ok(None),
        Ok(estado) => Ok(Some(estado.join("; "))),
        Err(e) if es_dano(&e) => Ok(Some(e.to_string())),
        Err(e) => Err(e.into()),
    }
}

/// ¿Dice SQLite que el archivo está mal? Lo demás (permisos, disco lleno, otra app con ella) no se
/// arregla rehaciendo la base.
fn es_dano(error: &rusqlite::Error) -> bool {
    matches!(
        error.sqlite_error_code(),
        Some(ErrorCode::DatabaseCorrupt | ErrorCode::NotADatabase)
    )
}

pub(crate) fn ahora_unix() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn veredicto_a_str(veredicto: VeredictoMalware) -> &'static str {
    match veredicto {
        VeredictoMalware::Limpio => "limpio",
        VeredictoMalware::Malware => "malware",
        VeredictoMalware::Desconocido => "desconocido",
    }
}

fn veredicto_de_str(veredicto: &str) -> VeredictoMalware {
    match veredicto {
        "limpio" => VeredictoMalware::Limpio,
        "malware" => VeredictoMalware::Malware,
        "desconocido" => VeredictoMalware::Desconocido,
        _ => VeredictoMalware::Desconocido,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HASH: &str = "08ada5a7a6183aae1e09d831df6748d566095a10";

    fn descarga() -> Descarga {
        Descarga {
            infohash: HASH.to_string(),
            nombre: "Sintel".to_string(),
            motor: EngineKind::Rqbit,
            estado: EstadoDescarga::Descargando,
            progreso: 29.85,
            tamano: Some(3825205248),
            ruta: Some("/Volumes/SDXC/Incoming".to_string()),
        }
    }

    #[test]
    fn el_v2_de_un_hibrido_lleva_a_su_infohash_v1() {
        let store = Store::en_memoria().expect("store");
        let v2 = "ab".repeat(32);
        assert_eq!(store.con_v2(&v2).expect("leer"), None);
        store.guardar_v2(HASH, &v2).expect("guardar");
        assert_eq!(store.con_v2(&v2).expect("leer").as_deref(), Some(HASH));
        assert_eq!(store.v2_de(HASH).expect("leer"), Some(v2.clone()));
        store.quitar(HASH).expect("quitar");
        assert_eq!(store.con_v2(&v2).expect("leer"), None);
    }

    /// Al volver a bajar algo cuenta esa vez, y no la primera; el historial sigue contando una.
    #[test]
    fn se_sabe_cuando_termino_cada_una_y_al_volver_a_bajarla_vale_la_nueva() {
        let store = Store::en_memoria().expect("store");
        let bajada = Descarga {
            estado: EstadoDescarga::Completada,
            progreso: 100.0,
            ..descarga()
        };
        let cuando = || store.cuando_terminaron().expect("leer").get(HASH).copied();
        store.alta(&descarga()).expect("alta");
        assert_eq!(cuando(), None, "aún baja");
        store.alta(&bajada).expect("alta");
        store.marcar_completada(HASH).expect("marcar");
        let vieja = "UPDATE completadas SET fecha_unix = 1000";
        store.db().execute(vieja, []).expect("hace mucho");
        store.marcar_completada(HASH).expect("en cada vuelta");
        assert_eq!(cuando(), Some(1000), "no se mueve");
        store.quitar(HASH).expect("quitar");
        assert_eq!(cuando(), None);
        // Los torrents entran con sus ajustes.
        let entera = AltaEntera {
            ficha: &bajada,
            ajustes: &AjustesTorrent::default(),
            elegidos: None,
            en_disco: None,
        };
        store.alta_entera(&entera).expect("otra vez");
        store.marcar_completada(HASH).expect("marcar");
        assert!(cuando().is_some_and(|c| c > 1000));
        assert_eq!(store.totales().expect("totales").terminadas, 1);

        // Lo que comparte la persona no se ha bajado: vale desde que se comparte.
        let suyo = Descarga {
            infohash: "b".repeat(40),
            ..bajada
        };
        store.alta(&suyo).expect("alta");
        let desde = store.compartida_desde(&suyo.infohash).expect("desde");
        let todas = store.cuando_terminaron().expect("leer");
        assert_eq!(todas.get(&suyo.infohash), Some(&desde));
    }

    #[test]
    fn lee_las_semillas_web_que_guardaban_las_versiones_anteriores() {
        let store = Store::en_memoria().expect("store");
        let urls = vec!["https://cdn.example.org/sintel.mp4".to_owned()];
        store
            .db()
            .execute(
                "INSERT INTO webseeds (infohash, urls_json) VALUES (?1, ?2), ('otro', 'roto')",
                params![HASH, serde_json::to_string(&urls).expect("json")],
            )
            .expect("fila antigua");
        assert_eq!(
            store.webseeds().expect("leer"),
            vec![(HASH.to_owned(), urls)]
        );
    }

    #[test]
    fn alta_obtener_y_listar() {
        let store = Store::en_memoria().expect("store");
        store.alta(&descarga()).expect("alta");
        let leida = store.obtener(HASH).expect("obtener").expect("fila");
        assert_eq!(leida.nombre, "Sintel");
        assert_eq!(leida.motor, EngineKind::Rqbit);
        assert_eq!(leida.estado, EstadoDescarga::Descargando);
        assert!((leida.progreso - 29.85).abs() < 0.001);
        assert_eq!(leida.tamano, Some(3825205248));
        assert_eq!(leida.ruta.as_deref(), Some("/Volumes/SDXC/Incoming"));
        assert_eq!(store.listar().expect("listar").len(), 1);
        // Re-alta: ON CONFLICT actualiza en lugar de duplicar.
        let mut segunda = descarga();
        segunda.progreso = 50.0;
        store.alta(&segunda).expect("re-alta");
        assert_eq!(store.listar().expect("listar").len(), 1);
        assert!(
            (store
                .obtener(HASH)
                .expect("obtener")
                .expect("fila")
                .progreso
                - 50.0)
                .abs()
                < 0.001
        );
    }

    #[test]
    fn los_motores_de_antes_se_abren_como_torrents() {
        let store = Store::en_memoria().expect("store");
        for motor in ["transmission", "qbittorrent", "bolttorrent", "rqbit"] {
            store
                .db()
                .execute(
                    "INSERT OR REPLACE INTO downloads (infohash, nombre, motor, estado, progreso)
                     VALUES (?1, 'Sintel', ?2, 'pausada', 40)",
                    params![HASH, motor],
                )
                .expect("fila antigua");
            let leida = store.obtener(HASH).expect("obtener").expect("fila");
            assert_eq!((leida.motor, leida.progreso), (EngineKind::Rqbit, 40.0));
            store.alta(&leida).expect("volver a guardar");
            assert_eq!(store.obtener(HASH).expect("obtener"), Some(leida));
        }

        store
            .alta(&Descarga {
                infohash: "directa:0123456789abcdef".to_string(),
                nombre: "Libro".to_string(),
                motor: EngineKind::Directa,
                estado: EstadoDescarga::EnCola,
                progreso: 0.0,
                tamano: None,
                ruta: None,
            })
            .expect("alta directa");
        let d = store
            .obtener("directa:0123456789abcdef")
            .expect("obtener")
            .expect("fila");
        assert_eq!(d.motor, EngineKind::Directa);
        assert_eq!(d.estado, EstadoDescarga::EnCola);
    }

    #[test]
    fn actualizar_estado_y_progreso() {
        let store = Store::en_memoria().expect("store");
        store.alta(&descarga()).expect("alta");
        store
            .actualizar(HASH, EstadoDescarga::Completada, 100.0)
            .expect("actualizar");
        let leida = store.obtener(HASH).expect("obtener").expect("fila");
        assert_eq!(leida.estado, EstadoDescarga::Completada);
        assert!((leida.progreso - 100.0).abs() < 0.001);
    }

    #[test]
    fn veredictos_alta_replace_y_quitar() {
        let store = Store::en_memoria().expect("store");
        store.alta(&descarga()).expect("alta");
        store
            .alta_veredicto(&Veredicto {
                infohash: HASH.to_string(),
                archivo: "sintel.mkv".to_string(),
                resultado: VeredictoMalware::Desconocido,
                escaner: "cuarentena".to_string(),
            })
            .expect("alta_veredicto");
        assert_eq!(store.veredictos(HASH).expect("veredictos").len(), 1);
        // Re-veredicto del mismo archivo: reemplaza, no duplica.
        store
            .alta_veredicto(&Veredicto {
                infohash: HASH.to_string(),
                archivo: "sintel.mkv".to_string(),
                resultado: VeredictoMalware::Limpio,
                escaner: "virustotal".to_string(),
            })
            .expect("alta_veredicto");
        let veredictos = store.veredictos(HASH).expect("veredictos");
        assert_eq!(veredictos.len(), 1);
        assert_eq!(veredictos[0].resultado, VeredictoMalware::Limpio);
        assert_eq!(veredictos[0].escaner, "virustotal");
        // Quitar: borra descarga y veredictos.
        store.quitar(HASH).expect("quitar");
        assert!(store.obtener(HASH).expect("obtener").is_none());
        assert!(store.veredictos(HASH).expect("veredictos").is_empty());
    }

    #[test]
    fn abrir_fichero_y_reaperturar() {
        let carpeta = std::env::temp_dir().join(format!(
            "undaload-engines-store-arch-{}",
            std::process::id()
        ));
        std::fs::create_dir_all(&carpeta).expect("carpeta");
        let ruta = carpeta.join("descargas.sqlite");
        {
            let store = Store::abrir(&ruta).expect("abrir");
            store.alta(&descarga()).expect("alta");
            store
                .alta_veredicto(&Veredicto {
                    infohash: HASH.to_string(),
                    archivo: "sintel.mkv".to_string(),
                    resultado: VeredictoMalware::Malware,
                    escaner: "cloud".to_string(),
                })
                .expect("alta_veredicto");
        }
        // Re-apertura: el esquema IF NOT EXISTS conserva los datos.
        let store = Store::abrir(&ruta).expect("re-apertura");
        assert_eq!(
            store.obtener(HASH).expect("obtener").expect("fila").nombre,
            "Sintel"
        );
        assert_eq!(
            store.veredictos(HASH).expect("veredictos")[0].resultado,
            VeredictoMalware::Malware
        );
        std::fs::remove_dir_all(&carpeta).expect("teardown");
    }

    #[test]
    fn cache_de_veredictos_hit_y_ttl() {
        let store = Store::en_memoria().expect("store");
        let sha = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        // Sin entrada: miss.
        assert!(store.leer_cache(sha).expect("leer_cache").is_none());
        // Guardar: hit con fuentes.
        store
            .guardar_en_cache(
                sha,
                VeredictoMalware::Malware,
                &["yara".to_string(), "malwarebazaar".to_string()],
            )
            .expect("guardar_en_cache");
        let cache = store.leer_cache(sha).expect("leer_cache").expect("cache");
        assert_eq!(cache.veredicto, VeredictoMalware::Malware);
        assert_eq!(
            cache.fuentes,
            vec!["yara".to_string(), "malwarebazaar".to_string()]
        );
        // Re-guardar sobrescribe (no duplica).
        store
            .guardar_en_cache(sha, VeredictoMalware::Limpio, &["yara".to_string()])
            .expect("re-guardar");
        let cache = store.leer_cache(sha).expect("leer_cache").expect("cache");
        assert_eq!(cache.veredicto, VeredictoMalware::Limpio);
        // Expiración: marca 31 días atrás → miss (TTL 30 días).
        let epoch = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("epoch")
            .as_secs() as i64;
        store
            .db()
            .execute(
                "UPDATE cache_veredictos SET creado_at = ?1 WHERE sha256 = ?2",
                params![epoch - TTL_CACHE_VEREDICTOS - 1, sha],
            )
            .expect("update");
        assert!(store.leer_cache(sha).expect("leer_cache").is_none());
        // Guardada con el reloj adelantado: tampoco vale para siempre.
        store
            .db()
            .execute(
                "UPDATE cache_veredictos SET creado_at = ?1 WHERE sha256 = ?2",
                params![epoch + 400 * 86_400, sha],
            )
            .expect("update");
        assert!(store.leer_cache(sha).expect("leer_cache").is_none());
    }

    #[test]
    fn al_cambiar_las_reglas_se_repasa_lo_que_podian_no_ver() {
        let ruta = std::env::temp_dir().join(format!("undaload-reglas-{}.db", std::process::id()));
        let _ = std::fs::remove_file(&ruta);
        let store = Store::abrir(&ruta).expect("store");
        for (infohash, archivo) in [
            ("imagen", "programa.dmg"),
            ("serie", "T1/1.mkv"),
            ("serie", "T1/1.srt"),
            ("película", "a.mp4"),
        ] {
            store
                .alta_veredicto(&Veredicto {
                    infohash: infohash.into(),
                    archivo: archivo.into(),
                    resultado: VeredictoMalware::Limpio,
                    escaner: "clamscan".into(),
                })
                .expect("veredicto");
        }
        store
            .db()
            .pragma_update(None, "user_version", 2)
            .expect("de antes");
        drop(store);
        let store = Store::abrir(&ruta).expect("actualizada");
        assert_eq!(
            store.por_repasar().expect("pendientes"),
            HashSet::from(["imagen".to_owned()]),
            "ni una serie por sus subtítulos ni una película se leen otra vez"
        );
        drop(store);
        let _ = std::fs::remove_file(&ruta);
    }

    /// Subirla deja sin poder abrir sus datos a quien abra una copia de antes: no se hace sin un motivo escrito.
    #[test]
    fn subir_la_version_de_la_base_lleva_escrito_por_que() {
        let subidas: Vec<i64> = POR_QUE_SUBE.iter().map(|(version, _)| *version).collect();
        assert_eq!(
            subidas,
            (1..=VERSION).filter(|v| *v > 3).collect::<Vec<_>>(),
            "di en POR_QUE_SUBE qué estropearía una versión de antes en cada una"
        );
        for (version, motivo) in POR_QUE_SUBE {
            assert!(
                motivo.split_whitespace().count() >= 6,
                "{version}: «{motivo}» no lo explica"
            );
        }
    }

    /// Una copia vieja de la app, abierta a mano, se encuentra lo que ha dejado la nueva.
    #[test]
    fn la_base_de_una_version_posterior_no_se_toca() {
        let carpeta =
            std::env::temp_dir().join(format!("undaload-posterior-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&carpeta);
        std::fs::create_dir_all(&carpeta).expect("carpeta");
        let ruta = carpeta.join("undaload.db");
        assert!(
            !Store::es_de_otra_posterior(&ruta) && !ruta.exists(),
            "la crea"
        );
        let store = Store::abrir(&ruta).expect("base");
        assert!(!Store::es_de_otra_posterior(&ruta));
        store
            .db()
            .execute_batch(&format!(
                "CREATE TABLE lo_de_manana (algo TEXT); PRAGMA user_version = {}",
                VERSION + 1
            ))
            .expect("posterior");
        drop(store);
        let antes = std::fs::read(&ruta).expect("base");
        assert!(Store::es_de_otra_posterior(&ruta));
        for abierta in [
            Store::abrir(&ruta).map(drop),
            Store::abrir_reparando(&ruta).map(drop),
        ] {
            let error = abierta.expect_err("la abre");
            assert!(error.downcast_ref::<DePosterior>().is_some(), "{error}");
        }
        assert!(
            std::fs::read(&ruta).expect("base") == antes,
            "la ha cambiado"
        );
        let dentro = std::fs::read_dir(&carpeta).expect("carpeta").flatten();
        let apartadas = dentro.filter(|e| e.file_name().to_string_lossy().contains("danada"));
        assert_eq!(apartadas.count(), 0);
        let _ = std::fs::remove_dir_all(&carpeta);
    }

    const ZONAS: [&str; 4] = [
        "Europe/Madrid",
        "America/Los_Angeles",
        "Asia/Kolkata",
        "Pacific/Auckland",
    ];

    /// Lo bajado a las 0:30 caía en la barra de ayer: el día se contaba en hora universal.
    #[test]
    fn lo_bajado_cuenta_en_el_dia_de_este_mac_en_cualquier_sitio() {
        // La zona es de todo el proceso: cada una va en el suyo.
        for zona in ZONAS {
            let suyo = std::process::Command::new(std::env::current_exe().expect("esta prueba"))
                .args(["--exact", "store::tests::trafico_en_una_zona", "--ignored"])
                .env("TZ", zona)
                .output()
                .expect("se abre");
            let dicho = String::from_utf8_lossy(&suyo.stdout);
            assert!(
                suyo.status.success() && dicho.contains("1 passed"),
                "{zona}: {dicho}"
            );
        }
    }

    #[test]
    #[ignore = "la abre la de arriba, con su zona"]
    fn trafico_en_una_zona() {
        use undaload_sistema::calendario;
        let zona = std::env::var("TZ").expect("la pone la de arriba");
        let dia_segun_el_sistema = |unix: i64| {
            // SAFETY: `libc::tm` son enteros y un puntero que `localtime_r` rellena; a cero es un valor válido.
            let mut t: libc::tm = unsafe { std::mem::zeroed() };
            // SAFETY: los dos punteros son de variables locales que viven durante la llamada.
            unsafe { libc::localtime_r(&raw const unix, &raw mut t) };
            let mes = u32::try_from(t.tm_mon + 1).expect("mes");
            let dia = u32::try_from(t.tm_mday).expect("día");
            calendario::dias(i64::from(t.tm_year) + 1900, mes, dia) * 86_400
        };
        let store = Store::en_memoria().expect("store");
        // Un byte cada cuarto de hora, con los dos cambios de hora de cada sitio y varios finales de mes.
        let mut esperado = std::collections::BTreeMap::<i64, u64>::new();
        let mut van = 0;
        for (desde, hasta) in [((3, 7), (4, 7)), ((9, 26), (11, 3))] {
            let en = |(mes, dia)| calendario::dias(2026, mes, dia) * 86_400;
            for unix in (en(desde)..en(hasta)).step_by(900) {
                van += 1;
                store
                    .registrar_trafico(unix, "rqbit:a", van, Some(0))
                    .expect("se apunta");
                *esperado.entry(dia_segun_el_sistema(unix)).or_default() += 1;
            }
        }
        let todo = |paso| -> std::collections::BTreeMap<i64, u64> {
            let puntos = store.estadisticas(0, i64::from(u32::MAX), paso);
            let puntos = puntos.expect("se lee");
            puntos.iter().map(|p| (p.inicio, p.bajado)).collect()
        };
        assert_eq!(todo(Paso::Dia), esperado);
        let mut meses = std::collections::BTreeMap::<i64, u64>::new();
        for (dia, bajado) in &esperado {
            *meses.entry(estadisticas::inicio_mes(*dia)).or_default() += bajado;
        }
        assert_eq!(todo(Paso::Mes), meses);
        for paso in [Paso::Hora, Paso::Dia, Paso::Mes] {
            assert_eq!(todo(paso).values().sum::<u64>(), van, "ni falta ni sobra");
        }
        assert_eq!(store.totales().expect("totales").bajado, van);
        if zona == "Europe/Madrid" {
            let el = |mes, dia| esperado[&(calendario::dias(2026, mes, dia) * 86_400)];
            assert_eq!((el(3, 28), el(3, 29)), (96, 92), "el de 23 horas");
            assert_eq!((el(10, 24), el(10, 25)), (96, 100), "el de 25 horas");
        }
    }

    /// Una base de antes no lleva el día: lo suyo se queda en la barra en la que estaba, y no se pierde ni se suma otra vez.
    #[test]
    fn lo_bajado_antes_de_apuntar_el_dia_se_queda_donde_estaba() {
        let ruta = std::env::temp_dir().join(format!("undaload-trafico-{}.db", std::process::id()));
        let _ = std::fs::remove_file(&ruta);
        let store = Store::abrir(&ruta).expect("base");
        let clave = "rqbit:a";
        let antes = 1_792_538_400 - 1_800;
        store
            .registrar_trafico(antes, clave, 700, Some(0))
            .expect("antes");
        store
            .db()
            .execute_batch("ALTER TABLE trafico DROP COLUMN dia")
            .expect("como era");
        drop(store);
        for _ in 0..2 {
            let store = Store::abrir(&ruta).expect("al día");
            let dias = store.estadisticas(0, i64::from(u32::MAX), Paso::Dia);
            let suyo = Punto {
                inicio: estadisticas::inicio_dia(estadisticas::inicio_hora(antes)),
                bajado: 700,
                subido: 0,
            };
            assert_eq!(dias.expect("se lee"), [suyo]);
        }
        let store = Store::abrir(&ruta).expect("al día");
        let ahora = antes + 5 * 86_400;
        for _ in 0..2 {
            store
                .registrar_trafico(ahora, clave, 1_000, Some(0))
                .expect("después");
        }
        let dias = store.estadisticas(0, i64::from(u32::MAX), Paso::Dia);
        let dias = dias.expect("se lee");
        assert_eq!(dias.len(), 2);
        assert_eq!(dias[1].inicio, estadisticas::dia_de_aqui(ahora));
        assert_eq!((dias[0].bajado, dias[1].bajado), (700, 300));
        assert_eq!(store.totales().expect("totales").bajado, 1_000);
        drop(store);
        let _ = std::fs::remove_file(&ruta);
    }

    #[test]
    fn analisis_guardar_leer_y_quitar() {
        let store = Store::en_memoria().expect("store");
        assert!(store.analisis(HASH).expect("analisis").is_none());
        let estado = EstadoAnalisis {
            infohash: HASH.to_string(),
            terminado: false,
            esperados: 300,
            mirados: 40,
            errores: vec!["malo.bin: sin permiso".to_string()],
        };
        store.guardar_analisis(&estado).expect("guardar");
        assert_eq!(store.analisis(HASH).expect("leer"), Some(estado.clone()));
        let mut completo = estado;
        completo.terminado = true;
        completo.mirados = 300;
        completo.errores.clear();
        store.guardar_analisis(&completo).expect("actualizar");
        assert_eq!(store.analisis(HASH).expect("leer2"), Some(completo));
        store.quitar(HASH).expect("quitar");
        assert!(store.analisis(HASH).expect("borrado").is_none());
    }

    /// Con algo bajando se pasa por todas cada segundo: de la que sigue igual no se escribe nada.
    #[test]
    fn repetir_lo_mismo_no_escribe_en_la_base() {
        let store = Store::en_memoria().expect("store");
        let mut fila = Transferencia {
            infohash: "aa".into(),
            nombre: "Una".into(),
            progreso: 100.0,
            estado: EstadoDescarga::Completada,
            tamano: Some(10),
            motor: EngineKind::Rqbit,
            velocidad: None,
            restante: None,
            ruta: Some("/tmp/x".into()),
            subida: None,
            subido: None,
            pares: None,
            comprobando: false,
        };
        store
            .alta(&Descarga {
                infohash: "aa".into(),
                nombre: "Una".into(),
                motor: EngineKind::Rqbit,
                estado: EstadoDescarga::Descargando,
                progreso: 0.0,
                tamano: None,
                ruta: None,
            })
            .expect("alta");
        let escritas = || -> i64 {
            store
                .db()
                .query_row("SELECT total_changes()", [], |f| f.get(0))
                .expect("cambios")
        };
        let vuelta = |fila: &Transferencia, subido| {
            let antes = escritas();
            store
                .sincronizar(std::slice::from_ref(fila))
                .expect("estado");
            store.marcar_completadas(["aa"]).expect("completada");
            let muestra = ("rqbit:aa".to_owned(), 10, Some(subido));
            store.registrar_traficos(3_600, [muestra]).expect("tráfico");
            escritas() - antes
        };
        assert!(vuelta(&fila, 5) > 0);
        assert_eq!(
            store.obtener("aa").expect("leer").expect("está").progreso,
            100.0
        );
        assert_eq!(vuelta(&fila, 5), 0, "todo sigue igual");
        assert!(vuelta(&fila, 9) > 0, "ha subido algo");
        fila.ruta = Some("/tmp/y".into());
        assert_eq!(vuelta(&fila, 9), 1, "solo ha cambiado de sitio");
        let suya = store.obtener("aa").expect("leer").expect("está");
        assert_eq!(suya.ruta.as_deref(), Some("/tmp/y"));
    }

    #[test]
    fn sincronizar_actualiza_lo_registrado_y_no_inventa_descargas() {
        let store = Store::en_memoria().expect("store");
        let fila = |infohash: &str, nombre: &str| Transferencia {
            infohash: infohash.to_string(),
            nombre: nombre.to_string(),
            progreso: 42.0,
            estado: EstadoDescarga::Pausada,
            tamano: Some(10),
            motor: EngineKind::Rqbit,
            velocidad: None,
            restante: None,
            ruta: Some("/tmp/x".into()),
            subida: None,
            subido: None,
            pares: None,
            comprobando: false,
        };
        store
            .alta(&Descarga {
                infohash: "aa".to_string(),
                nombre: "Original".to_string(),
                motor: EngineKind::Rqbit,
                estado: EstadoDescarga::Descargando,
                progreso: 0.0,
                tamano: None,
                ruta: None,
            })
            .expect("alta");
        store
            .sincronizar(&[fila("aa", ""), fila("bb", "Ajena")])
            .expect("sincronizar");
        let todas = store.listar().expect("listar");
        assert_eq!(todas.len(), 1, "la ajena no se registra");
        assert_eq!(
            todas[0].nombre, "Original",
            "un nombre vacío no borra el que había"
        );
        assert_eq!(todas[0].progreso, 42.0);
        assert_eq!(todas[0].tamano, Some(10));
        assert_eq!(todas[0].ruta.as_deref(), Some("/tmp/x"));
    }

    #[test]
    fn lo_dado_por_limpio_sin_mirarlo_entero_se_repasa_una_vez() {
        let ruta = std::env::temp_dir().join(format!("undaload-limpio-{}.db", std::process::id()));
        let _ = std::fs::remove_file(&ruta);
        let fuentes = ["clamscan".to_string()];
        let store = Store::abrir(&ruta).expect("store");
        for (huella, veredicto) in [
            ("a", VeredictoMalware::Limpio),
            ("b", VeredictoMalware::Malware),
        ] {
            store
                .guardar_en_cache(huella, veredicto, &fuentes)
                .expect("guardar");
        }
        let veredicto = |infohash: &str, archivo: &str, resultado, escaner: &str| Veredicto {
            infohash: infohash.into(),
            archivo: archivo.into(),
            resultado,
            escaner: escaner.into(),
        };
        let limpio = VeredictoMalware::Limpio;
        for v in [
            veredicto("entera", "1", limpio, "clamscan"),
            veredicto("entera", "2", limpio, "clamscan"),
            veredicto("a medias", "1", limpio, "clamscan"),
            veredicto("dudosa", "1", limpio, "clamscan"),
            veredicto("dudosa", "2", VeredictoMalware::Desconocido, "yara"),
        ] {
            store.alta_veredicto(&v).expect("veredicto");
        }
        for (infohash, terminado) in [("entera", true), ("a medias", false), ("dudosa", true)] {
            store
                .guardar_analisis(&EstadoAnalisis {
                    infohash: infohash.into(),
                    terminado,
                    esperados: 2,
                    mirados: 2,
                    errores: vec![],
                })
                .expect("análisis");
        }
        // Como la dejaba una versión anterior.
        store
            .db()
            .pragma_update(None, "user_version", 0)
            .expect("de antes");
        drop(store);

        let store = Store::abrir(&ruta).expect("actualizada");
        assert!(store.leer_cache("a").expect("leer").is_none());
        assert!(store.leer_cache("b").expect("leer").is_some());
        let pendientes = HashSet::from(["entera".to_owned()]);
        assert_eq!(store.por_repasar().expect("pendientes"), pendientes);
        // Mientras tanto conserva su resultado; lo demás se mira entero otra vez.
        assert_eq!(store.veredictos("entera").expect("leer").len(), 2);
        assert!(store.veredictos("a medias").expect("leer").is_empty());

        // Se mira uno, el otro ya no está, y se da por acabada.
        store
            .guardar_en_cache("a", limpio, &fuentes)
            .expect("mirada otra vez");
        store
            .alta_veredicto(&veredicto("entera", "1", limpio, "clamscan"))
            .expect("mirado");
        assert_eq!(store.por_repasar().expect("pendientes"), pendientes);
        store.repasada("entera").expect("repasada");
        drop(store);

        let store = Store::abrir(&ruta).expect("otra vez");
        assert!(store.por_repasar().expect("pendientes").is_empty());
        assert!(store.leer_cache("a").expect("leer").is_some());
        assert_eq!(store.veredictos("entera").expect("leer").len(), 1);
        drop(store);
        let _ = std::fs::remove_file(&ruta);
    }

    #[test]
    fn una_base_de_antes_conserva_su_prioridad() {
        let ruta = std::env::temp_dir().join(format!("undaload-prio-{}.db", std::process::id()));
        let _ = std::fs::remove_file(&ruta);
        let vieja = Connection::open(&ruta).expect("abrir");
        vieja
            .execute_batch(&format!(
                "CREATE TABLE prioridad_archivo (infohash TEXT PRIMARY KEY, indice INTEGER NOT NULL,
                 seleccion_previa_json TEXT);
                 INSERT INTO prioridad_archivo VALUES ('{HASH}', 3, '[1,3]');"
            ))
            .expect("tabla de antes");
        drop(vieja);
        let store = Store::abrir(&ruta).expect("store");
        assert_eq!(
            store.prioridad_archivo(HASH).expect("leer"),
            Some((vec![3], Some(vec![1, 3])))
        );
        drop(store);
        let _ = std::fs::remove_file(&ruta);
    }

    #[test]
    fn se_recuerda_por_donde_va_cada_archivo_hasta_quitar_la_descarga() {
        let ruta = std::env::temp_dir().join(format!("undaload-vistas-{}.db", std::process::id()));
        let _ = std::fs::remove_file(&ruta);
        let store = Store::abrir(&ruta).expect("store");
        let en = |segundo, retraso| Vista { segundo, retraso };
        assert_eq!(store.vista(HASH, 3).expect("leer"), None);
        store
            .guardar_vista(HASH, 3, en(2_536.0, -0.4), 20)
            .expect("guardar");
        store
            .guardar_vista(HASH, 4, en(10.0, 0.0), 21)
            .expect("otro archivo");
        // Uno anterior que llega tarde no pisa al último.
        store
            .guardar_vista(HASH, 3, en(5.0, 0.0), 19)
            .expect("guardar");
        // Reparar una base dañada los conserva.
        let apertura = store.recuperar_base().expect("recuperar").expect("copia");
        let Apertura::Reparada(Rescate {
            copia: Some(copia),
            entera: true,
            ..
        }) = apertura
        else {
            panic!("{apertura:?}");
        };
        drop(store);
        let store = Store::abrir(&ruta).expect("reabrir");
        assert_eq!(store.vista(HASH, 3).expect("leer"), Some(en(2_536.0, -0.4)));
        assert_eq!(store.vista(HASH, 4).expect("leer"), Some(en(10.0, 0.0)));
        assert_eq!(
            store.ultima_vista(HASH).expect("leer"),
            Some((4, en(10.0, 0.0)))
        );
        // Los de antes se ordenaban con la hora: aunque el reloj se atrase, manda el de ahora.
        assert_eq!(store.siguiente_orden(), 22);
        store
            .guardar_vista(HASH, 4, en(70.0, 0.0), store.siguiente_orden())
            .expect("guardar");
        assert_eq!(store.vista(HASH, 4).expect("leer"), Some(en(70.0, 0.0)));
        store.quitar(HASH).expect("quitar");
        assert_eq!(store.vista(HASH, 3).expect("leer"), None);
        assert_eq!(store.ultima_vista(HASH).expect("leer"), None);
        drop(store);
        let _ = std::fs::remove_file(copia);
        let _ = std::fs::remove_file(&ruta);
    }

    #[test]
    fn una_base_de_antes_admite_ajustes_por_torrent_y_los_recuerda() {
        let ruta = std::env::temp_dir().join(format!("undaload-ajustes-{}.db", std::process::id()));
        let _ = std::fs::remove_file(&ruta);
        let vieja = Connection::open(&ruta).expect("abrir");
        vieja
            .execute_batch(&format!(
                "CREATE TABLE downloads (infohash TEXT PRIMARY KEY, nombre TEXT NOT NULL,
                 motor TEXT NOT NULL, estado TEXT NOT NULL, progreso REAL NOT NULL DEFAULT 0,
                 tamano INTEGER, ruta TEXT);
                 INSERT INTO downloads VALUES ('{HASH}', 'vieja', 'rqbit', 'completada', 100, 4, NULL);"
            ))
            .expect("base de antes");
        drop(vieja);

        let store = Store::abrir(&ruta).expect("store");
        assert_eq!(
            store.obtener(HASH).expect("leer").expect("fila").nombre,
            "vieja"
        );
        assert_eq!(
            store.ajustes_torrent(HASH).expect("leer"),
            AjustesTorrent::default()
        );
        let regla = ReglaCompartir::Propia {
            ratio: Some(1.5),
            tiempo: Some(Duration::from_secs(3600)),
        };
        let limites = LimitesTorrent {
            bajada: None,
            subida: NonZeroU32::new(100_000),
        };
        store.guardar_regla(HASH, regla).expect("regla");
        store.guardar_limites(HASH, limites).expect("límites");
        store
            .guardar_publicos(HASH, &["udp://a.example:80".into()])
            .expect("públicos");
        store.guardar_nombre(HASH, "El mío").expect("nombre");
        // Dos arranques del motor: su contador de subida vuelve a empezar y la suma no.
        let clave = format!("rqbit:{HASH}");
        store
            .registrar_trafico(3600, &clave, 4, Some(700))
            .expect("antes");
        store
            .registrar_trafico(3600, &clave, 4, Some(300))
            .expect("después");
        drop(store);

        let store = Store::abrir(&ruta).expect("reabrir");
        let guardado = store.ajustes_torrent(HASH).expect("leer");
        assert_eq!(guardado.regla, regla);
        assert_eq!(guardado.limites, limites);
        assert_eq!(guardado.publicos, ["udp://a.example:80"]);
        assert_eq!(guardado.nombre.as_deref(), Some("El mío"));
        assert_eq!(guardado.subido, 1000);
        assert_eq!(store.todos_ajustes().expect("todos").len(), 1);

        store.quitar(HASH).expect("quitar");
        assert_eq!(
            store.ajustes_torrent(HASH).expect("leer"),
            AjustesTorrent::default()
        );
        drop(store);
        let _ = std::fs::remove_file(&ruta);
    }

    #[test]
    fn lo_que_se_deja_para_el_final_se_recuerda_y_se_va_con_su_descarga() {
        let store = Store::en_memoria().expect("store");
        assert!(store.al_final(HASH).expect("nada").is_empty());
        store.dejar_al_final(HASH, &[2, 5]).expect("dos");
        store.dejar_al_final(HASH, &[5]).expect("uno");
        assert_eq!(store.al_final(HASH).expect("leer"), [5]);
        assert_eq!(
            store.todos_al_final().expect("todos"),
            [(HASH.to_owned(), vec![5])]
        );
        store.quitar(HASH).expect("quitar");
        assert!(store.todos_al_final().expect("nada").is_empty());
    }

    #[test]
    fn prioridad_archivo_y_compartidos_propios_persisten_y_se_limpian() {
        let store = Store::en_memoria().expect("store");
        assert!(store.prioridad_archivo(HASH).expect("vacio").is_none());
        store
            .guardar_prioridad_archivo(HASH, &[2, 3], Some(&[0, 2, 3]))
            .expect("guardar prio");
        assert_eq!(
            store.prioridad_archivo(HASH).expect("leer prio"),
            Some((vec![2, 3], Some(vec![0, 2, 3])))
        );
        store
            .guardar_prioridad_archivo(HASH, &[1], None)
            .expect("guardar prio todos");
        assert_eq!(
            store.todas_prioridades_archivo().expect("todas"),
            vec![(HASH.to_string(), vec![1], None)]
        );
        store
            .registrar_compartido_propio(
                HASH,
                Some(Path::new("/tmp/comp/h")),
                Some("ed2k://|file|a|1|AB|/"),
            )
            .expect("registrar");
        assert!(store.es_compartido_propio(HASH).expect("es propio"));
        assert_eq!(
            store.compartido_propio(HASH).expect("comp"),
            Some((
                Some(PathBuf::from("/tmp/comp/h")),
                Some("ed2k://|file|a|1|AB|/".to_string())
            ))
        );
        store.quitar(HASH).expect("quitar");
        assert!(store.prioridad_archivo(HASH).expect("borrada").is_none());
        assert!(!store.es_compartido_propio(HASH).expect("borrado"));
    }

    /// En un disco sin sitio, cada cosa que se guarda queda entera o como estaba. Se prueba con distintos
    /// restos, para que se acabe en cada punto.
    #[test]
    fn con_el_disco_lleno_nada_se_guarda_a_medias() {
        let raiz = std::env::temp_dir().join(format!("undaload-sin-sitio-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&raiz);
        std::fs::create_dir_all(&raiz).expect("carpeta");
        let disco = crate::manager::pruebas::Disco::montar(&raiz);
        let base = disco.0.join("undaload.db");
        let lista = disco.0.join("lista.json");
        // Lo bastante grandes para que no quepan en las páginas que ya hay.
        let (viejo, nuevo) = ("v".repeat(20_000), "n".repeat(60_000));
        let ficha = descarga();
        let otra = Descarga {
            infohash: "b".repeat(40),
            ..descarga()
        };
        let ajustes = AjustesTorrent {
            nombre: Some(nuevo.clone()),
            ..AjustesTorrent::default()
        };
        let alta = AltaEntera {
            ficha: &otra,
            ajustes: &ajustes,
            elegidos: Some(&[1]),
            en_disco: Some(9),
        };
        let apunte = format!(r#"{{"por_dar":"{nuevo}"}}"#);
        let quedan = Quedan {
            nombre: Some(nuevo.clone()),
            ruta: Some("/otra".into()),
            ..Quedan::default()
        };
        let mut fallos = [0; 4];
        for libre in (0..60).map(|n| n * 4_096) {
            let store = Store::abrir(&base).expect("abrir");
            store.alta(&ficha).expect("ficha");
            store.empezar_cambio(HASH, &viejo).expect("apunte");
            crate::guardado::guardar(&lista, viejo.as_bytes()).expect("lista");
            let relleno = disco.llenar(libre);

            if store.cambiar_apunte(HASH, &nuevo).is_err() {
                fallos[0] += 1;
                assert_eq!(
                    store.a_medias(HASH).expect("leer").as_deref(),
                    Some(&*viejo)
                );
            }
            if store.alta_por_acabar(&alta, &apunte).is_err() {
                fallos[1] += 1;
                assert!(store.obtener(&otra.infohash).expect("leer").is_none());
                assert_eq!(
                    store.ajustes_torrent(&otra.infohash).expect("leer"),
                    AjustesTorrent::default()
                );
                assert!(store.seleccion(&otra.infohash).expect("leer").is_none());
                assert!(store.a_medias(&otra.infohash).expect("leer").is_none());
            }
            let apuntado = store.a_medias(HASH).expect("leer");
            if store.terminar_cambio(HASH, &quedan).is_err() {
                fallos[2] += 1;
                assert_eq!(
                    store.a_medias(HASH).expect("leer"),
                    apuntado,
                    "sigue a medias"
                );
                assert_eq!(
                    store.obtener(HASH).expect("leer").expect("ficha").nombre,
                    ficha.nombre
                );
            }
            if crate::guardado::guardar(&lista, nuevo.as_bytes()).is_err() {
                fallos[3] += 1;
                assert!(std::fs::read(&lista).expect("leer") == viejo.as_bytes());
            }
            disco.vaciar(&relleno);
            assert_eq!(store.dano().expect("mirar"), None, "{libre}");
            store.terminar_cambio(HASH, &quedan).expect("con sitio");
            drop(store);
            for archivo in std::fs::read_dir(&disco.0).expect("leer").flatten() {
                if archivo
                    .file_name()
                    .to_string_lossy()
                    .starts_with("undaload.db")
                {
                    std::fs::remove_file(archivo.path()).expect("de cero");
                }
            }
        }
        assert!(
            fallos.iter().all(|f| *f > 0),
            "no ha faltado sitio: {fallos:?}"
        );
        drop(disco);
        let _ = std::fs::remove_dir_all(raiz);
    }
}
