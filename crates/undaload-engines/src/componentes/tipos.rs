use super::*;

/// Componente gestionado por Undaload.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Componente {
    /// Motor eD2k/Kad (`amuled` y `amuleapi`).
    Amule,
    /// Escáner antivirus local (`clamscan` y `freshclam`).
    Antivirus,
    /// Base propia de firmas de ClamAV.
    Firmas,
    /// Reproductor multimedia para ver archivos mientras bajan (`mpv`).
    Reproductor,
    /// Lee las páginas de vídeo y baja sus pistas (`yt-dlp`).
    Extractor,
    /// Ejecuta el JavaScript que necesitan algunas páginas de vídeo (`deno`).
    Javascript,
    /// Une las pistas de vídeo y audio (`ffmpeg`).
    Conversor,
    /// Mira por dentro un archivo de vídeo (`ffprobe`). Va en la carpeta de `ffmpeg`, donde lo busca `yt-dlp`.
    Medidor,
    /// Lee las galerías de imágenes de algunas webs (`gallery-dl`).
    Galerias,
    /// Lee y pulsa en la ventana de otra app cuando el asistente la maneja (`cua-driver`).
    Manos,
    /// Lee webs para el asistente sin enseñarlas (`blood-browser`).
    Ojos,
    /// Guarda lo que Undine apunta de la persona para otro día (`engram`).
    Apuntes,
    /// Entra en I2P para los torrents que van por esa red (`i2pd`).
    I2p,
}

impl Componente {
    /// Lo que hace falta para bajar vídeos. Va aparte de [`Self::TODOS`] porque solo se instala
    /// cuando se pide el primero.
    pub const VIDEO: [Self; 4] = [
        Self::Conversor,
        Self::Medidor,
        Self::Javascript,
        Self::Extractor,
    ];

    /// Orden secuencial de preparación: el reproductor primero, que es lo que menos ocupa y con lo que ya se ve lo que
    /// baja, y el antivirus siempre antes que sus firmas.
    pub const TODOS: [Self; 4] = [
        Self::Reproductor,
        Self::Amule,
        Self::Antivirus,
        Self::Firmas,
    ];

    /// Lo que viene detrás sin que nadie lo pida, que es lo de Undine: así ya está la primera vez que le hace falta.
    pub const DE_FONDO: [Self; 2] = [Self::Ojos, Self::Apuntes];

    /// Nombre legible en español para mostrar a la persona.
    #[must_use]
    pub fn nombre(self) -> &'static str {
        match self {
            Self::Amule => "aMule",
            Self::Antivirus => t!("Antivirus (ClamAV)"),
            Self::Firmas => t!("Lista de virus del antivirus"),
            Self::Reproductor => t!("Reproductor (mpv)"),
            Self::Extractor => t!("Extractor de vídeos (yt-dlp)"),
            Self::Javascript => t!("Motor de JavaScript (Deno)"),
            Self::Conversor => t!("Conversor de vídeo (ffmpeg)"),
            Self::Medidor => t!("Medidor de vídeo (ffprobe)"),
            Self::Galerias => t!("Lector de galerías (gallery-dl)"),
            Self::Manos => t!("Manejo de otras apps"),
            Self::Ojos => t!("Lectura de webs"),
            Self::Apuntes => t!("Apuntes de Undine (Engram)"),
            Self::I2p => t!("Router de I2P (i2pd)"),
        }
    }
}

/// Estado actual de un componente.
#[derive(Clone, Debug, PartialEq)]
pub enum EstadoComponente {
    /// Instalado, configurado y comprobado funcionalmente.
    Listo,
    /// Descargando, instalando, configurando o comprobando.
    Preparando {
        /// Descripción breve del paso en curso.
        que: String,
        /// Progreso normalizado en `0.0..=1.0`.
        progreso: f32,
    },
    /// En pausa temporal por condiciones del equipo (poca batería o red de uso medido).
    Esperando {
        /// Motivo legible en español.
        por_que: String,
    },
    /// Este Mac (versión de macOS o arquitectura) no admite ningún paquete oficial.
    NoCompatible {
        /// Explicación breve en español de qué falta y qué tiene este Mac.
        motivo: String,
    },
    /// Último intento fallido, con espera estimada antes del próximo reintento.
    Fallo {
        /// Descripción del error.
        motivo: String,
        /// Espera creciente antes de volver a intentarlo.
        reintento_en: Duration,
    },
}

/// Definición de un artefacto oficial descargable y fijado por SHA-256.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ArtefactoOficial {
    /// Nombre del archivo local.
    pub nombre: String,
    /// URL oficial (HTTPS; en pruebas se permite loopback `127.0.0.1`).
    pub url: String,
    /// Tamaño exacto esperado en bytes (`0` solo si no se fija tamaño en prueba local).
    pub bytes: u64,
    /// Resumen SHA-256 hexadecimal en minúsculas.
    pub sha256: String,
    /// Licencia declarada del artefacto.
    pub licencia: String,
    /// Si se exige firma de desarrollador con `pkgutil --check-signature`.
    pub verificar_firma_pkg: bool,
}

/// Información de un componente detectado.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InfoComponente {
    /// Componente correspondiente.
    pub componente: Componente,
    /// Ruta principal (binario o carpeta de datos).
    pub ruta: PathBuf,
    /// Ruta auxiliar si aplica (p. ej. `amuleapi` o `freshclam`).
    pub ruta_aux: Option<PathBuf>,
    /// `true` si se aprovecha una instalación ya presente en el sistema.
    pub del_sistema: bool,
    /// Versión leída, si se pudo consultar.
    pub version: Option<String>,
}

/// Condiciones del equipo que frenan descargas grandes en segundo plano.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CondicionesEntorno {
    /// `true` si el Mac está con batería y por debajo del umbral (20 %).
    pub bateria_baja: bool,
    /// `true` si la conexión activa es de uso medido/restringido.
    pub red_medida: bool,
}

/// Rutas de los programas con los que se bajan los vídeos.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HerramientasVideo {
    /// `yt-dlp`.
    pub ytdlp: PathBuf,
    /// `deno`.
    pub deno: PathBuf,
    /// `ffmpeg`.
    pub ffmpeg: PathBuf,
    /// `ffprobe`.
    pub ffprobe: PathBuf,
}
