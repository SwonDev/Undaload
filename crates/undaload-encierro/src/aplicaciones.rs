//! Ninguna prueba escribe en las carpetas de Aplicaciones de verdad, ni en la del Mac ni en la de la persona.
//!
//! Un ejemplar «de muestra» del instalador apuntaba a `/Applications`, y cada pasada dejaba allí carpetas vacías sin que
//! fallara nada. Aquí se miran las tres maneras de que aparezca algo en una carpeta: crear otra dentro, mover algo a ella y
//! poner un enlace. Quien lo intenta no puede, se dice qué prueba ha sido y el ejecutable acaba en error. También con
//! `--ignored`: probar algo de verdad se hace en una carpeta temporal.

use std::ffi::{CStr, OsStr, c_char, c_int, c_void};
use std::os::unix::ffi::OsStrExt as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicUsize;
use std::sync::{Mutex, OnceLock, PoisonError};

use crate::{de_verdad, escribir, la_de_macos, quien};

static INTENTOS: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// Las de verdad. La de la persona sale de su cuenta y no de `HOME`, que una prueba puede haber cambiado por la suya.
fn las_de_verdad() -> &'static [PathBuf] {
    static CUALES: OnceLock<Vec<PathBuf>> = OnceLock::new();
    CUALES.get_or_init(|| {
        let mut todas = vec![PathBuf::from("/Applications")];
        // SAFETY: macOS da una ficha suya, que vale hasta la siguiente vez que se pida: se copia lo que hace falta.
        unsafe {
            let ficha = libc::getpwuid(libc::getuid());
            if !ficha.is_null() && !(*ficha).pw_dir.is_null() {
                let casa = OsStr::from_bytes(CStr::from_ptr((*ficha).pw_dir).to_bytes());
                todas.push(Path::new(casa).join("Applications"));
            }
        }
        todas
    })
}

/// ¿Se deja poner algo en `ruta`? Si no, queda apuntado.
///
/// # Safety
/// `ruta` es nula o acaba en cero.
unsafe fn deja(ruta: *const c_char) -> bool {
    if ruta.is_null() {
        return true;
    }
    // SAFETY: lo promete quien llama.
    let ruta = Path::new(OsStr::from_bytes(
        unsafe { CStr::from_ptr(ruta) }.to_bytes(),
    ));
    if !las_de_verdad()
        .iter()
        .any(|a| ruta.starts_with(a) && ruta != a)
    {
        return true;
    }
    let dicho = format!("{} intenta poner {}", quien(), ruta.display());
    let mut intentos = INTENTOS.lock().unwrap_or_else(PoisonError::into_inner);
    if intentos.is_empty() {
        // SAFETY: `al_acabar` no recibe nada y dura lo que el programa.
        unsafe { libc::atexit(al_acabar) };
    }
    intentos.push(dicho.clone());
    drop(intentos);
    escribir(&format!(
        "\nNinguna prueba escribe en las Aplicaciones de verdad: {dicho}\n"
    ));
    false
}

extern "C" fn al_acabar() {
    let intentos = INTENTOS.lock().unwrap_or_else(PoisonError::into_inner);
    let lista: String = intentos.iter().map(|i| format!("  - {i}\n")).collect();
    escribir(&format!(
        "\nHAN INTENTADO ESCRIBIR EN APLICACIONES, y no han podido. Tienen que usar una carpeta temporal:\n{lista}"
    ));
    // SAFETY: acaba el proceso. Aunque todas las pruebas hayan pasado, no está bien.
    unsafe { libc::_exit(101) };
}

fn no() -> c_int {
    // SAFETY: `__error` da el sitio de `errno` de este hilo.
    unsafe { *libc::__error() = libc::EPERM };
    -1
}

/// # Safety
/// Como la de macOS.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mkdir(ruta: *const c_char, modo: libc::mode_t) -> c_int {
    type Forma = unsafe extern "C" fn(*const c_char, libc::mode_t) -> c_int;
    let la_suya = la_de_macos!(c"mkdir", Forma);
    // SAFETY: lo que ha dado quien llama, que promete lo mismo que a macOS.
    unsafe {
        if deja(ruta) {
            la_suya(ruta, modo)
        } else {
            no()
        }
    }
}

/// # Safety
/// Como la de macOS.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rename(de: *const c_char, a: *const c_char) -> c_int {
    type Forma = unsafe extern "C" fn(*const c_char, *const c_char) -> c_int;
    let la_suya = la_de_macos!(c"rename", Forma);
    // SAFETY: lo que ha dado quien llama, que promete lo mismo que a macOS.
    unsafe { if deja(a) { la_suya(de, a) } else { no() } }
}

/// # Safety
/// Como la de macOS.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn symlink(que: *const c_char, donde: *const c_char) -> c_int {
    type Forma = unsafe extern "C" fn(*const c_char, *const c_char) -> c_int;
    let la_suya = la_de_macos!(c"symlink", Forma);
    // SAFETY: lo que ha dado quien llama, que promete lo mismo que a macOS.
    unsafe {
        if deja(donde) {
            la_suya(que, donde)
        } else {
            no()
        }
    }
}
