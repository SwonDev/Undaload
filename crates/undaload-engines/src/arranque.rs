//! Qué arranca solo en este Mac, quién lo firma y qué hay nuevo desde la última vez; y cómo están las tres cosas que
//! más lo protegen. Solo se mira: aquí no hay ninguna forma de cambiar nada del sistema.
//!
//! Lo que cada app añade por su cuenta a «Ítems de inicio» solo lo enseña macOS, que pide la contraseña para
//! contarlo: eso no se lee, y se dice.

use std::path::{Path, PathBuf};
use std::process::Stdio;

use serde::{Deserialize, Serialize};
use tokio::process::Command;

use crate::instalar::detalle_firma;
use crate::propiedades::Propiedades;

/// Lo que se espera a una orden del sistema.
const PLAZO: std::time::Duration = std::time::Duration::from_secs(10);

/// Dónde se mira.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Lugares {
    pub casa: PathBuf,
    /// La biblioteca de todo el Mac.
    pub comun: PathBuf,
}

/// Con qué permisos corre.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Alcance {
    /// Al entrar esta persona.
    Tuyo,
    /// Al entrar cualquiera.
    DeTodos,
    /// Al encender el Mac, como administrador.
    DelMac,
}

impl Alcance {
    #[must_use]
    pub fn dicho(self) -> &'static str {
        match self {
            Self::Tuyo => t!("Al entrar tú"),
            Self::DeTodos => t!("Al entrar cualquiera"),
            Self::DelMac => t!("Al encender el Mac, con permisos de administrador"),
        }
    }
}

/// Quién firma el programa.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Firmante {
    Apple,
    /// Un autor identificado, por su nombre.
    De(String),
    /// Nadie identificado.
    Nadie,
    /// El programa ya no está: no arranca nada.
    NoEsta,
    /// No se ha podido saber qué programa es.
    NoSeSabe,
}

/// Cuándo se pone en marcha.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cuando {
    /// Está siempre en marcha: si se cierra, vuelve.
    Siempre,
    /// Una vez, al arrancar.
    AlEmpezar,
    /// Cada tantos segundos.
    Cada(i64),
    /// A una hora.
    ASuHora,
    /// Cuando hace falta: al cambiar un archivo o al pedírselo otra app.
    SiHaceFalta,
}

impl Cuando {
    #[must_use]
    pub fn dicho(self) -> String {
        match self {
            Self::Siempre => t!("Siempre en marcha").to_owned(),
            Self::AlEmpezar => t!("Una vez, al empezar").to_owned(),
            Self::Cada(s) if s < 120 => tf!("Cada {s} segundos"),
            Self::Cada(s) if s < 3_600 => tf!("Cada {} minutos", s / 60),
            Self::Cada(s) if s < 7_200 => t!("Cada hora").to_owned(),
            Self::Cada(s) => tf!("Cada {} horas", s / 3_600),
            Self::ASuHora => t!("A una hora fija").to_owned(),
            Self::SiHaceFalta => t!("Solo cuando hace falta").to_owned(),
        }
    }
}

/// Algo que arranca solo.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Arranque {
    /// Cómo se llama a sí mismo.
    pub nombre: String,
    /// Dónde está apuntado.
    pub ficha: PathBuf,
    pub programa: Option<PathBuf>,
    pub alcance: Alcance,
    pub cuando: Cuando,
    /// Está apuntado, pero apagado.
    pub apagado: bool,
    pub firmante: Firmante,
    /// No estaba la última vez que se miró, o ahora lanza otro programa.
    pub nuevo: bool,
}

/// Lo que había la última vez: la ficha y su programa.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Recuerdo {
    /// En segundos Unix; cero si no se ha mirado nunca.
    pub cuando: i64,
    habia: Vec<(PathBuf, Option<PathBuf>)>,
}

impl Recuerdo {
    #[must_use]
    pub fn de(hay: &[Arranque], cuando: i64) -> Self {
        Self {
            cuando,
            habia: hay
                .iter()
                .map(|a| (a.ficha.clone(), a.programa.clone()))
                .collect(),
        }
    }

    fn estaba(&self, ficha: &Path, programa: Option<&PathBuf>) -> bool {
        self.cuando == 0
            || self
                .habia
                .iter()
                .any(|(f, p)| f == ficha && p.as_ref() == programa)
    }
}

/// Una ficha de `launchd`.
fn leer(ruta: &Path, alcance: Alcance, antes: &Recuerdo) -> Option<Arranque> {
    let p = Propiedades::leer(ruta)?;
    let programa = p
        .texto("Program")
        .or_else(|| p.textos("ProgramArguments").into_iter().next())
        .map(PathBuf::from);
    let cuando = if p.si("KeepAlive") == Some(true) {
        Cuando::Siempre
    } else if let Some(s) = p.numero("StartInterval").filter(|s| *s > 0) {
        Cuando::Cada(s)
    } else if p.hay("StartCalendarInterval") {
        Cuando::ASuHora
    } else if p.si("RunAtLoad") == Some(true) {
        Cuando::AlEmpezar
    } else {
        Cuando::SiHaceFalta
    };
    let nombre = p.texto("Label").or_else(|| {
        let suyo = ruta.file_stem()?.to_string_lossy().into_owned();
        Some(suyo)
    })?;
    Some(Arranque {
        nuevo: !antes.estaba(ruta, programa.as_ref()),
        nombre,
        ficha: ruta.to_owned(),
        programa,
        alcance,
        cuando,
        apagado: p.si("Disabled") == Some(true),
        firmante: Firmante::NoSeSabe,
    })
}

/// Todo lo que arranca solo y se puede ver sin contraseña, lo nuevo primero. No cambia nada.
pub async fn mirar(lugares: &Lugares, antes: &Recuerdo) -> Vec<Arranque> {
    let sitios = [
        (lugares.casa.join("Library/LaunchAgents"), Alcance::Tuyo),
        (lugares.comun.join("LaunchAgents"), Alcance::DeTodos),
        (lugares.comun.join("LaunchDaemons"), Alcance::DelMac),
    ];
    let mut hay: Vec<Arranque> = Vec::new();
    for (carpeta, alcance) in sitios {
        let dentro = std::fs::read_dir(&carpeta).into_iter().flatten().flatten();
        let fichas = dentro
            .map(|e| e.path())
            .filter(|r| r.extension().is_some_and(|e| e == "plist"));
        hay.extend(fichas.filter_map(|r| leer(&r, alcance, antes)));
    }
    for a in &mut hay {
        a.firmante = firmante(a.programa.as_deref()).await;
    }
    hay.sort_by_cached_key(|a| {
        (
            !a.nuevo,
            matches!(a.firmante, Firmante::Apple | Firmante::De(_)),
            a.nombre.to_lowercase(),
        )
    });
    hay
}

async fn firmante(programa: Option<&Path>) -> Firmante {
    let Some(programa) = programa else {
        return Firmante::NoSeSabe;
    };
    if !programa.is_absolute() {
        return Firmante::NoSeSabe;
    }
    if !programa.exists() {
        return Firmante::NoEsta;
    }
    match detalle_firma(programa).await {
        Ok(detalle) => quien_firma(&detalle),
        Err(e) => {
            undaload_sistema::diario::anotar("qué arranca solo", e);
            Firmante::NoSeSabe
        }
    }
}

/// Lo que dice `codesign` de un programa.
fn quien_firma(detalle: &str) -> Firmante {
    let autoridades: Vec<&str> = detalle
        .lines()
        .filter_map(|l| l.strip_prefix("Authority="))
        .collect();
    let Some(primera) = autoridades.first() else {
        return Firmante::Nadie;
    };
    if *primera == "Software Signing" {
        return Firmante::Apple;
    }
    if primera.starts_with("Apple Mac OS Application Signing") {
        return Firmante::De("la App Store".to_owned());
    }
    let nombre = primera.split_once(": ").map_or(*primera, |(_, n)| n);
    let nombre = nombre.rsplit_once(" (").map_or(nombre, |(n, _)| n);
    let limpio: String = nombre
        .chars()
        .filter(|c| !c.is_control())
        .take(80)
        .collect();
    Firmante::De(limpio)
}

/// Una de las cosas que protegen el Mac.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Defensa {
    /// El disco va cifrado.
    Cifrado,
    /// El cortafuegos.
    Cortafuegos,
    /// macOS instala solo sus arreglos de seguridad.
    Actualizaciones,
}

impl Defensa {
    pub const TODAS: [Self; 3] = [Self::Cifrado, Self::Cortafuegos, Self::Actualizaciones];

    /// Con qué se le pregunta a macOS. Ninguna de estas órdenes cambia nada.
    fn pregunta(self) -> (&'static str, &'static [&'static str]) {
        match self {
            Self::Cifrado => ("/usr/bin/fdesetup", &["status"]),
            Self::Cortafuegos => (
                "/usr/libexec/ApplicationFirewall/socketfilterfw",
                &["--getglobalstate"],
            ),
            Self::Actualizaciones => (
                "/usr/bin/defaults",
                &[
                    "read",
                    "/Library/Preferences/com.apple.SoftwareUpdate",
                    "CriticalUpdateInstall",
                ],
            ),
        }
    }

    /// Lo que ha contestado: puesta o no. Nada si no se entiende.
    fn leer(self, dicho: &str) -> Option<bool> {
        let dicho = dicho.trim();
        match self {
            Self::Cifrado if dicho.starts_with("FileVault is On") => Some(true),
            Self::Cifrado if dicho.starts_with("FileVault is Off") => Some(false),
            Self::Cortafuegos if dicho.contains("State = 0") => Some(false),
            Self::Cortafuegos if dicho.contains("State = 1") || dicho.contains("State = 2") => {
                Some(true)
            }
            Self::Actualizaciones if dicho == "1" => Some(true),
            Self::Actualizaciones if dicho == "0" => Some(false),
            _ => None,
        }
    }
}

/// Cómo está cada una. Lo que no se sabe no se da por bueno ni por malo.
pub async fn defensas() -> Vec<(Defensa, Option<bool>)> {
    let mut hay = Vec::new();
    for d in Defensa::TODAS {
        let (programa, args) = d.pregunta();
        let orden = Command::new(programa)
            .args(args)
            .stdin(Stdio::null())
            .kill_on_drop(true)
            .output();
        let dicho = match tokio::time::timeout(PLAZO, orden).await {
            Ok(Ok(salida)) => d.leer(&String::from_utf8_lossy(&salida.stdout)),
            Ok(Err(e)) => {
                undaload_sistema::diario::anotar("defensas del Mac", e);
                None
            }
            Err(e) => {
                undaload_sistema::diario::anotar("defensas del Mac", e);
                None
            }
        };
        hay.push((d, dicho));
    }
    hay
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Mac(Lugares, PathBuf);

    impl Mac {
        fn nuevo(que: &str) -> Self {
            let base = std::env::temp_dir()
                .join(format!("undaload-arranque-{que}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&base);
            for c in [
                "casa/Library/LaunchAgents",
                "comun/LaunchAgents",
                "comun/LaunchDaemons",
            ] {
                std::fs::create_dir_all(base.join(c)).expect("carpeta");
            }
            let lugares = Lugares {
                casa: base.join("casa"),
                comun: base.join("comun"),
            };
            Self(lugares, base)
        }

        fn ficha(&self, donde: &str, nombre: &str, dentro: &str) {
            let texto = format!(
                r#"<?xml version="1.0"?><!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd"><plist version="1.0"><dict><key>Label</key><string>{nombre}</string>{dentro}</dict></plist>"#
            );
            std::fs::write(self.1.join(donde).join(format!("{nombre}.plist")), texto)
                .expect("ficha");
        }
    }

    impl Drop for Mac {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.1);
        }
    }

    #[tokio::test]
    async fn se_ve_lo_que_arranca_y_lo_nuevo_va_delante() {
        let mac = Mac::nuevo("ver");
        mac.ficha(
            "comun/LaunchDaemons",
            "org.faena.siempre",
            "<key>Program</key><string>/no/esta</string><key>KeepAlive</key><true/>",
        );
        mac.ficha(
            "casa/Library/LaunchAgents",
            "org.faena.rato",
            "<key>ProgramArguments</key><array><string>relativo</string></array><key>StartInterval</key><integer>3600</integer>",
        );
        let hay = mirar(&mac.0, &Recuerdo::default()).await;
        assert_eq!(hay.len(), 2);
        assert!(
            hay.iter().all(|a| !a.nuevo),
            "la primera vez no hay con qué comparar"
        );
        let siempre = hay
            .iter()
            .find(|a| a.nombre == "org.faena.siempre")
            .expect("está");
        assert_eq!(
            (siempre.alcance, siempre.cuando, siempre.firmante.clone()),
            (Alcance::DelMac, Cuando::Siempre, Firmante::NoEsta)
        );
        let rato = hay
            .iter()
            .find(|a| a.nombre == "org.faena.rato")
            .expect("está");
        assert_eq!(rato.cuando.dicho(), "Cada hora");
        assert_eq!(rato.firmante, Firmante::NoSeSabe);

        let antes = Recuerdo::de(&hay, 1);
        mac.ficha(
            "comun/LaunchAgents",
            "zz.nueva",
            "<key>RunAtLoad</key><true/>",
        );
        // La misma ficha con otro programa también es nueva.
        mac.ficha(
            "comun/LaunchDaemons",
            "org.faena.siempre",
            "<key>Program</key><string>/otro</string>",
        );
        let hay = mirar(&mac.0, &antes).await;
        let nuevos: Vec<_> = hay.iter().filter(|a| a.nuevo).map(|a| &*a.nombre).collect();
        assert_eq!(nuevos.len(), 2, "{nuevos:?}");
        assert!(hay[0].nuevo && hay[1].nuevo && !hay[2].nuevo);
    }

    #[test]
    fn se_entiende_quien_firma() {
        for (detalle, quien) in [
            (
                "Authority=Software Signing\nAuthority=Apple Root CA",
                Firmante::Apple,
            ),
            (
                "Authority=Developer ID Application: Faena, S.L. (ABCDE12345)\nAuthority=Apple Root CA",
                Firmante::De("Faena, S.L.".into()),
            ),
            (
                "Authority=Apple Mac OS Application Signing",
                Firmante::De("la App Store".into()),
            ),
            ("Signature=adhoc\nTeamIdentifier=not set", Firmante::Nadie),
            ("/x: code object is not signed at all", Firmante::Nadie),
        ] {
            assert_eq!(quien_firma(detalle), quien, "{detalle}");
        }
    }

    #[test]
    fn lo_que_no_se_entiende_no_se_da_por_bueno() {
        use Defensa::{Actualizaciones, Cifrado, Cortafuegos};
        for (d, dicho, esta) in [
            (Cifrado, "FileVault is On.\n", Some(true)),
            (Cifrado, "FileVault is Off.\n", Some(false)),
            (Cifrado, "Error", None),
            (
                Cortafuegos,
                "Firewall is enabled. (State = 1)\n",
                Some(true),
            ),
            (
                Cortafuegos,
                "Firewall is disabled. (State = 0)\n",
                Some(false),
            ),
            (Cortafuegos, "", None),
            (Actualizaciones, "1\n", Some(true)),
            (Actualizaciones, "0\n", Some(false)),
            (Actualizaciones, "", None),
        ] {
            assert_eq!(d.leer(dicho), esta, "{d:?}: {dicho}");
        }
    }
}
