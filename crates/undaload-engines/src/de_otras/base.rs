//! Las bases de otra app: se abre una copia, para no estorbar a quien la tenga abierta ni perder lo que aún no ha pasado
//! a su archivo principal.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

use rusqlite::{Connection, OpenFlags};

use crate::Result;

/// Una base de más no es de una persona.
const MAX_BASE: u64 = 4 << 30;

/// Una copia abierta, que se borra al soltarla.
pub(super) struct Copia {
    // Antes que su carpeta: se sueltan en este orden.
    pub(super) db: Connection,
    _carpeta: Carpeta,
}

/// Lleva lo de la persona: no se queda por ahí, tampoco si algo falla a medias.
struct Carpeta(PathBuf);

impl Drop for Carpeta {
    fn drop(&mut self) {
        if let Err(e) = std::fs::remove_dir_all(&self.0) {
            undaload_sistema::diario::anotar("de otras", e);
        }
    }
}

impl Copia {
    pub(super) fn de(ruta: &Path) -> Result<Self> {
        static VAN: AtomicU32 = AtomicU32::new(0);
        if ruta.metadata()?.len() > MAX_BASE {
            return Err(t!("es demasiado grande").into());
        }
        let carpeta = std::env::temp_dir().join(format!(
            "undaload-de-otras-{}-{}",
            std::process::id(),
            VAN.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir(&carpeta)?;
        let carpeta = Carpeta(carpeta);
        let base = carpeta.0.join("base");
        std::fs::copy(ruta, &base)?;
        for cola in ["-wal", "-shm"] {
            let junto = |r: &Path| {
                let mut n = r.as_os_str().to_owned();
                n.push(cola);
                PathBuf::from(n)
            };
            let de = junto(ruta);
            if de.is_file() {
                std::fs::copy(de, junto(&base))?;
            }
        }
        // Para escribir, que es como se recoge lo que quedó en su `-wal`. Es la copia.
        let db = Connection::open_with_flags(&base, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
        db.pragma_update(None, "trusted_schema", false)?;
        db.pragma_update(None, "query_only", true)?;
        Ok(Self {
            db,
            _carpeta: carpeta,
        })
    }

    /// Las columnas de una tabla: cambian de una versión a otra.
    pub(super) fn columnas(&self, tabla: &str) -> Result<HashSet<String>> {
        let mut consulta = self.db.prepare("SELECT name FROM pragma_table_info(?1)")?;
        let filas = consulta.query_map([tabla], |f| f.get(0))?;
        Ok(filas.collect::<rusqlite::Result<_>>()?)
    }
}
