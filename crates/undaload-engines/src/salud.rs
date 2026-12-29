//! Diagnóstico de salud, clasificación común de fallos, autorreparación y envío seguro a la
//! Papelera de macOS.

use std::collections::VecDeque;
use std::ffi::CString;
use std::os::unix::ffi::{OsStrExt as _, OsStringExt as _};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::Result;
use crate::componentes::Componente;

/// Umbral por defecto de espacio libre mínimo antes de pausar por disco lleno (512 MiB).
pub const ESPACIO_MINIMO_BYTES: u64 = 512 * 1024 * 1024;

/// Clasificación única de fallos externos compartida por todos los motores (BitTorrent, directa,
/// vídeo y eD2k).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CausaFallo {
    /// Sin espacio suficiente en el volumen de destino (`ENOSPC`, `EDQUOT`, cuota llena).
    DiscoLleno,
    /// Volumen externo desconectado o error de E/S del dispositivo (`EIO`, `ENXIO`, `ENODEV`,
    /// `ESTALE`, o ruta bajo `/Volumes/<nombre>` no montado).
    VolumenDesconectado,
    /// Carpeta de solo lectura o sin permiso de escritura (`EROFS`, `EACCES`, `EPERM`).
    CarpetaSoloLectura,
    /// La carpeta de destino ya no existe (y no pertenece a un volumen externo ausente).
    CarpetaAusente,
    /// Este Mac no tiene red, o no se puede usar la que se ha elegido.
    RedCaida,
    /// Hay red, pero el servidor no contesta, corta, falla (`5xx`) o pide ir más despacio (`429`). Se arregla
    /// esperando.
    Servidor,
    /// Un torrent lleva demasiado tiempo sin conseguir metadatos de ningún par.
    AtascadoMetadatos,
    /// Un torrent está en el último trozo sin pares que lo compartan.
    AtascadoUltimoTrozo,
    /// Cualquier otro fallo no clasificado como condición de entorno.
    Otro,
}

/// Se ha preguntado un rato qué trae un torrent, y no se va a seguir.
pub const NADIE_CONTESTA: &str =
    "No ha contestado nadie que lo comparta. Prueba otra vez dentro de un rato.";

/// Lo que se dice de uno que se sigue buscando, según lo que se sabe.
#[must_use]
pub fn sin_nadie(cuenta: &crate::busca::Cuenta) -> String {
    if cuenta.hay_alguien() {
        "Hay gente que lo comparte, pero aún no contesta; sigue probando sola."
    } else if cuenta.contestan == 0 && cuenta.rastreadores > 0 {
        "No contesta ningún rastreador; sigue probando sola."
    } else {
        "Todavía nadie lo comparte; sigue buscando sola."
    }
    .to_owned()
}

/// ¿Dice este motivo que la descarga seguirá sola cuando se arregle la causa? De ella no se pide
/// reintentar.
#[must_use]
pub fn sigue_sola(motivo: &str) -> bool {
    ["seguirá", "Seguirá", "sigue buscando", "sigue probando"]
        .iter()
        .any(|f| motivo.contains(f))
}

/// ¿Está parada porque no se pudo conectar?
#[must_use]
pub fn sin_conexion(motivo: &str) -> bool {
    motivo.starts_with("No hay conexión")
}

/// ¿Está parada porque su servidor no la da ahora?
#[must_use]
pub fn falla_su_servidor(motivo: &str) -> bool {
    CausaFallo::clasificar_texto(motivo, None) == CausaFallo::Servidor
}

/// ¿Espera a que vuelva la red, o a que conteste su servidor, y seguirá entonces sin que nadie haga nada?
#[must_use]
pub fn espera_a_la_red(motivo: &str) -> bool {
    sigue_sola(motivo) && CausaFallo::clasificar_texto(motivo, None).es_de_red()
}

/// ¿Hay red en este Mac? Lo dice macOS y lo pone la app; mientras nadie lo diga, se supone que sí.
static HAY_RED: AtomicBool = AtomicBool::new(true);

/// macOS dice que este Mac tiene red, o que se ha quedado sin ella.
pub fn poner_red(hay: bool) {
    HAY_RED.store(hay, Ordering::Relaxed);
}

/// El código con el que ha contestado un servidor, si `dicho` lo cuenta: «error 503», «HTTP Error 503», «http 503».
#[must_use]
pub fn codigo_en(dicho: &str) -> Option<u16> {
    let m = dicho.to_ascii_lowercase();
    ["error ", "http "].iter().find_map(|delante| {
        m.match_indices(delante).find_map(|(i, _)| {
            let sigue = &m[i + delante.len()..];
            let numero = &sigue[..sigue.bytes().take_while(u8::is_ascii_digit).count()];
            numero.parse().ok().filter(|n| (400..600).contains(n))
        })
    })
}

/// ¿Se arregla esperando lo que dice ese código? Saturado, caído, tardando o pidiendo una pausa. Lo que el servidor no
/// sabe hacer (`501`, `505`) no lo aprenderá solo.
#[must_use]
pub const fn se_arregla_esperando(codigo: u16) -> bool {
    matches!(codigo, 408 | 425 | 429 | 500 | 502..=504 | 507 | 509 | 520..=530)
}

/// Qué se sabe de una conexión que no ha salido bien. Ni más ni menos: de un servidor que falla no se dice que no haya
/// red, ni que el archivo ya no esté.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Percance {
    SinRed,
    Falla(u16),
    MasDespacio,
    NoSeEncuentra,
    Corta,
    NoContesta,
}

impl Percance {
    /// La de lo que ha dicho un motor o un programa. Si un servidor ha contestado, hay por dónde llegar a él: puede estar
    /// en esta casa.
    pub(crate) fn de(dicho: &str) -> Self {
        if HAY_RED.load(Ordering::Relaxed) || codigo_en(dicho).is_some() {
            Self::con_red(dicho)
        } else {
            Self::SinRed
        }
    }

    fn con_red(dicho: &str) -> Self {
        let m = dicho.to_ascii_lowercase();
        let dice = |frases: &[&str]| frases.iter().any(|f| m.contains(f));
        match codigo_en(dicho) {
            _ if dice(&SIN_RED) => Self::SinRed,
            Some(429) => Self::MasDespacio,
            Some(codigo) => Self::Falla(codigo),
            None if dice(&PIDE_CALMA) => Self::MasDespacio,
            None if dice(&SIN_ENCONTRARLO) => Self::NoSeEncuentra,
            None if dice(&CORTADA) => Self::Corta,
            None => Self::NoContesta,
        }
    }

    pub(crate) fn causa(self) -> CausaFallo {
        if self == Self::SinRed {
            CausaFallo::RedCaida
        } else {
            CausaFallo::Servidor
        }
    }

    /// Lo que se dice de algo que se queda esperando y sigue solo.
    pub(crate) fn sigue_sola(self) -> String {
        match self {
            Self::SinRed => {
                "No hay conexión ahora mismo; seguirá sola cuando vuelva la red.".to_owned()
            }
            Self::Falla(codigo) => {
                format!("El servidor falla ahora (error {codigo}); seguirá sola en cuanto pueda.")
            }
            Self::MasDespacio => {
                "El servidor pide ir más despacio; seguirá sola dentro de un rato.".to_owned()
            }
            Self::NoSeEncuentra => {
                "No se encuentra el servidor; seguirá sola en cuanto pueda.".to_owned()
            }
            Self::Corta => {
                "El servidor corta la descarga; seguirá sola en cuanto pueda.".to_owned()
            }
            Self::NoContesta => "El servidor no contesta; seguirá sola en cuanto pueda.".to_owned(),
        }
    }

    /// Lo mismo cuando el servidor ha dicho cuánto hay que esperar, con la hora a la que se vuelve a probar.
    pub(crate) fn sigue_sola_a(self, hora: &str) -> Option<String> {
        match self {
            Self::MasDespacio => Some(format!(
                "El servidor pide ir más despacio; seguirá sola. Próximo intento: {hora}."
            )),
            Self::Falla(codigo) => Some(format!(
                "El servidor falla ahora (error {codigo}); seguirá sola. Próximo intento: {hora}."
            )),
            Self::SinRed | Self::NoSeEncuentra | Self::Corta | Self::NoContesta => None,
        }
    }

    /// Lo mismo, con el servidor que no se encuentra si está en `dicho`: en un enlace mal escrito, así se ve la errata.
    pub(crate) fn sigue_sola_de(self, dicho: &str) -> String {
        match servidor_en(dicho).filter(|_| self == Self::NoSeEncuentra) {
            Some(cual) => {
                format!("No se encuentra el servidor «{cual}»; seguirá sola en cuanto pueda.")
            }
            None => self.sigue_sola(),
        }
    }

    /// Como [`Self::para_ahora`], diciendo también cuál.
    pub(crate) fn para_ahora_de(self, dicho: &str) -> String {
        match servidor_en(dicho).filter(|_| self == Self::NoSeEncuentra) {
            Some(cual) => format!(
                "No se encuentra el servidor «{cual}». Mira que la dirección esté bien o prueba más tarde."
            ),
            None => self.para_ahora(),
        }
    }

    /// Lo mismo de algo que se ha pedido en el momento y no se repite solo.
    pub(crate) fn para_ahora(self) -> String {
        match self {
            Self::SinRed => {
                "No hay conexión ahora mismo. Prueba otra vez cuando vuelva la red.".to_owned()
            }
            Self::Falla(codigo) => {
                format!(
                    "El servidor falla ahora (error {codigo}). Prueba otra vez dentro de un rato."
                )
            }
            Self::MasDespacio => {
                "El servidor pide ir más despacio. Prueba otra vez dentro de un rato.".to_owned()
            }
            Self::NoSeEncuentra => {
                "No se encuentra el servidor. Mira que la dirección esté bien o prueba más tarde."
                    .to_owned()
            }
            Self::Corta => "El servidor ha cortado antes de acabar. Prueba otra vez.".to_owned(),
            Self::NoContesta => {
                "El servidor no contesta. Prueba otra vez dentro de un rato.".to_owned()
            }
        }
    }
}

/// El servidor del que habla un motivo, como lo escriben los motores o `yt-dlp`.
fn servidor_en(dicho: &str) -> Option<&str> {
    let entre = |abre: &str, cierra: char| dicho.split_once(abre)?.1.split_once(cierra);
    let (cual, _) = entre("servidor «", '»').or_else(|| entre("Failed to resolve '", '\''))?;
    es_un_servidor(cual).then_some(cual)
}

fn es_un_servidor(nombre: &str) -> bool {
    let vale = |c: char| c.is_alphanumeric() || matches!(c, '.' | '-');
    nombre.contains('.') && nombre.len() <= 100 && nombre.chars().all(vale)
}

/// Lo que le pasa al certificado de un servidor, diciendo de cuál.
pub(crate) fn del_certificado_de(motivo: &str, cual: &str) -> String {
    if es_un_servidor(cual) {
        motivo.replace(
            "certificado de ese servidor",
            &format!("certificado de «{cual}»"),
        )
    } else {
        motivo.to_owned()
    }
}

/// El mismo motivo sin decir de qué servidor es, para lo que se pidió en privado o es de Adultos: con él se sabría la web.
#[must_use]
pub fn sin_nombrar_el_servidor(motivo: &str) -> String {
    for (con, sin) in [
        ("certificado de «", "certificado de ese servidor"),
        ("servidor «", "servidor"),
    ] {
        if let Some((antes, resto)) = motivo.split_once(con)
            && let Some((cual, despues)) = resto.split_once('»')
            && es_un_servidor(cual)
        {
            return format!("{antes}{sin}{despues}");
        }
    }
    motivo.to_owned()
}

/// Solo esto dice que no hay red ninguna.
const SIN_RED: [&str; 7] = [
    "este mac no tiene red",
    "network is unreachable",
    "network is down",
    "no hay conexión ahora",
    "no hay conexión:",
    "os error 50)",
    "os error 51)",
];
const SIN_ENCONTRARLO: [&str; 5] = [
    "failed to resolve",
    "getaddrinfo",
    "nodename nor servname",
    "error de dns",
    "no se encuentra el servidor",
];
const CORTADA: [&str; 18] = [
    "connection reset",
    "connection aborted",
    "broken pipe",
    "remote end closed",
    "unexpected eof",
    "error leyendo",
    "se cortó la conexión",
    "no ha llegado bien",
    "ha llegado a medias",
    "ha dejado de llegar",
    "descarga incompleta",
    "se ha cortado",
    "el servidor corta la descarga",
    "el servidor ha cortado antes",
    "os error 32)",
    "os error 52)",
    "os error 53)",
    "os error 54)",
];
const SIN_CONTESTAR: [&str; 16] = [
    "el servidor falla ahora",
    "error de conexión",
    "error de conexion",
    "timed out",
    "timeout",
    "connection refused",
    "no route to host",
    "ha tardado demasiado",
    "tarda demasiado en contestar",
    "no hay conexión con ese equipo",
    "el servidor no contesta",
    "el sitio no contesta",
    "os error 60)",
    "os error 61)",
    "os error 64)",
    "os error 65)",
];
const PIDE_CALMA: [&str; 4] = [
    "too many requests",
    "ha pedido una pausa",
    "pide esperar",
    "pide ir más despacio",
];

/// ¿Está parada por falta de sitio en el disco?
#[cfg(test)]
#[must_use]
pub fn falta_sitio(motivo: &str) -> bool {
    motivo.starts_with("No queda espacio")
}

impl CausaFallo {
    /// Clasifica un error de E/S atendiendo al código del sistema y a si `ruta` vive en un
    /// volumen externo ausente.
    #[must_use]
    pub fn clasificar_io(err: &std::io::Error, ruta: Option<&Path>) -> Self {
        if let Some(p) = ruta
            && volumen_ausente(p).is_some()
        {
            return Self::VolumenDesconectado;
        }
        match err.raw_os_error() {
            // Darwin/POSIX: ENOSPC=28, EDQUOT=69
            Some(28 | 69) => return Self::DiscoLleno,
            // EIO=5, ENXIO=6, ENODEV=19, ESTALE=70
            Some(5 | 6 | 19 | 70) => return Self::VolumenDesconectado,
            // EPERM=1, EACCES=13, EROFS=30
            Some(1 | 13 | 30) => return Self::CarpetaSoloLectura,
            // ENOENT=2
            Some(2) => return Self::CarpetaAusente,
            // ENETDOWN=50, ENETUNREACH=51
            Some(50 | 51) => return Self::RedCaida,
            // ENETRESET=52, ECONNABORTED=53, ECONNRESET=54, ETIMEDOUT=60, ECONNREFUSED=61, EHOSTDOWN=64,
            // EHOSTUNREACH=65, EPIPE=32
            Some(32 | 52 | 53 | 54 | 60 | 61 | 64 | 65) => return Self::Servidor,
            _ => {}
        }
        match err.kind() {
            std::io::ErrorKind::StorageFull => Self::DiscoLleno,
            std::io::ErrorKind::PermissionDenied | std::io::ErrorKind::ReadOnlyFilesystem => {
                Self::CarpetaSoloLectura
            }
            std::io::ErrorKind::NotFound => Self::CarpetaAusente,
            std::io::ErrorKind::ConnectionReset
            | std::io::ErrorKind::ConnectionAborted
            | std::io::ErrorKind::ConnectionRefused
            | std::io::ErrorKind::NotConnected
            | std::io::ErrorKind::BrokenPipe
            | std::io::ErrorKind::TimedOut
            | std::io::ErrorKind::UnexpectedEof
            | std::io::ErrorKind::HostUnreachable => Self::Servidor,
            std::io::ErrorKind::NetworkUnreachable | std::io::ErrorKind::NetworkDown => {
                Self::RedCaida
            }
            _ => Self::clasificar_texto(&err.to_string(), ruta),
        }
    }

    /// Clasifica un mensaje de error textual producido por cualquier motor o subproceso.
    #[must_use]
    pub fn clasificar_texto(mensaje: &str, ruta: Option<&Path>) -> Self {
        if let Some(p) = ruta
            && volumen_ausente(p).is_some()
        {
            return Self::VolumenDesconectado;
        }
        let m = mensaje.to_ascii_lowercase();
        let dice = |frases: &[&str]| frases.iter().any(|f| m.contains(f));
        if dice(&[
            "volumen externo desconectado",
            "se ha desconectado",
            "input/output error",
            "device not configured",
            "no such device",
            "stale nfs file handle",
            "stale file handle",
            "os error 5)",
            "os error 6)",
            "os error 19)",
            "os error 70)",
        ]) {
            return Self::VolumenDesconectado;
        }
        if dice(&[
            "no space left",
            "insufficient_disk",
            "insufficient disk",
            "disk quota exceeded",
            "storage full",
            "espacio libre insuficiente",
            "no cabe en el disco",
            "no cabe. ocupa",
            "no queda espacio",
            "disco lleno",
            "os error 28)",
            "os error 69)",
        ]) {
            return Self::DiscoLleno;
        }
        if dice(&[
            "read-only file system",
            "readonly filesystem",
            "solo lectura",
            "permission denied",
            "operation not permitted",
            "sin permiso",
            "no hay permiso",
            "os error 1)",
            "os error 13)",
            "os error 30)",
        ]) {
            return Self::CarpetaSoloLectura;
        }
        if dice(&[
            "no such file or directory",
            "carpeta de descargas ausente",
            "carpeta de descargas ya no existe",
            "no se encuentra el archivo o la carpeta",
            "os error 2)",
        ]) {
            return Self::CarpetaAusente;
        }
        if codigo_en(&m).is_some_and(se_arregla_esperando) {
            return Self::Servidor;
        }
        if dice(&SIN_CONTESTAR) || dice(&SIN_ENCONTRARLO) || dice(&CORTADA) || dice(&PIDE_CALMA) {
            return Self::Servidor;
        }
        if dice(&SIN_RED) {
            return Self::RedCaida;
        }
        if dice(&[
            "metadatos",
            "no se sabe qué trae el torrent",
            "nadie comparte este torrent",
            "nadie lo comparte",
            "aún no contesta",
            "no contesta ningún rastreador",
            "no ha contestado nadie",
            // Un v2 sin las huellas de sus piezas tampoco se puede empezar.
            "huellas de las piezas",
            "piece layers",
        ]) {
            return Self::AtascadoMetadatos;
        }
        if dice(&[
            "última parte",
            "ultima parte",
            "último trozo",
            "ultimo trozo",
        ]) {
            return Self::AtascadoUltimoTrozo;
        }
        Self::Otro
    }

    /// Indica si Undaload debe reintentar solo cuando vuelva la condición, sin pedir clic.
    #[must_use]
    pub const fn es_reintentable_solo(self) -> bool {
        matches!(
            self,
            Self::DiscoLleno
                | Self::VolumenDesconectado
                | Self::CarpetaSoloLectura
                | Self::CarpetaAusente
                | Self::RedCaida
                | Self::Servidor
        )
    }

    /// Falta la red o el servidor: se vuelve a probar cada cierto rato, que nadie avisa de que ya va.
    #[must_use]
    pub const fn es_de_red(self) -> bool {
        matches!(self, Self::RedCaida | Self::Servidor)
    }

    /// Indica si el fallo afecta al disco o a la carpeta de descargas.
    #[must_use]
    pub const fn es_de_disco(self) -> bool {
        matches!(
            self,
            Self::DiscoLleno
                | Self::VolumenDesconectado
                | Self::CarpetaSoloLectura
                | Self::CarpetaAusente
        )
    }

    /// Lo mismo para algo que se ha pedido en el momento y no se repite solo. `hace_falta`: los
    /// bytes que necesita, si es lo que falta.
    #[must_use]
    pub fn mensaje_puntual(self, hace_falta: Option<u64>) -> String {
        match (self, hace_falta) {
            (Self::DiscoLleno, Some(bytes)) => format!(
                "No queda espacio en el disco: hacen falta {:.1} GB libres. Libera espacio y vuelve \
                 a probar.",
                bytes as f64 / 1e9
            )
            .replacen('.', ",", 1),
            (Self::DiscoLleno, None) => {
                "No queda espacio en el disco. Libera espacio y vuelve a probar.".to_owned()
            }
            _ => self.mensaje_usuario(None),
        }
    }

    /// Una frase en español que explica la causa y qué puede hacer la persona.
    #[must_use]
    pub fn mensaje_usuario(self, ruta: Option<&Path>) -> String {
        let vol = ruta.and_then(nombre_volumen);
        match self {
            Self::DiscoLleno => match vol {
                Some(nombre) => {
                    format!("No queda espacio en «{nombre}»; libera espacio y seguirá sola.")
                }
                None => "No queda espacio en el disco; libera espacio y seguirá sola.".to_owned(),
            },
            Self::VolumenDesconectado => match vol {
                Some(nombre) => {
                    format!(
                        "El disco «{nombre}» se ha desconectado; vuelve a conectarlo y seguirá sola."
                    )
                }
                None => {
                    "El disco externo se ha desconectado; vuelve a conectarlo y seguirá sola."
                        .to_owned()
                }
            },
            Self::CarpetaSoloLectura => match vol {
                Some(nombre) => format!(
                    "«{nombre}» está en solo lectura; cambia los permisos o elige otra carpeta en Ajustes."
                ),
                None => {
                    "No hay permiso para escribir en la carpeta; cambia los permisos o elige otra en Ajustes."
                        .to_owned()
                }
            },
            Self::CarpetaAusente => {
                "La carpeta de descargas ya no existe; vuelve a crearla o elige otra en Ajustes."
                    .to_owned()
            }
            Self::RedCaida => Percance::SinRed.sigue_sola(),
            Self::Servidor => Percance::NoContesta.sigue_sola(),
            Self::AtascadoMetadatos => {
                "Todavía nadie lo comparte; sigue buscando sola.".to_owned()
            }
            Self::AtascadoUltimoTrozo => {
                "Falta la última parte y nadie la tiene ahora; seguirá esperando sola."
                    .to_owned()
            }
            Self::Otro => String::new(),
        }
    }

    /// Clave estable para persistir en JSON (`directas.json`, `videos.json`).
    #[must_use]
    pub const fn clave(self) -> &'static str {
        match self {
            Self::DiscoLleno => "disco_lleno",
            Self::VolumenDesconectado => "volumen_desconectado",
            Self::CarpetaSoloLectura => "carpeta_solo_lectura",
            Self::CarpetaAusente => "carpeta_ausente",
            Self::RedCaida => "red_caida",
            Self::Servidor => "servidor",
            Self::AtascadoMetadatos => "atascado_metadatos",
            Self::AtascadoUltimoTrozo => "atascado_ultimo_trozo",
            Self::Otro => "otro",
        }
    }

    /// Recupera una causa desde su clave persistida.
    #[must_use]
    pub fn desde_clave(clave: &str) -> Option<Self> {
        match clave {
            "disco_lleno" => Some(Self::DiscoLleno),
            "volumen_desconectado" => Some(Self::VolumenDesconectado),
            "carpeta_solo_lectura" => Some(Self::CarpetaSoloLectura),
            "carpeta_ausente" => Some(Self::CarpetaAusente),
            "red_caida" => Some(Self::RedCaida),
            "servidor" => Some(Self::Servidor),
            "atascado_metadatos" => Some(Self::AtascadoMetadatos),
            "atascado_ultimo_trozo" => Some(Self::AtascadoUltimoTrozo),
            "otro" => Some(Self::Otro),
            _ => None,
        }
    }
}

/// Información del volumen montado que contiene una ruta.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InfoMontaje {
    /// Punto de montaje más profundo que contiene la ruta.
    pub punto: PathBuf,
    /// Tipo de sistema de archivos en minúsculas (`apfs`, `exfat`, `msdos`, ...).
    pub tipo: String,
    /// `true` si el volumen está montado en solo lectura.
    pub solo_lectura: bool,
}

impl InfoMontaje {
    /// `true` si el volumen es exFAT (sin permisos POSIX ni archivos dispersos).
    #[must_use]
    pub fn es_exfat(&self) -> bool {
        self.tipo == "exfat"
    }
}

/// Acción correctiva aplicada o propuesta ante una avería.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Arreglo {
    /// Apartar la sesión dañada de librqbit y reconstruirla desde el registro.
    ReconstruirSesionRqbit,
    /// Cambiar el puerto de escucha ocupado por uno libre.
    CambiarPuerto,
    /// Recrear la carpeta de descargas eliminada (solo en disco presente).
    RecrearCarpetaDescargas,
    /// Esperar a que vuelva a conectarse un volumen externo sin recrearlo en el disco interno.
    EsperarVolumen(String),
    /// Avisar de carpeta en solo lectura o sin permiso de escritura.
    RevisarPermisos(String),
    /// Pausar descargas activas por falta de espacio en disco.
    PausarPorDiscoLleno,
    /// Reanudar descargas pausadas automáticamente cuando vuelve a haber espacio.
    ReanudarTrasEspacio,
    /// Relanzar `amuled` tras una espera creciente.
    RelanzarAmuled,
    /// Apartar la base SQLite corrupta y recuperar una limpia.
    RecuperarBaseDatos,
    /// Volver a comprobar un torrent en error por archivo ausente.
    RecomprobarTorrent(String),
    /// Reparar o reinstalar un componente gestionado.
    RepararComponente(Componente),
}

/// Qué puede hacer la persona con una avería que la app no ha podido arreglar sola.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Remedio {
    /// Que la app lo vuelva a intentar ahora mismo.
    Arreglar,
    /// Elegir otra carpeta de descargas.
    OtraCarpeta,
    /// Ver la carpeta en el Finder, para darle permiso.
    VerCarpeta(PathBuf),
    /// Ver qué ocupa el disco y borrar lo que sobre.
    HacerSitio,
}

/// Avería detectada por [`EngineManager::salud`](crate::manager::EngineManager::salud) o
/// tratada por [`EngineManager::reparar`](crate::manager::EngineManager::reparar).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Averia {
    /// Descripción breve en español de lo que ocurre.
    pub que: String,
    /// `true` si ya quedó solucionada.
    pub arreglada: bool,
    /// Acción correctiva asociada, si existe.
    pub accion: Option<Arreglo>,
}

impl Averia {
    /// Lo que se ofrece al lado: siempre hay algo que pulsar.
    #[must_use]
    pub fn remedio(&self) -> Remedio {
        match &self.accion {
            Some(Arreglo::RevisarPermisos(carpeta)) => Remedio::VerCarpeta(carpeta.into()),
            Some(Arreglo::PausarPorDiscoLleno) => Remedio::HacerSitio,
            // Con el disco lejos se puede esperar o seguir en otro sitio.
            Some(Arreglo::EsperarVolumen(_) | Arreglo::RecrearCarpetaDescargas) => {
                Remedio::OtraCarpeta
            }
            _ => Remedio::Arreglar,
        }
    }
}

/// Si `ruta` está dentro de `/Volumes/<Nombre>`, devuelve `/Volumes/<Nombre>`.
#[must_use]
pub fn volumen_de(ruta: &Path) -> Option<PathBuf> {
    let mut comps = ruta.components();
    if !matches!(comps.next(), Some(Component::RootDir)) {
        return None;
    }
    if comps.next()?.as_os_str() != "Volumes" {
        return None;
    }
    let nombre = comps.next()?;
    let punto = PathBuf::from("/Volumes").join(nombre.as_os_str());
    if crate::volumenes::puestos().iter().any(|v| v.punto == punto) {
        return Some(punto);
    }
    // Un enlace simbólico `/Volumes/Macintosh HD -> /` apunta al disco interno.
    if std::fs::read_link(&punto).is_ok_and(|d| d == Path::new("/")) {
        return None;
    }
    Some(punto)
}

/// Nombre del volumen externo si `ruta` vive bajo `/Volumes/<Nombre>`.
#[must_use]
pub fn nombre_volumen(ruta: &Path) -> Option<String> {
    volumen_de(ruta)?
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
}

/// Devuelve el nombre del volumen externo si `ruta` pertenece a `/Volumes/<Nombre>` y ese
/// volumen no está montado actualmente (evita recrear la carpeta en el disco interno o consultar
/// el espacio del disco del sistema por error). De uno de la red, también si está puesto y no contesta: se espera
/// un momento, nunca lo que tarde en rendirse macOS.
#[must_use]
pub fn volumen_ausente(ruta: &Path) -> Option<String> {
    let nombre_de = |punto: &Path| Some(punto.file_name()?.to_string_lossy().into_owned());
    let puesto = crate::volumenes::de(ruta);
    if puesto.as_ref().is_some_and(|v| v.de_la_red) {
        return nombre_de(&crate::volumenes::mudo(ruta)?.punto);
    }
    let punto = volumen_de(ruta)?;
    if puesto.is_some_and(|v| v.punto.starts_with(&punto)) {
        return None;
    }
    let nombre = nombre_de(&punto)?;
    let Ok(meta_punto) = std::fs::metadata(&punto) else {
        return Some(nombre);
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if let Ok(meta_raiz) = std::fs::metadata("/Volumes")
            && meta_punto.dev() == meta_raiz.dev()
        {
            return Some(nombre);
        }
    }
    let _ = meta_punto;
    None
}

/// Crea `ruta` solo si NO pertenece a un volumen externo desconectado.
pub fn crear_carpeta_segura(ruta: &Path) -> std::io::Result<()> {
    if let Some(nombre) = volumen_ausente(ruta) {
        return Err(std::io::Error::new(
            std::io::ErrorKind::NotFound,
            format!("volumen externo desconectado: {nombre}"),
        ));
    }
    std::fs::create_dir_all(ruta)
}

/// Lo que dice el sistema del volumen de `ruta`. Si aún no existe, el de la carpeta más cercana que sí.
fn volumen(ruta: &Path) -> Option<libc::statfs> {
    let mut actual = ruta;
    while !actual.exists() {
        actual = actual.parent()?;
    }
    let ruta = CString::new(actual.as_os_str().as_bytes()).ok()?;
    let mut datos = std::mem::MaybeUninit::<libc::statfs>::uninit();
    // SAFETY: `ruta` acaba en cero y `datos` tiene el tamaño que rellena el sistema.
    if unsafe { libc::statfs(ruta.as_ptr(), datos.as_mut_ptr()) } != 0 {
        return None;
    }
    // SAFETY: con un cero de vuelta, el sistema lo ha rellenado.
    Some(unsafe { datos.assume_init() })
}

/// El tipo y si es de solo lectura el volumen de `ruta`. Se pregunta en cada descarga: no abre ningún
/// programa.
#[must_use]
pub fn info_montaje(ruta: &Path) -> Option<InfoMontaje> {
    let datos = volumen(ruta)?;
    let texto = |letras: &[libc::c_char]| {
        let bytes: Vec<u8> = letras
            .iter()
            .map(|c| c.to_ne_bytes()[0])
            .take_while(|b| *b != 0)
            .collect();
        std::ffi::OsString::from_vec(bytes)
    };
    Some(InfoMontaje {
        punto: PathBuf::from(texto(&datos.f_mntonname)),
        tipo: texto(&datos.f_fstypename)
            .to_string_lossy()
            .to_ascii_lowercase(),
        solo_lectura: datos.f_flags & libc::MNT_RDONLY as u32 != 0,
    })
}

/// `true` si la carpeta está en un volumen exFAT (no admite archivos dispersos ni permisos POSIX).
#[must_use]
pub fn es_exfat(ruta: &Path) -> bool {
    info_montaje(ruta).is_some_and(|m| m.es_exfat())
}

/// ¿Admite el disco de `carpeta` un archivo así de grande? En FAT, como muchos pendrives, no pasan de 4 GB.
pub(crate) fn admite(carpeta: &Path, bytes: u64) -> bool {
    bytes <= u64::from(u32::MAX) || !info_montaje(carpeta).is_some_and(|m| m.tipo == "msdos")
}

/// Comprueba si `ruta` está lista para escribir sin recrear volúmenes externos ausentes.
pub fn carpeta_escribible(ruta: &Path) -> std::result::Result<(), CausaFallo> {
    if volumen_ausente(ruta).is_some() {
        return Err(CausaFallo::VolumenDesconectado);
    }
    if !ruta.exists() {
        return Err(CausaFallo::CarpetaAusente);
    }
    let info = info_montaje(ruta);
    if info.as_ref().is_some_and(|i| i.solo_lectura) {
        return Err(CausaFallo::CarpetaSoloLectura);
    }
    // Comprobación sin escribir en disco: en exFAT/FAT los bits POSIX se ignoran, pero en APFS
    // una carpeta `chmod 555` marca `readonly()`.
    #[cfg(unix)]
    if let Ok(meta) = std::fs::metadata(ruta)
        && meta.permissions().readonly()
        && !info.as_ref().is_some_and(InfoMontaje::es_exfat)
    {
        return Err(CausaFallo::CarpetaSoloLectura);
    }
    Ok(())
}

/// Aparta un archivo de estado que no se entiende, con un nombre que no use nadie, para no perderlo.
pub fn respaldar_corrupto(ruta: &Path) -> Option<PathBuf> {
    ruta.symlink_metadata().ok()?;
    let destino = nombre_libre(ruta, "corrupto");
    std::fs::rename(ruta, &destino).ok().map(|()| destino)
}

/// `estado.json` → `estado.corrupto-1797935748.json`, o el siguiente número si ya está cogido.
pub(crate) fn nombre_libre(ruta: &Path, que: &str) -> PathBuf {
    let ahora = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let extension = ruta.extension().and_then(|e| e.to_str());
    let con = |numero: u64| {
        ruta.with_extension(match extension {
            Some(extension) => format!("{que}-{numero}.{extension}"),
            None => format!("{que}-{numero}"),
        })
    };
    (ahora..)
        .map(con)
        .find(|r| r.symlink_metadata().is_err())
        .unwrap_or_else(|| con(ahora))
}

/// Comprueba el espacio libre en disco (en bytes) para la ruta dada o su ancestro existente.
///
/// Devuelve `None` si `ruta` pertenece a un volumen externo desconectado, para no confundirlo
/// con el espacio libre del disco interno.
#[must_use]
pub fn espacio_libre_bytes(ruta: &Path) -> Option<u64> {
    if volumen_ausente(ruta).is_some() {
        return None;
    }
    let datos = volumen(ruta)?;
    Some(datos.f_bavail.saturating_mul(u64::from(datos.f_bsize)))
}

/// Comprueba si una ruta de descarga es estrictamente descendiente de `carpeta_base` (sin
/// escapes por `..` ni enlaces simbólicos, y nunca igual a la propia `carpeta_base`).
pub fn ruta_segura_dentro_de(candidata: &Path, carpeta_base: &Path) -> Result<PathBuf> {
    if candidata
        .components()
        .any(|c| matches!(c, Component::ParentDir))
    {
        return Err(format!("ruta no permitida con '..': {}", candidata.display()).into());
    }
    let base_canon = std::fs::canonicalize(carpeta_base).map_err(|e| {
        format!(
            "no se pudo resolver la carpeta base {}: {}",
            carpeta_base.display(),
            crate::fallos::causa(&e)
        )
    })?;
    let cand_canon = std::fs::canonicalize(candidata).map_err(|e| {
        format!(
            "no se pudo resolver la ruta de la descarga {}: {}",
            candidata.display(),
            crate::fallos::causa(&e)
        )
    })?;
    if cand_canon == base_canon {
        return Err("no se puede enviar la carpeta raíz de descargas a la Papelera".into());
    }
    if !cand_canon.starts_with(&base_canon) {
        return Err(format!(
            "la ruta {} queda fuera de la carpeta de descargas {}",
            cand_canon.display(),
            base_canon.display()
        )
        .into());
    }
    Ok(cand_canon)
}
/// La Papelera no admitió todo lo que se le mandó.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrasladoFallido {
    /// Lo que sí está ya en la Papelera.
    pub movidas: Vec<PathBuf>,
    /// Lo que sigue en su sitio, con el motivo del primero.
    pub quedan: Vec<PathBuf>,
    motivo: String,
}

impl std::fmt::Display for TrasladoFallido {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let nombre = self
            .quedan
            .first()
            .and_then(|r| r.file_name())
            .unwrap_or_default()
            .to_string_lossy();
        let (movidas, todas) = (self.movidas.len(), self.movidas.len() + self.quedan.len());
        if movidas == 0 {
            write!(f, "No se ha movido nada a la Papelera")?;
        } else {
            write!(f, "Solo {movidas} de {todas} archivos están en la Papelera")?;
        }
        write!(
            f,
            ": no se pudo con «{nombre}» ({}). La descarga sigue en la lista; arréglalo y vuelve a \
             intentarlo",
            self.motivo
        )
    }
}

impl std::error::Error for TrasladoFallido {}

/// ¿Ha llegado a moverse algo antes de este error de [`mover_a_papelera`]?
pub(crate) fn se_movio_algo(error: &(dyn std::error::Error + Send + Sync + 'static)) -> bool {
    error
        .downcast_ref::<TrasladoFallido>()
        .is_some_and(|t| !t.movidas.is_empty())
}

/// Lo que llegó a la Papelera antes de este error de [`mover_a_papelera`].
pub(crate) fn se_fueron(error: &(dyn std::error::Error + Send + Sync + 'static)) -> Vec<PathBuf> {
    error
        .downcast_ref::<TrasladoFallido>()
        .map_or_else(Vec::new, |t| t.movidas.clone())
}

/// ¿Está ahí y se puede llegar a él ahora? Sin quedarse esperando a un disco que no contesta.
#[must_use]
pub fn se_llega_a(ruta: &Path) -> bool {
    volumen_ausente(ruta).is_none() && ruta.exists()
}

/// ¿Consta que ya no está? Si su disco está lejos o no se deja mirar, no se sabe.
#[must_use]
pub fn ya_no_esta(ruta: &Path) -> bool {
    volumen_ausente(ruta).is_none()
        && ruta
            .symlink_metadata()
            .is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound)
}

/// ¿Sigue `ruta` en el disco? Que no se pueda mirar no es que ya no esté.
///
/// # Errors
/// Si está en un disco sin conectar o no se deja mirar.
pub(crate) fn sigue_en_disco(ruta: &Path) -> Result<bool> {
    if let Some(disco) = volumen_ausente(ruta) {
        return Err(format!("El disco «{disco}» no está conectado: conéctalo para llevar sus archivos a la Papelera, o quita la descarga sin ellos").into());
    }
    match ruta.symlink_metadata() {
        Ok(_) => Ok(true),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(format!(
            "No se puede llegar a {}: {}",
            ruta.display(),
            crate::fallos::causa(&e)
        )
        .into()),
    }
}

/// Mueve `rutas` a la Papelera de macOS si están dentro de `carpeta_base`. Las que ya no están no
/// cuentan: así se puede repetir lo que quedó a medias. Devuelve las que ha movido.
///
/// # Errors
/// Si alguna ruta no es de fiar o su disco no está conectado, sin mover nada; o un
/// [`TrasladoFallido`] si la Papelera rechaza alguna.
pub fn mover_a_papelera(rutas: &[PathBuf], carpeta_base: &Path) -> Result<Vec<PathBuf>> {
    let mut verificadas = Vec::new();
    for ruta in rutas {
        if !sigue_en_disco(ruta)? {
            continue;
        }
        let mut segura = ruta_segura_dentro_de(ruta, carpeta_base)?;
        // De un enlace se tira el enlace, y no el archivo al que lleva.
        if ruta.symlink_metadata().is_ok_and(|m| m.is_symlink())
            && let (Some(carpeta), Some(nombre)) = (ruta.parent(), ruta.file_name())
        {
            let suya = carpeta.canonicalize()?.join(nombre);
            ruta_segura_dentro_de(&suya, carpeta_base)?;
            segura = suya;
        }
        if !verificadas.contains(&segura) {
            verificadas.push(segura);
        }
    }
    let mut fallo = TrasladoFallido {
        movidas: Vec::new(),
        quedan: Vec::new(),
        motivo: String::new(),
    };
    for ruta in verificadas {
        match tirar(&ruta) {
            Ok(()) => fallo.movidas.push(ruta),
            Err(e) => {
                if fallo.quedan.is_empty() {
                    fallo.motivo = motivo_papelera(&ruta, e);
                }
                fallo.quedan.push(ruta);
            }
        }
    }
    if fallo.quedan.is_empty() {
        Ok(fallo.movidas)
    } else {
        Err(fallo.into())
    }
}

/// Lo que suele impedirlo, dicho para la persona; si no es eso, lo que diga macOS.
fn motivo_papelera(ruta: &Path, causa: String) -> String {
    let carpeta = ruta.parent().unwrap_or(ruta);
    if crate::volumenes::de(ruta).is_some_and(|v| v.de_la_red) {
        // Allí el Finder borra para siempre: que lo decida la persona, sabiéndolo.
        "los discos de red no tienen Papelera: bórralo desde el Finder, y no se podrá recuperar"
            .to_owned()
    } else if carpeta_escribible(carpeta).is_err() {
        "no hay permiso para cambiar su carpeta".to_owned()
    } else {
        causa
    }
}

/// Algo que se ha llevado a la Papelera. Quien lo recibe lo apunta en el diario, con
/// [`crate::manager::EngineManager::apuntar_tirados`]: sin apuntarlo no se puede devolver desde la app.
#[derive(Clone, Debug, PartialEq, Eq)]
#[must_use = "sin apuntarlo en el diario no se puede devolver"]
pub struct Tirado {
    /// Adónde vuelve si se devuelve.
    pub de: PathBuf,
    /// Dónde ha quedado.
    pub a: PathBuf,
}

/// Lleva a la Papelera lo que hay en `ruta`, que para la persona estaba en `de`.
///
/// # Errors
/// La causa, si no se puede mover.
pub(crate) fn tirar_lo_de(ruta: &Path, de: &Path) -> std::result::Result<Tirado, String> {
    Ok(Tirado {
        de: de.to_owned(),
        a: llevar(ruta)?,
    })
}

/// A la Papelera de macOS; al desarrollar, a la de este proceso, para no dejar nada en la de la persona.
fn llevar(ruta: &Path) -> std::result::Result<PathBuf, String> {
    match undaload_sistema::desarrollo::papelera_propia() {
        Some(propia) => tirar_en(ruta, &propia).map_err(|e| crate::fallos::causa(&e)),
        None => tirar_de_verdad(ruta),
    }
}

/// Lleva una ruta a la Papelera. Dónde queda lo dice [`adonde_fue`], a quien lo vaya a apuntar.
///
/// # Errors
/// La causa, si no se puede mover.
pub(crate) fn tirar(ruta: &Path) -> std::result::Result<(), String> {
    let adonde = llevar(ruta)?;
    let mut tirados = TIRADOS.lock().unwrap_or_else(PoisonError::into_inner);
    if tirados.len() >= MAX_TIRADOS {
        tirados.pop_front();
    }
    tirados.push_back((ruta.to_owned(), adonde));
    Ok(())
}

/// Dónde ha quedado en la Papelera cada cosa que se ha tirado, hasta que alguien lo apunta. Entre pedirlo y
/// hacerlo hay motores que solo dicen qué han movido.
static TIRADOS: Mutex<VecDeque<(PathBuf, PathBuf)>> = Mutex::new(VecDeque::new());
const MAX_TIRADOS: usize = 10_000;

/// Dónde quedó lo que se acaba de tirar de `ruta`, si fue la app. Se dice una vez.
pub(crate) fn adonde_fue(ruta: &Path) -> Option<PathBuf> {
    let mut tirados = TIRADOS.lock().unwrap_or_else(PoisonError::into_inner);
    let puesto = tirados.iter().rposition(|(de, _)| de == ruta)?;
    tirados.remove(puesto).map(|(_, a)| a)
}

/// Lo hace `NSFileManager`: sin pedírselo al Finder, no hay diálogos ni esperas, y dice dónde queda.
fn tirar_de_verdad(ruta: &Path) -> std::result::Result<PathBuf, String> {
    use objc2_foundation::{NSFileManager, NSString, NSURL};
    let texto = ruta.to_str().ok_or("su nombre no se puede leer")?;
    objc2::rc::autoreleasepool(|_| {
        let url = NSURL::fileURLWithPath(&NSString::from_str(texto));
        let mut queda = None;
        NSFileManager::defaultManager()
            .trashItemAtURL_resultingItemURL_error(&url, Some(&mut queda))
            .map_err(|e| e.localizedDescription().to_string())?;
        queda
            .and_then(|q| q.path())
            .map(|q| PathBuf::from(q.to_string()))
            .ok_or_else(|| "macOS no dice dónde lo ha dejado".to_owned())
    })
}

/// Como hace macOS: conserva el nombre y, si ya hay otro igual, le añade un número.
fn tirar_en(ruta: &Path, papelera: &Path) -> std::io::Result<PathBuf> {
    // De uno en uno: esa papelera es solo de este proceso, y dos a la vez elegirían el mismo nombre.
    static TURNO: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _turno = TURNO
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    std::fs::create_dir_all(papelera)?;
    let nombre = ruta.file_name().ok_or(std::io::ErrorKind::InvalidInput)?;
    let mut destino = papelera.join(nombre);
    let mut n = 2;
    while destino.symlink_metadata().is_ok() {
        let mut otro = nombre.to_os_string();
        otro.push(format!(" {n}"));
        destino = papelera.join(otro);
        n += 1;
    }
    std::fs::rename(ruta, &destino)?;
    Ok(destino)
}

/// Comprueba si la carpeta de sesión de librqbit contiene algún fichero JSON corrupto.
#[must_use]
pub fn sesion_rqbit_corrupta(carpeta_sesion: &Path) -> Option<String> {
    if !carpeta_sesion.exists() {
        return None;
    }
    let entradas = match std::fs::read_dir(carpeta_sesion) {
        Ok(e) => e,
        Err(err) => {
            return Some(format!(
                "No se puede leer la lista de torrents: {}",
                crate::fallos::causa(&err)
            ));
        }
    };
    for entrada in entradas.flatten() {
        let ruta = entrada.path();
        if ruta.extension().and_then(|e| e.to_str()) != Some("json") {
            continue;
        }
        match std::fs::read(&ruta) {
            Ok(bytes) => {
                if serde_json::from_slice::<serde_json::Value>(&bytes).is_err() {
                    let nombre = ruta
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("sesion.json");
                    undaload_sistema::diario::anotar(
                        "torrents",
                        format_args!("la sesión tiene dañado {nombre}"),
                    );
                    return Some("La lista de torrents está dañada".to_owned());
                }
            }
            Err(err) => {
                return Some(format!(
                    "No se puede leer la lista de torrents: {}",
                    crate::fallos::causa(&err)
                ));
            }
        }
    }
    None
}

/// Vacía lo que una prueba ha tirado, y nada más: va a la Papelera de este proceso. La de la persona no se lee ni se
/// toca.
#[cfg(test)]
pub(crate) mod basura {
    use std::collections::HashSet;
    use std::os::unix::fs::MetadataExt;
    use std::path::{Path, PathBuf};

    /// Lo que había en una carpeta de pruebas, por su inodo: moverlo no lo cambia y macOS puede
    /// ponerle otro nombre. Al soltarlo se borra de la Papelera.
    #[must_use]
    pub(crate) struct Basura(HashSet<(u64, u64)>);

    impl Basura {
        pub(crate) fn de(carpeta: &Path) -> Self {
            let mut suyos = HashSet::new();
            let mut quedan = vec![carpeta.to_path_buf()];
            while let Some(ruta) = quedan.pop() {
                let Ok(meta) = ruta.symlink_metadata() else {
                    continue;
                };
                suyos.insert((meta.dev(), meta.ino()));
                if meta.is_dir() {
                    let dentro = std::fs::read_dir(&ruta).into_iter().flatten().flatten();
                    quedan.extend(dentro.map(|e| e.path()));
                }
            }
            Self(suyos)
        }
    }

    /// Donde acaba lo que tiran las pruebas.
    pub(crate) fn papelera() -> PathBuf {
        undaload_sistema::desarrollo::papelera_propia().expect("al desarrollar hay una propia")
    }

    impl Drop for Basura {
        fn drop(&mut self) {
            for entrada in std::fs::read_dir(papelera())
                .into_iter()
                .flatten()
                .flatten()
            {
                let Ok(meta) = entrada.metadata() else {
                    continue;
                };
                if !self.0.contains(&(meta.dev(), meta.ino())) {
                    continue;
                }
                let _ = if meta.is_dir() {
                    std::fs::remove_dir_all(entrada.path())
                } else {
                    std::fs::remove_file(entrada.path())
                };
            }
        }
    }
}

/// Un disco en FAT de mentira, para las pruebas: una imagen que se quita al acabar.
#[cfg(test)]
pub(crate) mod fat {
    use std::path::PathBuf;
    use std::process::Command;

    pub(crate) struct Fat(PathBuf);

    impl Fat {
        pub(crate) fn poner(nombre: &str) -> Self {
            let b = std::env::temp_dir().join(format!("undaload-{nombre}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&b);
            std::fs::create_dir_all(b.join("punto")).expect("carpeta");
            let disco = Self(b);
            let hacer = "create -quiet -size 40m -layout NONE d.dmg -fs";
            let hacer = hacer.split(' ').chain(["MS-DOS FAT32"]).collect();
            let montar = "attach -quiet -nobrowse -mountpoint punto d.dmg";
            for orden in [hacer, montar.split(' ').collect::<Vec<_>>()] {
                assert!(disco.mandar(&orden), "{orden:?}");
            }
            disco
        }

        pub(crate) fn punto(&self) -> PathBuf {
            self.0.join("punto")
        }

        fn mandar(&self, orden: &[&str]) -> bool {
            let fin = Command::new("/usr/bin/hdiutil")
                .args(orden)
                .current_dir(&self.0)
                .output();
            fin.is_ok_and(|f| f.status.success())
        }
    }

    impl Drop for Fat {
        fn drop(&mut self) {
            // Con el disco puesto no se borra nada: sería borrar dentro de él.
            if self.mandar(&["detach", "-quiet", "-force", "punto"]) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn solo_lo_que_se_reintenta_solo_dice_que_seguira() {
        use CausaFallo::{
            AtascadoMetadatos, AtascadoUltimoTrozo, CarpetaAusente, CarpetaSoloLectura, DiscoLleno,
            Otro, RedCaida, Servidor, VolumenDesconectado,
        };
        for causa in [
            DiscoLleno,
            VolumenDesconectado,
            RedCaida,
            Servidor,
            AtascadoMetadatos,
            AtascadoUltimoTrozo,
        ] {
            assert!(sigue_sola(&causa.mensaje_usuario(None)), "{causa:?}");
        }
        for causa in [CarpetaSoloLectura, CarpetaAusente, Otro] {
            assert!(!sigue_sola(&causa.mensaje_usuario(None)), "{causa:?}");
        }
        // Lo que se le dice a la persona se vuelve a leer igual: de ello depende el botón que sale.
        for causa in [
            DiscoLleno,
            VolumenDesconectado,
            CarpetaSoloLectura,
            CarpetaAusente,
            RedCaida,
            Servidor,
            AtascadoMetadatos,
            AtascadoUltimoTrozo,
        ] {
            let dicho = causa.mensaje_usuario(None);
            assert_eq!(CausaFallo::clasificar_texto(&dicho, None), causa, "{dicho}");
        }
        assert!(falta_sitio(&DiscoLleno.mensaje_usuario(None)));
        assert!(!falta_sitio(&RedCaida.mensaje_usuario(None)));
    }

    use super::*;

    /// Solo sin red ninguna se dice que no hay conexión, y lo que se dice se vuelve a leer igual.
    #[test]
    fn de_un_servidor_que_falla_no_se_dice_que_no_haya_red() {
        for (dicho, pega) in [
            ("HTTP Error 503: Service Unavailable", Percance::Falla(503)),
            (
                "el servidor ha contestado con un error 500",
                Percance::Falla(500),
            ),
            ("HTTP Error 429: Too Many Requests", Percance::MasDespacio),
            ("Failed to resolve 'a.example'", Percance::NoSeEncuentra),
            ("[Errno 61] Connection refused", Percance::NoContesta),
            ("The read operation timed out", Percance::NoContesta),
            ("[Errno 54] Connection reset by peer", Percance::Corta),
            (
                "el trozo 2 ha llegado a medias (3 de 9 bytes)",
                Percance::Corta,
            ),
            ("[Errno 51] Network is unreachable", Percance::SinRed),
        ] {
            assert_eq!(Percance::con_red(dicho), pega, "{dicho}");
            assert_eq!(
                CausaFallo::clasificar_texto(dicho, None),
                pega.causa(),
                "{dicho}"
            );
            let (sola, ahora) = (pega.sigue_sola(), pega.para_ahora());
            for texto in [&sola, &ahora] {
                assert_eq!(Percance::con_red(texto), pega, "{texto}");
                assert_eq!(
                    CausaFallo::clasificar_texto(texto, None),
                    pega.causa(),
                    "{texto}"
                );
                assert_eq!(sin_conexion(texto), pega == Percance::SinRed, "{texto}");
            }
            assert!(sigue_sola(&sola) && !sigue_sola(&ahora), "{sola} · {ahora}");
        }
        for dicho in [
            "Failed to resolve 'archivos.ejemplo.org' ([Errno 8] nodename nor servname provided)",
            "no se encuentra el servidor «archivos.ejemplo.org»: error de dns",
        ] {
            let sola = Percance::con_red(dicho).sigue_sola_de(dicho);
            let ahora = Percance::con_red(&sola).para_ahora_de(&sola);
            for texto in [&sola, &ahora] {
                assert!(texto.contains("servidor «archivos.ejemplo.org»"), "{texto}");
                assert_eq!(Percance::con_red(texto), Percance::NoSeEncuentra);
            }
            assert!(sigue_sola(&sola) && !sigue_sola(&ahora), "{sola} · {ahora}");
        }
        // Lo que no es un nombre no se repite.
        for dicho in ["no se encuentra el servidor", "Failed to resolve '<b>x.y'"] {
            let pega = Percance::NoSeEncuentra;
            assert_eq!(pega.sigue_sola_de(dicho), pega.sigue_sola(), "{dicho}");
        }
        for (dicho, codigo) in [
            ("HTTP Error 404: Not Found", Some(404)),
            ("no se pudo leer (os error 54)", None),
            ("error 12345", None),
            ("error 200", None),
        ] {
            assert_eq!(codigo_en(dicho), codigo, "{dicho}");
        }
    }

    /// Las dos que siguen usan la Papelera de la persona. No corren en ninguna tanda, tampoco con `--ignored`: hay que
    /// decirlo con `UNDALOAD_PAPELERA_DE_LA_PERSONA=1`. Solo borran lo que han creado, por la ruta que da macOS.
    fn con_la_de_la_persona() -> bool {
        std::env::var_os("UNDALOAD_PAPELERA_DE_LA_PERSONA").is_some_and(|v| v == "1")
    }

    /// Comprueba que macOS acepta lo que se le manda y dice dónde lo ha dejado.
    #[test]
    #[ignore = "usa la Papelera de la persona: UNDALOAD_PAPELERA_DE_LA_PERSONA=1"]
    fn la_papelera_de_macos_lo_recibe() {
        if !con_la_de_la_persona() {
            return;
        }
        let base = std::env::temp_dir().join(format!("undaload-tirar-{}", std::process::id()));
        std::fs::create_dir_all(&base).expect("carpeta");
        let ruta = base.join(format!(
            "undaload, prueba de la Papelera {}.txt",
            std::process::id()
        ));
        std::fs::write(&ruta, "prueba").expect("archivo");
        let queda = tirar_de_verdad(&ruta).expect("a la Papelera");
        assert!(!ruta.exists());
        assert_eq!(queda.file_name(), ruta.file_name(), "llega con su nombre");
        assert_eq!(std::fs::read(&queda).expect("está"), b"prueba");
        std::fs::remove_file(&queda).expect("y se retira");
        std::fs::remove_dir_all(&base).expect("limpiar");
    }

    /// Lo que tarda macOS en llevarse una tanda, de uno en uno y a la vez.
    #[test]
    #[ignore = "mide con la Papelera de la persona: UNDALOAD_PAPELERA_DE_LA_PERSONA=1"]
    fn lo_que_tarda_la_papelera_de_macos() {
        if !con_la_de_la_persona() {
            return;
        }
        for (n, hilos) in [
            (7_usize, 1),
            (7, 4),
            (50, 1),
            (50, 4),
            (200, 1),
            (200, 4),
            (200, 8),
        ] {
            let base = std::env::temp_dir().join(format!("undaload-medir-{}", std::process::id()));
            std::fs::create_dir_all(&base).expect("carpeta");
            let rutas: Vec<PathBuf> = (0..n)
                .map(|i| base.join(format!("undaload, medida {} {i}.txt", std::process::id())))
                .collect();
            for r in &rutas {
                std::fs::write(r, "prueba").expect("archivo");
            }
            let quedan = Mutex::new(Vec::new());
            let empieza = std::time::Instant::now();
            std::thread::scope(|s| {
                for suyas in rutas.chunks(n.div_ceil(hilos)) {
                    let quedan = &quedan;
                    s.spawn(move || {
                        for r in suyas {
                            let queda = tirar_de_verdad(r).expect("a la Papelera");
                            quedan.lock().expect("libre").push(queda);
                        }
                    });
                }
            });
            println!("PAPELERA: {n} con {hilos}: {:.1?}", empieza.elapsed());
            for queda in quedan.into_inner().expect("libre") {
                std::fs::remove_file(queda).expect("y se retira");
            }
            std::fs::remove_dir_all(&base).expect("limpiar");
        }
    }

    #[test]
    fn dos_iguales_caben_en_la_papelera_y_lo_que_no_se_puede_mover_se_dice() {
        let base = std::env::temp_dir().join(format!("undaload-tirar-dos-{}", std::process::id()));
        let papelera = base.join("papelera");
        for texto in ["uno", "dos"] {
            std::fs::create_dir_all(&base).expect("carpeta");
            std::fs::write(base.join("a.txt"), texto).expect("archivo");
            tirar_en(&base.join("a.txt"), &papelera).expect("tirar");
        }
        let leer = |n: &str| std::fs::read_to_string(papelera.join(n)).expect("está");
        assert_eq!([leer("a.txt"), leer("a.txt 2")], ["uno", "dos"]);
        // Y a la vez: carpetas que se llaman igual, cada una desde su sitio.
        std::thread::scope(|hilos| {
            for n in 0..16 {
                let (base, papelera) = (&base, &papelera);
                hilos.spawn(move || {
                    let suya = base.join(n.to_string()).join("Faena.app");
                    std::fs::create_dir_all(suya.join("Contents")).expect("carpeta");
                    tirar_en(&suya, papelera).expect("tirar a la vez");
                });
            }
        });
        let hay = std::fs::read_dir(&papelera).expect("papelera").count();
        assert_eq!(hay, 18, "ninguna pisa a otra");
        tirar_en(&base.join("no-existe"), &papelera).expect_err("no está");
        std::fs::remove_dir_all(&base).expect("limpiar");
    }

    #[test]
    fn ruta_segura_bloquea_raiz_padre_y_symlink_externo() {
        let base = std::env::temp_dir().join(format!("undaload-salud-seg-{}", std::process::id()));
        let fuera =
            std::env::temp_dir().join(format!("undaload-salud-fuera-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let _ = std::fs::remove_dir_all(&fuera);
        std::fs::create_dir_all(&base).expect("base");
        std::fs::create_dir_all(&fuera).expect("fuera");

        let legit = base.join("pelicula.mkv");
        let externo = fuera.join("secreto.txt");
        std::fs::write(&legit, b"hola").expect("legit");
        std::fs::write(&externo, b"no tocar").expect("externo");

        assert!(ruta_segura_dentro_de(&legit, &base).is_ok());
        assert!(ruta_segura_dentro_de(&base, &base).is_err());
        assert!(ruta_segura_dentro_de(&externo, &base).is_err());
        assert!(ruta_segura_dentro_de(&base.join("../secreto.txt"), &base).is_err());

        #[cfg(unix)]
        {
            let enlace = base.join("escape");
            std::os::unix::fs::symlink(&externo, &enlace).expect("symlink");
            assert!(ruta_segura_dentro_de(&enlace, &base).is_err());
        }

        let _ = std::fs::remove_dir_all(&base);
        let _ = std::fs::remove_dir_all(&fuera);
    }

    #[test]
    fn detecta_sesion_rqbit_corrupta() {
        let dir = std::env::temp_dir().join(format!("undaload-salud-ses-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("dir");
        assert!(sesion_rqbit_corrupta(&dir).is_none());
        std::fs::write(dir.join("session.json"), b"{\"ok\":true}").expect("ok");
        assert!(sesion_rqbit_corrupta(&dir).is_none());
        std::fs::write(dir.join("session.json"), b"{roto").expect("roto");
        assert!(sesion_rqbit_corrupta(&dir).is_some());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn espacio_libre_devuelve_valor_positivo() {
        let libre = espacio_libre_bytes(&std::env::temp_dir()).expect("espacio libre");
        assert!(libre > 0);
    }

    #[test]
    fn volumen_ausente_no_confunde_con_disco_interno() {
        let falsa = Path::new("/Volumes/UndaloadDiscoInexistente99999/Descargas");
        assert_eq!(
            volumen_ausente(falsa).as_deref(),
            Some("UndaloadDiscoInexistente99999")
        );
        assert!(espacio_libre_bytes(falsa).is_none());
        let err = crear_carpeta_segura(falsa).expect_err("no debe recrear en disco interno");
        assert_eq!(
            CausaFallo::clasificar_io(&err, Some(falsa)),
            CausaFallo::VolumenDesconectado
        );
        assert!(!Path::new("/Volumes/UndaloadDiscoInexistente99999").exists());
    }

    #[test]
    fn lo_que_se_pide_en_el_momento_dice_cuanto_falta_y_no_promete_seguir_solo() {
        let lleno = CausaFallo::DiscoLleno;
        let con = lleno.mensaje_puntual(Some(4_512_000_000));
        assert!(con.contains("hacen falta 4,5 GB libres"), "{con}");
        let sin = lleno.mensaje_puntual(None);
        for texto in [&con, &sin] {
            assert!(
                texto.contains("No queda espacio") && !texto.contains("sola"),
                "{texto}"
            );
        }
        let otra = CausaFallo::AtascadoMetadatos;
        assert_eq!(otra.mensaje_puntual(None), otra.mensaje_usuario(None));
    }

    #[test]
    fn clasifica_errores_io_y_texto_para_todos_los_motores() {
        assert_eq!(
            CausaFallo::clasificar_io(&std::io::Error::from_raw_os_error(28), None),
            CausaFallo::DiscoLleno
        );
        assert_eq!(
            CausaFallo::clasificar_io(&std::io::Error::from_raw_os_error(5), None),
            CausaFallo::VolumenDesconectado
        );
        assert_eq!(
            CausaFallo::clasificar_io(&std::io::Error::from_raw_os_error(6), None),
            CausaFallo::VolumenDesconectado
        );
        assert_eq!(
            CausaFallo::clasificar_io(&std::io::Error::from_raw_os_error(30), None),
            CausaFallo::CarpetaSoloLectura
        );
        assert_eq!(
            CausaFallo::clasificar_io(&std::io::Error::from_raw_os_error(13), None),
            CausaFallo::CarpetaSoloLectura
        );
        assert_eq!(
            CausaFallo::clasificar_io(&std::io::Error::from_raw_os_error(2), None),
            CausaFallo::CarpetaAusente
        );
        assert_eq!(
            CausaFallo::clasificar_io(&std::io::Error::from_raw_os_error(54), None),
            CausaFallo::Servidor
        );
        assert_eq!(
            CausaFallo::clasificar_io(&std::io::Error::from_raw_os_error(51), None),
            CausaFallo::RedCaida
        );
        assert_eq!(
            CausaFallo::clasificar_texto("insufficient_disk", None),
            CausaFallo::DiscoLleno
        );
        assert_eq!(
            CausaFallo::clasificar_texto("ERROR: [Errno 5] Input/output error", None),
            CausaFallo::VolumenDesconectado
        );
        assert_eq!(
            CausaFallo::clasificar_texto("Read-only file system (os error 30)", None),
            CausaFallo::CarpetaSoloLectura
        );
        // Lo que se le dice a la persona también se entiende aquí.
        for dicho in [
            "el servidor ha contestado con un error 503",
            "el servidor no ha dado el archivo entero (error 504)",
            "la descarga se ha cortado antes de acabar (3 de 9 bytes)",
            "el trozo 2 no ha llegado bien: timed out",
            "no se encuentra el servidor: ejemplo.org",
        ] {
            assert_eq!(
                CausaFallo::clasificar_texto(dicho, None),
                CausaFallo::Servidor,
                "{dicho}"
            );
        }
        assert_eq!(
            CausaFallo::clasificar_texto("el servidor ha contestado con un error 404", None),
            CausaFallo::Otro
        );
        assert_eq!(
            CausaFallo::clasificar_texto("todavía no se sabe qué trae el torrent", None),
            CausaFallo::AtascadoMetadatos
        );
        assert_eq!(
            CausaFallo::clasificar_texto("connection reset by peer", None),
            CausaFallo::Servidor
        );
        assert_eq!(
            CausaFallo::clasificar_texto("connect: Network is unreachable", None),
            CausaFallo::RedCaida
        );
        assert_eq!(
            CausaFallo::clasificar_texto("no peer sent the v2 piece layers of this torrent", None),
            CausaFallo::AtascadoMetadatos
        );
        assert_eq!(
            CausaFallo::clasificar_texto("DRM protected", None),
            CausaFallo::Otro
        );
        let msg = CausaFallo::VolumenDesconectado
            .mensaje_usuario(Some(Path::new("/Volumes/MiDisco/Descargas")));
        assert!(
            msg.contains("MiDisco") && msg.contains("seguirá sola"),
            "{msg}"
        );
    }

    #[test]
    fn el_volumen_de_una_carpeta_se_sabe_aunque_no_exista_todavia() {
        let aqui = std::env::temp_dir();
        let suyo = info_montaje(&aqui.join("aún/no/existe")).expect("volumen");
        assert_eq!(Some(&suyo), info_montaje(&aqui).as_ref());
        assert!(!suyo.tipo.is_empty() && !suyo.solo_lectura && !suyo.es_exfat());
        // El sistema de macOS está en un volumen de solo lectura, y lo de la persona en otro.
        assert!(
            info_montaje(Path::new("/usr/bin"))
                .expect("sistema")
                .solo_lectura
        );
        assert!(carpeta_escribible(&aqui).is_ok());
    }
    #[test]
    fn respalda_json_corrupto_con_marca_de_tiempo() {
        let dir =
            std::env::temp_dir().join(format!("undaload-salud-corrupto-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("dir");
        let ruta = dir.join("estado.json");
        std::fs::write(&ruta, b"{roto").expect("write");
        let copia = respaldar_corrupto(&ruta).expect("respaldo");
        assert!(!ruta.exists());
        assert!(copia.exists());
        assert_eq!(std::fs::read(&copia).expect("read"), b"{roto");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Tirar un enlace no tira el archivo al que lleva, y con una ruta que no es de la descarga no se mueve ninguna.
    #[test]
    fn a_la_papelera_va_lo_que_se_pide_y_nada_de_fuera() {
        let base = std::env::temp_dir().join(format!("undaload-tirar-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(base.join("bajadas/dentro")).expect("carpeta");
        let base = base.canonicalize().expect("raíz");
        let suya = base.join("bajadas");
        for r in ["bajadas/a.txt", "bajadas/dentro/b.txt", "fuera.txt"] {
            std::fs::write(base.join(r), r).expect("escribir");
        }
        std::os::unix::fs::symlink("a.txt", suya.join("enlace")).expect("enlace");
        std::os::unix::fs::symlink("../fuera.txt", suya.join("sale")).expect("enlace");
        for mala in [
            base.join("fuera.txt"),
            suya.join("../fuera.txt"),
            suya.join("sale"),
            suya.clone(),
        ] {
            let pide = [suya.join("a.txt"), mala.clone()];
            assert!(
                mover_a_papelera(&pide, &suya).is_err(),
                "{}",
                mala.display()
            );
            assert!(
                suya.join("a.txt").exists(),
                "se comprueban todas antes de mover"
            );
        }
        let ya_no_esta = suya.join("no-esta.txt");
        let pide = [suya.join("enlace"), suya.join("dentro"), ya_no_esta];
        let movidas = mover_a_papelera(&pide, &suya).expect("a la Papelera");
        assert_eq!(movidas, [suya.join("enlace"), suya.join("dentro")]);
        assert!(suya.join("enlace").symlink_metadata().is_err());
        assert!(suya.join("a.txt").exists() && base.join("fuera.txt").exists());
        let _ = std::fs::remove_dir_all(&base);
    }

    /// Un disco sin conectar no es un archivo borrado: de confundirlo se daría por perdido lo que está en él.
    #[test]
    fn lo_de_un_disco_sin_conectar_no_se_da_por_perdido() {
        let lejos = Path::new("/Volumes/No hay tal disco 7f3a/Cine/a.mkv");
        assert_eq!(
            volumen_de(lejos).as_deref(),
            Some(Path::new("/Volumes/No hay tal disco 7f3a"))
        );
        assert!(!se_llega_a(lejos) && !ya_no_esta(lejos));
        for de_aqui in ["/Users/x/Volumes/a", "/Volumes", "Volumes/Disco/a", ""] {
            assert_eq!(volumen_de(Path::new(de_aqui)), None, "{de_aqui}");
        }
        let aqui = std::env::temp_dir();
        assert!(se_llega_a(&aqui) && !ya_no_esta(&aqui));
        let falta = aqui.join("undaload-esto-no-esta-7f3a");
        assert!(!se_llega_a(&falta) && ya_no_esta(&falta));
    }
}
