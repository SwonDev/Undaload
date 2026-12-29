//! Los programas ajenos y lo que nunca cambia de ellos.

use serde::{Deserialize, Serialize};

/// Un programa ajeno que la app instala y mantiene.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Pieza {
    /// aMule: eD2k y Kad.
    Amule,
    /// ClamAV: el antivirus.
    Clamav,
    /// 7-Zip: abre comprimidos e imágenes de disco.
    SieteZip,
    /// mpv: el reproductor.
    Mpv,
    /// yt-dlp: lee las páginas de vídeo.
    YtDlp,
    /// Deno: ejecuta el JavaScript que piden algunas de esas páginas.
    Deno,
    /// ffmpeg y ffprobe, que tienen que ser de la misma versión.
    Ffmpeg,
    /// gallery-dl con su Python y sus bibliotecas.
    GalleryDl,
    /// cua-driver: maneja otras apps.
    CuaDriver,
    /// Blood Browser: lee webs para el asistente, sin ventana.
    BloodBrowser,
    /// Engram: donde Undine apunta lo que sirve otro día.
    Engram,
    /// i2pd: entra en I2P para los torrents que van por esa red. Lo compila Undaload.
    I2pd,
    /// Splash: el motor del asistente.
    Splash,
    /// llama.cpp: el motor del índice, y el del asistente donde Splash no va.
    Llama,
    /// `ScummVM`: abre juegos antiguos.
    Scummvm,
    /// Qwen4 35B: el modelo de Undine, sin censura y con la compresión de ISTA.
    Qwen4,
    /// DFlash2: adelanta palabras del modelo.
    Dflash2,
}

/// De donde se bajan los paquetes de Python.
const PYPI: &str = "https://files.pythonhosted.org/packages/";

impl Pieza {
    /// Todas.
    pub const TODAS: [Self; 17] = [
        Self::Amule,
        Self::Clamav,
        Self::SieteZip,
        Self::Mpv,
        Self::YtDlp,
        Self::Deno,
        Self::Ffmpeg,
        Self::GalleryDl,
        Self::CuaDriver,
        Self::BloodBrowser,
        Self::Engram,
        Self::I2pd,
        Self::Splash,
        Self::Llama,
        Self::Scummvm,
        Self::Qwen4,
        Self::Dflash2,
    ];

    /// Cómo se llama en la lista, en el registro y al pedírselo al asistente.
    #[must_use]
    pub const fn id(self) -> &'static str {
        match self {
            Self::Amule => "amule",
            Self::Clamav => "clamav",
            Self::SieteZip => "siete-zip",
            Self::Mpv => "mpv",
            Self::YtDlp => "yt-dlp",
            Self::Deno => "deno",
            Self::Ffmpeg => "ffmpeg",
            Self::GalleryDl => "gallery-dl",
            Self::CuaDriver => "cua-driver",
            Self::BloodBrowser => "blood-browser",
            Self::Engram => "engram",
            Self::I2pd => "i2pd",
            Self::Splash => "splash",
            Self::Llama => "llama",
            Self::Scummvm => "scummvm",
            Self::Qwen4 => "qwen4",
            Self::Dflash2 => "dflash2",
        }
    }

    /// La que se llama así.
    #[must_use]
    pub fn de_id(id: &str) -> Option<Self> {
        Self::TODAS.into_iter().find(|p| p.id() == id)
    }

    /// El nombre que le da su autor.
    #[must_use]
    pub const fn nombre(self) -> &'static str {
        match self {
            Self::Amule => "aMule",
            Self::Clamav => "ClamAV",
            Self::SieteZip => "7-Zip",
            Self::Mpv => "mpv",
            Self::YtDlp => "yt-dlp",
            Self::Deno => "Deno",
            Self::Ffmpeg => "ffmpeg",
            Self::GalleryDl => "gallery-dl",
            Self::CuaDriver => "cua-driver",
            Self::BloodBrowser => "Blood Browser",
            Self::Engram => "Engram",
            Self::I2pd => "i2pd",
            Self::Splash => "Splash",
            Self::Llama => "llama.cpp",
            Self::Scummvm => "ScummVM",
            Self::Qwen4 => "Qwen4 35B",
            Self::Dflash2 => "DFlash 2",
        }
    }

    /// Por dónde tiene que empezar la dirección de cada uno de sus paquetes.
    #[must_use]
    pub const fn sitios(self) -> &'static [&'static str] {
        match self {
            Self::Amule => &["https://github.com/amule-org/amule/releases/download/"],
            Self::Clamav => &["https://github.com/Cisco-Talos/clamav/releases/download/"],
            Self::SieteZip => &["https://github.com/ip7z/7zip/releases/download/"],
            Self::Mpv => &["https://github.com/mpv-player/mpv/releases/download/"],
            Self::YtDlp => &["https://github.com/yt-dlp/yt-dlp/releases/download/"],
            Self::Deno => &["https://github.com/denoland/deno/releases/download/"],
            Self::Ffmpeg => &["https://ffmpeg.martin-riedl.de/download/macos/"],
            Self::GalleryDl => &[
                PYPI,
                "https://github.com/astral-sh/python-build-standalone/releases/download/",
            ],
            Self::CuaDriver => &["https://github.com/trycua/cua/releases/download/cua-driver-rs-v"],
            Self::BloodBrowser => {
                &["https://github.com/context-dot-dev/blood-browser/releases/download/v"]
            }
            Self::Engram => {
                &["https://github.com/Gentleman-Programming/engram/releases/download/v"]
            }
            Self::I2pd => &["https://github.com/SwonDev/Undaload/releases/download/i2pd-"],
            Self::Splash => &["https://github.com/incoai/splash/releases/download/"],
            Self::Llama => &["https://github.com/ggml-org/llama.cpp/releases/download/"],
            Self::Scummvm => &["https://downloads.scummvm.org/frs/scummvm/"],
            Self::Qwen4 => &[
                "https://huggingface.co/Abiray/Qwen4-35B-A3B-GSQ-RCO-Uncensored-abliterated-GGUF/resolve/",
            ],
            Self::Dflash2 => &["https://huggingface.co/RadixArk/Qwen4-35B-A3B-Dflash2/resolve/"],
        }
    }

    /// Equipo de desarrollador de Apple con el que la firma su autor, si la firma. Se exige además de la lista.
    #[must_use]
    pub const fn equipo(self) -> Option<&'static str> {
        match self {
            Self::Clamav => Some("DE8Y96K9QP"),
            Self::Deno => Some("2H4KBF436B"),
            Self::Ffmpeg => Some("KU3N25YGLU"),
            Self::CuaDriver => Some("YCK386LBJ7"),
            Self::Scummvm => Some("W5BM726PG6"),
            Self::Amule
            | Self::SieteZip
            | Self::Mpv
            | Self::YtDlp
            | Self::GalleryDl
            | Self::BloodBrowser
            | Self::Engram
            | Self::I2pd
            | Self::Splash
            | Self::Llama
            | Self::Qwen4
            | Self::Dflash2 => None,
        }
    }

    /// En PyPI publica cualquiera, y todos en el mismo sitio: los paquetes que se admiten de ahí. El suyo es el único que
    /// deja PyPI que se llame así.
    const DE_PYPI: [&'static str; 6] = [
        "gallery_dl",
        "requests",
        "urllib3",
        "idna",
        "certifi",
        "charset_normalizer",
    ];

    /// ¿Puede salir de esa dirección?
    #[must_use]
    pub fn admite(self, url: &str) -> bool {
        self.sitios()
            .iter()
            .filter_map(|sitio| url.strip_prefix(sitio))
            .any(|resto| {
                // El `+` de las versiones de Python va escrito así; ningún otro carácter necesita `%`.
                let resto = resto.replace("%2B", "+");
                let paquete = resto
                    .rsplit('/')
                    .next()
                    .and_then(|n| n.strip_suffix(".whl")?.split('-').next());
                let vale =
                    !url.starts_with(PYPI) || paquete.is_some_and(|p| Self::DE_PYPI.contains(&p));
                vale && !resto.is_empty()
                    && !resto.contains("..")
                    && resto
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b"-_./+".contains(&b))
            })
    }
}

/// Los números de una versión: `v0.42.0`, `b13583`, `26.06` o `2026.12.12`. Nada, si no lo es. También acota lo
/// que puede acabar siendo el nombre de una carpeta.
#[must_use]
pub fn numeros(version: &str) -> Option<Vec<u32>> {
    let cifras = version.strip_prefix(['v', 'b']).unwrap_or(version);
    cifras
        .split('.')
        .map(|p| {
            let limpio = (1..=9).contains(&p.len()) && p.bytes().all(|b| b.is_ascii_digit());
            limpio.then(|| p.parse().ok()).flatten()
        })
        .collect::<Option<Vec<u32>>>()
        .filter(|n| n.len() <= 5)
}

/// ¿Es `nueva` posterior a `actual`? Lo que no se entiende no es posterior a nada.
#[must_use]
pub fn es_mayor(nueva: &str, actual: &str) -> bool {
    match (numeros(nueva), numeros(actual)) {
        (Some(n), Some(a)) => n > a,
        _ => false,
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn las_versiones_se_comparan_por_numeros() {
        for (nueva, actual) in [
            ("v0.42.0", "0.41.0"),
            ("b13721", "b9583"),
            ("2026.12.12", "2026.12.9"),
            ("26.06", "25.01"),
            ("1.5.5.1", "1.5.5"),
        ] {
            assert!(es_mayor(nueva, actual), "{nueva} > {actual}");
            assert!(!es_mayor(actual, nueva), "{actual} < {nueva}");
        }
        assert!(!es_mayor("1.2", "1.2"));
        for mala in ["", "../x", "1..2", "1.2-beta", "1.2.3.4.5.6", "uno", "1/2"] {
            assert_eq!(numeros(mala), None, "{mala}");
        }
    }

    #[test]
    fn cada_pieza_solo_sale_de_la_web_de_su_autor() {
        let deno = "https://github.com/denoland/deno/releases/download/v2.9.10/deno.zip";
        assert!(Pieza::Deno.admite(deno));
        assert!(!Pieza::Mpv.admite(deno));
        let python = "https://github.com/astral-sh/python-build-standalone/releases/download/20261215/a%2B1.tar.gz";
        assert!(Pieza::GalleryDl.admite(python));
        // En PyPI cualquiera puede publicar: solo valen los que lleva gallery-dl.
        let de_pypi = |nombre: &str| Pieza::GalleryDl.admite(&format!("{PYPI}c4/df/ef/{nombre}"));
        assert!(de_pypi("requests-2.34.2-py3-none-any.whl"));
        for malo in [
            "requests_malo-2.34.2-py3-none-any.whl",
            "malo-1.0-py3-none-any.whl",
            "requests-2.34.2.tar.gz",
            "requests-2.34.2-py3-none-any.whl/malo-1.0.whl",
            "",
        ] {
            assert!(!de_pypi(malo), "{malo}");
        }
        for mala in [
            "https://github.com/denoland/deno/releases/download/",
            "https://github.com/denoland/deno/releases/download/../../../otro/a.zip",
            "https://github.com/denoland/deno/releases/download/%2e%2e/a.zip",
            "https://github.com/denoland/deno/releases/download/v1/a.zip?x=1",
            "http://github.com/denoland/deno/releases/download/v1/a.zip",
            "https://github.com.malo.example/denoland/deno/releases/download/v1/a.zip",
        ] {
            assert!(!Pieza::Deno.admite(mala), "{mala}");
        }
    }

    #[test]
    fn ninguna_se_llama_como_otra() {
        for p in Pieza::TODAS {
            assert_eq!(Pieza::de_id(p.id()), Some(p));
            let escrita = serde_json::to_string(&p).expect("texto");
            assert_eq!(escrita, format!("\"{}\"", p.id()));
        }
    }
}
