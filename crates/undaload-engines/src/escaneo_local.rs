//! Scan local barato del gate (paso 3): `clamscan` (se lanza para cada tanda, o espera un rato: `despierto.rs`) +
//! reglas YARA-X (yara-x 1.25.0, sin subprocess) y escaneo de miembros de contenedores vía bsdtar.
//!
//! YARA-X compila las reglas una vez y escanea con `scan_file` (mmap para archivos >32 MiB, sin
//! cargar el archivo en memoria). clamscan es opcional: sin binario en el PATH o si sale con error
//! (código distinto de 0/1, p.ej. 2 sin base de firmas), el resultado es parcial / no analizado y
//! nunca se da por limpio. El set por defecto aporta **indicios** (cabecera PE real con `PE\0\0`
//! en `e_lfanew` y texto de bait); ampliable con reglas propias vía [`EscaneoYara::nueva`] o
//! [`EscaneoYara::de_archivo`].
//!
//! Los contenedores (`TipoArchivo::Archivo`) se extraen con bsdtar a una carpeta temporal con
//! guarda `Drop` (se limpia siempre, también con error), sin seguir enlaces simbólicos y con
//! límites de bytes, miembros, profundidad, tiempo y espacio libre en disco frente a bombas de
//! descompresión. Se abren también los que lleven dentro, y al final se mira todo junto: cada
//! `clamscan` tarda segundos en cargar sus firmas.
//!
//! Las imágenes de disco las abre 7-Zip, encerrado y sin montarlas. ClamAV dice «OK» de un DMG con
//! APFS, LZFSE o LZMA sin haber visto nada de lo que lleva.

use std::{
    borrow::Cow,
    collections::{BTreeSet, HashMap},
    fs,
    io::{BufRead, BufReader, Read, Write},
    os::unix::{
        fs::{DirBuilderExt, PermissionsExt},
        process::CommandExt,
    },
    path::{Path, PathBuf},
    process::{Child, Command, ExitStatus, Stdio},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use crate::Result;
use crate::abridor::{Abridor, Como, FALTAN, Marcha, NOTA_DANADO, SIN_7ZZ};
use crate::despierto::{self, RUTA_MAXIMA};
use crate::firmas::{EstadoFirmas, Firmas, ruta_absoluta};
use crate::politica::TipoArchivo;
use crate::presupuesto::{self, OCUPADO, Presupuesto, Reserva};
use undaload_sistema::caja::{Caja, Permisos};

/// Reglas YARA-X por defecto del gate (indicios de ejecutable PE real y texto de bait).
pub const REGLAS_POR_DEFECTO: &str = r#"rule CabeceraEjecutablePE {
    meta:
        description = "Ejecutable PE de Windows: cabecera MZ (4D 5A 90 00) y firma PE\0\0 en e_lfanew"
        severidad = "indicio"
    strings:
        $mz = { 4D 5A 90 00 }
    condition:
        filesize >= 0x40
        and $mz at 0
        and uint32(0x3C) >= 0x40
        and uint32(0x3C) <= filesize - 4
        and uint32(uint32(0x3C)) == 0x00004550
}

rule BaitDeTorrent {
    meta:
        description = "Texto de bait de torrents falsos (indicio, nunca malware por sí solo)"
        severidad = "indicio"
    strings:
        $bait = "bait" fullword nocase
        $torrent = "torrent" nocase
        $falso = "fake" fullword nocase
    condition:
        // Una nota corta: «bait» es una palabra corriente y sale en cualquier libro en inglés.
        filesize < 64KB and $bait and ($torrent or $falso)
}
"#;

/// Profundidad máxima de contenedores anidados al escanear miembros.
const PROFUNDIDAD_MAX: usize = 8;
/// Límite total de bytes extraídos por contenedor (4 GiB).
const MAX_BYTES_EXTRAIDOS: u64 = 4 * 1024 * 1024 * 1024;
/// Cuántas veces lo que ocupa puede medir abierto algo grande. La imagen de una tarjeta, casi vacía, crece
/// cinco o diez; una bomba, miles.
const CRECE: u64 = 12;
/// Límite total de miembros extraídos por contenedor.
const MAX_MIEMBROS_EXTRAIDOS: usize = 20_000;
/// Lo más que se saca nunca de un archivo, ocupe lo que ocupe.
const TECHO_BYTES: u64 = presupuesto::TECHO;
/// Lo más que se tarda nunca en abrir uno.
const TECHO_TIEMPO: Duration = Duration::from_secs(60 * 60);
/// Lo que se dedica como mucho a abrir los libros que vengan en un comprimido.
const TIEMPO_LIBROS: Duration = Duration::from_secs(30 * 60);
/// Tiempo máximo de ejecución de `bsdtar` por contenedor.
const TIEMPO_MAX_EXTRACCION: Duration = Duration::from_secs(60);
/// Bytes por segundo de un disco externo lento, para calcular lo que tarda en abrirse algo grande.
const LECTURA_LENTA: u64 = 40 * 1024 * 1024;
/// Espacio libre mínimo adicional exigido en disco tras extraer (64 MiB).
const MARGEN_DISCO_MINIMO: u64 = 64 * 1024 * 1024;
/// Número máximo de archivos agrupados en cada invocación `clamscan --file-list`.
const TAMANO_LOTE_CLAMSCAN: usize = 5_000;
/// Lo que pueden sumar los nombres de lo que se deja leer a cada `clamscan`: van en su orden, que tiene un tope.
const NOMBRES_POR_ORDEN: usize = 100_000;

/// Lo más grande que ClamAV sabe mirar (2 GiB - 1).
pub const MAXIMO_CLAMSCAN: u64 = 2_147_483_647;
/// Lo que ClamAV llega a mirar dentro de un archivo que lleva otros dentro.
pub const MAXIMO_DENTRO_CLAMSCAN: u64 = 4_000_000_000;
/// Milisegundos que puede dedicar a un archivo.
const TIEMPO_CLAMSCAN_MS: u32 = 15 * 60 * 1000;
/// Lo mismo de fondo: cuenta el reloj, y con lo que sobra del Mac tarda varias veces más.
const TIEMPO_CLAMSCAN_FONDO_MS: u32 = 3 * 60 * 60 * 1000;
/// Con lo que ClamAV avisa de que no lo ha mirado entero. No es una detección.
const AVISO_LIMITE: &str = "Heuristics.Limits.Exceeded";
/// Con lo que avisa de que lleva dentro algo con contraseña. Tampoco es una detección.
const AVISO_CIFRADO: &str = "Heuristics.Encrypted";
/// Lo que se deja sacado a la vez para mirar varios comprimidos juntos.
const MAXIMO_JUNTOS: u64 = 2 * 1024 * 1024 * 1024;
/// Hasta qué tamaño se pasa también el comprimido tal cual, además de lo que lleva: hay firmas del
/// paquete entero. Los que hacen daño son pequeños, y abrirlo otra vez tarda.
const MAXIMO_PAQUETE: u64 = 100 * 1024 * 1024;
/// Contador para garantizar nombres únicos de carpeta temporal dentro del mismo proceso.
static CONTADOR_TEMP: AtomicU64 = AtomicU64::new(0);

const TEMPORAL_CLAMSCAN: &str = "undaload-clamscan";
const TEMPORAL_LISTA: &str = "undaload-clamscan-lista";
pub(crate) const TEMPORAL_MIEMBROS: &str = "undaload-gate-miembros";
pub(crate) const TEMPORAL_COPIA: &str = "undaload-gate-copia";
/// Donde van juntas las copias de los que se miran a la vez.
pub(crate) const TEMPORAL_TANDA: &str = "undaload-gate-tanda";
pub(crate) const TEMPORAL_DE_RATO: &str = "undaload-de-rato";
pub(crate) const TEMPORAL_TARJETA: &str = "undaload-de-la-tarjeta";

/// Guarda RAII para carpetas temporales: siempre intenta eliminarla al salir del ámbito.
#[derive(Debug)]
pub(crate) struct CarpetaTemporal {
    ruta: PathBuf,
    /// El sitio que ocupa lo que se ha sacado en ella. Se suelta al borrarla.
    sitio: Option<Reserva>,
}

impl CarpetaTemporal {
    pub(crate) fn crear(prefijo: &str) -> Result<Self> {
        Self::crear_en(&std::env::temp_dir(), prefijo)
    }

    pub(crate) fn crear_en(donde: &Path, prefijo: &str) -> Result<Self> {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or_default();
        let seq = CONTADOR_TEMP.fetch_add(1, Ordering::Relaxed);
        let ruta = donde.join(format!("{prefijo}-{}-{nanos}-{seq}", std::process::id()));
        fs::create_dir_all(donde)?;
        // Nace cerrada, y si ya había algo con ese nombre no se usa: podría ser de otro.
        fs::DirBuilder::new().mode(0o700).create(&ruta)?;
        Ok(Self { ruta, sitio: None })
    }

    /// Una en la que cabe un enchufe con nombre de una letra. La carpeta temporal la dice el entorno: si es larga, va en la de macOS.
    pub(crate) fn para_enchufes(prefijo: &str) -> Result<Self> {
        Self::para_enchufes_en(&std::env::temp_dir(), prefijo)
    }

    fn para_enchufes_en(donde: &Path, prefijo: &str) -> Result<Self> {
        let suya = Self::crear_en(donde, prefijo)?;
        if suya.ruta.as_os_str().len() + "/x".len() <= RUTA_DE_ENCHUFE {
            return Ok(suya);
        }
        Self::crear_en(Path::new(TEMPORAL_CORTA), prefijo)
    }

    pub(crate) fn ruta(&self) -> &Path {
        &self.ruta
    }
}

/// Lo más larga que puede ser en macOS la ruta de un enchufe, en bytes.
const RUTA_DE_ENCHUFE: usize = 103;
/// La temporal de macOS, que es de todos: lo de la app lleva su propia carpeta, que solo abre la persona.
const TEMPORAL_CORTA: &str = "/private/tmp";

/// Lo de paso que no es una [`CarpetaTemporal`], de cualquier parte de la app: detrás llevan el número del proceso.
const DE_PASO: [&str; 8] = [
    "undaload-copia-",
    "undaload-de-otras-",
    "undaload-de-web-",
    "undaload-previa-",
    "undaload-recibos-",
    "undaload-taller-",
    // Donde iban antes de tener sitio propio lo sacado de un comprimido y lo que suena de un documento.
    "undaload-visor-",
    ".undaload-",
];

/// Borra lo que dejó en la carpeta temporal una app que se cerró de golpe: un comprimido abierto o una imagen a medio
/// analizar ocupan gigas, y las copias de las bases de otras apps llevan cosas de la persona.
pub fn recoger_temporales() {
    let donde = std::iter::once(std::env::temp_dir()).chain(crate::de_rato::cache_del_mac());
    // En la que es de todos, solo lo que pone la app.
    let suyo = |e: &fs::DirEntry| {
        let nombre = e.file_name();
        nombre.to_string_lossy().starts_with(TEMPORAL_DE_RATO)
    };
    let en_la_corta = fs::read_dir(TEMPORAL_CORTA).into_iter().flatten().flatten();
    let todas = donde.flat_map(fs::read_dir).flatten().flatten();
    for entrada in todas.chain(en_la_corta.filter(suyo)) {
        let nombre = entrada.file_name();
        let Some(pid) = nombre.to_str().and_then(proceso_de_temporal) else {
            continue;
        };
        let vive = Command::new("/bin/kill")
            .args(["-0", &pid.to_string()])
            .stderr(Stdio::null())
            .status();
        if vive.is_ok_and(|s| !s.success()) {
            if entrada.file_type().is_ok_and(|t| t.is_dir()) {
                borrar_entera(&entrada.path());
            } else {
                let _ = fs::remove_file(entrada.path());
            }
        }
    }
}

/// El proceso que creó una [`CarpetaTemporal`], por su nombre; nada si no es una de ellas.
fn proceso_de_temporal(nombre: &str) -> Option<u32> {
    // Un torrent mientras se añade: «undaload-501-0.torrent».
    if let Some(suyo) = nombre
        .strip_prefix("undaload-")
        .and_then(|n| n.strip_suffix(".torrent"))
    {
        let (pid, cual) = suyo.split_once('-')?;
        cual.parse::<u32>().ok()?;
        return pid.parse().ok();
    }
    if let Some((prefijo, resto)) = DE_PASO
        .iter()
        .find_map(|p| Some((*p, nombre.strip_prefix(p)?)))
    {
        // Los ocultos dicen antes para qué eran.
        let suyo = match prefijo {
            ".undaload-" => resto.split_once('-')?.1,
            _ => resto,
        };
        let (pid, cual) = suyo.split_once('-')?;
        return pid.parse().ok().filter(|_| !cual.is_empty());
    }
    let resto = [
        TEMPORAL_LISTA,
        TEMPORAL_CLAMSCAN,
        TEMPORAL_MIEMBROS,
        TEMPORAL_COPIA,
        TEMPORAL_TANDA,
        TEMPORAL_DE_RATO,
        TEMPORAL_TARJETA,
    ]
    .iter()
    .find_map(|p| nombre.strip_prefix(p)?.strip_prefix('-'))?;
    let partes: Vec<&str> = resto.split('-').collect();
    let [pid, nanos, seq] = partes[..] else {
        return None;
    };
    nanos.parse::<u128>().ok()?;
    seq.parse::<u64>().ok()?;
    pid.parse().ok()
}

/// Borra una carpeta de análisis. Las de una ISO salen como de solo lectura, y así no se puede.
fn borrar_entera(carpeta: &Path) {
    if fs::remove_dir_all(carpeta).is_err() {
        dejar_escribir(carpeta);
        let _ = fs::remove_dir_all(carpeta);
    }
}

fn dejar_escribir(carpeta: &Path) {
    // En su lugar puede haber un enlace, y lo de detrás no se toca.
    if !fs::symlink_metadata(carpeta).is_ok_and(|m| m.is_dir()) {
        return;
    }
    let _ = fs::set_permissions(carpeta, fs::Permissions::from_mode(0o700));
    for entrada in fs::read_dir(carpeta).into_iter().flatten().flatten() {
        // `file_type` no sigue enlaces: no se toca nada de fuera.
        if entrada.file_type().is_ok_and(|t| t.is_dir()) {
            dejar_escribir(&entrada.path());
        }
    }
}

impl Drop for CarpetaTemporal {
    fn drop(&mut self) {
        borrar_entera(&self.ruta);
    }
}

/// Límites de extracción de contenedores (defensa frente a bombas de descompresión).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LimitesExtraccion {
    /// Bytes totales máximos extraídos (acumulados entre contenedores anidados).
    pub max_bytes: u64,
    /// Número máximo de miembros extraídos (acumulados entre contenedores anidados).
    pub max_miembros: usize,
    /// Profundidad máxima de contenedores anidados.
    pub max_profundidad: usize,
    /// Tiempo máximo de ejecución de `bsdtar` (se mata al superarlo).
    pub tiempo_max: Duration,
    /// Espacio libre adicional mínimo que debe quedar en disco tras extraer.
    pub margen_disco: u64,
}

impl LimitesExtraccion {
    /// Límites por defecto de Undaload (4 GiB, 20.000 miembros, profundidad 8, 60 s).
    #[must_use]
    pub const fn por_defecto() -> Self {
        Self {
            max_bytes: MAX_BYTES_EXTRAIDOS,
            max_miembros: MAX_MIEMBROS_EXTRAIDOS,
            max_profundidad: PROFUNDIDAD_MAX,
            tiempo_max: TIEMPO_MAX_EXTRACCION,
            margen_disco: MARGEN_DISCO_MINIMO,
        }
    }

    /// Los de [`Self::por_defecto`], y más margen para lo que ya ocupa mucho sin abrir: una bomba
    /// multiplica su tamaño por mucho más. Con un techo: por grande que sea, no llena el disco.
    #[must_use]
    pub(crate) fn para(archivo: &Path) -> Self {
        // De uno partido cuentan todos sus trozos.
        let bytes = crate::trozos::de(archivo).map_or_else(
            || fs::metadata(archivo).map_or(0, |m| m.len()),
            |c| c.bytes(),
        );
        let base = Self::por_defecto();
        Self {
            max_bytes: bytes
                .saturating_mul(CRECE)
                .clamp(base.max_bytes, TECHO_BYTES),
            tiempo_max: Duration::from_secs(bytes / LECTURA_LENTA)
                .clamp(base.tiempo_max, TECHO_TIEMPO),
            ..base
        }
    }

    /// Lo que tiene que quedar libre al sacar `bytes`: algo grande no apura el disco, y algo pequeño se abre
    /// aunque quede poco.
    pub(crate) fn margen(self, bytes: u64) -> u64 {
        self.margen_disco
            .max(bytes.min(crate::salud::ESPACIO_MINIMO_BYTES))
    }
}

/// Acumulador compartido entre niveles recursivos de extracción.
#[derive(Clone, Copy)]
pub(crate) struct EstadoExtraccion {
    bytes: u64,
    miembros: usize,
    pub(crate) presupuesto: &'static Presupuesto,
}

impl EstadoExtraccion {
    pub(crate) fn nuevo(presupuesto: &'static Presupuesto) -> Self {
        Self {
            bytes: 0,
            miembros: 0,
            presupuesto,
        }
    }
}

/// Resultado de ejecutar una regla YARA-X clasificado entre detecciones reales e indicios.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HallazgosYara {
    /// Reglas que implican detección directa de malware.
    pub detecta: Vec<String>,
    /// Reglas informativas/riesgo (`meta: severidad = "indicio"`), no malware por sí solas.
    pub indicios: Vec<String>,
}

/// Cómo se llama la de [`REGLAS_MODELOS`].
pub(crate) const REGLA_DE_MODELOS: &str = "ModeloQueEjecutaOrdenes";

/// Órdenes metidas en un modelo de IA de los que se cargan con pickle: Python las ejecuta al abrirlo. Solo se
/// pasan por los modelos, porque un libro sobre seguridad puede traerlas escritas.
const REGLAS_MODELOS: &str = r#"rule ModeloQueEjecutaOrdenes {
    meta:
        description = "Un pickle que llama al sistema al cargarse"
    strings:
        $a = /c(posix|nt|os)\n(system|popen|execv|execve|spawnv)\n/
        $b = /csubprocess\n(Popen|call|run|check_output|check_call)\n/
        $c = /c(__builtin__|builtins)\n(eval|exec)\n/
        $d = /\x8c(\x05posix|\x02nt|\x02os)(\x94)?\x8c[\x01-\x14](system|popen|execv|execve|spawnv)/
        $e = /\x8c\x0asubprocess(\x94)?\x8c[\x01-\x14](Popen|call|run|check_output|check_call)/
        $f = /\x8c\x08builtins(\x94)?\x8c\x04(eval|exec)/
    condition:
        any of them
}
"#;

/// A las reglas de la app les basta con el principio: miran notas cortas y cabeceras. Leer entero un vídeo
/// de 50 GB no encontraría nada más.
pub(crate) const PRINCIPIO_YARA: u64 = 4 * 1024 * 1024;

/// Escáner YARA-X: compila un set de reglas y devuelve las que matchean.
pub struct EscaneoYara {
    rules: yara_x::Rules,
    /// Hasta dónde se lee un archivo grande; nada si hay que leerlo entero.
    principio: Option<u64>,
}

impl EscaneoYara {
    /// Set por defecto ([`REGLAS_POR_DEFECTO`], indicios de PE real y bait).
    pub fn por_defecto() -> Self {
        Self {
            principio: Some(PRINCIPIO_YARA),
            ..Self::nueva(REGLAS_POR_DEFECTO).expect("reglas por defecto")
        }
    }

    fn de_modelos() -> &'static Self {
        static REGLAS: std::sync::OnceLock<EscaneoYara> = std::sync::OnceLock::new();
        REGLAS.get_or_init(|| Self::nueva(REGLAS_MODELOS).expect("reglas de modelos"))
    }

    /// Compila `reglas` (código YARA con una o varias reglas).
    pub fn nueva(reglas: &str) -> Result<Self> {
        let mut compiler = yara_x::Compiler::new();
        compiler.add_source(reglas)?;
        Ok(Self {
            rules: compiler.build(),
            principio: None,
        })
    }

    /// Compila las reglas de un archivo YARA (`.yar`/`.yara`).
    pub fn de_archivo(ruta: &Path) -> Result<Self> {
        let reglas = fs::read_to_string(ruta)?;
        Self::nueva(&reglas)
    }

    /// Identificadores de todas las reglas que matchean en `bytes` (detecciones e indicios).
    #[cfg(test)]
    pub fn escanear_bytes(&self, bytes: &[u8]) -> Result<Vec<String>> {
        let h = self.escanear_bytes_clasificado(bytes)?;
        Ok(h.detecta.into_iter().chain(h.indicios).collect())
    }

    /// Hallazgos de `bytes` separados entre detecciones reales e indicios.
    pub fn escanear_bytes_clasificado(&self, bytes: &[u8]) -> Result<HallazgosYara> {
        let mut scanner = yara_x::Scanner::new(&self.rules);
        let resultados = scanner.scan(bytes)?;
        Ok(clasificar_yara(&resultados))
    }

    /// Identificadores de todas las reglas que matchean en `ruta` (`scan_file`: mmap para
    /// >32 MiB, sin cargar el archivo en memoria).
    pub fn escanear_archivo(&self, ruta: &Path) -> Result<Vec<String>> {
        let h = self.escanear_archivo_clasificado(ruta)?;
        Ok(h.detecta.into_iter().chain(h.indicios).collect())
    }

    /// Hallazgos de `ruta` separados entre detecciones reales e indicios.
    pub fn escanear_archivo_clasificado(&self, ruta: &Path) -> Result<HallazgosYara> {
        if let Some(principio) = self.principio
            && fs::metadata(ruta)?.len() > principio
        {
            let mut inicio = Vec::new();
            fs::File::open(ruta)?
                .take(principio)
                .read_to_end(&mut inicio)?;
            return self.escanear_bytes_clasificado(&inicio);
        }
        let mut scanner = yara_x::Scanner::new(&self.rules);
        let resultados = scanner.scan_file(ruta)?;
        Ok(clasificar_yara(&resultados))
    }
}

impl EscaneoYara {
    /// Mira `ruta` y apunta lo que encuentra; en un modelo, también las órdenes que lleve.
    fn apuntar(&self, ruta: &Path, r: &mut ReporteEscaneo) -> Result<()> {
        let h = self.escanear_archivo_clasificado(ruta)?;
        r.detecta.extend(h.detecta);
        r.indicios.extend(h.indicios);
        if TipoArchivo::de(ruta) == TipoArchivo::Modelo {
            r.detecta.extend(Self::de_modelos().escanear_archivo(ruta)?);
        }
        Ok(())
    }
}

fn clasificar_yara(resultados: &yara_x::ScanResults<'_, '_>) -> HallazgosYara {
    let mut detecta = Vec::new();
    let mut indicios = Vec::new();
    for rule in resultados.matching_rules() {
        let es_indicio = rule.metadata().any(|(clave, valor)| {
            clave == "severidad" && matches!(valor, yara_x::MetaValue::String("indicio"))
        });
        if es_indicio {
            indicios.push(rule.identifier().to_string());
        } else {
            detecta.push(rule.identifier().to_string());
        }
    }
    HallazgosYara { detecta, indicios }
}

/// Estado de un archivo tras ser evaluado por `clamscan`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EstadoClamscan {
    /// Código 0: analizado sin detecciones.
    Limpio,
    /// Código 1 con líneas `FOUND`: infectado con las firmas indicadas.
    Infectado(Vec<String>),
    /// Cualquier otro código, señal o salida inconsistente: no analizado.
    NoAnalizado(String),
    /// Pasa de lo que ClamAV sabe mirar.
    DemasiadoGrande,
}

/// Separa lo detectado de los avisos de límite. Con aviso y sin nada detectado, no se ha mirado.
fn con_limites(encontrado: Vec<String>) -> EstadoClamscan {
    let (limites, detecta): (Vec<_>, Vec<_>) = encontrado
        .into_iter()
        .partition(|d| d.starts_with(AVISO_LIMITE) || d.starts_with(AVISO_CIFRADO));
    if detecta.is_empty() && !limites.is_empty() {
        if limites.iter().any(|l| l.starts_with(AVISO_CIFRADO)) {
            return EstadoClamscan::NoAnalizado(NOTA_CLAVE.to_owned());
        }
        // Por tiempo puede ser que el Mac estuviera ocupado; por lo demás, siempre saldrá igual.
        let por_tiempo = limites.iter().any(|l| l.contains("MaxScanTime"));
        EstadoClamscan::NoAnalizado(
            if por_tiempo {
                "El antivirus no llegó a revisarlo entero"
            } else {
                NOTA_LIMITE
            }
            .to_string(),
        )
    } else {
        EstadoClamscan::Infectado(detecta)
    }
}

/// De un vídeo enorme solo se mira el principio: ni el antivirus ni las reglas llegan más allá.
pub(crate) fn le_basta_el_principio(ruta: &Path) -> bool {
    TipoArchivo::de(ruta) == TipoArchivo::Media && demasiado_grande(ruta)
}

fn demasiado_grande(ruta: &Path) -> bool {
    fs::metadata(ruta).is_ok_and(|m| m.len() > MAXIMO_CLAMSCAN)
}

/// Un vídeo o un modelo de más de 2 GB es lo normal, y no se ejecuta: basta con ver que es lo que dice ser y,
/// en un modelo, con buscarle órdenes. A cualquier otro le falta el antivirus.
fn basta_sin_clamav(ruta: &Path) -> bool {
    matches!(
        TipoArchivo::de(ruta),
        TipoArchivo::Media | TipoArchivo::Modelo
    )
}

const NOTA_GRANDE: &str = "El antivirus no revisa archivos de más de 2 GB";
const NOTA_LIMITE: &str = "Lleva dentro más de lo que el antivirus revisa";
pub(crate) const NOTA_CLAVE: &str =
    "Está protegido con contraseña: el antivirus no puede ver lo que lleva dentro";
const NOTA_IMAGEN: &str = "No se ha podido mirar lo que lleva dentro esta imagen de disco";
pub(crate) const NOTA_SIN_ANTIVIRUS: &str = "El antivirus no ha podido arrancar";
pub(crate) const NOTA_SIN_INSTALAR: &str = "El antivirus no está instalado";
const NOTA_SIN_FIRMAS: &str = "El antivirus aún no tiene su lista de virus";

/// ¿Se quedó un análisis sin acabar por el antivirus, y no por el archivo? Entonces merece repetirse cuando
/// vuelva a ir.
#[must_use]
pub fn faltaba_el_antivirus(motivo: &str) -> bool {
    [NOTA_SIN_ANTIVIRUS, NOTA_SIN_INSTALAR, NOTA_SIN_FIRMAS].contains(&motivo)
}

/// Por qué no se pudo abrir algo, para la persona; lo que dijo la herramienta va al diario.
fn en_claro(motivo: &str) -> Cow<'static, str> {
    let dice = |que: &[&str]| que.iter().any(|q| motivo.contains(q));
    if motivo.starts_with(FALTAN) {
        return format!("{motivo}. Hasta tenerlos todos no se puede abrir ni mirar").into();
    }
    let claro = if motivo == NOTA_CLAVE || dice(&["ncrypt", "assphrase", "assword"]) {
        NOTA_CLAVE
    } else if dice(&[OCUPADO]) {
        OCUPADO
    } else if dice(&["límite de"]) {
        "Lleva dentro muchísimo más de lo que ocupa: no se ha abierto entero"
    } else if dice(&["tiempo máximo"]) {
        "Tarda demasiado en abrirse: no se ha visto entero"
    } else if dice(&["espacio", "o space left", "ot enough space"]) {
        "No cabe en el disco para abrirlo y mirarlo: libera espacio y repite el análisis"
    } else if dice(&[NOTA_IMAGEN]) {
        NOTA_IMAGEN
    } else {
        "Está dañado o incompleto: no se puede abrir para mirarlo"
    };
    claro.into()
}

/// ¿Es de lo que se quedará sin mirar por mucho que se repita el análisis?
pub(crate) fn sin_remedio(nota: &str) -> bool {
    [NOTA_GRANDE, NOTA_LIMITE].contains(&nota)
}

/// ¿Se mira lo que lleva dentro, en vez del archivo tal cual? Los comprimidos, siempre; las imágenes
/// de disco y los programas que por dentro son un ZIP, cuando son demasiado grandes para ClamAV. Con
/// 7-Zip se abren además todas las imágenes: [`EscaneoLocal::por_dentro`].
pub(crate) fn por_dentro(ruta: &Path) -> bool {
    let abrible = || {
        ruta.extension().is_some_and(|e| {
            ["iso", "apk", "ipa", "jar"]
                .iter()
                .any(|a| e.eq_ignore_ascii_case(a))
        })
    };
    es_paquete(ruta) || (abrible() && demasiado_grande(ruta))
}

/// ¿Es un comprimido, lo diga su nombre o lo que lleva dentro? El visor abre por lo de dentro, así que aquí
/// se mira igual: un RAR llamado «foto.jpg» se enseñaría sin que nadie lo hubiera mirado.
fn es_paquete(ruta: &Path) -> bool {
    use crate::abridor::Formato;
    if TipoArchivo::de(ruta).scan_miembros() {
        return true;
    }
    // Los libros tienen su propio camino, y las imágenes de disco también.
    if es_libro_paquete(ruta) || es_imagen(ruta) {
        return false;
    }
    match Formato::de(ruta) {
        None | Some(Formato::Imagen) => false,
        // Los documentos, los libros y muchos programas son un ZIP por dentro, y ClamAV los abre él.
        Some(Formato::Zip) => crate::formatos::por_dentro(ruta).is_ok_and(|e| e == Some("zip")),
        Some(_) => true,
    }
}

fn con_extension(ruta: &Path, cuales: &[&str]) -> bool {
    ruta.extension()
        .is_some_and(|e| cuales.iter().any(|c| e.eq_ignore_ascii_case(c)))
}

/// Una imagen de disco de las que se abren sin montarlas.
fn es_imagen(ruta: &Path) -> bool {
    con_extension(ruta, &["dmg", "iso"])
}

/// ¿Es de lo que se ve distinto desde que se miran por dentro las imágenes, los disfraces de un comprimido y
/// las órdenes de un modelo? De eso no vale un «limpio» de antes.
pub(crate) fn lo_ve_distinto(ruta: &Path) -> bool {
    es_paquete(ruta)
        || TipoArchivo::de(ruta) == TipoArchivo::Modelo
        || es_imagen(ruta)
        || es_libro_paquete(ruta)
}

/// Libros que por dentro son un paquete. ClamAV los abre él solo; aquí se mira que no lleven un programa.
fn es_libro_paquete(ruta: &Path) -> bool {
    con_extension(ruta, &["epub", "cbz", "cbr", "cb7", "cbt"])
}

/// Análisis que alguien está esperando. Mientras haya, los de fondo ceden el turno.
static CON_PRISA: AtomicUsize = AtomicUsize::new(0);

struct Prisa;

impl Prisa {
    fn nueva() -> Self {
        CON_PRISA.fetch_add(1, Ordering::SeqCst);
        Self
    }

    fn hay() -> bool {
        CON_PRISA.load(Ordering::SeqCst) > 0
    }
}

impl Drop for Prisa {
    fn drop(&mut self) {
        CON_PRISA.fetch_sub(1, Ordering::SeqCst);
    }
}

fn ejecutar_clamscan(orden: &Command, de_fondo: bool) -> std::io::Result<std::process::Output> {
    // Antes que la prisa: esperando con ella, el de fondo no volvería nunca.
    #[cfg(test)]
    let _otra = despierto::pruebas::a_su_vez();
    let _prisa = (!de_fondo).then(Prisa::nueva);
    loop {
        while de_fondo && Prisa::hay() {
            thread::sleep(Duration::from_secs(1));
        }
        // Carga su base de firmas entera, más de un gigabyte: en toda la app va de uno en uno.
        let _turno = despierto::turno();
        let hijo = Command::new(orden.get_program())
            .args(orden.get_args())
            .env_clear()
            .envs(orden.get_envs().filter_map(|(k, v)| Some((k, v?))))
            .current_dir("/")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .process_group(0)
            .spawn()?;
        // Con un archivo grande tarda minutos: si la app muere, nadie esperaría la respuesta.
        let _testigo = crate::procesos::Testigo::de(hijo.id(), true);
        if !de_fondo {
            return hijo.wait_with_output();
        }
        let grupo = format!("-{}", hijo.id());
        let (avisa, fin) = mpsc::channel();
        thread::spawn(move || avisa.send(hijo.wait_with_output()));
        loop {
            match fin.recv_timeout(Duration::from_millis(300)) {
                Ok(salida) => return salida,
                Err(mpsc::RecvTimeoutError::Timeout) if !Prisa::hay() => {}
                Err(_) => break,
            }
        }
        // Alguien espera otro análisis: este deja el turno y se repite después.
        let _ = Command::new("/bin/kill")
            .args(["-TERM", "--", &grupo])
            .status();
        let _ = fin.recv();
    }
}

/// Escáner clamscan (CLI one-shot): `clamscan --no-summary --stdout -- <archivo>` o por lotes
/// con `--file-list`.
pub struct EscaneoClamscan {
    bin: String,
    base: Option<PathBuf>,
    /// Se puede pasar a él con el análisis empezado.
    de_fondo: AtomicBool,
    sin_caja: bool,
    /// Se queda un rato con las firmas cargadas, por si viene otro.
    espera: bool,
}

impl EscaneoClamscan {
    /// clamscan en rutas típicas de macOS o `PATH`.
    #[must_use]
    pub fn nuevo() -> Self {
        Self {
            bin: "clamscan".to_string(),
            base: None,
            de_fondo: AtomicBool::new(false),
            sin_caja: false,
            espera: false,
        }
    }

    /// clamscan en `bin` (ruta o nombre del ejecutable).
    #[must_use]
    pub fn nueva(bin: impl Into<String>) -> Self {
        Self {
            bin: bin.into(),
            base: None,
            de_fondo: AtomicBool::new(false),
            sin_caja: false,
            espera: false,
        }
    }

    /// Configura una carpeta propia de firmas (`--database=<carpeta>`).
    #[must_use]
    pub fn con_base(mut self, carpeta: impl Into<PathBuf>) -> Self {
        self.base = Some(carpeta.into());
        self
    }

    /// Con las firmas cargadas de un análisis para el siguiente: ver [`crate::despierto`]. Solo con su propia base.
    #[must_use]
    pub fn que_espera(mut self) -> Self {
        self.espera = true;
        self
    }

    /// Para un `clamscan` de mentira, que es un guion y lanza otros programas.
    #[doc(hidden)]
    #[must_use]
    pub fn sin_caja(mut self) -> Self {
        self.sin_caja = true;
        self
    }

    fn va_de_fondo(&self) -> bool {
        self.de_fondo.load(Ordering::Relaxed)
    }

    fn resolver_bin(&self) -> std::io::Result<PathBuf> {
        if self.bin.contains(std::path::is_separator) {
            return Ok(PathBuf::from(&self.bin));
        }
        crate::firmas::buscar_binario(&self.bin)
            .ok_or_else(|| std::io::Error::from(std::io::ErrorKind::NotFound))
    }

    /// `clamscan` interpreta archivos hechos para romperlo: corre encerrado, y solo puede leer lo que
    /// se le da a mirar, sus firmas y su propia carpeta. Lo que saca de un archivo va a `temporal`.
    fn comando(&self, mira: Mira<'_>, temporal: &Path) -> Result<Command> {
        let (mira, de_paso) = match mira {
            Mira::Estos(estos) => (estos, None),
            Mira::LoDePaso => (&[][..], Some(suyas())),
        };
        let bin = self.resolver_bin()?;
        let entorno = crate::firmas::entorno_clamav(&bin);
        let mut cmd = if self.sin_caja {
            let mut cmd = Command::new(&bin);
            cmd.envs(entorno.iter().map(|(n, v)| (*n, v)));
            cmd
        } else {
            let carpeta = bin.parent().and_then(Path::parent);
            let lee: Vec<&Path> = mira
                .iter()
                .map(PathBuf::as_path)
                .chain(self.base.as_deref())
                .chain(carpeta.filter(|_| !entorno.is_empty()))
                .collect();
            let entorno: Vec<(&str, &Path)> =
                entorno.iter().map(|(n, v)| (*n, v.as_path())).collect();
            Caja {
                programa: &bin,
                lee: None,
                escribe: None,
                puerto: None,
            }
            .orden_con(&Permisos {
                lee: &lee,
                escribe: &[temporal],
                entorno: &entorno,
                de_fondo: self.va_de_fondo(),
                de_paso: de_paso.as_deref(),
                ..Permisos::default()
            })?
        };
        cmd.arg(format!("--tempdir={}", temporal.display()));
        if let Some(base) = &self.base {
            cmd.arg(format!("--database={}", base.display()));
        }
        // De fábrica se salta lo que pasa de 100 MB y lo da por limpio: se le piden sus máximos y que
        // avise de lo que no mire entero.
        cmd.arg("--no-summary")
            .arg("--stdout")
            .arg("--alert-exceeds-max=yes")
            // Solo los comprimidos: un PDF que no deja imprimir también cuenta como cifrado, y se lee.
            .arg("--alert-encrypted-archive=yes")
            .arg(format!("--max-filesize={MAXIMO_CLAMSCAN}"))
            .arg(format!("--max-scansize={MAXIMO_DENTRO_CLAMSCAN}"))
            .arg(format!(
                "--max-scantime={}",
                if self.va_de_fondo() {
                    TIEMPO_CLAMSCAN_FONDO_MS
                } else {
                    TIEMPO_CLAMSCAN_MS
                }
            ));
        Ok(cmd)
    }

    /// Detecciones de `clamscan ruta`. Devuelve `Err` si el archivo no se pudo analizar (p.ej.
    /// código 2 sin base de firmas o archivo ilegible).
    pub fn escanear(&self, ruta: &Path) -> Result<Vec<String>> {
        match self.escanear_estado(ruta)? {
            EstadoClamscan::Limpio => Ok(Vec::new()),
            EstadoClamscan::Infectado(detecta) => Ok(detecta),
            EstadoClamscan::NoAnalizado(motivo) => Err(motivo.into()),
            EstadoClamscan::DemasiadoGrande => Err(NOTA_GRANDE.into()),
        }
    }

    /// Resultado detallado de ejecutar `clamscan` sobre un único archivo.
    /// Código 0 = limpio, código 1 con `FOUND` = infectado, cualquier otro = no analizado.
    pub fn escanear_estado(&self, ruta: &Path) -> Result<EstadoClamscan> {
        if demasiado_grande(ruta) {
            return Ok(EstadoClamscan::DemasiadoGrande);
        }
        let ruta_arg = ruta_absoluta(ruta);
        if let Some(Some(estado)) = self.al_que_espera(&[&ruta_arg]).pop() {
            return Ok(estado);
        }
        let temporal = CarpetaTemporal::crear(TEMPORAL_CLAMSCAN)?;
        let suya = Mira::Estos(std::slice::from_ref(&ruta_arg));
        let mut orden = self.comando(suya, temporal.ruta())?;
        let salida = ejecutar_clamscan(orden.arg("--").arg(&ruta_arg), self.va_de_fondo())?;
        let informe = String::from_utf8_lossy(&salida.stdout);
        let errores = String::from_utf8_lossy(&salida.stderr);
        let mut detecta = Vec::new();
        let mut error_linea = None;
        for linea in informe.lines().chain(errores.lines()) {
            if let Some((_, deteccion)) = linea.rsplit_once(": ") {
                if deteccion.ends_with("FOUND") {
                    detecta.push(deteccion.to_string());
                } else if deteccion.ends_with("ERROR") && error_linea.is_none() {
                    error_linea = Some(deteccion.to_string());
                }
            }
        }
        if !detecta.is_empty() {
            return Ok(con_limites(detecta));
        }
        match salida.status.code() {
            Some(0) => {
                if let Some(err) = error_linea {
                    undaload_sistema::diario::anotar("antivirus", &err);
                    Ok(EstadoClamscan::NoAnalizado(
                        "El antivirus no pudo revisar el archivo".to_owned(),
                    ))
                } else {
                    Ok(EstadoClamscan::Limpio)
                }
            }
            codigo => {
                fallo_de_clamscan(codigo, &errores);
                Ok(EstadoClamscan::NoAnalizado(NOTA_SIN_ANTIVIRUS.to_owned()))
            }
        }
    }

    /// Escanea un lote de archivos agrupando los nombres seguros con `--file-list` y enviando de
    /// uno en uno (con `--`) los que contienen saltos de línea o bytes no UTF-8. Conserva el
    /// resultado individual en el mismo orden que `rutas`.
    pub fn escanear_lote(&self, rutas: &[PathBuf]) -> Result<Vec<EstadoClamscan>> {
        if rutas.is_empty() {
            return Ok(Vec::new());
        }
        let mut resultados: Vec<Option<EstadoClamscan>> = vec![None; rutas.len()];
        let mut agrupables: Vec<(usize, PathBuf)> = Vec::new();
        let mut individuales: Vec<(usize, PathBuf)> = Vec::new();

        for (indice, ruta) in rutas.iter().enumerate() {
            let absoluta = ruta_absoluta(ruta);
            if demasiado_grande(&absoluta) {
                resultados[indice] = Some(EstadoClamscan::DemasiadoGrande);
                continue;
            }
            if !absoluta.exists() {
                resultados[indice] = Some(EstadoClamscan::NoAnalizado("ya no está".to_string()));
                continue;
            }
            match absoluta.to_str() {
                Some(texto) if !texto.contains('\n') && !texto.contains('\r') => {
                    agrupables.push((indice, absoluta));
                }
                _ => individuales.push((indice, absoluta)),
            }
        }

        let suyas: Vec<&Path> = agrupables.iter().map(|(_, r)| r.as_path()).collect();
        for ((indice, _), estado) in agrupables.iter().zip(self.al_que_espera(&suyas)) {
            resultados[*indice] = estado;
        }
        agrupables.retain(|(indice, _)| resultados[*indice].is_none());

        for trozo in en_lotes(&agrupables) {
            if trozo.len() == 1 {
                let (indice, ref ruta) = trozo[0];
                resultados[indice] = Some(self.escanear_estado(ruta)?);
                continue;
            }
            self.escanear_trozo_file_list(trozo, &mut resultados)?;
        }

        for (indice, ruta) in individuales {
            resultados[indice] = Some(self.escanear_estado(&ruta)?);
        }

        Ok(resultados
            .into_iter()
            .map(|estado| {
                estado.unwrap_or_else(|| EstadoClamscan::NoAnalizado(NOTA_SIN_ANTIVIRUS.to_owned()))
            })
            .collect())
    }

    /// Cómo se lanza el que espera. Nada si no está o no se pueden ver sus firmas.
    fn receta<'a>(
        &self,
        base: &Path,
        orden: &'a dyn Fn(&Path) -> Result<Command>,
    ) -> Option<despierto::Receta<'a>> {
        let programa = self.resolver_bin().ok()?;
        let clave = despierto::Clave::de(&programa, base, self.va_de_fondo()).ok()?;
        Some(despierto::Receta {
            clave,
            orden,
            prefijo: TEMPORAL_LISTA,
        })
    }

    fn orden_que_espera(&self, temporal: &Path) -> Result<Command> {
        let mut orden = self.comando(Mira::LoDePaso, temporal)?;
        // La lista es lo que se le vaya diciendo.
        orden.arg("--file-list=/dev/stdin");
        Ok(orden)
    }

    fn preparar(&self) {
        let orden = |temporal: &Path| self.orden_que_espera(temporal);
        if self.espera
            && let Some(base) = &self.base
            && let Some(receta) = self.receta(base, &orden)
        {
            despierto::preparar(&receta);
        }
    }

    /// Lo que diga de cada uno el `clamscan` que espera. Nada de los que haya que mirar aparte.
    fn al_que_espera(&self, rutas: &[&Path]) -> Vec<Option<EstadoClamscan>> {
        let mut estados = vec![None; rutas.len()];
        // Solo puede leer lo que la app deja en sus carpetas de paso.
        let puede: Option<Vec<&str>> = rutas
            .iter()
            .map(|r| r.to_str().filter(|t| t.len() <= RUTA_MAXIMA && de_paso(r)))
            .collect();
        let (true, Some(base), Some(rutas)) = (self.espera, &self.base, puede) else {
            return estados;
        };
        #[cfg(test)]
        let _otra = despierto::pruebas::a_su_vez();
        let _prisa = (!self.va_de_fondo()).then(Prisa::nueva);
        let mut desde = 0;
        while desde < rutas.len() {
            let de_fondo = self.va_de_fondo();
            while de_fondo && Prisa::hay() {
                thread::sleep(Duration::from_secs(1));
            }
            let orden = |temporal: &Path| self.orden_que_espera(temporal);
            let Some(receta) = self.receta(base, &orden) else {
                break;
            };
            let ceder = || de_fondo && Prisa::hay();
            let acabado =
                despierto::preguntar(&receta, &rutas[desde..], &mut estados[desde..], ceder);
            if acabado {
                break;
            }
            // Lo ya contestado no se repite.
            desde += estados[desde..].iter().take_while(|e| e.is_some()).count();
        }
        estados
    }

    fn escanear_trozo_file_list(
        &self,
        trozo: &[(usize, PathBuf)],
        resultados: &mut [Option<EstadoClamscan>],
    ) -> Result<()> {
        let temp = CarpetaTemporal::crear(TEMPORAL_LISTA)?;
        let lista_path = temp.ruta().join("lista.txt");
        let mut mapa: HashMap<String, usize> = HashMap::new();
        {
            let mut lista = fs::File::create(&lista_path)?;
            for &(indice, ref ruta) in trozo {
                let texto = ruta.to_string_lossy();
                writeln!(lista, "{texto}")?;
                mapa.insert(texto.into_owned(), indice);
                if let Ok(canon) = fs::canonicalize(ruta) {
                    mapa.insert(canon.to_string_lossy().into_owned(), indice);
                }
            }
            lista.flush()?;
        }
        let arg_lista = format!("--file-list={}", lista_path.display());
        let mira = lo_que_lee(trozo.iter().map(|(_, ruta)| ruta.as_path()));
        let salida = ejecutar_clamscan(
            self.comando(Mira::Estos(&mira), temp.ruta())?
                .arg(&arg_lista),
            self.va_de_fondo(),
        )?;
        let informe = String::from_utf8_lossy(&salida.stdout);
        let errores = String::from_utf8_lossy(&salida.stderr);

        let mut detecciones: HashMap<usize, Vec<String>> = HashMap::new();
        let mut marcados_ok: HashMap<usize, bool> = HashMap::new();
        let mut errores_por_archivo: HashMap<usize, String> = HashMap::new();

        for linea in informe.lines().chain(errores.lines()) {
            let Some((ruta_linea, estado)) = linea.rsplit_once(": ") else {
                continue;
            };
            let Some(&indice) = mapa.get(ruta_linea) else {
                continue;
            };
            if estado.ends_with("FOUND") {
                detecciones
                    .entry(indice)
                    .or_default()
                    .push(estado.to_string());
            } else if estado == "OK" {
                marcados_ok.insert(indice, true);
            } else if estado.ends_with("ERROR") {
                errores_por_archivo.insert(indice, estado.to_string());
            }
        }

        let codigo = salida.status.code();
        if !matches!(codigo, Some(0 | 1)) && marcados_ok.is_empty() && detecciones.is_empty() {
            fallo_de_clamscan(codigo, &errores);
        }
        for &(indice, _) in trozo {
            let estado = if let Some(firmas) = detecciones.remove(&indice) {
                con_limites(firmas)
            } else if let Some(err) = errores_por_archivo.remove(&indice) {
                no_se_pudo(&err)
            } else {
                match codigo {
                    Some(0) => EstadoClamscan::Limpio,
                    // Con el aviso de un límite el código es 2, y lo demás del lote vale igual.
                    _ if marcados_ok.contains_key(&indice) => EstadoClamscan::Limpio,
                    _ => EstadoClamscan::NoAnalizado(NOTA_SIN_ANTIVIRUS.to_owned()),
                }
            };
            resultados[indice] = Some(estado);
        }
        Ok(())
    }
}

/// Lo que se le deja leer.
enum Mira<'a> {
    Estos(&'a [PathBuf]),
    /// Lo que haya en las carpetas de paso de esta app, ahora o más tarde: solo tienen lo que se está mirando.
    LoDePaso,
}

/// Cómo empiezan, para la caja, las carpetas de paso de esta app. Las de otra copia abierta no son suyas.
fn suyas() -> String {
    format!("undaload-gate-[a-z]+-{}-", std::process::id())
}

fn de_paso(ruta: &Path) -> bool {
    let dentro = ruta.strip_prefix(std::env::temp_dir()).ok();
    let carpeta = dentro.and_then(|d| d.components().next()?.as_os_str().to_str());
    let de_quien = carpeta.and_then(proceso_de_temporal);
    de_quien == Some(std::process::id()) && carpeta.is_some_and(|c| c.starts_with("undaload-gate-"))
}

/// Lo que dice de un archivo el `clamscan` que espera. Nada si no está claro: se mira aparte, como siempre.
pub(crate) fn de_lo_dicho(dicho: Vec<String>) -> Option<EstadoClamscan> {
    let (malo, resto): (Vec<String>, Vec<String>) =
        dicho.into_iter().partition(|d| d.ends_with("FOUND"));
    if !malo.is_empty() {
        return Some(con_limites(malo));
    }
    if let Some(e) = resto.iter().find(|d| d.ends_with("ERROR")) {
        return Some(no_se_pudo(e));
    }
    // De uno vacío no hay nada que decir, y termina bien.
    let bien = resto.iter().any(|d| d == "OK" || d == "Empty file");
    bien.then_some(EstadoClamscan::Limpio)
}

fn no_se_pudo(error: &str) -> EstadoClamscan {
    undaload_sistema::diario::anotar("antivirus", error);
    EstadoClamscan::NoAnalizado("El antivirus no pudo revisar el archivo".to_owned())
}

/// Lo que hay que dejar leer para mirar esos archivos. Los que están en una carpeta de paso de la app, por ella: solo
/// tiene lo que se está mirando.
fn lo_que_lee<'a>(rutas: impl Iterator<Item = &'a Path>) -> Vec<PathBuf> {
    let temporales = std::env::temp_dir();
    let mut lee: Vec<PathBuf> = Vec::new();
    let mut vistas = std::collections::HashSet::new();
    for ruta in rutas {
        let de_paso = ruta.strip_prefix(&temporales).ok().and_then(|dentro| {
            let primera = dentro.components().next()?.as_os_str();
            let suya = primera.to_str()?.starts_with("undaload-gate-");
            suya.then(|| temporales.join(primera))
        });
        let que = de_paso.unwrap_or_else(|| ruta.to_owned());
        if vistas.insert(que.clone()) {
            lee.push(que);
        }
    }
    lee
}

/// Los que se pasan juntos a cada `clamscan`: cuantos más, menos veces se cargan las firmas.
fn en_lotes(todos: &[(usize, PathBuf)]) -> Vec<&[(usize, PathBuf)]> {
    let mut lotes = Vec::new();
    let mut desde = 0;
    let mut nombres = 0;
    let mut antes: Option<PathBuf> = None;
    for (i, (_, ruta)) in todos.iter().enumerate() {
        let suya = lo_que_lee(std::iter::once(ruta.as_path())).pop();
        // Seguidos y en la misma carpeta de paso, cuentan una vez.
        let nuevo = if suya == antes {
            0
        } else {
            suya.as_ref().map_or(0, |r| r.as_os_str().len())
        };
        antes = suya;
        if i > desde && (i - desde == TAMANO_LOTE_CLAMSCAN || nombres + nuevo > NOMBRES_POR_ORDEN) {
            lotes.push(&todos[desde..i]);
            (desde, nombres) = (i, antes.as_ref().map_or(0, |r| r.as_os_str().len()));
        } else {
            nombres += nuevo;
        }
    }
    if desde < todos.len() {
        lotes.push(&todos[desde..]);
    }
    lotes
}

/// Un `clamscan` que no llega a mirar nada: lo suyo queda en el diario y se avisa de que hay que repararlo.
fn fallo_de_clamscan(codigo: Option<i32>, errores: &str) {
    undaload_sistema::diario::anotar(
        "antivirus",
        format_args!("clamscan salió con código {codigo:?}: {}", errores.trim()),
    );
    ANTIVIRUS_FALLA.store(true, Ordering::Release);
}

/// `clamscan` ha fallado por sí mismo desde la última vez que se preguntó.
static ANTIVIRUS_FALLA: AtomicBool = AtomicBool::new(false);

/// ¿Ha fallado el antivirus, y no lo que miraba, desde la última vez que se preguntó?
pub(crate) fn antivirus_ha_fallado() -> bool {
    ANTIVIRUS_FALLA.swap(false, Ordering::AcqRel)
}

impl Default for EscaneoClamscan {
    fn default() -> Self {
        Self::nuevo()
    }
}

/// Resultado del scan local: detecciones, indicios, motores que corrieron y si quedó parcial.
pub struct ReporteEscaneo {
    /// Firmas y reglas que implican malware detectado.
    pub detecta: Vec<String>,
    /// Indicios de riesgo (PE real, palabra «bait») que no son malware por sí solos.
    pub indicios: Vec<String>,
    /// Motores que miraron efectivamente (`yara`, `clamscan`).
    pub motores: Vec<String>,
    /// `true` si clamscan estaba disponible y terminó sin error (o no está configurado).
    pub clamscan_disponible: bool,
    /// `true` si algún motor faltó, falló o un contenedor no se pudo analizar entero.
    pub parcial: bool,
    /// Notas sobre incidencias (clamscan ausente/error, límites de extracción, enlaces omitidos).
    pub notas: Vec<String>,
    /// Lo que lleva dentro que se hace pasar por otra cosa, y de qué.
    pub disfrazados: Vec<String>,
    /// Por qué no se da por bueno, para la persona.
    pub por_que: Vec<String>,
}

/// Scan local del gate: YARA-X + clamscan sobre un archivo o sobre los miembros de un
/// contenedor.
pub struct EscaneoLocal {
    yara: Option<EscaneoYara>,
    clamscan: Option<EscaneoClamscan>,
    firmas: Option<Firmas>,
    /// Motivo permanente cuando ClamAV no es compatible en este Mac.
    sin_clamscan: Option<String>,
    /// 7-Zip, para ver lo que llevan las imágenes de disco.
    siete_zip: Option<PathBuf>,
    /// Lo que puede ocupar a la vez lo que se abra.
    presupuesto: &'static Presupuesto,
}

impl EscaneoLocal {
    /// YARA-X por defecto (indicios PE/bait) + clamscan del PATH o rutas estándar de macOS.
    pub fn nuevo() -> Self {
        Self {
            yara: Some(EscaneoYara::por_defecto()),
            clamscan: Some(EscaneoClamscan::nuevo()),
            firmas: None,
            sin_clamscan: None,
            siete_zip: None,
            presupuesto: &presupuesto::DE_LA_APP,
        }
    }

    #[cfg(test)]
    fn con_presupuesto(mut self, presupuesto: &'static Presupuesto) -> Self {
        self.presupuesto = presupuesto;
        self
    }

    /// Con qué se abren las imágenes de disco.
    #[must_use]
    pub fn con_7zz(mut self, siete_zip: impl Into<PathBuf>) -> Self {
        self.siete_zip = Some(siete_zip.into());
        self
    }

    /// ¿Se mira lo que lleva dentro, en vez del archivo tal cual?
    pub(crate) fn por_dentro(&self, ruta: &Path) -> bool {
        por_dentro(ruta) || es_imagen(ruta) && self.siete_zip.is_some()
    }

    /// Deja constancia de que ClamAV no puede ejecutarse en este Mac (no intenta bajarlo ni lanzarlo).
    #[must_use]
    pub fn sin_clamscan(mut self, motivo: impl Into<String>) -> Self {
        self.clamscan = None;
        self.firmas = None;
        self.sin_clamscan = Some(motivo.into());
        self
    }

    /// Configura el set de reglas YARA-X.
    #[cfg(test)]
    #[must_use]
    pub fn con_yara(mut self, yara: EscaneoYara) -> Self {
        self.yara = Some(yara);
        self
    }

    /// Configura el binario de clamscan.
    #[must_use]
    pub fn con_clamscan(mut self, clamscan: EscaneoClamscan) -> Self {
        self.clamscan = Some(clamscan);
        self.firmas = None;
        self
    }

    /// Configura la base propia de firmas ClamAV (`--database=<carpeta>`). No bloquea si aún se
    /// está descargando: lanza la descarga/refresco en segundo plano y deja el análisis parcial.
    #[must_use]
    pub fn con_firmas(mut self, firmas: &Firmas) -> Self {
        self.clamscan = firmas.clamscan_bin().map(|bin| {
            EscaneoClamscan::nueva(bin.to_string_lossy().into_owned())
                .con_base(firmas.carpeta())
                .que_espera()
        });
        self.firmas = Some(firmas.clone());
        self
    }

    /// Sin prisa: `clamscan` usa lo que sobra del Mac y cede el turno a quien esté esperando.
    pub(crate) fn de_fondo(self) -> Self {
        self.sin_prisa();
        self
    }

    /// Lo mismo, para uno que ya ha empezado.
    pub(crate) fn sin_prisa(&self) {
        if let Some(clamscan) = &self.clamscan {
            clamscan.de_fondo.store(true, Ordering::Relaxed);
        }
    }

    /// El `clamscan` es de mentira: ver [`EscaneoClamscan::sin_caja`].
    #[cfg(test)]
    pub(crate) fn con_guion(mut self) -> Self {
        self.clamscan = self.clamscan.map(|c| EscaneoClamscan {
            espera: false,
            ..c.sin_caja()
        });
        self
    }

    /// Carga ya las firmas para lo que está a punto de llegar, si están y al Mac le sobra memoria.
    pub(crate) fn preparar(&self) {
        if self.motivo_firmas_no_listas().is_none()
            && let Some(clamscan) = &self.clamscan
        {
            clamscan.preparar();
        }
    }

    /// Base propia de firmas asociada, si la hay.
    #[must_use]
    pub fn firmas(&self) -> Option<&Firmas> {
        self.firmas.as_ref()
    }

    /// Comprueba el estado de las firmas propias antes de invocar `clamscan`.
    /// Devuelve `Some(motivo)` si no se debe invocar `clamscan` todavía.
    fn motivo_firmas_no_listas(&self) -> Option<String> {
        if let Some(motivo) = &self.sin_clamscan {
            return Some(motivo.clone());
        }
        let firmas = self.firmas.as_ref()?;
        firmas.asegurar_en_segundo_plano();
        if firmas.tiene_base() {
            return None;
        }
        if let EstadoFirmas::Fallo(motivo) = firmas.estado() {
            undaload_sistema::diario::anotar("antivirus", format_args!("firmas: {motivo}"));
        }
        Some(
            match firmas.estado() {
                EstadoFirmas::SinClamav => NOTA_SIN_INSTALAR,
                _ => NOTA_SIN_FIRMAS,
            }
            .to_string(),
        )
    }

    /// Ejecuta clamscan en lote (reutilizado por `verificacion` para evitar un proceso por archivo).
    pub(crate) fn escanear_clamscan_lote(
        &self,
        rutas: &[PathBuf],
    ) -> Option<Result<Vec<EstadoClamscan>>> {
        if let Some(motivo) = self.motivo_firmas_no_listas() {
            return Some(Ok(vec![EstadoClamscan::NoAnalizado(motivo); rutas.len()]));
        }
        let clamscan = self.clamscan.as_ref()?;
        Some(clamscan.escanear_lote(rutas))
    }

    /// Scan de un archivo: YARA (si configurado) + clamscan (si hay binario).
    pub fn escanear(&self, ruta: &Path) -> Result<ReporteEscaneo> {
        self.escanear_con_clamscan(ruta, None)
    }

    /// Scan de un archivo reutilizando un resultado previo de clamscan (p.ej. de un lote).
    pub(crate) fn escanear_con_clamscan(
        &self,
        ruta: &Path,
        previo: Option<EstadoClamscan>,
    ) -> Result<ReporteEscaneo> {
        let mut r = ReporteEscaneo::vacio();
        if let Some(yara) = &self.yara {
            r.motores.push("yara".to_string());
            yara.apuntar(ruta, &mut r)?;
        }
        if es_libro_paquete(ruta) {
            let mut estado = EstadoExtraccion::nuevo(self.presupuesto);
            let limites = LimitesExtraccion::para(ruta);
            self.mirar_libro(ruta, limites, &mut estado, Instant::now(), &mut r)?;
        }
        let estado = match (previo, self.motivo_firmas_no_listas(), &self.clamscan) {
            (Some(previo), ..) => previo,
            (None, Some(motivo), _) => EstadoClamscan::NoAnalizado(motivo),
            (None, None, Some(clamscan)) => match clamscan.escanear_estado(ruta) {
                Ok(estado) => estado,
                Err(error) if no_arranca(error.as_ref()) => {
                    EstadoClamscan::NoAnalizado(NOTA_SIN_ANTIVIRUS.to_owned())
                }
                Err(error) => return Err(error),
            },
            (None, None, None) => return Ok(r),
        };
        match estado {
            EstadoClamscan::Limpio => {
                r.motores.push("clamscan".to_string());
                // Aquí solo llega uno si no hay con qué abrirlo, y de casi ninguno ve lo que lleva.
                if con_extension(ruta, &["dmg"]) {
                    r.falta(NOTA_IMAGEN);
                }
            }
            EstadoClamscan::Infectado(detecciones) => {
                r.motores.push("clamscan".to_string());
                r.detecta.extend(detecciones);
            }
            EstadoClamscan::NoAnalizado(motivo) => r.falta(&motivo),
            EstadoClamscan::DemasiadoGrande if basta_sin_clamav(ruta) => {
                r.notas.push(NOTA_GRANDE.to_string());
            }
            EstadoClamscan::DemasiadoGrande => r.falta(NOTA_GRANDE),
        }
        Ok(r)
    }

    /// Scan de los miembros de un contenedor con los límites por defecto.
    pub fn escanear_miembros(&self, archivo: &Path) -> Result<ReporteEscaneo> {
        self.escanear_miembros_con_limites(archivo, LimitesExtraccion::para(archivo))
    }

    /// Scan de los miembros de un contenedor aplicando `limites` explícitos (útil en pruebas).
    pub fn escanear_miembros_con_limites(
        &self,
        archivo: &Path,
        limites: LimitesExtraccion,
    ) -> Result<ReporteEscaneo> {
        let todo = self.desplegado(archivo, limites)?;
        let estados = self.estados_de(&[&todo])?;
        self.mirar_desplegado(archivo, &todo, estados)
    }

    /// Lo de [`Self::escanear_miembros`] para varios, con las firmas cargadas una vez para todos los que quepan
    /// juntos en el disco. Con treinta comprimidos, cargarlas treinta veces son cinco minutos.
    pub(crate) fn escanear_varios_por_dentro(
        &self,
        archivos: &[&Path],
    ) -> Vec<Result<ReporteEscaneo>> {
        let mut hechos = Vec::with_capacity(archivos.len());
        let mut juntos: Vec<(&Path, Desplegado)> = Vec::new();
        for (i, archivo) in archivos.iter().enumerate() {
            let limites = LimitesExtraccion::para(archivo);
            let mut fin = self.desplegado_ya(archivo, limites);
            if fin.as_ref().is_err_and(|e| e.to_string() == OCUPADO) {
                // Puede ser por los que ya están abiertos aquí: se acaba con ellos antes de esperar a nadie.
                self.mirar_juntos(&mut juntos, &mut hechos);
                fin = self.desplegado(archivo, limites);
            }
            match fin {
                Ok(todo) => juntos.push((archivo, todo)),
                Err(e) => {
                    self.mirar_juntos(&mut juntos, &mut hechos);
                    hechos.push(Err(e));
                }
            }
            let ocupan: u64 = juntos.iter().map(|(_, t)| t.estado.bytes).sum();
            if ocupan > MAXIMO_JUNTOS || i + 1 == archivos.len() {
                self.mirar_juntos(&mut juntos, &mut hechos);
            }
        }
        hechos
    }

    fn mirar_juntos(
        &self,
        juntos: &mut Vec<(&Path, Desplegado)>,
        hechos: &mut Vec<Result<ReporteEscaneo>>,
    ) {
        let todos: Vec<&Desplegado> = juntos.iter().map(|(_, t)| t).collect();
        match self.estados_de(&todos) {
            Ok(mut estados) => {
                for (archivo, todo) in juntos.iter() {
                    let suyos = estados
                        .as_mut()
                        .map(|e| e.drain(..todo.archivos.len()).collect());
                    hechos.push(self.mirar_desplegado(archivo, todo, suyos));
                }
            }
            Err(e) => {
                let motivo = crate::fallos::causa(&e);
                hechos.extend(juntos.iter().map(|_| Err(motivo.clone().into())));
            }
        }
        juntos.clear();
    }

    /// Abre `archivo` entero. Si no cabe por lo que otros tienen abierto, espera a que acaben.
    fn desplegado(&self, archivo: &Path, limites: LimitesExtraccion) -> Result<Desplegado> {
        self.presupuesto
            .por_turno(presupuesto::ESPERA, || self.desplegado_ya(archivo, limites))
    }

    fn desplegado_ya(&self, archivo: &Path, limites: LimitesExtraccion) -> Result<Desplegado> {
        let mut todo = Desplegado::nuevo(self.presupuesto);
        let nombre = PathBuf::from(archivo.file_name().unwrap_or_default());
        self.desplegar(archivo, &nombre, 0, limites, Instant::now(), &mut todo)?;
        Ok(todo)
    }

    /// Lo que dice `clamscan` de todo lo que hay en `todos`, seguido. Nada si no hay antivirus que preguntar.
    fn estados_de(&self, todos: &[&Desplegado]) -> Result<Option<Vec<EstadoClamscan>>> {
        let rutas: Vec<PathBuf> = todos
            .iter()
            .flat_map(|t| &t.archivos)
            .map(|m| m.ruta.clone())
            .collect();
        match self.escanear_clamscan_lote(&rutas) {
            Some(Err(error)) if no_arranca(error.as_ref()) => {
                let no = EstadoClamscan::NoAnalizado(NOTA_SIN_ANTIVIRUS.to_owned());
                Ok(Some(vec![no; rutas.len()]))
            }
            otro => otro.transpose(),
        }
    }

    /// Un libro que lleva dentro un programa. ClamAV ya lo abre y lo mira él; aquí solo se ve qué es cada cosa.
    /// Si no es algo que se abra así, vale lo que diga él; si no se abre por falta de sitio o de tiempo, se
    /// dice. `estado` suma lo de todos los libros de un mismo comprimido, que se miran desde `inicio`.
    fn mirar_libro(
        &self,
        libro: &Path,
        limites: LimitesExtraccion,
        estado: &mut EstadoExtraccion,
        inicio: Instant,
        r: &mut ReporteEscaneo,
    ) -> Result<()> {
        let mut carpetas = Vec::new();
        if let Err(motivo) = self.abrir_en(libro, limites, estado, inicio, &mut carpetas) {
            if no_lo_arregla_otro(&motivo) {
                r.falta(&en_claro(&motivo));
            }
            return Ok(());
        }
        let (mut suyos, mut anidados, mut notas) = (Vec::new(), Vec::new(), Vec::new());
        for carpeta in &carpetas {
            recorrer_extraidos(carpeta.ruta(), &mut suyos, &mut anidados, &mut notas)?;
            let (_, bytes) = medir_carpeta(carpeta.ruta())?;
            estado.bytes = estado.bytes.saturating_add(bytes);
        }
        for ruta in suyos {
            let nombre = carpetas
                .iter()
                .find_map(|c| ruta.strip_prefix(c.ruta()).ok())
                .unwrap_or(&ruta);
            self.aspecto_de(&ruta, nombre, r)?;
            if crate::disfraz::es_programa(&ruta) {
                r.avisar("Es un libro y lleva dentro un programa");
            }
        }
        Ok(())
    }

    /// Abre `archivo` y los comprimidos que lleve. Lo que no se pueda abrir se mira cerrado, y se dice.
    fn desplegar(
        &self,
        archivo: &Path,
        nombre: &Path,
        nivel: usize,
        limites: LimitesExtraccion,
        inicio: Instant,
        todo: &mut Desplegado,
    ) -> Result<()> {
        if nivel >= limites.max_profundidad {
            todo.sin_abrir(
                archivo,
                nombre,
                &format!(
                    "límite de profundidad de contenedores alcanzado ({})",
                    limites.max_profundidad
                ),
            );
            return Ok(());
        }
        let mut carpetas = Vec::new();
        let salio = self.abrir_en(archivo, limites, &todo.estado, inicio, &mut carpetas);
        if let Ok(Some(roto)) = &salio {
            todo.parcial = true;
            todo.notas.push((*roto).to_owned());
            if !todo.por_que.iter().any(|p| p == roto) {
                todo.por_que.push((*roto).to_owned());
            }
        }
        if let Err(motivo) = salio {
            match motivo {
                // Se repite entero cuando haya sitio.
                m if m == OCUPADO => return Err(m.into()),
                // Un `.gz` suelto no es un paquete para `tar`, y ClamAV sí sabe abrirlo.
                m if (m.contains(NO_ES_PAQUETE) || m == SIN_7ZZ) && comprimido_suelto(archivo) => {
                    todo.archivos.push(Miembro::nuevo(archivo, nombre));
                }
                m => todo.sin_abrir(archivo, nombre, &m),
            }
            return Ok(());
        }
        let mut regulares = Vec::new();
        let mut anidados = Vec::new();
        for carpeta in &carpetas {
            recorrer_extraidos(
                carpeta.ruta(),
                &mut regulares,
                &mut anidados,
                &mut todo.notas,
            )?;
        }
        let bytes = regulares
            .iter()
            .chain(&anidados)
            .filter_map(|r| fs::symlink_metadata(r).ok())
            .fold(0u64, |suma, m| suma.saturating_add(m.len()));
        todo.estado.miembros += regulares.len() + anidados.len();
        todo.estado.bytes = todo.estado.bytes.saturating_add(bytes);
        if todo.estado.miembros > limites.max_miembros || todo.estado.bytes > limites.max_bytes {
            todo.sin_abrir(
                archivo,
                nombre,
                "límite de extracción superado tras descomprimir",
            );
            return Ok(());
        }
        // De una imagen que abre `tar` solo vale lo que se ve si es todo lo que hay.
        let ocupa = fs::metadata(archivo).map_or(0, |m| m.len());
        if !es_paquete(archivo)
            && !(es_imagen(archivo) && self.siete_zip.is_some())
            && (bytes < ocupa / 10 * 9 || imagen_doble(archivo)?)
        {
            todo.sin_abrir(archivo, nombre, NOTA_IMAGEN);
            return Ok(());
        }
        if es_imagen(archivo) || ocupa <= MAXIMO_PAQUETE {
            todo.archivos.push(Miembro {
                abierto: true,
                ..Miembro::nuevo(archivo, nombre)
            });
        }
        let suyo = |ruta: &Path| {
            let dentro = carpetas
                .iter()
                .find_map(|c| ruta.strip_prefix(c.ruta()).ok())
                .unwrap_or(ruta);
            nombre.join(dentro)
        };
        for ruta in regulares {
            todo.archivos.push(Miembro::nuevo(&ruta, &suyo(&ruta)));
        }
        // Los trozos de uno partido se abren juntos, por el primero.
        let mut sueltos: Vec<PathBuf> = anidados;
        for c in crate::trozos::juntar(&sueltos.iter().map(PathBuf::as_path).collect::<Vec<_>>()) {
            let primero = c.primero().to_owned();
            sueltos.retain(|r| *r == primero || !c.trozos.contains(r));
        }
        let anidados: Vec<_> = sueltos.into_iter().map(|r| (suyo(&r), r)).collect();
        // Se borran cuando ya se ha mirado todo.
        todo.carpetas.append(&mut carpetas);
        for (nombre, ruta) in anidados {
            self.desplegar(&ruta, &nombre, nivel + 1, limites, inicio, todo)?;
        }
        Ok(())
    }

    /// Saca lo que lleva `archivo` a carpetas temporales: una, o una por cada sistema de archivos que tenga
    /// una imagen. Si no se puede, dice por qué; si sale con algo roto, también, y lo que ha salido vale.
    fn abrir_en(
        &self,
        archivo: &Path,
        limites: LimitesExtraccion,
        estado: &EstadoExtraccion,
        inicio: Instant,
        carpetas: &mut Vec<CarpetaTemporal>,
    ) -> std::result::Result<Option<&'static str>, String> {
        let nueva =
            || CarpetaTemporal::crear(TEMPORAL_MIEMBROS).map_err(|e| crate::fallos::causa(&e));
        if es_imagen(archivo) {
            let Some(siete_zip) = &self.siete_zip else {
                let mut carpeta = nueva()?;
                let sitio = abrir_con_tar(archivo, carpeta.ruta(), limites, estado, inicio)?;
                carpeta.sitio = Some(sitio);
                carpetas.push(carpeta);
                return Ok(None);
            };
            // Cuenta lo de todos: cada uno puede traer sus propios archivos.
            let mut estado = *estado;
            for como in sistemas_de(archivo, siete_zip, limites, &estado, inicio)? {
                let mut carpeta = nueva()?;
                let orden = SieteZip {
                    programa: siete_zip,
                    como,
                };
                carpeta.sitio =
                    Some(orden.abrir(archivo, carpeta.ruta(), limites, &estado, inicio)?);
                let (miembros, bytes) =
                    medir_carpeta(carpeta.ruta()).map_err(|e| crate::fallos::causa(&e))?;
                estado.miembros = estado.miembros.saturating_add(miembros);
                estado.bytes = estado.bytes.saturating_add(bytes);
                carpetas.push(carpeta);
            }
            return Ok(None);
        }
        let mut carpeta = nueva()?;
        let como = Como {
            // Lo que se salve se mira: la persona puede querer quedárselo.
            lo_que_se_pueda: true,
            marcha: None,
        };
        let sacado = Abridor::nuevo(archivo, self.siete_zip.as_deref())?.sacar(
            carpeta.ruta(),
            limites,
            estado,
            inicio,
            como,
        )?;
        carpeta.sitio = Some(sacado.sitio);
        carpetas.push(carpeta);
        if sacado.danados.is_empty() {
            Ok(None)
        } else {
            Ok(Some(NOTA_DANADO))
        }
    }

    /// Mira todo lo que ha salido de `archivo`, con lo que ya ha dicho `clamscan` de ello.
    fn mirar_desplegado(
        &self,
        archivo: &Path,
        todo: &Desplegado,
        estados: Option<Vec<EstadoClamscan>>,
    ) -> Result<ReporteEscaneo> {
        let mut r = ReporteEscaneo {
            parcial: todo.parcial,
            notas: todo.notas.clone(),
            por_que: todo.por_que.clone(),
            ..ReporteEscaneo::vacio()
        };
        let mut motores = BTreeSet::new();
        let limites = LimitesExtraccion::para(archivo);
        let de_libros = LimitesExtraccion {
            tiempo_max: limites.tiempo_max.max(TIEMPO_LIBROS),
            ..limites
        };
        // Uno a uno, y se borran: lo que ocupan no se junta, pero lo que cuesta abrirlos sí.
        let (mut en_libros, inicio) = (EstadoExtraccion::nuevo(self.presupuesto), Instant::now());
        for m in &todo.archivos {
            if m.ruta != archivo {
                // Su nombre empieza por el del paquete, que ya se ha mirado: aquí cuenta lo de dentro.
                let nombre: PathBuf = m.nombre.iter().skip(1).collect();
                self.aspecto_de(&m.ruta, &nombre, &mut r)?;
                if es_libro_paquete(&m.ruta) {
                    self.mirar_libro(&m.ruta, de_libros, &mut en_libros, inicio, &mut r)?;
                }
            }
            if let Some(yara) = &self.yara {
                motores.insert("yara".to_owned());
                yara.apuntar(&m.ruta, &mut r)?;
            }
        }
        for (m, estado) in todo.archivos.iter().zip(estados.into_iter().flatten()) {
            match estado {
                EstadoClamscan::Limpio => {
                    motores.insert("clamscan".to_owned());
                }
                EstadoClamscan::Infectado(firmas) => {
                    motores.insert("clamscan".to_owned());
                    r.detecta.extend(firmas);
                }
                // Lo que lleva se ha mirado aparte.
                _ if m.abierto => {}
                EstadoClamscan::NoAnalizado(motivo) => r.falta(&motivo),
                EstadoClamscan::DemasiadoGrande => {
                    if basta_sin_clamav(&m.ruta) {
                        r.notas.push(NOTA_GRANDE.to_owned());
                    } else {
                        r.falta(NOTA_GRANDE);
                    }
                }
            }
        }
        r.motores = motores.into_iter().collect();
        Ok(r)
    }

    /// Lo que se ve en un archivo que iba dentro de otro, sin compararlo con ninguna lista.
    fn aspecto_de(&self, ruta: &Path, nombre: &Path, r: &mut ReporteEscaneo) -> Result<()> {
        let visto = crate::disfraz::mirar(ruta, nombre)?;
        r.disfrazados.extend(visto.disfraz);
        if visto.cerrado {
            r.falta(NOTA_CLAVE);
        }
        if let Some(aviso) = visto.aviso {
            r.avisar(&aviso);
        }
        Ok(())
    }
}

impl ReporteEscaneo {
    fn vacio() -> Self {
        Self {
            detecta: Vec::new(),
            indicios: Vec::new(),
            motores: Vec::new(),
            clamscan_disponible: true,
            parcial: false,
            notas: Vec::new(),
            disfrazados: Vec::new(),
            por_que: Vec::new(),
        }
    }

    /// Algo se ha quedado sin mirar.
    fn falta(&mut self, motivo: &str) {
        self.clamscan_disponible = false;
        self.parcial = true;
        self.notas.push(motivo.to_owned());
        self.avisar(motivo);
    }

    /// Algo que conviene saber antes de abrirlo. Una sola vez, aunque pase en cien archivos.
    fn avisar(&mut self, que: &str) {
        if !self.por_que.iter().any(|p| p == que) {
            self.por_que.push(que.to_owned());
        }
    }
}

/// ¿Es que `clamscan` no está o no se deja ejecutar?
fn no_arranca(error: &(dyn std::error::Error + Send + Sync + 'static)) -> bool {
    let suyo = error.downcast_ref::<std::io::Error>().is_some_and(|io| {
        matches!(
            io.kind(),
            std::io::ErrorKind::NotFound | std::io::ErrorKind::PermissionDenied
        ) || io.raw_os_error() == Some(OTRA_ARQUITECTURA)
    });
    if suyo {
        ANTIVIRUS_FALLA.store(true, Ordering::Release);
    }
    suyo
}

/// `EBADARCH`: el programa es de otro procesador.
const OTRA_ARQUITECTURA: i32 = 86;

/// Un archivo de los que ha dado un comprimido.
struct Miembro {
    ruta: PathBuf,
    /// Cómo se llama dentro, con el del paquete delante.
    nombre: PathBuf,
    /// Es el propio paquete, y ya se ha sacado lo que lleva.
    abierto: bool,
}

impl Miembro {
    fn nuevo(ruta: &Path, nombre: &Path) -> Self {
        Self {
            ruta: ruta.to_owned(),
            nombre: nombre.to_owned(),
            abierto: false,
        }
    }
}

/// Lo que sale de abrir un comprimido y los que lleve dentro.
struct Desplegado {
    archivos: Vec<Miembro>,
    /// Donde están, que se borran al soltarlas.
    carpetas: Vec<CarpetaTemporal>,
    estado: EstadoExtraccion,
    parcial: bool,
    notas: Vec<String>,
    por_que: Vec<String>,
}

impl Desplegado {
    fn nuevo(presupuesto: &'static Presupuesto) -> Self {
        Self {
            archivos: Vec::new(),
            carpetas: Vec::new(),
            estado: EstadoExtraccion::nuevo(presupuesto),
            parcial: false,
            notas: Vec::new(),
            por_que: Vec::new(),
        }
    }

    fn sin_abrir(&mut self, archivo: &Path, nombre: &Path, motivo: &str) {
        self.archivos.push(Miembro::nuevo(archivo, nombre));
        self.parcial = true;
        self.notas.push(motivo.to_owned());
        let en_claro = en_claro(motivo).into_owned();
        if !self.por_que.contains(&en_claro) {
            self.por_que.push(en_claro);
        }
    }
}

impl Default for EscaneoLocal {
    fn default() -> Self {
        Self::nuevo()
    }
}

/// Recorre `carpeta` usando `symlink_metadata`, omitiendo enlaces simbólicos y cualquier entrada
/// que no sea archivo regular o directorio.
fn recorrer_extraidos(
    carpeta: &Path,
    regulares: &mut Vec<PathBuf>,
    anidados: &mut Vec<PathBuf>,
    notas: &mut Vec<String>,
) -> Result<()> {
    let mut entradas = fs::read_dir(carpeta)?
        .map(|e| e.map(|entry| entry.path()))
        .collect::<std::io::Result<Vec<_>>>()?;
    entradas.sort();
    for path in entradas {
        let meta = fs::symlink_metadata(&path)?;
        let tipo = meta.file_type();
        if tipo.is_symlink() {
            notas.push(format!("enlace simbólico omitido: {}", path.display()));
            continue;
        }
        if tipo.is_dir() {
            recorrer_extraidos(&path, regulares, anidados, notas)?;
            continue;
        }
        if !tipo.is_file() {
            notas.push(format!("entrada no regular omitida: {}", path.display()));
            continue;
        }
        if es_paquete(&path) {
            anidados.push(path);
        } else {
            regulares.push(path);
        }
    }
    Ok(())
}

/// Lo que dice `tar` de algo que no es un paquete de archivos.
const NO_ES_PAQUETE: &str = "Unrecognized archive format";

fn comprimido_suelto(ruta: &Path) -> bool {
    ruta.extension().is_some_and(|e| {
        ["gz", "bz2", "xz"]
            .iter()
            .any(|a| e.eq_ignore_ascii_case(a))
    })
}

/// ¿Lleva la imagen otro sistema de archivos además del que enseña `tar`? macOS o Windows podrían
/// abrir ese, con otra cosa dentro.
fn imagen_doble(ruta: &Path) -> std::io::Result<bool> {
    let Marcas { udf, apple } = marcas_de_imagen(ruta)?;
    Ok(udf || apple)
}

/// Los sistemas de archivos que lleva una imagen además del de siempre.
struct Marcas {
    udf: bool,
    apple: bool,
}

fn marcas_de_imagen(ruta: &Path) -> std::io::Result<Marcas> {
    const SECTOR: usize = 2048;
    let mut inicio = Vec::new();
    fs::File::open(ruta)?
        .take(64 * SECTOR as u64)
        .read_to_end(&mut inicio)?;
    let en = |donde: usize, marca: &[u8]| {
        inicio
            .get(donde..)
            .is_some_and(|resto| resto.starts_with(marca))
    };
    let udf = (16..64).any(|n| [b"NSR02", b"NSR03"].iter().any(|m| en(n * SECTOR + 1, *m)));
    let mapa_de_apple = en(0, b"ER") || (1..8).any(|n| en(n * 512, b"PM\0\0"));
    let hfs = [b"H+", b"HX", b"BD"].iter().any(|m| en(1024, *m));
    Ok(Marcas {
        udf,
        apple: mapa_de_apple || hfs,
    })
}

/// ¿Se quedó sin abrir por lo que ocupa o por lo que tarda? Entonces no es que no se sepa leer: probar con
/// otro programa daría lo mismo.
pub(crate) fn no_lo_arregla_otro(motivo: &str) -> bool {
    [OCUPADO, "límite", "tiempo máximo", "espacio"]
        .iter()
        .any(|m| motivo.contains(m))
}

/// Saca lo que lleva `archivo` en `destino`, con `tar`, si cabe en los límites y en el disco. Devuelve el
/// sitio que ocupa.
fn abrir_con_tar(
    archivo: &Path,
    destino: &Path,
    limites: LimitesExtraccion,
    estado: &EstadoExtraccion,
    inicio: Instant,
) -> std::result::Result<Reserva, String> {
    let bytes = inspeccionar_contenedor(abrir_comprimido(archivo)?, limites, estado, inicio)?;
    let sitio = estado
        .presupuesto
        .reservar(destino, bytes, limites.margen(bytes))?;
    extraer_con_limites(
        abrir_comprimido(archivo)?,
        destino,
        &sitio,
        limites,
        estado,
        inicio,
    )?;
    Ok(sitio)
}

/// Extrae `comprimido` en `destino` vigilando tiempo, tamaño y número real de miembros.
fn extraer_con_limites(
    comprimido: fs::File,
    destino: &Path,
    sitio: &Reserva,
    limites: LimitesExtraccion,
    estado: &EstadoExtraccion,
    inicio: Instant,
) -> std::result::Result<(), String> {
    let mut tar = tar_encerrado(comprimido, Some(destino))?;
    tar.arg("-x")
        .arg("--no-same-owner")
        .arg("--no-same-permissions")
        .current_dir(destino);
    vigilar_extraccion(&mut tar, destino, sitio, limites, estado, inicio)
}

/// 7-Zip, encerrado: solo lee el archivo que se le da y solo escribe en la carpeta temporal. No monta nada:
/// descomprime y lee él mismo los sistemas de archivos.
struct SieteZip<'a> {
    programa: &'a Path,
    /// Como qué hay que leerlo, si caben varias respuestas.
    como: Option<&'static str>,
}

impl SieteZip<'_> {
    fn orden(
        &self,
        que: &str,
        archivo: &Path,
        destino: Option<&Path>,
    ) -> std::result::Result<Command, String> {
        // Un enlace llevaría a leer otra cosa.
        abrir_comprimido(archivo)?;
        let mut orden = Caja {
            programa: self.programa,
            lee: Some(archivo),
            escribe: destino,
            puerto: None,
        }
        .orden_con(&Permisos::default())
        .map_err(|e| {
            undaload_sistema::diario::anotar("antivirus", e);
            NOTA_IMAGEN.to_owned()
        })?;
        orden.args([que, "-y", "-bd", "-p-", "-snl-"]);
        if let Some(como) = self.como {
            orden.arg(format!("-t{como}"));
        }
        orden.stdin(Stdio::null());
        Ok(orden)
    }

    fn abrir(
        &self,
        archivo: &Path,
        destino: &Path,
        limites: LimitesExtraccion,
        estado: &EstadoExtraccion,
        inicio: Instant,
    ) -> std::result::Result<Reserva, String> {
        let real = archivo
            .canonicalize()
            .map_err(|e| crate::fallos::causa(&e))?;
        let listado = self
            .orden("l", archivo, None)?
            .args(["-slt", "-ba", "--"])
            .arg(&real)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| crate::fallos::causa(&e))?;
        let bytes = leer_listado_con(listado, limites, estado, inicio, |linea| {
            if linea.starts_with("Path = ") {
                return Some((1, 0));
            }
            let bytes = linea.strip_prefix("Size = ")?.trim().parse().ok()?;
            Some((0, bytes))
        })?;
        let sitio = estado
            .presupuesto
            .reservar(destino, bytes, limites.margen(bytes))?;
        let mut en = std::ffi::OsString::from("-o");
        en.push(
            destino
                .canonicalize()
                .map_err(|e| crate::fallos::causa(&e))?,
        );
        let mut orden = self.orden("x", archivo, Some(destino))?;
        orden.arg(en).arg("--").arg(&real);
        vigilar_extraccion(&mut orden, destino, &sitio, limites, estado, inicio)?;
        Ok(sitio)
    }
}

/// Las particiones de un DMG que no llevan archivos.
const PARTICIONES_DE_ORDEN: [&str; 7] = [
    "mbr",
    "gpt",
    "free",
    "partition_map",
    "partition map",
    "driver",
    "ddm",
];

/// Como qué sistemas de archivos hay que abrir una imagen para verla entera. Un disco puede enseñar una cosa
/// en Windows y otra en un Mac: se miran todas. Lo que lista lo escribe quien hizo la imagen: va con los mismos
/// límites que al abrirla.
fn sistemas_de(
    archivo: &Path,
    siete_zip: &Path,
    limites: LimitesExtraccion,
    estado: &EstadoExtraccion,
    inicio: Instant,
) -> std::result::Result<Vec<Option<&'static str>>, String> {
    let causa = |e: std::io::Error| crate::fallos::causa(&e);
    if con_extension(archivo, &["iso"]) {
        let Marcas { udf, apple } = marcas_de_imagen(archivo).map_err(causa)?;
        let mut cuales = vec![Some("iso")];
        cuales.extend(udf.then_some(Some("udf")));
        // Con mapa de particiones o sin él, 7-Zip encuentra solo la de Apple.
        cuales.extend(apple.then_some(None));
        return Ok(cuales);
    }
    let orden = SieteZip {
        programa: siete_zip,
        como: Some("dmg"),
    };
    let listado = orden
        .orden("l", archivo, None)?
        .args(["-slt", "-ba", "--"])
        .arg(archivo.canonicalize().map_err(causa)?)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(causa)?;
    let con_archivos = Arc::new(AtomicUsize::new(0));
    let cuenta = Arc::clone(&con_archivos);
    let leido = leer_listado_con(listado, limites, estado, inicio, move |linea| {
        let particion = linea.strip_prefix("Path = ")?.to_lowercase();
        let de_orden = PARTICIONES_DE_ORDEN.iter().any(|o| particion.contains(o));
        cuenta.fetch_add(usize::from(!de_orden), Ordering::Relaxed);
        Some((1, 0))
    });
    // Que 7-Zip se queje de la imagen no es pasarse: si no se deja abrir, se dirá al abrirla.
    if let Err(motivo) = leido
        && no_lo_arregla_otro(&motivo)
    {
        return Err(motivo);
    }
    // 7-Zip abre una sola: con dos, la otra quedaría sin mirar.
    if con_archivos.load(Ordering::Relaxed) > 1 {
        return Err(NOTA_IMAGEN.to_owned());
    }
    Ok(vec![None])
}

/// `tar`, que solo puede leer `archivo` y escribir en `destino`.
fn abrir_comprimido(archivo: &Path) -> std::result::Result<fs::File, String> {
    crate::dentro::abrir_suelto(archivo).map_err(|e| crate::fallos::causa(&e))
}

/// `tar` con el comprimido ya abierto en su entrada: no puede abrir ningún otro archivo de la persona.
pub(crate) fn tar_encerrado(
    comprimido: fs::File,
    destino: Option<&Path>,
) -> std::result::Result<Command, String> {
    let mut orden = Caja {
        programa: Path::new("/usr/bin/tar"),
        lee: None,
        escribe: destino,
        puerto: None,
    }
    .orden_con(&Permisos::default())
    .map_err(|e| {
        undaload_sistema::diario::anotar("antivirus", e);
        "no se pudo preparar la lectura del comprimido".to_owned()
    })?;
    // Con una contraseña que no es, falla en el acto. Sin ninguna, si hay una terminal, se queda preguntándola.
    orden
        .args(["--passphrase", "-", "-f", "-"])
        .stdin(comprimido);
    Ok(orden)
}

/// Ejecuta `tar -tvf` con límite de tiempo, miembros y bytes antes de extraer.
fn inspeccionar_contenedor(
    comprimido: fs::File,
    limites: LimitesExtraccion,
    estado: &EstadoExtraccion,
    inicio: Instant,
) -> std::result::Result<u64, String> {
    let tar = tar_encerrado(comprimido, None)?
        .arg("-t")
        .arg("-v")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| {
            format!(
                "no se pudo inspeccionar contenedor: {}",
                crate::fallos::causa(&e)
            )
        })?;
    leer_listado(tar, limites, estado, inicio, |_| {})
}

/// Suma lo que lista `tar`; `mira` recibe cada línea que habla de un miembro.
pub(crate) fn leer_listado(
    tar: Child,
    limites: LimitesExtraccion,
    estado: &EstadoExtraccion,
    inicio: Instant,
    mut mira: impl FnMut(&str) + Send + 'static,
) -> std::result::Result<u64, String> {
    leer_listado_con(tar, limites, estado, inicio, move |linea| {
        let primero = linea.chars().next()?;
        if !matches!(primero, '-' | 'd' | 'l' | 'b' | 'c' | 'p' | 's') {
            return None;
        }
        mira(linea);
        let bytes = if primero == '-' {
            linea.split_whitespace().nth(4).and_then(|s| s.parse().ok())
        } else {
            None
        };
        Some((1, bytes.unwrap_or(0)))
    })
}

/// Lo más largo que puede ser un renglón de un listado: una ruta no pasa de unos pocos KiB.
const LINEA_MAX: u64 = 256 * 1024;

/// Suma los miembros y los bytes que `entender` saca de cada línea y espera a que el programa acabe. Si pasa
/// de un límite deja de leer, y se cierra al no tener quien le lea.
pub(crate) fn leer_listado_con(
    mut child: Child,
    limites: LimitesExtraccion,
    estado: &EstadoExtraccion,
    inicio: Instant,
    mut entender: impl FnMut(&str) -> Option<(usize, u64)> + Send + 'static,
) -> std::result::Result<u64, String> {
    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    let stderr_handle = crate::abridor::quejas(stderr);

    let mut miembros = estado.miembros;
    let mut bytes = estado.bytes;
    let bytes_propios;
    let mut error_limite: Option<String> = None;
    let base_miembros = estado.miembros;
    let base_bytes = estado.bytes;

    let lector_handle = thread::spawn(move || {
        let mut m = 0usize;
        let mut b = 0u64;
        if let Some(out) = stdout {
            let mut out = BufReader::new(out);
            let mut linea = Vec::new();
            loop {
                linea.clear();
                let leidos = (&mut out).take(LINEA_MAX).read_until(b'\n', &mut linea);
                if !leidos.is_ok_and(|n| n > 0) {
                    break;
                }
                if linea.len() as u64 == LINEA_MAX {
                    return Err("límite de largo de un nombre superado".to_owned());
                }
                let texto = String::from_utf8_lossy(&linea);
                let Some((miembros, bytes)) = entender(texto.trim_end_matches(['\n', '\r'])) else {
                    continue;
                };
                m = m.saturating_add(miembros);
                if base_miembros.saturating_add(m) > limites.max_miembros {
                    return Err(format!(
                        "límite de miembros superado ({})",
                        limites.max_miembros
                    ));
                }
                b = b.saturating_add(bytes);
                if base_bytes.saturating_add(b) > limites.max_bytes {
                    return Err(format!(
                        "límite de bytes extraídos superado ({})",
                        limites.max_bytes
                    ));
                }
            }
        }
        Ok((m, b))
    });

    let status = loop {
        if inicio.elapsed() >= limites.tiempo_max {
            let _ = child.kill();
            let _ = child.wait();
            error_limite = Some("tiempo máximo de inspección superado".to_string());
            break None;
        }
        match child.try_wait() {
            Ok(Some(st)) => break Some(st),
            Ok(None) => thread::sleep(Duration::from_millis(20)),
            Err(e) => {
                error_limite = Some(format!(
                    "No se pudo leer el contenido del comprimido: {}",
                    crate::fallos::causa(&e)
                ));
                break None;
            }
        }
    };

    let stderr_texto = stderr_handle.join().unwrap_or_default();
    if let Some(motivo) = error_limite {
        let _ = lector_handle.join();
        return Err(motivo);
    }

    match lector_handle.join() {
        Ok(Ok((m, b))) => {
            miembros = miembros.saturating_add(m);
            bytes = bytes.saturating_add(b);
            bytes_propios = b;
        }
        Ok(Err(motivo)) => return Err(motivo),
        Err(_) => return Err("fallo interno leyendo listado de tar".to_string()),
    }

    if miembros > limites.max_miembros {
        return Err(format!(
            "límite de miembros superado ({})",
            limites.max_miembros
        ));
    }
    if bytes > limites.max_bytes {
        return Err(format!(
            "límite de bytes extraídos superado ({})",
            limites.max_bytes
        ));
    }

    match status {
        Some(st) if st.success() => Ok(bytes_propios),
        Some(st) => {
            let detalle = stderr_texto.trim();
            if detalle.is_empty() {
                Err(format!("tar -t falló con código {:?}", st.code()))
            } else {
                Err(format!("tar -t falló: {detalle}"))
            }
        }
        None => Err("no se pudo completar la inspección del contenedor".to_string()),
    }
}

/// Saca un comprimido en `destino`, que está vacío, con los límites del análisis y comprobando antes que cabe.
/// Devuelve lo que ocupa lo que ha salido y lo que ha salido roto.
pub(crate) fn extraer_en(
    archivo: &Path,
    destino: &Path,
    limites: LimitesExtraccion,
    como: Como<'_>,
) -> Result<(u64, Vec<String>)> {
    let siete_zip = crate::abridor::siete_zip();
    let abridor = Abridor::nuevo(archivo, siete_zip.as_deref())?;
    let sacado = extraer_con(&presupuesto::DE_LA_APP, destino, |estado| {
        abridor.sacar(destino, limites, estado, Instant::now(), como)
    })?;
    Ok((medir_carpeta(destino)?.1, sacado.danados))
}

/// Un ZIP que trae un programa: `ditto` conserva los permisos y las fichas sin los que no
/// abriría. Devuelve el sitio que ocupa, para soltarlo al borrarlo.
pub(crate) fn extraer_programa(zip: &Path, destino: &Path) -> Result<Reserva> {
    let limites = LimitesExtraccion::para(zip);
    extraer_con(&presupuesto::DE_LA_APP, destino, |estado| {
        let inicio = Instant::now();
        let bytes = inspeccionar_contenedor(abrir_comprimido(zip)?, limites, estado, inicio)?;
        let sitio = estado
            .presupuesto
            .reservar(destino, bytes, limites.margen(bytes))?;
        let mut ditto = Caja {
            programa: Path::new("/usr/bin/ditto"),
            lee: None,
            escribe: Some(destino),
            puerto: None,
        }
        .orden_con(&Permisos {
            lee: &[zip],
            ..Permisos::default()
        })
        .map_err(|e| crate::fallos::causa(&e))?;
        ditto
            .args(["-x", "-k"])
            .arg(zip)
            .arg(destino)
            .stdin(Stdio::null());
        vigilar_extraccion(&mut ditto, destino, &sitio, limites, estado, inicio)?;
        Ok(sitio)
    })
}

/// Hace `sacar` en `destino` cuando haya sitio para ello.
fn extraer_con<T>(
    presupuesto: &'static Presupuesto,
    destino: &Path,
    sacar: impl Fn(&EstadoExtraccion) -> std::result::Result<T, String>,
) -> Result<T> {
    presupuesto.por_turno(presupuesto::ESPERA, || {
        // Puede quedar algo de un intento que se quedó sin sitio a medias.
        vaciar(destino)?;
        sacar(&EstadoExtraccion::nuevo(presupuesto))
            .map_err(|m| crate::abridor::para_la_persona(&m).into())
    })
}

/// Borra lo que haya en `carpeta`, y a ella no.
pub(crate) fn vaciar(carpeta: &Path) -> std::io::Result<()> {
    for resto in fs::read_dir(carpeta)?.flatten() {
        if resto.file_type()?.is_dir() {
            borrar_entera(&resto.path());
        } else {
            fs::remove_file(resto.path())?;
        }
    }
    Ok(())
}

/// Ejecuta la extracción y la corta si se pasa de tiempo, de tamaño o de miembros.
fn vigilar_extraccion(
    orden: &mut Command,
    destino: &Path,
    sitio: &Reserva,
    limites: LimitesExtraccion,
    estado: &EstadoExtraccion,
    inicio: Instant,
) -> std::result::Result<(), String> {
    let child = orden
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("no se pudo abrir: {}", crate::fallos::causa(&e)))?;
    let (status, quejas) = vigilar(child, destino, sitio, limites, estado, inicio, None)?;
    if !status.success() {
        let detalle = quejas.trim();
        return Err(if detalle.is_empty() {
            format!("tar -x falló con código {:?}", status.code())
        } else {
            format!("tar -x falló: {detalle}")
        });
    }
    sitio.escrita();
    Ok(())
}

/// Espera a que `child` acabe de sacar en `destino`, y lo corta si se pasa de tiempo, de tamaño o de miembros
/// o si se le pide en `marcha`. Da cómo ha acabado y de qué se ha quejado.
pub(crate) fn vigilar(
    mut child: Child,
    destino: &Path,
    sitio: &Reserva,
    limites: LimitesExtraccion,
    estado: &EstadoExtraccion,
    inicio: Instant,
    marcha: Option<&Marcha>,
) -> std::result::Result<(ExitStatus, String), String> {
    let stderr = child.stderr.take();
    let stderr_handle = crate::abridor::quejas(stderr);

    // Lo que ha salido hasta ahora, si no se pasa de nada. Lo que se lista puede mentir.
    let medir = || -> std::result::Result<(), String> {
        let Ok((m, b)) = medir_carpeta(destino) else {
            return Ok(());
        };
        if estado.miembros.saturating_add(m) > limites.max_miembros {
            return Err(format!(
                "límite de miembros extraídos superado ({})",
                limites.max_miembros
            ));
        }
        if estado.bytes.saturating_add(b) > limites.max_bytes {
            return Err(format!(
                "límite de bytes extraídos superado ({})",
                limites.max_bytes
            ));
        }
        if let Some(marcha) = marcha {
            marcha.va_por(b);
        }
        sitio.cubrir(destino, b)
    };
    let mut ultimo_chequeo = Instant::now();
    // Lo que ha estado en pausa no cuenta como que tarda.
    let mut en_pausa = Duration::ZERO;
    let fin = loop {
        if marcha.is_some_and(Marcha::parada) {
            break Err(crate::abridor::PARADO.to_owned());
        }
        if marcha.is_some_and(Marcha::en_pausa) {
            let desde = Instant::now();
            senal(&child, libc::SIGSTOP);
            while marcha.is_some_and(|m| m.en_pausa() && !m.parada()) {
                thread::sleep(Duration::from_millis(50));
            }
            senal(&child, libc::SIGCONT);
            en_pausa += desde.elapsed();
            continue;
        }
        if inicio.elapsed().saturating_sub(en_pausa) >= limites.tiempo_max {
            break Err("tiempo máximo de extracción superado".to_string());
        }
        if ultimo_chequeo.elapsed() >= Duration::from_millis(100) {
            if let Err(motivo) = medir() {
                break Err(motivo);
            }
            ultimo_chequeo = Instant::now();
        }
        match child.try_wait() {
            Ok(Some(status)) => break Ok(status),
            Ok(None) => thread::sleep(Duration::from_millis(20)),
            Err(e) => {
                break Err(format!(
                    "error esperando extracción de tar: {}",
                    crate::fallos::causa(&e)
                ));
            }
        }
    };
    if fin.is_err() {
        let _ = child.kill();
        let _ = child.wait();
    }
    let stderr_texto = stderr_handle.join().unwrap_or_default();
    let status = fin?;
    // Se mira a ratos: falta lo que haya salido desde la última vez.
    medir()?;
    Ok((status, stderr_texto))
}

pub(crate) fn senal(proceso: &Child, cual: libc::c_int) {
    if let Ok(pid) = libc::pid_t::try_from(proceso.id()) {
        // SAFETY: es un hijo nuestro que aún no se ha recogido: su número no puede ser ya de otro.
        unsafe { libc::kill(pid, cual) };
    }
}

/// Cuenta entradas y bytes reales bajo `carpeta` sin seguir enlaces simbólicos.
fn medir_carpeta(carpeta: &Path) -> std::io::Result<(usize, u64)> {
    let mut miembros = 0usize;
    let mut bytes = 0u64;
    for entrada in fs::read_dir(carpeta)? {
        let entrada = entrada?;
        let ruta = entrada.path();
        let meta = fs::symlink_metadata(&ruta)?;
        let tipo = meta.file_type();
        if tipo.is_symlink() {
            continue;
        }
        if tipo.is_dir() {
            let (m, b) = medir_carpeta(&ruta)?;
            miembros = miembros.saturating_add(m);
            bytes = bytes.saturating_add(b);
        } else if tipo.is_file() {
            miembros = miembros.saturating_add(1);
            bytes = bytes.saturating_add(meta.len());
        }
    }
    Ok((miembros, bytes))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// El `clamscan` de `UNDALOAD_CLAMSCAN`, como el que se instala la app, o el del sistema.
    fn el_de_verdad() -> EscaneoClamscan {
        std::env::var("UNDALOAD_CLAMSCAN").map_or_else(
            |_| EscaneoClamscan::nuevo(),
            |ruta| {
                assert!(!crate::firmas::entorno_clamav(Path::new(&ruta)).is_empty());
                EscaneoClamscan::nueva(ruta)
            },
        )
    }

    fn pe_real() -> Vec<u8> {
        let mut pe = vec![0u8; 0x90];
        pe[0..4].copy_from_slice(&[0x4D, 0x5A, 0x90, 0x00]);
        pe[0x3C..0x40].copy_from_slice(&0x80u32.to_le_bytes());
        pe[0x80..0x84].copy_from_slice(b"PE\0\0");
        pe
    }

    /// Lo que lista un `tar` de mentira que hace `orden`.
    fn listado(orden: &str, max_miembros: usize) -> std::result::Result<u64, String> {
        let tar = Command::new("/bin/sh")
            .args(["-c", orden])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("sh");
        let limites = LimitesExtraccion {
            max_miembros,
            ..LimitesExtraccion::por_defecto()
        };
        leer_listado(
            tar,
            limites,
            &EstadoExtraccion::nuevo(&presupuesto::DE_LA_APP),
            Instant::now(),
            |_| {},
        )
    }

    #[test]
    fn un_tar_que_tarda_en_cerrarse_no_ha_fallado() {
        let fila = "echo '-rw-r--r-- 0 yo yo 7 Dec 22 10:00 a.txt'";
        assert_eq!(listado(&format!("{fila}; exec >&-; sleep 0.3"), 9), Ok(7));
        let falla = listado(&format!("{fila}; exec >&-; sleep 0.1; exit 1"), 9);
        assert!(falla.is_err_and(|e| e.contains("Some(1)")));
        let desde = Instant::now();
        let muchos = listado(&format!("while :; do {fila}; done"), 9);
        assert!(muchos.is_err_and(|e| e.contains("límite de miembros")));
        assert!(desde.elapsed() < Duration::from_secs(5));
    }

    #[test]
    fn yara_por_defecto_detecta_cabecera_pe_real() {
        let yara = EscaneoYara::por_defecto();
        let pe = pe_real();
        let hallazgos = yara.escanear_bytes_clasificado(&pe).expect("scan");
        assert!(
            hallazgos
                .indicios
                .contains(&"CabeceraEjecutablePE".to_string()),
            "un PE real debe registrarse como indicio, no como malware directo"
        );
        assert!(
            hallazgos.detecta.is_empty(),
            "un PE por sí solo no es malware"
        );
        // La firma antigua 4D 5A 09 00 no es una cabecera PE real.
        let falso_antiguo = yara
            .escanear_bytes_clasificado(b"\x4d\x5a\x09\x00\x02\x00\x00\x00")
            .expect("scan");
        assert!(
            !falso_antiguo
                .indicios
                .contains(&"CabeceraEjecutablePE".to_string())
        );
        assert!(falso_antiguo.detecta.is_empty());
        // 4D 5A 90 00 sin PE\0\0 en e_lfanew no debe coincidir.
        let mut sin_pe = vec![0u8; 0x90];
        sin_pe[0..4].copy_from_slice(&[0x4D, 0x5A, 0x90, 0x00]);
        sin_pe[0x3C..0x40].copy_from_slice(&0x80u32.to_le_bytes());
        sin_pe[0x80..0x84].copy_from_slice(b"XXXX");
        let sin_firma = yara.escanear_bytes_clasificado(&sin_pe).expect("scan");
        assert!(
            !sin_firma
                .indicios
                .contains(&"CabeceraEjecutablePE".to_string())
        );
    }

    #[test]
    fn yara_por_defecto_bait_es_indicio_no_malware() {
        let yara = EscaneoYara::por_defecto();
        let hallazgos = yara
            .escanear_bytes_clasificado(b"README de bait: este torrent es fake")
            .expect("scan");
        assert!(hallazgos.indicios.contains(&"BaitDeTorrent".to_string()));
        assert!(hallazgos.detecta.is_empty());
        // Una palabra suelta en un texto cualquiera no es indicio de nada.
        let libro = yara
            .escanear_bytes_clasificado(b"And she steal love's sweet bait from fearful hooks")
            .expect("scan");
        assert!(libro.indicios.is_empty());
        // «bait» dentro de otra palabra (fullword): sin match.
        let dentro = yara
            .escanear_bytes_clasificado(b"debaiting the torrent")
            .expect("scan");
        assert!(dentro.indicios.is_empty());
        assert!(dentro.detecta.is_empty());
    }

    /// Un `clamscan` de mentira que apunta cada vez que carga las firmas y cada archivo que mira. Con «ROMPE» se cae.
    fn que_espera(nombre: &str, por_archivo: &str) -> (PathBuf, EscaneoClamscan) {
        let base =
            std::env::temp_dir().join(format!("undaload-espera-{nombre}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(base.join("firmas")).expect("firmas");
        fs::write(base.join("firmas/daily.cld"), "una").expect("firma");
        let bin = base.join("clamscan");
        let guion = format!(
            "#!/bin/sh\nB='{}'\necho carga >> \"$B/cargas\"\nfin=0\nver() {{ case \"$1\" in */fin) echo \"$1: OK\"; return;; esac; \
             echo x >> \"$B/mirados\"; {por_archivo}\nif grep -q ROMPE \"$1\"; then kill -9 $$; fi; \
             if grep -q MALO \"$1\"; then echo \"$1: Malo FOUND\"; fin=1; elif [ -s \"$1\" ]; then echo \"$1: OK\"; \
             else echo \"$1: Empty file\"; fi; }}\nfor a; do case \"$a\" in --file-list=*) while read -r r; do ver \"$r\"; \
             done < \"${{a#*=}}\";; -*) ;; *) ver \"$a\";; esac; done\nexit $fin\n",
            base.display()
        );
        fs::write(&bin, guion).expect("guion");
        fs::set_permissions(&bin, fs::Permissions::from_mode(0o755)).expect("chmod");
        let clamscan = EscaneoClamscan::nueva(bin.to_str().expect("utf8"))
            .con_base(base.join("firmas"))
            .sin_caja()
            .que_espera();
        (base, clamscan)
    }

    fn lineas(base: &Path, cual: &str) -> usize {
        fs::read_to_string(base.join(cual)).map_or(0, |t| t.lines().count())
    }

    /// Unos archivos en una carpeta de paso, como los deja el análisis.
    fn de_paso_con(que: &[&str]) -> (CarpetaTemporal, Vec<PathBuf>) {
        let carpeta = CarpetaTemporal::crear(TEMPORAL_COPIA).expect("carpeta");
        let rutas = que.iter().enumerate().map(|(i, que)| {
            let ruta = carpeta.ruta().join(format!("{i}: raro.txt"));
            fs::write(&ruta, que).expect("archivo");
            ruta
        });
        let rutas = rutas.collect();
        (carpeta, rutas)
    }

    const MALO: &str = "Malo FOUND";

    #[test]
    fn las_firmas_se_cargan_una_vez_para_varios_y_luego_se_sueltan() {
        let _mia = despierto::pruebas::para_mi();
        let (base, clamscan) = que_espera("una-vez", "");
        let (_c, rutas) = de_paso_con(&["bueno", "MALO", ""]);
        let malo = EstadoClamscan::Infectado(vec![MALO.to_owned()]);
        for _ in 0..3 {
            let juntos = clamscan.escanear_lote(&rutas).expect("lote");
            assert_eq!(
                juntos,
                [EstadoClamscan::Limpio, malo.clone(), EstadoClamscan::Limpio]
            );
            assert_eq!(clamscan.escanear_estado(&rutas[1]).expect("uno"), malo);
        }
        assert_eq!((lineas(&base, "cargas"), lineas(&base, "mirados")), (1, 12));

        // Con otras firmas, el que estaba ya no vale.
        fs::write(base.join("firmas/daily.cld"), "otras").expect("firma");
        clamscan.escanear_estado(&rutas[0]).expect("uno");
        assert_eq!(lineas(&base, "cargas"), 2);
        // Lo que no es de paso no se le puede enseñar: va aparte, y dos a la vez no caben.
        let fuera = base.join("fuera.txt");
        fs::write(&fuera, "MALO").expect("fuera");
        assert_eq!(clamscan.escanear_estado(&fuera).expect("aparte"), malo);
        assert_eq!(despierto::quien_espera(), None);

        clamscan.escanear_estado(&rutas[0]).expect("uno");
        assert!(despierto::quien_espera().is_some());
        despierto::soltar();
        assert_eq!(
            despierto::quien_espera(),
            None,
            "si alguien necesita el sitio, ya"
        );
        clamscan.escanear_estado(&rutas[0]).expect("uno");
        let limite = Instant::now() + Duration::from_secs(30);
        while despierto::quien_espera().is_some() {
            assert!(Instant::now() < limite, "en reposo no se queda nada");
            thread::sleep(Duration::from_millis(50));
        }
        let _ = fs::remove_dir_all(&base);
    }

    /// Si se cae con uno, los demás se miran igual, y de ese se dice lo mismo que sin él.
    #[test]
    fn si_se_cae_sale_lo_mismo_que_sin_el() {
        let _mia = despierto::pruebas::para_mi();
        let (base, clamscan) = que_espera("se-cae", "");
        let mut que = vec!["bueno"; 40];
        (que[3], que[35]) = ("MALO", "MALO");
        que.push("ROMPE");
        let (_c, rutas) = de_paso_con(&que);
        let con_el = clamscan.escanear_lote(&rutas).expect("lote");
        let sin_el = EscaneoClamscan {
            espera: false,
            ..clamscan
        };
        let solos = sin_el.escanear_lote(&rutas[..40]).expect("lote");
        assert_eq!(con_el[..32], solos[..32], "lo contestado vale");
        assert_eq!(con_el[3], EstadoClamscan::Infectado(vec![MALO.to_owned()]));
        // El trozo en el que se cayó se repite aparte y vuelve a caerse: nada de eso se da por limpio sin constar.
        assert_eq!(con_el[35], EstadoClamscan::Infectado(vec![MALO.to_owned()]));
        assert_eq!(
            con_el[40],
            EstadoClamscan::NoAnalizado(NOTA_SIN_ANTIVIRUS.to_owned())
        );
        assert_eq!(despierto::quien_espera(), None);

        // Tras caerse no se insiste.
        let cargas = lineas(&base, "cargas");
        let con_el = EscaneoClamscan {
            espera: true,
            ..sin_el
        };
        assert_eq!(
            con_el.escanear_estado(&rutas[0]).expect("uno"),
            EstadoClamscan::Limpio
        );
        assert_eq!(lineas(&base, "cargas"), cargas + 1);
        assert_eq!(despierto::quien_espera(), None);
        let _ = fs::remove_dir_all(&base);
    }

    /// Uno que nadie espera deja el sitio en cuanto hay prisa, y al volver no repite lo que ya sabía.
    #[test]
    fn el_de_fondo_cede_y_sigue_por_donde_iba() {
        let _mia = despierto::pruebas::para_mi();
        let (base, clamscan) = que_espera("cede", "sleep 0.02;");
        clamscan.de_fondo.store(true, Ordering::Relaxed);
        let (_c, rutas) = de_paso_con(&["bueno"; 96]);
        let hilo = thread::spawn(move || {
            despierto::pruebas::tambien_mia();
            clamscan.escanear_lote(&rutas).expect("lote")
        });
        let limite = Instant::now() + Duration::from_secs(120);
        while lineas(&base, "mirados") < 50 {
            assert!(Instant::now() < limite, "no avanza");
            thread::sleep(Duration::from_millis(5));
        }
        let prisa = Prisa::nueva();
        thread::sleep(Duration::from_secs(1));
        let paro = lineas(&base, "mirados");
        thread::sleep(Duration::from_secs(1));
        assert_eq!(lineas(&base, "mirados"), paro, "ha dejado el sitio");
        assert!(!hilo.is_finished(), "y le queda por mirar");
        drop(prisa);
        let fin = hilo.join().expect("acaba");
        assert_eq!(fin, vec![EstadoClamscan::Limpio; 96]);
        let (total, cargas) = (lineas(&base, "mirados"), lineas(&base, "cargas"));
        assert!(cargas >= 2, "volvió a por el resto");
        let repetidos = total - 96;
        assert!(
            repetidos <= 32 * (cargas - 1),
            "{total} en {cargas}: solo se repite lo que quedó a medias"
        );
        despierto::soltar();
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn de_lo_que_no_queda_claro_no_se_dice_nada() {
        let de = |que: &[&str]| de_lo_dicho(que.iter().map(|q| (*q).to_owned()).collect());
        assert_eq!(de(&["OK"]), Some(EstadoClamscan::Limpio));
        assert_eq!(de(&["Empty file"]), Some(EstadoClamscan::Limpio));
        assert_eq!(de(&[]), None);
        assert_eq!(de(&["Symbolic link"]), None);
        assert_eq!(
            de(&["No such file or directory", "Can't access file"]),
            None
        );
        let malo = Some(EstadoClamscan::Infectado(vec![MALO.to_owned()]));
        assert_eq!(de(&["OK", MALO]), malo, "manda lo malo");
        let limite = de(&["Heuristics.Limits.Exceeded.MaxScanSize FOUND"]);
        assert_eq!(
            limite,
            Some(EstadoClamscan::NoAnalizado(NOTA_LIMITE.to_owned()))
        );
    }

    #[test]
    fn solo_es_de_paso_lo_de_las_carpetas_de_esta_app() {
        let en = |c: String| std::env::temp_dir().join(c).join("a.txt");
        let yo = std::process::id();
        assert!(de_paso(&en(format!("undaload-gate-copia-{yo}-1-2"))));
        assert!(de_paso(&en(format!("undaload-gate-tanda-{yo}-1-2/0"))));
        assert!(!de_paso(&en(format!("undaload-gate-copia-{}-1-2", yo + 1))));
        assert!(!de_paso(&en(format!("undaload-clamscan-{yo}-1-2"))));
        assert!(!de_paso(&en("undaload-gate-copia".to_owned())));
        assert!(!de_paso(Path::new("/Users/alguien/a.txt")));
    }

    #[test]
    fn clamscan_codigos_de_salida_0_1_y_2() {
        let carpeta = std::env::temp_dir().join(format!(
            "undaload-engines-clamscan-codigos-{}",
            std::process::id()
        ));
        fs::create_dir_all(&carpeta).expect("carpeta");
        let ruta = carpeta.join("muestra.txt");
        fs::write(&ruta, b"hola").expect("write");

        let escribir_bin = |nombre: &str, script: &str| {
            let bin = carpeta.join(nombre);
            fs::write(&bin, script).expect("write");
            fs::set_permissions(&bin, fs::Permissions::from_mode(0o755)).expect("chmod");
            EscaneoClamscan::nueva(bin.to_str().expect("utf8")).sin_caja()
        };

        let bin_limpio = escribir_bin("clam-0", "#!/bin/sh\necho \"$1: OK\"\nexit 0\n");
        assert_eq!(
            bin_limpio.escanear_estado(&ruta).expect("0"),
            EstadoClamscan::Limpio
        );

        let bin_infectado = escribir_bin(
            "clam-1",
            "#!/bin/sh\necho \"$1: Win.Test.EICAR_HDB-1 FOUND\"\nexit 1\n",
        );
        assert_eq!(
            bin_infectado.escanear_estado(&ruta).expect("1"),
            EstadoClamscan::Infectado(vec!["Win.Test.EICAR_HDB-1 FOUND".to_string()])
        );

        let bin_sin_found = escribir_bin("clam-1-vacio", "#!/bin/sh\nexit 1\n");
        assert!(matches!(
            bin_sin_found.escanear_estado(&ruta).expect("1 vacio"),
            EstadoClamscan::NoAnalizado(_)
        ));

        let bin_error = escribir_bin(
            "clam-2",
            "#!/bin/sh\necho \"LibClamAV Error: No database\" >&2\nexit 2\n",
        );
        assert!(matches!(
            bin_error.escanear_estado(&ruta).expect("2"),
            EstadoClamscan::NoAnalizado(_)
        ));

        fs::remove_dir_all(&carpeta).expect("teardown");
    }

    #[test]
    fn nunca_hay_dos_clamscan_a_la_vez() {
        let carpeta =
            std::env::temp_dir().join(format!("undaload-clamscan-turno-{}", std::process::id()));
        fs::create_dir_all(&carpeta).expect("carpeta");
        let bin = carpeta.join("clamscan");
        // `mkdir` falla si ya hay otro dentro.
        let script = format!(
            "#!/bin/sh\nmkdir '{0}' || {{ echo \"x: Coinciden FOUND\"; exit 1; }}\nsleep 0.1\nrmdir '{0}'\n",
            carpeta.join("dentro").display()
        );
        fs::write(&bin, script).expect("write");
        fs::set_permissions(&bin, fs::Permissions::from_mode(0o755)).expect("chmod");
        let archivo = carpeta.join("a.txt");
        fs::write(&archivo, b"hola").expect("write");
        let bin = bin.to_str().expect("utf8");
        thread::scope(|s| {
            let varios: Vec<_> = (0..5)
                .map(|_| {
                    s.spawn(|| {
                        EscaneoClamscan::nueva(bin)
                            .sin_caja()
                            .escanear_estado(&archivo)
                    })
                })
                .collect();
            for uno in varios {
                let estado = uno.join().expect("hilo").expect("clamscan");
                assert_eq!(estado, EstadoClamscan::Limpio);
            }
        });
        fs::remove_dir_all(&carpeta).expect("teardown");
    }

    #[test]
    fn el_de_fondo_deja_su_turno_a_quien_espera_y_lo_retoma() {
        let _mia = despierto::pruebas::para_mi();
        let carpeta =
            std::env::temp_dir().join(format!("undaload-clamscan-cede-{}", std::process::id()));
        fs::create_dir_all(&carpeta).expect("carpeta");
        let bin = carpeta.join("clamscan");
        let diario = carpeta.join("diario");
        let script = format!(
            "#!/bin/sh\nfor a; do :; done\nn=${{a##*/}}\necho \"empieza $n\" >> '{0}'\n\
             case $n in fondo) sleep 2;; esac\necho \"acaba $n\" >> '{0}'\n",
            diario.display()
        );
        fs::write(&bin, script).expect("write");
        fs::set_permissions(&bin, fs::Permissions::from_mode(0o755)).expect("chmod");
        for nombre in ["fondo", "prisa"] {
            fs::write(carpeta.join(nombre), b"hola").expect("write");
        }
        let escaneo = |nombre: &str| {
            let mut clamscan = EscaneoClamscan::nueva(bin.to_str().expect("utf8")).sin_caja();
            clamscan.de_fondo = AtomicBool::new(nombre == "fondo");
            clamscan.escanear_estado(&carpeta.join(nombre))
        };
        let escrito = || fs::read_to_string(&diario).unwrap_or_default();
        thread::scope(|s| {
            let fondo = s.spawn(|| {
                despierto::pruebas::tambien_mia();
                escaneo("fondo")
            });
            while escrito().is_empty() {
                thread::sleep(Duration::from_millis(20));
            }
            assert_eq!(escaneo("prisa").expect("prisa"), EstadoClamscan::Limpio);
            assert!(!escrito().contains("acaba fondo"), "{}", escrito());
            let fondo = fondo.join().expect("hilo").expect("fondo");
            assert_eq!(fondo, EstadoClamscan::Limpio);
        });
        let diario = escrito();
        assert!(diario.matches("empieza fondo").count() > 1, "{diario}");
        assert_eq!(diario.matches("acaba fondo").count(), 1, "{diario}");
        fs::remove_dir_all(&carpeta).expect("teardown");
    }

    #[test]
    fn lo_que_clamav_no_mira_entero_no_es_limpio() {
        let carpeta =
            std::env::temp_dir().join(format!("undaload-clamscan-limites-{}", std::process::id()));
        fs::create_dir_all(&carpeta).expect("carpeta");
        // Como el de verdad: sin que se le pidan sus máximos, lo grande es «OK» sin mirarlo.
        let bin = carpeta.join("clamscan");
        fs::write(
            &bin,
            "#!/bin/sh\ncase \"$*\" in\n\
             *--alert-exceeds-max=yes*--max-filesize=2147483647*) ;;\n\
             *) echo \"falta pedirle que avise\"; exit 0;;\nesac\n\
             lista=\"\"\nfor a; do case \"$a\" in --file-list=*) lista=$(cat \"${a#*=}\");; esac; u=\"$a\"; done\n\
             [ -n \"$lista\" ] || lista=\"$u\"\ncodigo=0\n\
             echo \"$lista\" | while read -r r; do case \"$r\" in\n\
             *enorme*) echo \"$r: Heuristics.Limits.Exceeded.MaxScanSize FOUND\";;\n\
             *malo*) echo \"$r: Heuristics.Limits.Exceeded.MaxFiles FOUND\"; echo \"$r: Win.Prueba-1 FOUND\";;\n\
             *) echo \"$r: OK\";; esac; done\n\
             case \"$lista\" in *enorme*|*malo*) exit 2;; esac\n",
        )
        .expect("write");
        fs::set_permissions(&bin, fs::Permissions::from_mode(0o755)).expect("chmod");
        let clam = EscaneoClamscan::nueva(bin.to_str().expect("utf8")).sin_caja();
        let archivo = |nombre: &str| {
            let ruta = carpeta.join(nombre);
            fs::write(&ruta, b"hola").expect("write");
            ruta
        };
        let rutas = [
            archivo("enorme.dmg"),
            archivo("malo.zip"),
            archivo("bien.txt"),
        ];
        let esperado = |estados: &[EstadoClamscan]| {
            assert!(
                matches!(&estados[0], EstadoClamscan::NoAnalizado(_)),
                "{estados:?}"
            );
            assert_eq!(
                estados[1],
                EstadoClamscan::Infectado(vec!["Win.Prueba-1 FOUND".to_string()])
            );
            assert_eq!(estados[2], EstadoClamscan::Limpio);
        };
        esperado(&clam.escanear_lote(&rutas).expect("lote"));
        let sueltos: Vec<_> = rutas
            .iter()
            .map(|r| clam.escanear_estado(r).expect("suelto"))
            .collect();
        esperado(&sueltos);

        // Pasados los 2 GB no hay máximo que valga: un instalador se queda sin mirar; un vídeo, que no
        // se ejecuta, tiene bastante con las reglas propias.
        let gigante = |nombre: &str| {
            let ruta = carpeta.join(nombre);
            let archivo = fs::File::create(&ruta).expect("crear");
            archivo.set_len(MAXIMO_CLAMSCAN + 1).expect("largo");
            ruta
        };
        let (imagen, video) = (gigante("sistema.iso"), gigante("pelicula.mkv"));
        assert_eq!(
            clam.escanear_lote(&[imagen.clone(), rutas[2].clone()])
                .expect("lote"),
            [EstadoClamscan::DemasiadoGrande, EstadoClamscan::Limpio]
        );
        let local = EscaneoLocal {
            sin_clamscan: None,
            yara: None,
            clamscan: Some(clam),
            firmas: None,
            siete_zip: None,
            presupuesto: &presupuesto::DE_LA_APP,
        };
        let imagen = local.escanear(&imagen).expect("imagen");
        assert!(imagen.parcial && !imagen.clamscan_disponible);
        let video = local.escanear(&video).expect("vídeo");
        assert!(!video.parcial && video.clamscan_disponible);
        assert_eq!(video.notas, [NOTA_GRANDE]);
        fs::remove_dir_all(&carpeta).expect("teardown");
    }

    #[test]
    fn un_temporal_de_solo_lectura_tambien_se_borra() {
        let temporal = CarpetaTemporal::crear(TEMPORAL_MIEMBROS).expect("temporal");
        let ruta = temporal.ruta().to_path_buf();
        let fuera = std::env::temp_dir().join(format!("undaload-de-fuera-{}", std::process::id()));
        fs::create_dir_all(&fuera).expect("carpeta");
        let solo_lectura = fs::Permissions::from_mode(0o555);
        fs::set_permissions(&fuera, solo_lectura.clone()).expect("chmod");
        fs::create_dir_all(ruta.join("a/b")).expect("carpeta");
        fs::write(ruta.join("a/b/c"), b"hola").expect("write");
        std::os::unix::fs::symlink(&fuera, ruta.join("a/enlace")).expect("enlace");
        for carpeta in ["a/b", "a"] {
            fs::set_permissions(ruta.join(carpeta), solo_lectura.clone()).expect("chmod");
        }
        drop(temporal);
        assert!(!ruta.exists());
        let modo = fs::metadata(&fuera).expect("sigue").permissions().mode();
        assert_eq!(modo & 0o777, 0o555, "lo de fuera no se toca");
        fs::remove_dir(&fuera).expect("teardown");
    }

    /// Con una carpeta temporal larga no se podía ni empezar una descarga por SFTP.
    #[test]
    fn el_enchufe_cabe_aunque_la_carpeta_temporal_sea_larga() {
        let corta = undaload_encierro::carpeta_corta();
        let larga = corta.join("a".repeat(90));
        for (donde, dentro) in [(&corta, true), (&larga, false)] {
            let suya = CarpetaTemporal::para_enchufes_en(donde, "p").expect("carpeta");
            let ruta = suya.ruta().to_owned();
            assert_eq!(ruta.starts_with(donde), dentro, "{}", ruta.display());
            let modo = fs::metadata(&ruta).expect("está").permissions().mode();
            assert_eq!(modo & 0o777, 0o700, "solo la abre la persona");
            std::os::unix::net::UnixListener::bind(ruta.join("r")).expect("cabe");
            drop(suya);
            assert!(!ruta.exists(), "no deja nada");
        }
        assert_eq!(fs::read_dir(&larga).expect("está").count(), 0);
    }

    #[test]
    fn solo_recoge_los_temporales_de_una_app_cerrada() {
        let de = |pid: u32, resto: &str| {
            let ruta = std::env::temp_dir().join(format!("{TEMPORAL_MIEMBROS}-{pid}-{resto}"));
            fs::create_dir_all(&ruta).expect("carpeta");
            ruta
        };
        let mut cerrado = Command::new("/bin/date")
            .stdout(Stdio::null())
            .spawn()
            .expect("proceso");
        cerrado.wait().expect("acaba");
        let abandonada = de(cerrado.id(), "17-0");
        let en_uso = de(std::process::id(), "17-0");
        let ajena = de(cerrado.id(), "otra-cosa");
        recoger_temporales();
        assert!(!abandonada.exists() && en_uso.exists() && ajena.exists());
        for ruta in [en_uso, ajena] {
            fs::remove_dir_all(ruta).expect("teardown");
        }
    }

    /// Todo lo que la app deja de paso en la temporal se reconoce por su nombre, y nada más.
    #[test]
    fn se_sabe_de_quien_es_cada_cosa_de_paso() {
        for (nombre, pid) in [
            ("undaload-501-0.torrent", Some(501)),
            ("undaload-copia-501-3.png", Some(501)),
            ("undaload-de-otras-501-0", Some(501)),
            ("undaload-de-web-501-0", Some(501)),
            ("undaload-previa-501-7", Some(501)),
            ("undaload-recibos-501-0", Some(501)),
            ("undaload-taller-501-0", Some(501)),
            ("undaload-visor-501-2", Some(501)),
            (".undaload-melodia-501-3f9a", Some(501)),
            ("undaload-de-rato-501-17-0", Some(501)),
            ("undaload-w-3f9a", None),
            ("undaload-copia-de-ana", None),
            ("undaload-visor-501-", None),
            ("undaload-notas.torrent", None),
            (".undaload", None),
        ] {
            assert_eq!(proceso_de_temporal(nombre), pid, "{nombre}");
        }
    }

    /// Lo que escribe `pickle` de Python, a mano: aquí no se ejecuta ninguno.
    #[test]
    fn un_modelo_que_ejecuta_ordenes_se_reconoce_y_uno_normal_no() {
        let ordenes: [&[u8]; 7] = [
            b"cposix\nsystem\n(S'echo hola'\ntR.",
            b"\x80\x02csubprocess\ncheck_call\nq\x00.",
            b"\x80\x02c__builtin__\neval\nq\x00X\x01\x00\x00\x001.",
            b"\x80\x04\x95\x1f\0\0\0\0\0\0\0\x8c\x05posix\x94\x8c\x06system\x94\x93\x94.",
            // Las de diez letras llevan delante un 10, que es un salto de línea.
            b"\x80\x04\x8c\x0asubprocess\x94\x8c\x0acheck_call\x94\x93.",
            b"\x80\x04\x8c\x0asubprocess\x94\x8c\x05Popen\x94\x93.",
            b"\x80\x04\x8c\x08builtins\x94\x8c\x04exec\x94\x93.",
        ];
        let reglas = EscaneoYara::de_modelos();
        for orden in ordenes {
            assert_eq!(
                reglas.escanear_bytes(orden).expect("mirar"),
                [REGLA_DE_MODELOS],
                "{}",
                String::from_utf8_lossy(orden)
            );
        }
        for normal in [
            &b"\x80\x02ccollections\nOrderedDict\nq\x00)Rq\x01ctorch._utils\n_rebuild_tensor_v2\n"
                [..],
            b"\x80\x04\x8c\x05torch\x94\x8c\x0cFloatStorage\x94\x93.",
            b"GGUF\x03\0\0\0 system posix subprocess eval",
        ] {
            assert!(reglas.escanear_bytes(normal).expect("mirar").is_empty());
        }
        // Lo que cuenta de esto un libro no es un modelo.
        let base = std::env::temp_dir().join(format!("undaload-pickle-{}", std::process::id()));
        fs::create_dir_all(&base).expect("carpeta");
        for (nombre, senala) in [("m.ckpt", true), ("m.pt", true), ("seguridad.txt", false)] {
            let ruta = base.join(nombre);
            // Detrás de lo que se lee de los demás.
            let mut datos = vec![b' '; PRINCIPIO_YARA as usize + 10];
            datos.extend(ordenes[0]);
            fs::write(&ruta, datos).expect("escribir");
            let mut r = ReporteEscaneo::vacio();
            EscaneoYara::por_defecto()
                .apuntar(&ruta, &mut r)
                .expect("mirar");
            assert_eq!(!r.detecta.is_empty(), senala, "{nombre}");
        }
        fs::remove_dir_all(&base).expect("teardown");
    }

    #[test]
    fn el_motivo_se_cuenta_sin_la_jerga_de_la_herramienta() {
        for (dicho, parte) in [
            (
                "tar -x falló: tar: Passphrase required for this entry",
                "contraseña",
            ),
            ("7-Zip: ERROR: Wrong password : a.txt", "contraseña"),
            (
                "tar -x falló: Write failed: No space left on device",
                "No cabe en el disco",
            ),
            ("límite de miembros superado (20000)", "muchísimo más"),
            ("tiempo máximo de extracción superado", "Tarda demasiado"),
            (
                "tar -t falló: Truncated ZIP file data",
                "dañado o incompleto",
            ),
            (NOTA_IMAGEN, "imagen de disco"),
        ] {
            assert!(
                en_claro(dicho).contains(parte),
                "{dicho} → {}",
                en_claro(dicho)
            );
        }
    }

    #[test]
    fn un_gz_suelto_lo_abre_clamav() {
        let carpeta =
            std::env::temp_dir().join(format!("undaload-gz-suelto-{}", std::process::id()));
        fs::create_dir_all(&carpeta).expect("carpeta");
        let bin = carpeta.join("clamscan");
        fs::write(&bin, "#!/bin/sh\nexit 0\n").expect("write");
        fs::set_permissions(&bin, fs::Permissions::from_mode(0o755)).expect("chmod");
        let suelto = carpeta.join("lista.txt.gz");
        let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        gz.write_all(b"hola").expect("comprimir");
        fs::write(&suelto, gz.finish().expect("comprimir")).expect("write");
        let local = EscaneoLocal {
            sin_clamscan: None,
            yara: None,
            clamscan: Some(EscaneoClamscan::nueva(bin.to_str().expect("utf8")).sin_caja()),
            firmas: None,
            siete_zip: None,
            presupuesto: &presupuesto::DE_LA_APP,
        };
        let reporte = local.escanear_miembros(&suelto).expect("gz");
        assert!(!reporte.parcial, "{:?}", reporte.notas);
        // Un ZIP que no se puede abrir sigue sin darse por bueno.
        let roto = carpeta.join("roto.zip");
        fs::write(&roto, b"no es un zip").expect("write");
        assert!(local.escanear_miembros(&roto).expect("zip").parcial);
        fs::remove_dir_all(&carpeta).expect("teardown");
    }

    #[test]
    fn una_imagen_se_mira_por_dentro_si_se_ve_entera() {
        let carpeta =
            std::env::temp_dir().join(format!("undaload-imagen-enorme-{}", std::process::id()));
        let dentro = carpeta.join("dentro");
        fs::create_dir_all(&dentro).expect("carpeta");
        let bin = carpeta.join("clamscan");
        fs::write(
            &bin,
            "#!/bin/sh\nfor a; do case \"$a\" in --file-list=*) lista=$(cat \"${a#*=}\");; esac; done\n\
             echo \"$lista\" | while read -r r; do case \"$r\" in\n\
             *malo*) echo \"$r: Win.Prueba-1 FOUND\";; *) echo \"$r: OK\";; esac; done\n\
             case \"$lista\" in *malo*) exit 1;; esac\n",
        )
        .expect("write");
        fs::set_permissions(&bin, fs::Permissions::from_mode(0o755)).expect("chmod");
        let local = EscaneoLocal {
            sin_clamscan: None,
            yara: None,
            clamscan: Some(EscaneoClamscan::nueva(bin.to_str().expect("utf8")).sin_caja()),
            firmas: None,
            siete_zip: None,
            presupuesto: &presupuesto::DE_LA_APP,
        };
        fs::write(dentro.join("a.bin"), vec![7; 8_000_000]).expect("write");
        fs::write(dentro.join("malo.txt"), b"hola").expect("write");
        let imagen = carpeta.join("sistema.ISO");
        let hecho = Command::new("/usr/bin/tar")
            .args(["-c", "--format=iso9660", "-f"])
            .arg(&imagen)
            .arg("-C")
            .arg(&dentro)
            .arg(".")
            .status()
            .expect("tar");
        assert!(hecho.success());
        let entera = local.escanear_miembros(&imagen).expect("imagen");
        assert_eq!(entera.detecta, ["Win.Prueba-1 FOUND"], "{:?}", entera.notas);
        assert!(!entera.parcial, "{:?}", entera.notas);

        // Con otro sistema de archivos al lado, aunque `tar` lo enseñe casi todo, tampoco.
        for (donde, marca) in [(20 * 2048 + 1, &b"NSR03"[..]), (0, b"ER"), (1024, b"H+")] {
            let mut bytes = fs::read(&imagen).expect("leer");
            bytes[donde..donde + marca.len()].copy_from_slice(marca);
            let doble = carpeta.join("doble.iso");
            fs::write(&doble, bytes).expect("escribir");
            assert!(imagen_doble(&doble).expect("mirar"));
            assert!(local.escanear_miembros(&doble).expect("imagen").parcial);
        }
        assert!(!imagen_doble(&imagen).expect("mirar"));

        // Con algo detrás que `tar` no enseña no se puede dar por buena.
        let alargar = |bytes| {
            let archivo = fs::File::options().write(true).open(&imagen);
            archivo.expect("abrir").set_len(bytes).expect("alargar");
        };
        alargar(12_000_000);
        assert!(local.escanear_miembros(&imagen).expect("imagen").parcial);

        // Solo hace falta cuando ClamAV no puede con ella entera.
        assert!(!por_dentro(&imagen));
        alargar(MAXIMO_CLAMSCAN + 1);
        assert!(por_dentro(&imagen));
        let dmg = carpeta.join("otra.dmg");
        fs::rename(&imagen, &dmg).expect("renombrar");
        assert!(!por_dentro(&dmg));
        fs::remove_dir_all(&carpeta).expect("teardown");
    }

    /// `UNDALOAD_IMAGEN` es una ISO de más de 2 GB y `UNDALOAD_FIRMAS`, una carpeta con firmas.
    #[test]
    #[ignore = "necesita ClamAV, sus firmas y una imagen de verdad"]
    fn en_vivo_una_iso_de_mas_de_2_gb_se_mira_entera() {
        let de = |nombre| PathBuf::from(std::env::var_os(nombre).expect(nombre));
        let imagen = de("UNDALOAD_IMAGEN");
        assert!(por_dentro(&imagen));
        let clamscan = el_de_verdad().con_base(de("UNDALOAD_FIRMAS"));
        let local = EscaneoLocal::nuevo().con_clamscan(clamscan).de_fondo();
        let reporte = local.escanear_miembros(&imagen).expect("imagen");
        println!("{:?} {:?}", reporte.motores, reporte.notas);
        assert!(reporte.detecta.is_empty(), "{:?}", reporte.detecta);
        assert!(!reporte.parcial && reporte.clamscan_disponible);
    }

    /// Con el ClamAV de verdad y en su caja: nombres raros, un comprimido y otro disco.
    #[test]
    #[ignore = "necesita ClamAV instalado y monta una imagen"]
    fn en_vivo_clamav_encerrado_mira_lo_mismo() {
        let base = std::env::temp_dir().join(format!("undaload clam é-{}", std::process::id()));
        let firmas = base.join("mis firmas");
        fs::create_dir_all(&firmas).expect("carpeta");
        fs::write(
            firmas.join("p.ndb"),
            "Prueba:0:*:554e44414c4f41442d4d41524341444f52\n",
        )
        .expect("firma");
        let imagen = base.join("disco.dmg");
        let hdiutil = |argumentos: &[&str]| {
            let hecho = Command::new("/usr/bin/hdiutil")
                .args(argumentos)
                .stdout(Stdio::null())
                .status()
                .expect("hdiutil");
            assert!(hecho.success(), "{argumentos:?}");
        };
        let volumen = format!("Disco ñ {}", std::process::id());
        hdiutil(&[
            "create",
            "-size",
            "20m",
            "-fs",
            "APFS",
            "-volname",
            &volumen,
            &imagen.to_string_lossy(),
        ]);
        hdiutil(&["attach", "-nobrowse", &imagen.to_string_lossy()]);
        let fuera = Path::new("/Volumes").join(&volumen);
        let marca = b"antes UNDALOAD-MARCADOR despues";
        let clam = el_de_verdad().con_base(&firmas);
        let estados = std::panic::catch_unwind(|| {
            let mut rutas = Vec::new();
            for carpeta in [base.join("con espacios"), fuera.join("película")] {
                fs::create_dir_all(&carpeta).expect("carpeta");
                for (nombre, datos) in [("malo «x».bin", &marca[..]), ("bueno.txt", b"nada")] {
                    let ruta = carpeta.join(nombre);
                    fs::write(&ruta, datos).expect("escribir");
                    rutas.push(ruta);
                }
            }
            let comprimido = base.join("dentro.zip");
            let hecho = Command::new("/usr/bin/ditto")
                .args(["-c", "-k"])
                .arg(&rutas[0])
                .arg(&comprimido)
                .status()
                .expect("ditto");
            assert!(hecho.success());
            let local = EscaneoLocal {
                sin_clamscan: None,
                yara: None,
                clamscan: Some(el_de_verdad().con_base(&firmas)),
                firmas: None,
                siete_zip: None,
                presupuesto: &presupuesto::DE_LA_APP,
            };
            let miembros = local.escanear_miembros(&comprimido).expect("miembros");
            assert!(!miembros.parcial, "{:?}", miembros.notas);
            (
                clam.escanear_lote(&rutas).expect("lote"),
                clam.escanear_estado(&rutas[2]).expect("suelto"),
                miembros.detecta,
            )
        });
        hdiutil(&["detach", "-force", "-quiet", &fuera.to_string_lossy()]);
        let _ = fs::remove_dir_all(&base);
        let (lote, suelto, miembros) = estados.expect("análisis");
        let malo = EstadoClamscan::Infectado(vec!["Prueba.UNOFFICIAL FOUND".to_string()]);
        assert_eq!(
            lote,
            [
                malo.clone(),
                EstadoClamscan::Limpio,
                malo.clone(),
                EstadoClamscan::Limpio
            ]
        );
        assert_eq!(suelto, malo);
        assert_eq!(miembros, ["Prueba.UNOFFICIAL FOUND"]);
    }

    #[test]
    #[ignore = "necesita ClamAV instalado"]
    fn en_vivo_clamav_mira_lo_que_pasa_de_100_mb() {
        use std::io::{Seek, SeekFrom};
        let carpeta =
            std::env::temp_dir().join(format!("undaload-clamscan-grande-{}", std::process::id()));
        fs::create_dir_all(carpeta.join("base")).expect("carpeta");
        // Una firma de prueba propia, en hexadecimal: «UNDALOAD-MARCADOR».
        fs::write(
            carpeta.join("base/p.ndb"),
            "Prueba:0:*:554e44414c4f41442d4d41524341444f52\n",
        )
        .expect("firma");
        let ruta = carpeta.join("grande.dmg");
        let mut archivo = fs::File::create(&ruta).expect("crear");
        archivo.set_len(300 * 1024 * 1024).expect("largo");
        archivo
            .seek(SeekFrom::Start(200 * 1024 * 1024))
            .expect("saltar");
        archivo.write_all(b"UNDALOAD-MARCADOR").expect("marca");
        drop(archivo);
        let estado = el_de_verdad()
            .con_base(carpeta.join("base"))
            .escanear_estado(&ruta)
            .expect("clamscan");
        assert!(matches!(estado, EstadoClamscan::Infectado(_)), "{estado:?}");
        fs::remove_dir_all(&carpeta).expect("teardown");
    }

    #[test]
    fn clamscan_lote_agrupa_y_maneja_nombres_hostiles() {
        let carpeta = std::env::temp_dir().join(format!(
            "undaload-engines-clamscan-lote-{}",
            std::process::id()
        ));
        fs::create_dir_all(&carpeta).expect("carpeta");
        let contador = carpeta.join("llamadas.txt");
        let f_ok = carpeta.join("bueno.txt");
        let f_guion = carpeta.join("-hostil.txt");
        let f_salto = carpeta.join("salto\nmalo.txt");
        fs::write(&f_ok, b"ok").expect("write");
        fs::write(&f_guion, b"guion").expect("write");
        fs::write(&f_salto, b"salto").expect("write");

        let bin = carpeta.join("clam-lote");
        let script = format!(
            "#!/bin/sh\n\
case \"$*\" in *--file-list=*) echo lista;; *) echo suelto;; esac >> '{contador}'\n\
lista=\"\"\n\
for arg in \"$@\"; do\n\
  case \"$arg\" in\n\
    --file-list=*) lista=\"${{arg#--file-list=}}\" ;;\n\
  esac\n\
done\n\
if [ -n \"$lista\" ]; then\n\
  while IFS= read -r linea; do\n\
    case \"$linea\" in\n\
      *-hostil.txt) echo \"$linea: Win.Test.HOSTIL FOUND\" ;;\n\
      *) echo \"$linea: OK\" ;;\n\
    esac\n\
  done < \"$lista\"\n\
  exit 1\n\
fi\n\
echo \"salto: Win.Test.SALTO FOUND\"\n\
exit 1\n",
            contador = contador.display()
        );
        fs::write(&bin, script).expect("write");
        fs::set_permissions(&bin, fs::Permissions::from_mode(0o755)).expect("chmod");

        let clam = EscaneoClamscan::nueva(bin.to_str().expect("utf8")).sin_caja();
        let rutas = vec![f_ok, f_guion, f_salto];
        let estados = clam.escanear_lote(&rutas).expect("lote");
        assert_eq!(estados.len(), 3);
        assert_eq!(estados[0], EstadoClamscan::Limpio);
        assert_eq!(
            estados[1],
            EstadoClamscan::Infectado(vec!["Win.Test.HOSTIL FOUND".to_string()])
        );
        assert_eq!(
            estados[2],
            EstadoClamscan::Infectado(vec!["Win.Test.SALTO FOUND".to_string()])
        );
        // Dos invocaciones: una con --file-list para [bueno, -hostil] y otra individual para salto\nmalo.
        let llamadas = fs::read_to_string(&contador).expect("contador");
        assert_eq!(llamadas, "lista\nsuelto\n");
        fs::remove_dir_all(&carpeta).expect("teardown");
    }

    #[test]
    fn escaneo_miembros_limita_profundidad_anidada() {
        let base = std::env::temp_dir().join(format!(
            "undaload-engines-miembros-prof-{}",
            std::process::id()
        ));
        let staging = base.join("staging");
        fs::create_dir_all(&staging).expect("staging");
        fs::write(staging.join("hola.txt"), b"contenido").expect("hola");
        let interno = staging.join("interno.tar");
        assert!(
            Command::new("tar")
                .arg("-cf")
                .arg(&interno)
                .arg("hola.txt")
                .current_dir(&staging)
                .output()
                .expect("tar interno")
                .status
                .success()
        );
        let externo = base.join("externo.tar");
        assert!(
            Command::new("tar")
                .arg("-cf")
                .arg(&externo)
                .arg("interno.tar")
                .current_dir(&staging)
                .output()
                .expect("tar externo")
                .status
                .success()
        );
        let escaneo =
            EscaneoLocal::nuevo().con_clamscan(EscaneoClamscan::nueva("undaload-no-existe-xyz"));
        let limite = LimitesExtraccion {
            max_profundidad: 1,
            ..LimitesExtraccion::por_defecto()
        };
        let reporte = escaneo
            .escanear_miembros_con_limites(&externo, limite)
            .expect("prof");
        assert!(reporte.parcial);
        assert!(reporte.notas.iter().any(|n| n.contains("profundidad")));
        fs::remove_dir_all(&base).expect("teardown");
    }

    /// Un 7-Zip de mentira que lista sin parar: por renglones, en uno solo o sin decir nada. Se compila, que la
    /// caja no deja arrancar un guion.
    #[test]
    fn el_listado_de_un_dmg_tiene_tope_y_plazo() {
        const LISTA: &str = r#"
            #include <stdio.h>
            #include <time.h>
            #include <unistd.h>
            int main(void) {
                time_t fin = time(0) + 12;
                for (long n = 0; time(0) < fin && n < 3000000; n++) {
                    if (MODO == 0) puts("Path = particion mbr");
                    if (MODO == 1) fputs("Path = aaaaaaaaaaaaaaa", stdout);
                    if (MODO == 2) usleep(10000);
                }
                return 0;
            }"#;
        let base =
            std::env::temp_dir().join(format!("undaload-dmg-sin-fin-{}", std::process::id()));
        fs::create_dir_all(&base).expect("base");
        let (imagen, fuente) = (base.join("hostil.dmg"), base.join("lista.c"));
        fs::write(&imagen, vec![7_u8; 4096]).expect("imagen");
        fs::write(&fuente, LISTA).expect("fuente");
        let estado = EstadoExtraccion::nuevo(&presupuesto::DE_LA_APP);
        for (modo, dice) in ["miembros", "largo", "tiempo"].into_iter().enumerate() {
            let falso = base.join(format!("7zz-{modo}"));
            let hecho = Command::new("/usr/bin/cc")
                .arg(format!("-DMODO={modo}"))
                .arg(&fuente)
                .arg("-o")
                .arg(&falso)
                .status();
            assert!(hecho.expect("cc").success());
            let limites = LimitesExtraccion {
                tiempo_max: Duration::from_secs(3),
                ..LimitesExtraccion::por_defecto()
            };
            let inicio = Instant::now();
            let fin = EscaneoLocal::nuevo().con_7zz(&falso).abrir_en(
                &imagen,
                limites,
                &estado,
                inicio,
                &mut Vec::new(),
            );
            let motivo = fin.expect_err(dice);
            assert!(motivo.contains(dice), "{dice}: {motivo}");
            assert!(
                inicio.elapsed() < Duration::from_secs(8),
                "{dice}: no se ha cortado"
            );
        }
        fs::remove_dir_all(&base).expect("limpiar");
    }

    #[test]
    fn escaneo_miembros_omite_enlace_simbolico_hacia_fuera() {
        let base = std::env::temp_dir().join(format!(
            "undaload-engines-miembros-symlink-{}",
            std::process::id()
        ));
        let staging = base.join("staging");
        fs::create_dir_all(&staging).expect("staging");
        // Archivo externo con una regla custom inequívoca (no debe leerse jamás).
        let ajeno = base.join("secreto.txt");
        fs::write(&ajeno, b"SECRETO_EXTERNO_PROHIBIDO").expect("ajeno");
        let benigno = staging.join("ok.txt");
        fs::write(&benigno, b"contenido normal").expect("benigno");
        std::os::unix::fs::symlink(&ajeno, staging.join("escape.txt")).expect("symlink");
        let archivo_tar = base.join("con-symlink.tar");
        let creacion = Command::new("tar")
            .arg("-cf")
            .arg(&archivo_tar)
            .arg("ok.txt")
            .arg("escape.txt")
            .current_dir(&staging)
            .output()
            .expect("tar -cf");
        assert!(creacion.status.success());

        let yara = EscaneoYara::nueva(
            "rule Secreto { strings: $s = \"SECRETO_EXTERNO_PROHIBIDO\" condition: $s }",
        )
        .expect("yara");
        let escaneo = EscaneoLocal::nuevo()
            .con_yara(yara)
            .con_clamscan(EscaneoClamscan::nueva("undaload-no-existe-xyz"));
        let reporte = escaneo.escanear_miembros(&archivo_tar).expect("miembros");
        assert!(
            !reporte.detecta.contains(&"Secreto".to_string()),
            "no debe seguir enlaces simbólicos hacia fuera"
        );
        assert!(reporte.notas.iter().any(|n| n.contains("enlace simbólico")));
        fs::remove_dir_all(&base).expect("teardown");
    }

    #[test]
    fn escaneo_miembros_limita_bomba_de_bytes_y_miembros() {
        let base = std::env::temp_dir().join(format!(
            "undaload-engines-miembros-limites-{}",
            std::process::id()
        ));
        let staging = base.join("staging");
        fs::create_dir_all(&staging).expect("staging");
        fs::write(staging.join("a.txt"), vec![b'A'; 1024]).expect("a");
        fs::write(staging.join("b.txt"), vec![b'B'; 1024]).expect("b");
        let archivo_tar = base.join("grande.tar");
        let creacion = Command::new("tar")
            .arg("-cf")
            .arg(&archivo_tar)
            .arg("a.txt")
            .arg("b.txt")
            .current_dir(&staging)
            .output()
            .expect("tar -cf");
        assert!(creacion.status.success());

        let escaneo =
            EscaneoLocal::nuevo().con_clamscan(EscaneoClamscan::nueva("undaload-no-existe-xyz"));
        let limite_bytes = LimitesExtraccion {
            max_bytes: 512,
            ..LimitesExtraccion::por_defecto()
        };
        let reporte = escaneo
            .escanear_miembros_con_limites(&archivo_tar, limite_bytes)
            .expect("bytes");
        assert!(reporte.parcial);
        assert!(!reporte.notas.is_empty());

        let limite_miembros = LimitesExtraccion {
            max_miembros: 1,
            ..LimitesExtraccion::por_defecto()
        };
        let reporte = escaneo
            .escanear_miembros_con_limites(&archivo_tar, limite_miembros)
            .expect("miembros");
        assert!(reporte.parcial);
        assert!(!reporte.notas.is_empty());

        let limite_disco = LimitesExtraccion {
            margen_disco: u64::MAX / 2,
            ..LimitesExtraccion::por_defecto()
        };
        let reporte = escaneo
            .escanear_miembros_con_limites(&archivo_tar, limite_disco)
            .expect("disco");
        assert!(reporte.parcial);
        assert!(!reporte.notas.is_empty());

        fs::remove_dir_all(&base).expect("teardown");
    }

    #[test]
    fn escaneo_miembros_mata_bsdtar_al_agotar_tiempo() {
        let base = std::env::temp_dir().join(format!(
            "undaload-engines-miembros-timeout-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(&base).expect("base");
        let fifo = base.join("lento.tar");
        assert!(
            Command::new("mkfifo")
                .arg(&fifo)
                .status()
                .expect("mkfifo")
                .success()
        );

        let (tx_fin, rx_fin) = std::sync::mpsc::channel::<()>();
        let fifo_writer = fifo.clone();
        let writer = thread::spawn(move || {
            if let Ok(_f) = fs::OpenOptions::new().write(true).open(&fifo_writer) {
                let _ = rx_fin.recv_timeout(Duration::from_secs(5));
            }
        });

        let escaneo =
            EscaneoLocal::nuevo().con_clamscan(EscaneoClamscan::nueva("undaload-no-existe-xyz"));
        let limites = LimitesExtraccion {
            tiempo_max: Duration::from_millis(250),
            ..LimitesExtraccion::por_defecto()
        };

        // 1) Timeout real sobre bsdtar -t.
        let inicio = Instant::now();
        let err_t = inspeccionar_contenedor(
            fs::File::open(&fifo).expect("tubería"),
            limites,
            &EstadoExtraccion::nuevo(&presupuesto::DE_LA_APP),
            inicio,
        );
        let transcurrido = inicio.elapsed();
        assert!(matches!(err_t, Err(m) if m.contains("tiempo máximo")));
        assert!(transcurrido < Duration::from_secs(2));

        // En el flujo completo una tubería ni se abre: no es un archivo, y no se da por mirada.
        let inicio = Instant::now();
        let reporte = escaneo
            .escanear_miembros_con_limites(&fifo, limites)
            .expect("tubería");
        assert!(reporte.parcial, "notas: {:?}", reporte.notas);
        assert!(inicio.elapsed() < Duration::from_secs(2));

        // 2) Timeout real sobre bsdtar -x directamente.
        let temp_x = CarpetaTemporal::crear("undaload-timeout-x").expect("temp");
        let inicio_x = Instant::now();
        let err_x = extraer_con_limites(
            fs::File::open(&fifo).expect("tubería"),
            temp_x.ruta(),
            &presupuesto::DE_LA_APP
                .reservar(temp_x.ruta(), 0, 0)
                .expect("sitio"),
            limites,
            &EstadoExtraccion::nuevo(&presupuesto::DE_LA_APP),
            inicio_x,
        );
        let transcurrido_x = inicio_x.elapsed();
        assert!(matches!(err_x, Err(m) if m.contains("tiempo máximo")));
        assert!(transcurrido_x < Duration::from_secs(2));

        let _ = tx_fin.send(());
        let _ = writer.join();
        let _ = fs::remove_dir_all(&base);
    }

    /// Por grande que sea lo que se abre, hay un techo de sitio y de tiempo.
    #[test]
    fn los_limites_no_crecen_sin_fin_con_lo_que_ocupa_el_archivo() {
        let ruta = std::env::temp_dir().join(format!("undaload-techo-{}.zip", std::process::id()));
        let de = |bytes: u64| {
            fs::File::create(&ruta)
                .and_then(|f| f.set_len(bytes))
                .expect("largo");
            LimitesExtraccion::para(&ruta)
        };
        const GIGA: u64 = 1 << 30;
        assert_eq!(de(GIGA / 4), LimitesExtraccion::por_defecto());
        // La imagen de una tarjeta de 8 GB, en menos de uno.
        assert_eq!(de(GIGA).max_bytes, 12 * GIGA);
        assert!(de(10 * GIGA).tiempo_max > TIEMPO_MAX_EXTRACCION);
        for enorme in [60 * GIGA, 4_000 * GIGA] {
            let limites = de(enorme);
            assert_eq!(limites.max_bytes, TECHO_BYTES);
            assert!(limites.tiempo_max <= TECHO_TIEMPO);
        }
        assert_eq!(de(4_000 * GIGA).tiempo_max, TECHO_TIEMPO);
        fs::remove_file(ruta).expect("quitar");
    }

    /// `cuantos` comprimidos de `megas` de ceros, que cerrados no ocupan casi nada.
    fn inflados(base: &Path, cuantos: usize, megas: u64) -> Vec<PathBuf> {
        let _ = fs::remove_dir_all(base);
        fs::create_dir_all(base).expect("base");
        fs::File::create(base.join("ceros.bin"))
            .and_then(|f| f.set_len(megas << 20))
            .expect("ceros");
        (0..cuantos)
            .map(|i| {
                let zip = base.join(format!("{i}.zip"));
                let hecho = Command::new("/usr/bin/zip")
                    .args(["-q", "-1", "-j"])
                    .arg(&zip)
                    .arg(base.join("ceros.bin"))
                    .status();
                assert!(hecho.expect("zip").success());
                zip
            })
            .collect()
    }

    /// Lo mismo, varios a la vez: juntos no pasan del techo, y el que no cabe espera sin escribir nada.
    #[test]
    fn varias_extracciones_a_la_vez_no_pasan_del_techo_comun() {
        static P: Presupuesto = Presupuesto::nuevo(100 << 20);
        let base = std::env::temp_dir().join(format!("undaload-a-la-vez-{}", std::process::id()));
        let zips = inflados(&base, 4, 40);
        let huellas = |z: &[PathBuf]| -> Vec<String> {
            z.iter()
                .map(|r| crate::hash::sha256_archivo(r).expect("huella"))
                .collect()
        };
        let antes = huellas(&zips);
        let destino = |i: usize| base.join(format!("sale-{i}"));
        for i in 0..5 {
            fs::create_dir(destino(i)).expect("destino");
        }
        let abrir = |i: usize, zip: &Path| -> Result<u64> {
            let (destino, limites) = (destino(i), LimitesExtraccion::por_defecto());
            extraer_con(&P, &destino, |estado| {
                abrir_con_tar(zip, &destino, limites, estado, Instant::now())
            })?;
            Ok(medir_carpeta(&destino)?.1)
        };

        // Con 70 de los 100 ya ocupados no cabe ninguno: no se escribe ni un byte hasta que se sueltan.
        let otro = P.reservar(&base, 70 << 20, 0).expect("otro");
        let hechas = AtomicUsize::new(0);
        thread::scope(|s| {
            for (i, zip) in zips.iter().enumerate() {
                let (abrir, hechas) = (&abrir, &hechas);
                s.spawn(move || {
                    assert_eq!(abrir(i, zip).expect("sale"), 40 << 20);
                    hechas.fetch_add(1, Ordering::SeqCst);
                });
            }
            thread::sleep(Duration::from_millis(700));
            let escrito = |i: usize| medir_carpeta(&destino(i)).expect("medir").1;
            assert_eq!((0..4).map(escrito).sum::<u64>(), 0);
            assert_eq!(hechas.load(Ordering::SeqCst), 0);
            drop(otro);
        });
        assert_eq!(hechas.load(Ordering::SeqCst), 4);

        // El que no cabría ni solo se rechaza sin esperar y sin escribir.
        let grande = inflados(&base.join("grande"), 1, 101);
        let error = abrir(4, &grande[0]).expect_err("no cabe").to_string();
        assert!(error.contains("muchísimo más"), "{error}");
        assert_eq!(medir_carpeta(&destino(4)).expect("medir"), (0, 0));
        assert_eq!(huellas(&zips), antes, "los originales siguen enteros");
        fs::remove_dir_all(&base).expect("teardown");
    }

    /// El análisis de varios juntos tampoco se pasa, y acaba con los que tiene abiertos en vez de esperarse a
    /// sí mismo.
    #[test]
    fn varios_comprimidos_que_no_caben_juntos_se_miran_igual() {
        static P: Presupuesto = Presupuesto::nuevo(100 << 20);
        let base = std::env::temp_dir().join(format!("undaload-por-partes-{}", std::process::id()));
        let zips = inflados(&base, 5, 40);
        let guion = base.join("clamscan");
        fs::write(&guion, "#!/bin/sh\nexit 0\n").expect("guion");
        fs::set_permissions(&guion, fs::Permissions::from_mode(0o755)).expect("chmod");
        let escaneo = EscaneoLocal::nuevo()
            .con_clamscan(EscaneoClamscan::nueva(guion.display().to_string()).sin_caja())
            .con_presupuesto(&P);
        let rutas: Vec<&Path> = zips.iter().map(PathBuf::as_path).collect();
        let desde = Instant::now();
        let vistos = escaneo.escanear_varios_por_dentro(&rutas);
        assert_eq!(vistos.len(), 5);
        for visto in vistos {
            let visto = visto.expect("visto");
            assert!(!visto.parcial, "{:?}", visto.notas);
        }
        assert!(desde.elapsed() < Duration::from_secs(60));
        // Uno que no cabe ni solo no es limpio, y dice por qué.
        let grande = inflados(&base.join("grande"), 1, 101);
        let r = escaneo.escanear_miembros(&grande[0]).expect("reporte");
        assert!(
            r.parcial && r.por_que[0].contains("muchísimo más"),
            "{:?}",
            r.por_que
        );
        fs::remove_dir_all(&base).expect("teardown");
    }

    #[test]
    fn carpeta_temporal_se_limpia_en_drop() {
        let ruta = {
            let temp = CarpetaTemporal::crear("undaload-drop-test").expect("crear");
            let ruta = temp.ruta().to_path_buf();
            fs::write(ruta.join("x"), b"1").expect("write");
            assert!(ruta.exists());
            ruta
        };
        assert!(!ruta.exists());
    }

    #[test]
    fn yara_por_defecto_detecta_cabecera_pe() {
        let yara = EscaneoYara::por_defecto();
        let pe = pe_real();
        let detecta = yara.escanear_bytes(&pe).expect("scan");
        assert!(detecta.contains(&"CabeceraEjecutablePE".to_string()));
        // Basura: sin match.
        let detecta = yara
            .escanear_bytes(b"\x1a\x45\xdf\xa3 datos inofensivos")
            .expect("scan");
        assert!(detecta.is_empty());
    }

    #[test]
    fn yara_por_defecto_detecta_bait() {
        let yara = EscaneoYara::por_defecto();
        let detecta = yara
            .escanear_bytes(b"README de bait: este torrent es fake")
            .expect("scan");
        assert!(detecta.contains(&"BaitDeTorrent".to_string()));
        // «bait» dentro de otra palabra (fullword): sin match.
        let detecta = yara.escanear_bytes(b"debaiting the torrent").expect("scan");
        assert!(!detecta.contains(&"BaitDeTorrent".to_string()));
    }

    #[test]
    fn yara_reglas_propias_y_archivo() {
        let yara = EscaneoYara::nueva("rule Hola { strings: $a = \"hola\" condition: $a }")
            .expect("nueva");
        assert_eq!(
            yara.escanear_bytes(b"hola mundo").expect("scan"),
            vec!["Hola".to_string()]
        );
        assert!(yara.escanear_bytes(b"adios").expect("scan").is_empty());
        // Reglas desde archivo.
        let ruta = std::env::temp_dir().join(format!(
            "undaload-engines-yara-arch-{}.yar",
            std::process::id()
        ));
        fs::write(&ruta, "rule Hola { strings: $a = \"hola\" condition: $a }").expect("write");
        let yara = EscaneoYara::de_archivo(&ruta).expect("de_archivo");
        assert_eq!(
            yara.escanear_bytes(b"hola mundo").expect("scan"),
            vec!["Hola".to_string()]
        );
        fs::remove_file(&ruta).expect("teardown");
    }

    #[test]
    fn yara_scan_file_detecta_en_disco() {
        let yara = EscaneoYara::por_defecto();
        let ruta = std::env::temp_dir().join(format!(
            "undaload-engines-yara-disco-{}",
            std::process::id()
        ));
        fs::write(&ruta, pe_real()).expect("write");
        let detecta = yara.escanear_archivo(&ruta).expect("scan_file");
        assert!(detecta.contains(&"CabeceraEjecutablePE".to_string()));
        fs::remove_file(&ruta).expect("teardown");
    }

    #[test]
    fn clamscan_falso_reporta_deteccion() {
        let carpeta = std::env::temp_dir().join(format!(
            "undaload-engines-clamscan-falso-{}",
            std::process::id()
        ));
        fs::create_dir_all(&carpeta).expect("carpeta");
        // clamscan falso: script que emula el informe de detección (exit 1 = infectado).
        let bin = carpeta.join("clamscan-falso");
        fs::write(
            &bin,
            "#!/bin/sh\necho \"tmp/x: Win.Test.EICAR_HDB-1 FOUND\"\nexit 1\n",
        )
        .expect("write");
        fs::set_permissions(&bin, fs::Permissions::from_mode(0o755)).expect("chmod");
        let ruta = carpeta.join("x");
        fs::write(&ruta, b"\xA2\x83\xA0\xE5").expect("write");
        let clamscan = EscaneoClamscan::nueva(bin.to_str().expect("utf8")).sin_caja();
        let detecta = clamscan.escanear(&ruta).expect("escanear");
        assert_eq!(detecta, vec!["Win.Test.EICAR_HDB-1 FOUND".to_string()]);
        fs::remove_dir_all(&carpeta).expect("teardown");
    }

    #[test]
    fn escaneo_local_sin_clamscan_sigue_con_yara() {
        let carpeta = std::env::temp_dir().join(format!(
            "undaload-engines-clamscan-ausente-{}",
            std::process::id()
        ));
        fs::create_dir_all(&carpeta).expect("carpeta");
        let ruta = carpeta.join("nota.txt");
        fs::write(&ruta, b"sintel").expect("write");
        let escaneo =
            EscaneoLocal::nuevo().con_clamscan(EscaneoClamscan::nueva("undaload-no-existe-xyz"));
        let reporte = escaneo.escanear(&ruta).expect("escanear");
        assert!(!reporte.clamscan_disponible);
        assert!(reporte.parcial);
        assert!(reporte.motores.contains(&"yara".to_string()));
        assert!(!reporte.motores.contains(&"clamscan".to_string()));
        fs::remove_dir_all(&carpeta).expect("teardown");
    }

    #[test]
    fn escaneo_miembros_detecta_ejecutable_dentro() {
        let carpeta =
            std::env::temp_dir().join(format!("undaload-engines-miembros-{}", std::process::id()));
        fs::create_dir_all(&carpeta).expect("carpeta");
        let zip = carpeta.join("paquete.zip");
        let bait = carpeta.join("bait.exe");
        fs::write(&bait, pe_real()).expect("write");
        let nota = carpeta.join("nota.txt");
        fs::write(&nota, b"instalador de prueba").expect("write");
        let creacion = Command::new("tar")
            .arg("-cf")
            .arg(&zip)
            .arg("bait.exe")
            .arg("nota.txt")
            .current_dir(&carpeta)
            .output()
            .expect("tar -cf");
        assert!(creacion.status.success());
        let escaneo = EscaneoLocal::nuevo();
        let reporte = escaneo.escanear_miembros(&zip).expect("miembros");
        assert!(
            reporte
                .indicios
                .contains(&"CabeceraEjecutablePE".to_string())
        );
        assert!(reporte.detecta.is_empty());
        fs::remove_dir_all(&carpeta).expect("teardown");
    }
}
