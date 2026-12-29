//! Los datos de este Mac pueden ser de otra copia de Undaload, que los señala. Se mira esa señal antes de abrir nada: dos
//! copias distintas sobre los mismos datos se los estropearían.

use std::fs::File;
use std::io::{self, Read as _};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde::Deserialize;

use crate::mac;
use crate::origen::APLICACION;

/// Dentro de la carpeta de datos.
const SENAL: &str = "copia.json";
/// Una señal es una línea.
const TOPE: u64 = 16 * 1024;

#[derive(Deserialize)]
struct Senal {
    app: PathBuf,
}

/// La copia de la que son los datos.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Otra {
    /// Dónde está, si sigue ahí.
    app: Option<PathBuf>,
}

impl Otra {
    /// De quién son los datos de `carpeta`. Nada si no los ha señalado nadie. Una señal que no se entiende también cuenta:
    /// ante la duda, no se tocan.
    #[must_use]
    pub fn de(carpeta: &Path) -> Option<Self> {
        let senal = carpeta.join(SENAL);
        if let Err(e) = senal.symlink_metadata()
            && matches!(
                e.kind(),
                io::ErrorKind::NotFound
                    | io::ErrorKind::NotADirectory
                    | io::ErrorKind::PermissionDenied
            )
        {
            // No hay señal. Y si lo que no se puede leer es la carpeta entera, no es que sea de otra: tampoco se va a abrir
            // nada, y quien la necesita ya dice por qué.
            return None;
        }
        let Ok(archivo) = File::open(senal) else {
            return Some(Self { app: None });
        };
        let mut dicho = Vec::new();
        let leido = archivo.take(TOPE).read_to_end(&mut dicho);
        let senal: Option<Senal> = leido.ok().and_then(|_| serde_json::from_slice(&dicho).ok());
        // La ruta sale de un archivo: solo vale si lleva a otra copia de esta app.
        let es_undaload =
            |app: &PathBuf| app.is_absolute() && mac::es_otra_copia_de(app, APLICACION);
        Some(Self {
            app: senal.map(|s| s.app).filter(es_undaload),
        })
    }

    /// Dónde está, si sigue ahí.
    #[must_use]
    pub fn app(&self) -> Option<&Path> {
        self.app.as_deref()
    }

    /// La abre. Si ya lo estaba, ella misma se trae delante.
    ///
    /// # Errors
    /// Si ya no está o macOS no la abre.
    pub fn abrir(&self) -> io::Result<()> {
        let app = self.app().ok_or(io::ErrorKind::NotFound)?;
        // Las dos se llaman igual para macOS: sin `-n` traería esta.
        let salida = Command::new("/usr/bin/open")
            .arg("-n")
            .arg(app)
            .current_dir("/")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()?;
        if salida.success() {
            Ok(())
        } else {
            Err(io::Error::other("macOS no la ha abierto"))
        }
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use crate::pruebas::temporal;

    fn app(donde: &Path, id: &str, marca: &str) -> PathBuf {
        let dentro = donde.join("Contents");
        std::fs::create_dir_all(&dentro).expect("la app");
        let plist = format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<plist version=\"1.0\"><dict>\n\
             <key>CFBundleIdentifier</key><string>{id}</string>\n\
             <key>CFBundleExecutable</key><string>undaload</string>\n\
             <key>CFBundleName</key><string>Undaload</string>\n\
             <key>CFBundleShortVersionString</key><string>0.1.0</string>{marca}\n</dict></plist>\n"
        );
        std::fs::write(dentro.join("Info.plist"), plist).expect("su ficha");
        donde.to_owned()
    }

    #[test]
    fn sin_senal_los_datos_son_de_esta() {
        let datos = temporal("ajena-sin");
        assert_eq!(Otra::de(&datos), None);
        assert_eq!(Otra::de(&datos.join("no-existe")), None);
        // Unos permisos estropeados no son una señal: a quien le pase no se le habla de otra copia.
        let permisos = |modo| {
            let modo = std::os::unix::fs::PermissionsExt::from_mode(modo);
            std::fs::set_permissions(&datos, modo).expect("permisos");
        };
        permisos(0o000);
        let sin_permiso = Otra::de(&datos);
        permisos(0o700);
        assert_eq!(sin_permiso, None);
        // Una que está y no se deja leer sí lo es.
        let senal = datos.join(SENAL);
        std::fs::write(&senal, "{}").expect("señal");
        let cerrada = std::os::unix::fs::PermissionsExt::from_mode(0o000);
        std::fs::set_permissions(&senal, cerrada).expect("permisos");
        assert_eq!(Otra::de(&datos), Some(Otra { app: None }));
        let _ = std::fs::remove_dir_all(datos);
    }

    #[test]
    fn con_senal_son_de_otra_y_solo_se_abre_si_es_undaload() {
        let datos = temporal("ajena-con");
        let marca = "\n<key>UndaloadCopia</key><string>otra</string>";
        let buena = app(&datos.join("Undaload.app"), APLICACION, marca);
        let igual = app(&datos.join("Igual.app"), APLICACION, "");
        let distinta = app(&datos.join("Distinta.app"), "org.ejemplo.app", marca);
        let senalar = |que: &str| std::fs::write(datos.join(SENAL), que).expect("señal");
        let con = |app: &Path| {
            senalar(&serde_json::json!({ "copia": "otra", "app": app }).to_string());
            Otra::de(&datos).expect("señalados").app
        };
        assert_eq!(con(&buena), Some(buena.clone()));
        for no in [&igual, &distinta, &datos.join("Ya no está.app")] {
            assert_eq!(con(no), None, "{}", no.display());
        }
        assert_eq!(con(Path::new("Undaload.app")), None);
        for rota in ["", "{", "{\"copia\":\"otra\"}", "[]"] {
            senalar(rota);
            assert_eq!(Otra::de(&datos), Some(Otra { app: None }), "«{rota}»");
        }
        let _ = std::fs::remove_dir_all(datos);
    }
}
