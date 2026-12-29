//! Lo que se ha visto, leído o terminado, y cuándo. Va por episodio y no por archivo: vale para la copia que
//! llegue después, y sigue aunque se quite la descarga.

use std::collections::HashMap;
use std::path::PathBuf;

use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};

use super::{De, Store, salidas};
use crate::Result;

/// Lo que se dijo de algo, o lo que pasó al acabarlo.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Visto {
    /// Está visto. `false` es que la persona dijo que no, aunque por el orden lo parezca.
    pub visto: bool,
    /// Cuándo, en segundos Unix. Cero si no se sabe, o si se quitó de la lista de lo visto.
    pub cuando: i64,
    /// Título visible.
    pub titulo: String,
    /// Dónde estaba.
    pub ruta: PathBuf,
    /// La descarga de la que es, si sigue en la lista.
    pub descarga: Option<String>,
    /// Es para adultos: no se enseña fuera de su sitio.
    pub adulto: bool,
}

pub(super) fn crear(destino: &Connection) -> Result<()> {
    destino.execute_batch(
        "CREATE TABLE IF NOT EXISTS vistos (
            clave TEXT PRIMARY KEY,
            visto INTEGER NOT NULL,
            cuando INTEGER NOT NULL,
            titulo TEXT NOT NULL,
            ruta TEXT NOT NULL,
            infohash TEXT,
            adulto INTEGER NOT NULL
        );",
    )?;
    Ok(())
}

impl Store {
    /// Todo lo que consta, por su clave.
    ///
    /// # Errors
    /// Si no se puede leer la base.
    pub fn vistos(&self) -> Result<HashMap<String, Visto>> {
        let db = self.db();
        let mut consulta =
            db.prepare("SELECT clave, visto, cuando, titulo, ruta, infohash, adulto FROM vistos")?;
        let filas = consulta.query_map([], |f| {
            let visto = Visto {
                visto: f.get(1)?,
                cuando: f.get(2)?,
                titulo: f.get(3)?,
                ruta: PathBuf::from(f.get::<_, String>(4)?),
                descarga: f.get(5)?,
                adulto: f.get(6)?,
            };
            Ok((f.get(0)?, visto))
        })?;
        Ok(filas.collect::<rusqlite::Result<_>>()?)
    }

    /// Apunta unos cuantos; los que van sin nada se olvidan.
    ///
    /// # Errors
    /// Si no se puede escribir; entonces no cambia ninguno.
    pub fn guardar_vistos(&self, cuales: &[(String, Option<Visto>)]) -> Result<()> {
        let mut db = self.db();
        let cambios = db.transaction()?;
        for (clave, visto) in cuales {
            salidas::olvidada(&cambios, De::Vistos, clave.as_bytes())?;
            if visto.is_some() {
                salidas::limpia(&cambios, De::Vistos, clave.as_bytes())?;
            }
            match visto {
                Some(v) => cambios.execute(
                    "INSERT OR REPLACE INTO vistos (clave, visto, cuando, titulo, ruta, infohash, adulto)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                    params![
                        clave,
                        v.visto,
                        v.cuando,
                        v.titulo,
                        v.ruta.to_string_lossy(),
                        v.descarga,
                        v.adulto
                    ],
                )?,
                None => cambios.execute("DELETE FROM vistos WHERE clave = ?1", params![clave])?,
            };
        }
        cambios.commit()?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lo_visto_se_apunta_se_cambia_y_se_olvida() {
        let s = Store::en_memoria().expect("base");
        let uno = Visto {
            visto: true,
            cuando: 1_766_000_000,
            titulo: "Silo · T1 · E3".into(),
            ruta: "/v/Silo S01E03.mkv".into(),
            descarga: Some("aa".into()),
            adulto: false,
        };
        let con = |v: Option<Visto>| [("serie:silo#1.3".to_owned(), v)];
        s.guardar_vistos(&con(Some(uno.clone()))).expect("guarda");
        assert_eq!(s.vistos().expect("lee")["serie:silo#1.3"], uno);
        let no = Visto {
            visto: false,
            ..uno
        };
        s.guardar_vistos(&con(Some(no.clone()))).expect("cambia");
        assert_eq!(s.vistos().expect("lee")["serie:silo#1.3"], no);
        s.guardar_vistos(&con(None)).expect("olvida");
        assert!(s.vistos().expect("lee").is_empty());
    }
}
