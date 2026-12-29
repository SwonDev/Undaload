//! El programa aparte que carga la libmpv (`undaload-reproductor`). La app no puede cargar bibliotecas de fuera: ni para ver un
//! vídeo, ni para que macOS las revise antes.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

/// Cómo se llama, al lado de la app.
const NOMBRE: &str = "undaload-reproductor";
/// Cómo se llama la app.
const LA_APP: &str = "undaload";

static LO_HACE_ESTE: AtomicBool = AtomicBool::new(false);

/// Este mismo programa sabe hacer de reproductor. Es para las pruebas y el visor, que se lanzan a sí mismos; la app no lo dice nunca.
pub fn lo_hace_este() {
    LO_HACE_ESTE.store(true, Ordering::Release);
}

/// Dónde está. Nada si falta: entonces no hay quien cargue la libmpv, y la app no la carga en su lugar.
#[must_use]
pub fn programa() -> Option<PathBuf> {
    let este = std::env::current_exe().ok()?;
    if LO_HACE_ESTE.load(Ordering::Acquire) {
        return Some(este);
    }
    let suyo = este.with_file_name(NOMBRE);
    suyo.is_file().then_some(suyo)
}

/// ¿Lo ha lanzado la app que tiene al lado? A nadie más le hace falta.
#[must_use]
pub fn lo_lanza_la_app() -> bool {
    let este = std::env::current_exe().and_then(|e| e.canonicalize());
    let quien = undaload_sistema::ajeno::quien_me_lanza()
        .and_then(|p| i32::try_from(p).ok())
        .and_then(undaload_sistema::tuneles::ruta_de)
        .and_then(|ruta| Path::new(&ruta).canonicalize().ok());
    este.is_ok_and(|este| quien.is_some_and(|quien| es_la_de_al_lado(&este, &quien)))
}

fn es_la_de_al_lado(este: &Path, quien: &Path) -> bool {
    quien == este.with_file_name(LA_APP)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn solo_vale_la_app_de_su_misma_carpeta() {
        let este = Path::new("/Applications/Undaload.app/Contents/MacOS/undaload-reproductor");
        let vale = |quien: &str| es_la_de_al_lado(este, Path::new(quien));
        assert!(vale("/Applications/Undaload.app/Contents/MacOS/undaload"));
        assert!(!vale("/private/tmp/undaload"));
        assert!(!vale(
            "/Applications/Undaload.app/Contents/MacOS/undaload-navegador"
        ));
        assert!(!vale("/bin/zsh"));
    }

    #[test]
    fn a_una_prueba_no_la_lanza_la_app_y_sin_el_auxiliar_no_hay_programa() {
        assert!(!lo_lanza_la_app());
        assert_eq!(programa(), None);
    }
}
