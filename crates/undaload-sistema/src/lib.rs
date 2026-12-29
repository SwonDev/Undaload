//! Detección y comprobación compartida de versión de macOS y arquitectura de procesador.
//!
//! Todos los componentes externos (aMule, ClamAV, mpv, yt-dlp, Deno, ffmpeg, llama-server y
//! Splash) consultan este mismo módulo para decidir qué paquete oficial sirve o si el equipo no
//! puede ejecutarlo, sin duplicar llamadas a `sw_vers` ni `sysctl`.

#[cfg(test)]
use undaload_encierro as _;

pub mod accesibilidad;
pub mod ajeno;
pub mod caja;
pub mod caja_windows;
pub mod calendario;
pub mod callado;
pub mod celebradas;
pub mod desarrollo;
pub mod diario;
pub mod en_la_red;
pub mod fiestas;
pub mod idiomas;
pub mod letras;
pub mod procesos;
pub mod puerto;
pub mod registro;
pub mod ritmo;
pub mod tuneles;
pub mod unico;
pub mod ventana;

use std::fmt;
use std::path::Path;
use std::process::{Command, Stdio};

/// Lo que distingue a este Mac de los demás, igual después de reinstalar macOS. Es de la persona: solo sale de aquí hecho
/// huella. Vacío si no se sabe.
#[must_use]
pub fn cual_es_este_equipo() -> Vec<u8> {
    #[cfg(target_os = "macos")]
    {
        let mut suyo = [0_u8; 16];
        let espera = libc::timespec {
            tv_sec: 1,
            tv_nsec: 0,
        };
        // SAFETY: escribe los 16 bytes de `suyo`, y solo lee `espera`.
        if unsafe { libc::gethostuuid(suyo.as_mut_ptr(), &raw const espera) } == 0 {
            return suyo.to_vec();
        }
    }
    Vec::new()
}

/// Versión numérica de macOS (`mayor.menor.parche`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct VersionMac {
    /// Versión principal (p. ej. `13`, `14`, `15`, `26`, `27`).
    pub mayor: u32,
    /// Versión secundaria (p. ej. `4` en `26.4`, `8` en `14.8`).
    pub menor: u32,
    /// Versión de parche (p. ej. `1` en `27.2.1`).
    pub parche: u32,
}

impl VersionMac {
    /// Construye una versión explícita.
    #[must_use]
    pub const fn nueva(mayor: u32, menor: u32, parche: u32) -> Self {
        Self {
            mayor,
            menor,
            parche,
        }
    }

    /// Interpreta la salida de `sw_vers -productVersion` (`"14"`, `"14.8"`, `"27.2.1"`).
    #[must_use]
    pub fn parsear(texto: &str) -> Option<Self> {
        let limpio = texto.trim();
        let mut partes = limpio.split('.');
        let mayor = partes.next()?.parse::<u32>().ok()?;
        let menor = match partes.next() {
            Some(p) => p.parse::<u32>().ok()?,
            None => 0,
        };
        let parche = match partes.next() {
            Some(p) => p.parse::<u32>().ok()?,
            None => 0,
        };
        Some(Self {
            mayor,
            menor,
            parche,
        })
    }
}

impl fmt::Display for VersionMac {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.parche > 0 {
            write!(f, "{}.{}.{}", self.mayor, self.menor, self.parche)
        } else if self.menor > 0 {
            write!(f, "{}.{}", self.mayor, self.menor)
        } else {
            write!(f, "{}.0", self.mayor)
        }
    }
}

/// Arquitectura de procesador del Mac.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Arquitectura {
    /// Apple Silicon (`arm64` / `aarch64`).
    Arm64,
    /// Intel (`x86_64`).
    X86_64,
}

impl Arquitectura {
    /// Arquitectura del binario compilado actual.
    #[must_use]
    pub const fn actual() -> Self {
        if cfg!(target_arch = "aarch64") {
            Self::Arm64
        } else {
            Self::X86_64
        }
    }

    /// `true` si es Apple Silicon.
    #[must_use]
    pub const fn es_arm64(self) -> bool {
        matches!(self, Self::Arm64)
    }

    /// Nombre legible en español.
    #[must_use]
    pub const fn nombre(self) -> &'static str {
        match self {
            Self::Arm64 => "Apple Silicon",
            Self::X86_64 => "Intel",
        }
    }
}

/// ¿Se llama como el paquete de una app? Para macOS «Faro.APP» lo es igual que «Faro.app». Se pregunta siempre aquí: cada sitio
/// que lo miraba por su cuenta se dejaba las mayúsculas.
#[must_use]
pub fn es_app(ruta: &Path) -> bool {
    ruta.extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("app"))
}

/// El nombre de una app sin su «.app»; nada si no es el de una.
#[must_use]
pub fn sin_app(nombre: &str) -> Option<&str> {
    es_app(Path::new(nombre)).then(|| &nombre[..nombre.len() - ".app".len()])
}

/// ¿Se pueden abrir aquí los programas de Intel? En un Mac con Apple Silicon, si está puesta Rosetta: se prueba con uno.
#[must_use]
pub fn abre_los_de_intel() -> bool {
    !Arquitectura::actual().es_arm64()
        || Command::new("/usr/bin/arch")
            .args(["-x86_64", "/usr/bin/true"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|fin| fin.success())
}

/// Versión de macOS y arquitectura del equipo actual (o inyectada en pruebas).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SistemaMac {
    /// Versión instalada de macOS.
    pub version: VersionMac,
    /// Arquitectura real del Mac (`hw.optional.arm64` o, si falla, la del binario).
    pub arquitectura: Arquitectura,
}

impl SistemaMac {
    /// Construye un descriptor explícito (útil en pruebas sin tocar el sistema).
    #[must_use]
    pub const fn nuevo(version: VersionMac, arquitectura: Arquitectura) -> Self {
        Self {
            version,
            arquitectura,
        }
    }

    /// Consulta la versión de macOS (`/usr/bin/sw_vers -productVersion`) y si el equipo tiene
    /// Apple Silicon (`/usr/sbin/sysctl -n hw.optional.arm64`).
    #[must_use]
    pub fn detectar() -> Option<Self> {
        // No cambia sin reiniciar, y se pregunta en cada vuelta: son dos programas que abrir.
        static ESTE: std::sync::OnceLock<SistemaMac> = std::sync::OnceLock::new();
        if let Some(este) = ESTE.get() {
            return Some(*este);
        }
        let este = Self {
            version: detectar_version()?,
            arquitectura: detectar_arquitectura(),
        };
        Some(*ESTE.get_or_init(|| este))
    }

    /// Comprueba si este Mac cumple un mínimo de macOS y, opcionalmente, Apple Silicon.
    #[must_use]
    pub fn admite(self, minimo: VersionMac, solo_arm64: bool) -> bool {
        (!solo_arm64 || self.arquitectura.es_arm64()) && self.version >= minimo
    }
}

/// Lee la versión actual de macOS con `/usr/bin/sw_vers -productVersion`.
#[must_use]
pub fn detectar_version() -> Option<VersionMac> {
    let salida = Command::new("/usr/bin/sw_vers")
        .arg("-productVersion")
        .output()
        .ok()?;
    if !salida.status.success() {
        return None;
    }
    let texto = String::from_utf8(salida.stdout).ok()?;
    VersionMac::parsear(&texto)
}

/// Lee `hw.optional.arm64` con `/usr/sbin/sysctl`; si no está disponible, usa `target_arch`.
#[must_use]
pub fn detectar_arquitectura() -> Arquitectura {
    let ok = Command::new("/usr/sbin/sysctl")
        .args(["-n", "hw.optional.arm64"])
        .output()
        .ok()
        .filter(|s| s.status.success())
        .and_then(|s| String::from_utf8(s.stdout).ok());
    match ok.as_deref().map(str::trim) {
        Some("1") => Arquitectura::Arm64,
        Some("0") => Arquitectura::X86_64,
        _ => Arquitectura::actual(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn una_app_lo_es_con_mayusculas_y_sin_ellas() {
        for (nombre, suyo) in [
            ("Faro.app", Some("Faro")),
            ("Otro Faro.APP", Some("Otro Faro")),
            ("Año 2.App", Some("Año 2")),
            ("Faro.app.zip", None),
            ("Faroapp", None),
            (".app", None),
            ("app", None),
            ("", None),
        ] {
            assert_eq!(sin_app(nombre), suyo, "{nombre}");
            assert_eq!(es_app(&Path::new("/A").join(nombre)), suyo.is_some());
        }
    }

    #[test]
    fn parsea_y_ordena_versiones_macos() {
        assert_eq!(
            VersionMac::parsear("13\n"),
            Some(VersionMac::nueva(13, 0, 0))
        );
        assert_eq!(
            VersionMac::parsear("14.8"),
            Some(VersionMac::nueva(14, 8, 0))
        );
        assert_eq!(
            VersionMac::parsear("27.2.1"),
            Some(VersionMac::nueva(27, 2, 1))
        );
        assert_eq!(VersionMac::parsear(""), None);
        assert_eq!(VersionMac::parsear("abc"), None);

        assert!(VersionMac::nueva(13, 2, 0) < VersionMac::nueva(13, 3, 0));
        assert!(VersionMac::nueva(14, 7, 9) < VersionMac::nueva(14, 8, 0));
        assert!(VersionMac::nueva(26, 3, 9) < VersionMac::nueva(26, 4, 0));
        assert!(VersionMac::nueva(27, 1, 9) < VersionMac::nueva(27, 2, 0));
        assert_eq!(VersionMac::nueva(26, 4, 0).to_string(), "26.4");
        assert_eq!(VersionMac::nueva(27, 2, 1).to_string(), "27.2.1");
        assert_eq!(VersionMac::nueva(15, 0, 0).to_string(), "15.0");
    }

    #[test]
    fn admite_version_y_arquitectura() {
        let m13 = SistemaMac::nuevo(VersionMac::nueva(13, 6, 0), Arquitectura::Arm64);
        let m26_4 = SistemaMac::nuevo(VersionMac::nueva(26, 4, 0), Arquitectura::Arm64);
        let intel27 = SistemaMac::nuevo(VersionMac::nueva(27, 2, 1), Arquitectura::X86_64);

        assert!(!m13.admite(VersionMac::nueva(14, 8, 0), false));
        assert!(m13.admite(VersionMac::nueva(13, 3, 0), true));
        assert!(!m13.admite(VersionMac::nueva(26, 4, 0), true));
        assert!(m26_4.admite(VersionMac::nueva(26, 4, 0), true));
        assert!(!intel27.admite(VersionMac::nueva(13, 3, 0), true));
        assert!(intel27.admite(VersionMac::nueva(15, 0, 0), false));
    }
}
