//! Cada ejecutable de pruebas tiene su carpeta temporal, y al acabar no queda nada suyo: ni archivos ni discos montados,
//! también si falla o si lo matan.
//!
//! Antes de `main` se crea una carpeta dentro de la temporal y `TMPDIR` pasa a ser esa: lo que pida
//! [`std::env::temp_dir`], y los programas que lance, cae dentro. Lo recoge otro proceso (`recoge.sh`), que espera a que
//! este se muera: así da igual cómo. Con `UNDALOAD_CONSERVAR=1` no se hace nada de esto, para mirar qué ha dejado una.

use std::hash::{BuildHasher as _, Hasher as _, RandomState};
use std::io::Result;
use std::os::unix::fs::{DirBuilderExt as _, MetadataExt as _};
use std::os::unix::process::CommandExt as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::OnceLock;

/// Detrás van el número del proceso, por el que se sabe si aún la usa alguien, y uno al azar: aunque el del proceso se
/// repita, la carpeta es otra.
const NOMBRE: &str = "undaload-p";
pub(crate) const RECOGE: &str = include_str!("recoge.sh");

/// La entrada del que recoge. Se cierra sola al morir este proceso, y no antes.
static ESPERA: OnceLock<std::io::PipeWriter> = OnceLock::new();

/// macOS llama a esto antes de `main`, cuando aún no hay más hilos.
#[used]
#[unsafe(link_section = "__DATA,__mod_init_func")]
static AL_EMPEZAR: extern "C" fn() = al_empezar;

extern "C" fn al_empezar() {
    if std::env::var_os("UNDALOAD_CONSERVAR").is_some_and(|v| v == "1") {
        return;
    }
    // Encerrada sin poder escribir ahí, la prueba sigue con la temporal de siempre.
    let _ = con_carpeta_propia();
}

/// Cómo se llama la de este proceso.
fn mia() -> &'static str {
    static MIA: OnceLock<String> = OnceLock::new();
    MIA.get_or_init(|| {
        let al_azar = RandomState::new().build_hasher().finish();
        format!("{NOMBRE}{}-{al_azar:016x}", std::process::id())
    })
}

fn con_carpeta_propia() -> Result<()> {
    let temporal = std::env::temp_dir();
    // La lanza otra prueba, y lo suyo se recoge con lo de esa.
    let nombre = temporal.file_name().unwrap_or_default();
    if nombre.to_string_lossy().starts_with(NOMBRE) {
        return Ok(());
    }
    let en = temporal.canonicalize()?;
    let suya = en.join(mia());
    // Antes que la carpeta: si no se puede avisar a quien recoge, no se deja nada que recoger.
    let (lee, escribe) = std::io::pipe()?;
    crear(&suya)?;
    let cual = match suya.symlink_metadata() {
        Ok(cual) => cual,
        Err(error) => {
            let _ = std::fs::remove_dir(&suya);
            return Err(error);
        }
    };
    // Suelto, para que no cuente entre los procesos de la prueba ni retenga su salida.
    let guion = format!("exec 3<&0\n(\nexec <&3 3<&-\n{RECOGE}\n) >/dev/null 2>&1 &");
    let puesto = Command::new("/bin/sh")
        .args(["-c", &guion])
        .env("EN", &en)
        .env("SUYA", mia())
        .env("CUAL", format!("{}:{}", cual.dev(), cual.ino()))
        .stdin(lee)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        // Cortar la tanda con el teclado no lo corta a él.
        .process_group(0)
        .status();
    if !puesto.is_ok_and(|p| p.success()) {
        return std::fs::remove_dir(&suya);
    }
    let _ = ESPERA.set(escribe);
    let suya = if temporal.is_absolute() {
        temporal.join(mia())
    } else {
        suya
    };
    // SAFETY: aún no ha empezado `main` y no hay otro hilo que lea las variables.
    unsafe { std::env::set_var("TMPDIR", suya) };
    Ok(())
}

/// Solo para esta persona, y nueva: si ya hay algo con ese nombre no es de este proceso, y falla.
fn crear(carpeta: &Path) -> Result<()> {
    std::fs::DirBuilder::new().mode(0o700).create(carpeta)
}

/// Una carpeta de esta prueba con la ruta corta, para los enchufes: en macOS no pasa de 104 letras. Se recoge como la otra.
///
/// # Panics
/// Si no se puede crear.
#[must_use]
pub fn carpeta_corta() -> PathBuf {
    static CORTA: OnceLock<PathBuf> = OnceLock::new();
    let corta = CORTA.get_or_init(|| {
        let corta = Path::new("/private/tmp").join(mia());
        crear(&corta).expect("carpeta corta");
        corta
    });
    corta.clone()
}
