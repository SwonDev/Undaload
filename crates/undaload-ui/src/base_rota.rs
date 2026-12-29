//! Para probar qué pasa cuando no se puede guardar: los datos de la app en una carpeta aparte, con una base que
//! rechaza lo que se le diga.

use std::path::PathBuf;

use crate::runtime::Entorno;

pub(crate) struct EnDisco(PathBuf);

impl Drop for EnDisco {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

impl EnDisco {
    pub(crate) fn nuevo(para: &str) -> Self {
        let base = std::env::temp_dir().join(format!("undaload-{para}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).expect("carpeta");
        Self(base.canonicalize().expect("está"))
    }

    pub(crate) fn entorno(&self) -> Entorno {
        Entorno::en(&self.0.join("datos"), &self.0.join("bajadas"))
            .expect("entorno")
            .sin_internet()
    }

    /// Desde ahora falla `que`: por ejemplo, `"UPDATE ON downloads"`.
    pub(crate) fn sin_dejar(&self, que: &str) {
        self.pedir(&format!(
            "CREATE TRIGGER sin_dejar BEFORE {que} BEGIN SELECT RAISE(ABORT, 'no'); END"
        ));
    }

    /// Lo contrario de [`Self::sin_dejar`].
    pub(crate) fn dejar(&self) {
        self.pedir("DROP TRIGGER sin_dejar");
    }

    fn pedir(&self, orden: &str) {
        let salida = std::process::Command::new("/usr/bin/sqlite3")
            .args(["-cmd", ".timeout 5000"])
            .arg(self.0.join("datos/undaload.db"))
            .arg(orden)
            .output()
            .expect("sqlite3");
        assert!(salida.status.success(), "{salida:?}");
    }
}
