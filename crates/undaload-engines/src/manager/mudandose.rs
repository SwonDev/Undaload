//! Mientras se lleva algo de un sitio a otro, falta de los dos o está en los dos: quien lo esté usando tiene que saber
//! que no se ha ido.

use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

use super::EngineManager;
use crate::rqbit::RqbitEngine;

/// Mientras vive, se está llevando algo.
pub(super) struct Mudandose<'a>(&'a AtomicUsize);

impl Drop for Mudandose<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::AcqRel);
    }
}

impl EngineManager {
    /// La app está llevando algo de un sitio a otro. Cuando deja de estarlo, la base ya dice dónde está.
    #[must_use]
    pub fn se_esta_mudando_algo(&self) -> bool {
        self.inner.mudandose.load(Ordering::Acquire) > 0
    }

    pub(super) fn empieza_una_mudanza(&self) -> Mudandose<'_> {
        self.inner.mudandose.fetch_add(1, Ordering::AcqRel);
        Mudandose(&self.inner.mudandose)
    }

    /// Lo de una descarga ha cambiado de sitio: las colas y lo que se comparte van detrás. Si no se puede apuntar, lo
    /// movido está bien movido igual.
    pub(super) fn que_lo_sigan(&self, de: Option<PathBuf>, a: Option<PathBuf>) {
        if let Some((de, a)) = de.zip(a)
            && let Err(e) = self.inner.store.seguir_a(&de, &a)
        {
            undaload_sistema::diario::anotar("biblioteca", e);
        }
    }
}

/// Lo que es solo de un torrent: su carpeta o, si no la tiene, su único archivo.
pub(super) fn lo_suyo(motor: &RqbitEngine, infohash: &str) -> Option<PathBuf> {
    motor
        .carpeta_propia_de(infohash)
        .or_else(|| motor.ruta(infohash).filter(|r| r.is_file()))
}
