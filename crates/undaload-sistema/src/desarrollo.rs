//! Lo que una compilación de desarrollo no puede hacerle al Mac de nadie.
//!
//! Pruebas, visor y `cargo run` corren en el Mac de una persona. Se decide aquí, al compilar, y no
//! con variables que pone cargo: un ejecutable de pruebas también se lanza a mano. La app publicada
//! se compila sin `debug_assertions` y nunca entra.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

/// `true` si `clave` vale `0`: quien prueba pide a propósito lo de verdad.
fn de_verdad(clave: &str) -> bool {
    std::env::var_os(clave).is_some_and(|v| v == "0")
}

/// Escuchar solo en este Mac. Cada compilación es un ejecutable nuevo y el cortafuegos de macOS
/// preguntaría por cada una. `UNDALOAD_SOLO_LOCAL=0` lo quita.
#[must_use]
pub fn solo_en_este_mac() -> bool {
    solo_en_este_mac_si(cfg!(debug_assertions))
}

/// Lo mismo para quien sabe si es una prueba: las del banco se compilan optimizadas, como la app.
#[must_use]
pub fn solo_en_este_mac_si(prueba: bool) -> bool {
    prueba && !de_verdad("UNDALOAD_SOLO_LOCAL")
}

static SERVIDORES_DE_AQUI: AtomicBool = AtomicBool::new(false);

/// Desde ahora se puede bajar de un servidor de este Mac, que la app rechaza. Lo piden los recorridos de
/// `undaload-ui`, que hacen de Internet con uno propio. En la app publicada no hace nada.
pub fn admitir_servidores_de_aqui() {
    SERVIDORES_DE_AQUI.store(cfg!(debug_assertions), Ordering::Relaxed);
}

/// ¿Lo ha pedido una prueba?
#[must_use]
pub fn admite_servidores_de_aqui() -> bool {
    cfg!(debug_assertions) && SERVIDORES_DE_AQUI.load(Ordering::Relaxed)
}

/// A una prueba le falta algo de este Mac y no se hace. En la puerta (`UNDALOAD_SIN_SALTOS`) es un fallo: en verde
/// parecería que se ha comprobado.
///
/// # Panics
/// En la puerta, siempre.
#[track_caller]
pub fn se_salta(por: &str) {
    assert!(
        std::env::var_os("UNDALOAD_SIN_SALTOS").is_none(),
        "la puerta no se salta ninguna prueba: {por}"
    );
    eprintln!("no se prueba: {por}");
}

static VISTA_RAPIDA: AtomicBool = AtomicBool::new(false);

/// Desde ahora se le puede pedir a macOS que prepare la vista previa de un documento. Lo dice solo la app, al arrancar:
/// si `qlmanage` se cae, el aviso le sale a la persona, y ninguna prueba, optimizada o no, puede lanzarlo.
pub fn admitir_vista_rapida() {
    VISTA_RAPIDA.store(true, Ordering::Relaxed);
}

/// ¿Es la app?
#[must_use]
pub fn con_vista_rapida() -> bool {
    VISTA_RAPIDA.load(Ordering::Relaxed)
}

/// Dónde va lo que se tira, si no es a la Papelera de la persona: una carpeta temporal de este
/// proceso. `UNDALOAD_PAPELERA_PROPIA=0` usa la de macOS.
#[must_use]
pub fn papelera_propia() -> Option<PathBuf> {
    static CARPETA: OnceLock<PathBuf> = OnceLock::new();
    if !cfg!(debug_assertions) || de_verdad("UNDALOAD_PAPELERA_PROPIA") {
        return None;
    }
    let carpeta = CARPETA.get_or_init(|| {
        let temporales = std::env::temp_dir();
        barrer(&temporales);
        temporales.join(format!("{PAPELERA}{}", std::process::id()))
    });
    Some(carpeta.clone())
}

const PAPELERA: &str = "undaload-papelera-";
/// Ninguna tanda de pruebas dura tanto.
const VIEJA: Duration = Duration::from_secs(6 * 3600);

/// Quita las papeleras de otras veces: un proceso al que matan no recoge la suya.
fn barrer(temporales: &Path) {
    for entrada in std::fs::read_dir(temporales)
        .into_iter()
        .flatten()
        .flatten()
    {
        let suya = entrada.file_name().to_string_lossy().starts_with(PAPELERA);
        let edad = entrada.metadata().and_then(|m| m.modified()).ok();
        if suya
            && edad
                .and_then(|t| t.elapsed().ok())
                .is_some_and(|e| e > VIEJA)
        {
            let _ = std::fs::remove_dir_all(entrada.path());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn al_desarrollar_no_se_sale_de_lo_propio() {
        assert!(solo_en_este_mac());
        assert!(!con_vista_rapida());
        let papelera = papelera_propia().expect("propia");
        assert!(papelera.starts_with(std::env::temp_dir()));
        assert_eq!(papelera_propia(), Some(papelera), "siempre la misma");
    }

    #[test]
    fn se_barren_las_papeleras_viejas_y_nada_mas() {
        let base = std::env::temp_dir().join(format!("undaload-barrer-{}", std::process::id()));
        let crear = |nombre: &str, horas: u64| {
            let ruta = base.join(nombre);
            std::fs::create_dir_all(&ruta).expect("carpeta");
            let cuando = std::time::SystemTime::now() - Duration::from_secs(horas * 3600);
            let abierta = std::fs::File::open(&ruta).expect("abrir");
            abierta.set_modified(cuando).expect("fecha");
            ruta
        };
        let vieja = crear("undaload-papelera-1", 9);
        let nueva = crear("undaload-papelera-2", 1);
        let ajena = crear("otra-cosa", 9);
        barrer(&base);
        assert_eq!(
            [&vieja, &nueva, &ajena].map(|r| r.exists()),
            [false, true, true]
        );
        std::fs::remove_dir_all(&base).expect("limpiar");
    }
}
