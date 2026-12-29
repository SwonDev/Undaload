//! Lo que se ha visto en los paquetes con un programa. Se guarda para no volver a montar cada imagen al abrir la app.

use std::collections::HashMap;

use rusqlite::{Connection, params};

use super::Store;
use crate::Result;
use crate::programa::Mirado;

pub(super) fn crear(destino: &Connection) -> Result<()> {
    destino.execute_batch(
        "CREATE TABLE IF NOT EXISTS programas_mirados (
            infohash TEXT PRIMARY KEY,
            marca TEXT NOT NULL,
            datos TEXT NOT NULL,
            icono BLOB
        );",
    )?;
    Ok(())
}

impl Store {
    /// Lo visto en cada descarga, con la marca que tenía entonces. Nada si se miró y no había ningún programa.
    ///
    /// # Errors
    /// Si no se puede leer la base.
    pub fn programas_mirados(&self) -> Result<HashMap<String, (String, Option<Mirado>)>> {
        let db = self.db();
        let mut consulta =
            db.prepare("SELECT infohash, marca, datos, icono FROM programas_mirados")?;
        let filas = consulta.query_map([], |f| {
            Ok((
                f.get::<_, String>(0)?,
                f.get::<_, String>(1)?,
                f.get::<_, String>(2)?,
                f.get::<_, Option<Vec<u8>>>(3)?,
            ))
        })?;
        let mut hay = HashMap::new();
        for fila in filas {
            let (id, marca, datos, icono) = fila?;
            // Lo que escribió otra versión y ya no se entiende se vuelve a mirar.
            let Ok(visto) = serde_json::from_str::<Option<Mirado>>(&datos) else {
                continue;
            };
            let visto = visto.map(|m| Mirado { icono, ..m });
            hay.insert(id, (marca, visto));
        }
        Ok(hay)
    }

    /// Apunta lo visto en una descarga.
    ///
    /// # Errors
    /// Si no se puede escribir.
    pub fn guardar_mirado(
        &self,
        infohash: &str,
        marca: &str,
        visto: Option<&Mirado>,
    ) -> Result<()> {
        self.db().execute(
            "INSERT OR REPLACE INTO programas_mirados (infohash, marca, datos, icono)
             SELECT ?1, ?2, ?3, ?4 WHERE EXISTS (SELECT 1 FROM downloads WHERE infohash = ?1)",
            params![
                infohash,
                marca,
                serde_json::to_string(&visto)?,
                visto.and_then(|m| m.icono.as_deref())
            ],
        )?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::programa::{App, Trae};
    use crate::store::Descarga;
    use crate::{EngineKind, EstadoDescarga};

    #[test]
    fn lo_visto_se_recuerda_hasta_que_se_quita_la_descarga() {
        let s = Store::en_memoria().expect("base");
        let visto = Mirado {
            paquete: "Faro.dmg".into(),
            suelta: false,
            trae: Trae::App(Box::new(App {
                nombre: "Faro".into(),
                version: Some("2.1".into()),
                ..App::default()
            })),
            cosas: Vec::new(),
            mas: 0,
            icono: Some(vec![1, 2, 3]),
        };
        // De una que ya se ha quitado no queda nada.
        s.guardar_mirado("aa", "m", Some(&visto)).expect("nada");
        assert!(s.programas_mirados().expect("lee").is_empty());
        for id in ["aa", "bb"] {
            s.alta(&Descarga {
                infohash: id.into(),
                nombre: id.into(),
                motor: EngineKind::Rqbit,
                estado: EstadoDescarga::Completada,
                progreso: 100.0,
                tamano: None,
                ruta: None,
            })
            .expect("alta");
        }
        s.guardar_mirado("aa", "m1", Some(&visto)).expect("guarda");
        s.guardar_mirado("bb", "m2", None).expect("guarda");
        let hay = s.programas_mirados().expect("lee");
        assert_eq!(hay["aa"], ("m1".into(), Some(visto)));
        assert_eq!(hay["bb"], ("m2".into(), None));
        s.quitar("aa").expect("quita");
        assert_eq!(s.programas_mirados().expect("lee").len(), 1);
    }
}
