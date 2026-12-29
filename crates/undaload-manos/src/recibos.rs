//! Si un paquete se ha instalado de verdad. macOS deja un recibo por cada parte que instala, con su
//! identificador, su versión y la hora: comparando los de este paquete antes y después se sabe de él, y
//! no de otro que se instalara a la vez.

use std::path::{Path, PathBuf};
use std::process::Stdio;

use core_foundation::base::{CFType, TCFType};
use core_foundation::date::CFDate;
use core_foundation::dictionary::CFDictionary;
use core_foundation::string::CFString;
use undaload_sistema::caja::{Caja, Permisos};

const RECIBOS: &str = "/var/db/receipts";
const XAR: &str = "/usr/bin/xar";
/// Lo que puede ocupar la ficha de una parte. Las de verdad no llegan a unos cientos de KB.
const TOPE_FICHA: u64 = 4 * 1024 * 1024;
/// Partes de un paquete. Los más grandes que se conocen no llegan al centenar.
const TOPE_PARTES: usize = 500;

/// Lo que se sabe de una instalación.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Instalado {
    /// macOS ha apuntado todas sus partes con su versión.
    Si,
    /// Ha apuntado alguna. De las demás no consta nada: o faltan, o solo ejecutan algo y no dejan recibo.
    EnParte,
    /// No consta nada suyo desde que se abrió.
    No,
    /// El paquete no dice qué instala, no deja recibo o lo apuntado no es de esta versión.
    NoSeSabe,
}

/// Una parte de un paquete, como la describe él mismo.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Parte {
    id: String,
    version: String,
    /// Trae archivos. Las que solo ejecutan algo pueden no dejar recibo.
    con_archivos: bool,
}

/// El recibo de una parte ya instalada.
#[derive(Clone, Debug, PartialEq)]
struct Recibo {
    version: String,
    cuando: f64,
}

/// Lo que hay que mirar para saber si un paquete se instala, tomado antes de empezar.
#[derive(Clone, Debug, Default)]
pub struct Antes(Vec<(Parte, Option<Recibo>)>);

impl Antes {
    /// Apunta cómo están ahora los recibos de lo que trae `paquete`. Si no se le entiende, después se
    /// dirá que no se sabe.
    #[must_use]
    pub fn de(paquete: &Path) -> Self {
        Self::en(paquete, Path::new(RECIBOS))
    }

    fn en(paquete: &Path, recibos: &Path) -> Self {
        let partes = partes_de(paquete).unwrap_or_default();
        Self(
            partes
                .into_iter()
                .map(|p| {
                    let recibo = recibo(recibos, &p.id);
                    (p, recibo)
                })
                .collect(),
        )
    }

    /// Qué ha pasado con él desde entonces.
    #[must_use]
    pub fn instalado(&self) -> Instalado {
        self.instalado_en(Path::new(RECIBOS))
    }

    fn instalado_en(&self, recibos: &Path) -> Instalado {
        let (mut hechas, mut dudoso) = (0, self.0.is_empty());
        for (parte, antes) in &self.0 {
            let ahora = recibo(recibos, &parte.id);
            match &ahora {
                Some(r) if ahora != *antes && r.version == parte.version => hechas += 1,
                // Alguien ha instalado otra versión, o quitado la que había.
                _ if ahora != *antes => dudoso = true,
                _ => dudoso |= !parte.con_archivos,
            }
        }
        match hechas {
            0 if dudoso => Instalado::NoSeSabe,
            0 => Instalado::No,
            todas if todas == self.0.len() => Instalado::Si,
            _ => Instalado::EnParte,
        }
    }
}

fn recibo(recibos: &Path, id: &str) -> Option<Recibo> {
    let datos = std::fs::read(recibos.join(format!("{id}.plist"))).ok()?;
    let ficha = crate::instalador::leer(&datos)?.downcast::<CFDictionary>()?;
    let valor = |clave: &str| {
        let v = *ficha.find(CFString::new(clave).as_CFTypeRef())?;
        // SAFETY: es un valor de un diccionario vivo; se retiene al envolverlo.
        Some(unsafe { CFType::wrap_under_get_rule(v) })
    };
    Some(Recibo {
        version: valor("PackageVersion")?.downcast::<CFString>()?.to_string(),
        cuando: valor("InstallDate")?.downcast::<CFDate>()?.abs_time(),
    })
}

/// Carpeta temporal que se borra al soltarla.
struct Temporal(PathBuf);

impl Drop for Temporal {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Las partes de un paquete, sacadas de sus fichas. Lo ha escrito otro: `xar` va encerrado, y si algo
/// no se entiende no se da por bueno el resto.
fn partes_de(paquete: &Path) -> Option<Vec<Parte>> {
    static CUAL: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let trabajo = std::env::temp_dir().join(format!(
        "undaload-recibos-{}-{}",
        std::process::id(),
        CUAL.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    std::fs::create_dir(&trabajo).ok()?;
    let trabajo = Temporal(trabajo);
    let caja = Caja {
        programa: Path::new(XAR),
        lee: None,
        escribe: Some(&trabajo.0),
        puerto: None,
    };
    let bien = caja
        .orden_con(&Permisos {
            lee: &[paquete],
            ..Permisos::default()
        })
        .ok()?
        .arg("-xf")
        .arg(paquete.canonicalize().ok()?)
        .arg("-C")
        .arg(trabajo.0.canonicalize().ok()?)
        .arg(".*PackageInfo")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success());
    if !bien {
        return None;
    }
    // La ficha está en la raíz si es de una sola parte, o en una carpeta por parte.
    let mut fichas = vec![trabajo.0.join("PackageInfo")];
    for e in std::fs::read_dir(&trabajo.0).ok()?.flatten() {
        if e.file_type().is_ok_and(|t| t.is_dir()) {
            fichas.push(e.path().join("PackageInfo"));
        }
    }
    fichas.retain(|f| f.symlink_metadata().is_ok());
    if fichas.is_empty() || fichas.len() > TOPE_PARTES {
        return None;
    }
    fichas
        .iter()
        .map(|f| {
            let m = f.symlink_metadata().ok()?;
            if !m.is_file() || m.len() > TOPE_FICHA {
                return None;
            }
            parte(&String::from_utf8(std::fs::read(f).ok()?).ok()?)
        })
        .collect()
}

/// Lo que dice una ficha `PackageInfo`.
fn parte(ficha: &str) -> Option<Parte> {
    let (_, resto) = ficha.split_once("<pkg-info")?;
    let (mut id, mut version) = (None, None);
    let mut resto = resto.trim_start();
    while !resto.starts_with(['>', '/']) {
        let (nombre, tras) = resto.split_once('=')?;
        let tras = tras.trim_start();
        let comilla = tras.chars().next().filter(|c| matches!(c, '"' | '\''))?;
        let (valor, tras) = tras[1..].split_once(comilla)?;
        match nombre.trim() {
            "identifier" => id = Some(valor),
            "version" => version = Some(valor),
            _ => {}
        }
        resto = tras.trim_start();
    }
    // Es el nombre de un archivo de la carpeta de recibos: que no pueda ser otro.
    let id = id.filter(|i| {
        !i.is_empty()
            && !i.starts_with('.')
            && i.chars()
                .all(|c| c.is_alphanumeric() || matches!(c, '.' | '-' | '_' | ' ' | '+'))
    })?;
    Some(Parte {
        id: id.to_owned(),
        version: version?.to_owned(),
        con_archivos: resto.contains("<payload"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;

    fn orden(programa: &str, argumentos: &[&str]) {
        let fin = Command::new(programa)
            .args(argumentos)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .expect(programa);
        assert!(fin.success(), "{programa} {argumentos:?}");
    }

    fn apuntar(recibos: &Path, id: &str, version: &str, minuto: u32) {
        let ficha = format!(
            "<?xml version=\"1.0\"?><plist version=\"1.0\"><dict>\
             <key>InstallDate</key><date>2026-12-22T12:{minuto:02}:00Z</date>\
             <key>InstallProcessName</key><string>Installer</string>\
             <key>PackageIdentifier</key><string>{id}</string>\
             <key>PackageVersion</key><string>{version}</string></dict></plist>"
        );
        std::fs::write(recibos.join(format!("{id}.plist")), ficha).expect("recibo");
    }

    #[test]
    fn solo_cuenta_el_recibo_de_este_paquete_y_de_su_version() {
        let b =
            std::env::temp_dir().join(format!("undaload-recibos-prueba-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&b);
        std::fs::create_dir_all(b.join("raiz")).expect("raíz");
        std::fs::create_dir_all(b.join("recibos")).expect("recibos");
        std::fs::write(b.join("raiz/hola.txt"), "hola").expect("archivo");
        let r = |n: &str| b.join(n).display().to_string();
        let recibos = b.join("recibos");
        orden(
            "/usr/bin/pkgbuild",
            &[
                "--root",
                &r("raiz"),
                "--identifier",
                "org.undaload.prueba",
                "--version",
                "1.2",
                "--install-location",
                "/tmp/undaload-nunca",
                &r("uno.pkg"),
            ],
        );
        orden(
            "/usr/bin/pkgbuild",
            &[
                "--nopayload",
                "--identifier",
                "org.undaload.guion",
                "--version",
                "3",
                &r("guion.pkg"),
            ],
        );
        orden(
            "/usr/bin/productbuild",
            &[
                "--package",
                &r("uno.pkg"),
                "--package",
                &r("guion.pkg"),
                &r("dos.pkg"),
            ],
        );

        apuntar(&recibos, "org.undaload.prueba", "1.2", 0);
        let antes = Antes::en(&b.join("uno.pkg"), &recibos);
        assert_eq!(antes.0.len(), 1);
        assert_eq!(antes.instalado_en(&recibos), Instalado::No);
        // Otro paquete, instalado a la vez por otro Instalador.
        apuntar(&recibos, "com.otro.programa", "9", 5);
        assert_eq!(antes.instalado_en(&recibos), Instalado::No);
        apuntar(&recibos, "org.undaload.prueba", "7.0", 5);
        assert_eq!(antes.instalado_en(&recibos), Instalado::NoSeSabe);
        // La misma versión otra vez: cambia la hora.
        apuntar(&recibos, "org.undaload.prueba", "1.2", 6);
        assert_eq!(antes.instalado_en(&recibos), Instalado::Si);

        // Uno que solo ejecuta algo no deja recibo, y con él no se puede asegurar que no.
        let antes = Antes::en(&b.join("guion.pkg"), &recibos);
        assert_eq!(antes.instalado_en(&recibos), Instalado::NoSeSabe);
        let antes = Antes::en(&b.join("dos.pkg"), &recibos);
        assert_eq!(antes.0.len(), 2);
        assert_eq!(antes.instalado_en(&recibos), Instalado::NoSeSabe);
        apuntar(&recibos, "org.undaload.prueba", "1.2", 9);
        assert_eq!(
            antes.instalado_en(&recibos),
            Instalado::EnParte,
            "del guion no se sabe"
        );

        std::fs::write(b.join("falso.pkg"), "no es un paquete").expect("falso");
        let antes = Antes::en(&b.join("falso.pkg"), &recibos);
        assert_eq!(antes.instalado_en(&recibos), Instalado::NoSeSabe);
        let _ = std::fs::remove_dir_all(b);
    }

    #[test]
    fn una_ficha_no_puede_senalar_otro_archivo() {
        let con = |id: &str| {
            parte(&format!(
                "<pkg-info version='1>2' identifier=\"{id}\" a=\"b\"/>"
            ))
        };
        assert_eq!(con("org.x").expect("vale").version, "1>2");
        for malo in ["", "../../etc/x", ".oculto", "a/b", "a&quot;"] {
            assert!(con(malo).is_none(), "{malo:?}");
        }
        assert!(parte("<pkg-info identifier=\"x\"").is_none());
    }

    #[test]
    fn se_entienden_los_recibos_de_este_mac() {
        let alguno = std::fs::read_dir(RECIBOS)
            .into_iter()
            .flatten()
            .flatten()
            .find_map(|e| Some(e.file_name().to_str()?.strip_suffix(".plist")?.to_owned()));
        if let Some(id) = alguno {
            assert!(recibo(Path::new(RECIBOS), &id).is_some(), "{id}");
        }
    }

    #[test]
    fn una_sola_parte_no_es_el_paquete_entero() {
        let b =
            std::env::temp_dir().join(format!("undaload-recibos-partes-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&b);
        std::fs::create_dir_all(b.join("raiz")).expect("raíz");
        std::fs::create_dir_all(b.join("recibos")).expect("recibos");
        std::fs::write(b.join("raiz/hola.txt"), "hola").expect("archivo");
        let r = |n: &str| b.join(n).display().to_string();
        let recibos = b.join("recibos");
        for (id, version, archivo) in [
            ("org.undaload.app", "1.2", "app.pkg"),
            ("org.undaload.ayuda", "4", "ayuda.pkg"),
        ] {
            orden(
                "/usr/bin/pkgbuild",
                &[
                    "--root",
                    &r("raiz"),
                    "--identifier",
                    id,
                    "--version",
                    version,
                    "--install-location",
                    "/tmp/undaload-nunca",
                    &r(archivo),
                ],
            );
        }
        orden(
            "/usr/bin/pkgbuild",
            &[
                "--nopayload",
                "--identifier",
                "org.undaload.guion",
                "--version",
                "3",
                &r("guion.pkg"),
            ],
        );
        let (app, ayuda, guion) = (r("app.pkg"), r("ayuda.pkg"), r("guion.pkg"));
        orden(
            "/usr/bin/productbuild",
            &["--package", &app, "--package", &ayuda, &r("dos.pkg")],
        );
        orden(
            "/usr/bin/productbuild",
            &["--package", &app, "--package", &guion, &r("con-guion.pkg")],
        );

        let dos = Antes::en(&b.join("dos.pkg"), &recibos);
        let con_guion = Antes::en(&b.join("con-guion.pkg"), &recibos);
        apuntar(&recibos, "org.undaload.app", "1.2", 1);
        assert_eq!(
            dos.instalado_en(&recibos),
            Instalado::EnParte,
            "falta la ayuda"
        );
        assert_eq!(
            con_guion.instalado_en(&recibos),
            Instalado::EnParte,
            "del guion no se sabe"
        );
        // Si un guion deja el suyo, también cuenta.
        apuntar(&recibos, "org.undaload.guion", "3", 2);
        assert_eq!(con_guion.instalado_en(&recibos), Instalado::Si);
        apuntar(&recibos, "org.undaload.ayuda", "4", 2);
        assert_eq!(dos.instalado_en(&recibos), Instalado::Si);
        let _ = std::fs::remove_dir_all(b);
    }
}
