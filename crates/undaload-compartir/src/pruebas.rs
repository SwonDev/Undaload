//! Una carpeta de usar y tirar para las pruebas.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

pub(crate) struct Taller(PathBuf);

impl Taller {
    pub fn nuevo(para: &str) -> Self {
        static CUANTOS: AtomicU32 = AtomicU32::new(0);
        let n = CUANTOS.fetch_add(1, Ordering::Relaxed);
        let ruta = std::env::temp_dir().join(format!(
            "undaload-compartir-{para}-{}-{n}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&ruta);
        std::fs::create_dir_all(&ruta).expect("carpeta de pruebas");
        Self(std::fs::canonicalize(ruta).expect("carpeta de pruebas"))
    }

    pub fn ruta(&self, dentro: impl AsRef<Path>) -> PathBuf {
        if dentro.as_ref().as_os_str().is_empty() {
            return self.0.clone();
        }
        self.0.join(dentro)
    }

    pub fn poner(&self, dentro: &str, datos: &[u8]) {
        let ruta = self.ruta(dentro);
        std::fs::create_dir_all(ruta.parent().expect("padre")).expect("carpeta");
        std::fs::write(ruta, datos).expect("archivo");
    }
}

impl Drop for Taller {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
