//! De qué programa de fuera es cada descarga que se dio de alta por la API: Sonarr, Radarr… Quién es va en una suma de
//! la que no se saca su clave, y nadie ve lo de otro.

use std::collections::{BTreeMap, HashMap};

use rusqlite::{Connection, params};

use super::Store;
use crate::Result;

/// Lo que consta de una descarga para el programa que la pidió.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Pedida {
    /// La añadió él. Si no, ya estaba, y solo se le deja saber que la pidió.
    pub suya: bool,
    /// La categoría que le puso; vacía, ninguna.
    pub categoria: String,
    /// La carpeta que pidió; vacía, la general.
    pub ruta: String,
}

/// Todo lo que consta de un programa.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DePrograma {
    /// Por infohash, en minúsculas.
    pub pedidas: HashMap<String, Pedida>,
    /// Sus categorías y la carpeta de cada una.
    pub categorias: BTreeMap<String, String>,
}

pub(super) fn crear(destino: &Connection) -> Result<()> {
    destino.execute_batch(
        "CREATE TABLE IF NOT EXISTS programas_pedidas (
            infohash TEXT NOT NULL,
            de TEXT NOT NULL,
            suya INTEGER NOT NULL,
            categoria TEXT NOT NULL,
            ruta TEXT NOT NULL,
            PRIMARY KEY (infohash, de)
        );
        CREATE TABLE IF NOT EXISTS programas_categorias (
            de TEXT NOT NULL,
            nombre TEXT NOT NULL,
            ruta TEXT NOT NULL,
            PRIMARY KEY (de, nombre)
        );",
    )?;
    Ok(())
}

impl Store {
    /// Lo que consta del programa `de`.
    ///
    /// # Errors
    /// Si no se puede leer la base.
    pub fn de_programa(&self, de: &str) -> Result<DePrograma> {
        let db = self.db();
        let pedidas = db
            .prepare("SELECT infohash, suya, categoria, ruta FROM programas_pedidas WHERE de = ?1")?
            .query_map(params![de], |f| {
                let pedida = Pedida {
                    suya: f.get(1)?,
                    categoria: f.get(2)?,
                    ruta: f.get(3)?,
                };
                Ok((f.get(0)?, pedida))
            })?
            .collect::<rusqlite::Result<_>>()?;
        let categorias = db
            .prepare("SELECT nombre, ruta FROM programas_categorias WHERE de = ?1")?
            .query_map(params![de], |f| Ok((f.get(0)?, f.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        Ok(DePrograma {
            pedidas,
            categorias,
        })
    }

    /// Apunta lo que ha pedido el programa `de`. Si ya es de otro no pasa a ser suya, y lo que ya era suyo lo sigue
    /// siendo.
    ///
    /// # Errors
    /// Si no se puede escribir.
    pub fn apuntar_de_programa(&self, de: &str, infohash: &str, pedida: &Pedida) -> Result<()> {
        self.db().execute(
            "INSERT INTO programas_pedidas (infohash, de, suya, categoria, ruta)
             VALUES (?1, ?2, ?3 AND NOT EXISTS (
                SELECT 1 FROM programas_pedidas WHERE infohash = ?1 AND de <> ?2 AND suya), ?4, ?5)
             ON CONFLICT (infohash, de) DO UPDATE SET
                suya = excluded.suya, categoria = excluded.categoria, ruta = excluded.ruta
             WHERE NOT suya",
            params![
                infohash.to_ascii_lowercase(),
                de,
                pedida.suya,
                pedida.categoria,
                pedida.ruta
            ],
        )?;
        Ok(())
    }

    /// Cambia la categoría de lo que ha pedido, y la carpeta si se da.
    ///
    /// # Errors
    /// Si no se puede escribir.
    pub fn categoria_de_programa(
        &self,
        de: &str,
        infohash: &str,
        categoria: &str,
        ruta: Option<&str>,
    ) -> Result<()> {
        self.db().execute(
            "UPDATE programas_pedidas SET categoria = ?3, ruta = COALESCE(?4, ruta)
             WHERE infohash = ?1 AND de = ?2",
            params![infohash.to_ascii_lowercase(), de, categoria, ruta],
        )?;
        Ok(())
    }

    /// Apunta una categoría suya y su carpeta.
    ///
    /// # Errors
    /// Si no se puede escribir.
    pub fn crear_categoria_de_programa(&self, de: &str, nombre: &str, ruta: &str) -> Result<()> {
        self.db().execute(
            "INSERT OR REPLACE INTO programas_categorias (de, nombre, ruta) VALUES (?1, ?2, ?3)",
            params![de, nombre, ruta],
        )?;
        Ok(())
    }

    /// El programa `de` ya no quiere saber de ella.
    ///
    /// # Errors
    /// Si no se puede escribir.
    pub fn soltar_de_programa(&self, de: &str, infohash: &str) -> Result<()> {
        self.db().execute(
            "DELETE FROM programas_pedidas WHERE infohash = ?1 AND de = ?2",
            params![infohash.to_ascii_lowercase(), de],
        )?;
        Ok(())
    }

    /// Deja de ser de ningún programa: la ha quitado la persona, o la ha pedido ella.
    ///
    /// # Errors
    /// Si no se puede escribir.
    pub fn no_es_de_programas(&self, infohash: &str) -> Result<()> {
        self.db().execute(
            "DELETE FROM programas_pedidas WHERE infohash = ?1",
            params![infohash.to_ascii_lowercase()],
        )?;
        Ok(())
    }

    /// Olvida a todos los programas. Al cambiar la clave, nadie puede volver a ser quien era.
    ///
    /// # Errors
    /// Si no se puede escribir.
    pub fn olvidar_programas(&self) -> Result<()> {
        self.db()
            .execute_batch("DELETE FROM programas_pedidas; DELETE FROM programas_categorias;")?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const UNA: &str = "0123456789abcdef0123456789abcdef01234567";

    fn pedida(suya: bool, categoria: &str) -> Pedida {
        Pedida {
            suya,
            categoria: categoria.to_owned(),
            ruta: String::new(),
        }
    }

    #[test]
    fn lo_de_un_programa_sigue_al_reabrir_y_no_lo_ve_otro() {
        let carpeta =
            std::env::temp_dir().join(format!("undaload-programas-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&carpeta);
        std::fs::create_dir_all(&carpeta).expect("carpeta");
        let ruta = carpeta.join("undaload.db");
        {
            let s = Store::abrir(&ruta).expect("base");
            s.apuntar_de_programa("sonarr", &UNA.to_uppercase(), &pedida(true, "series"))
                .expect("apunta");
            s.crear_categoria_de_programa("sonarr", "series", "/d/series")
                .expect("categoría");
        }
        let s = Store::abrir(&ruta).expect("reabre");
        let suyo = s.de_programa("sonarr").expect("lee");
        assert_eq!(suyo.pedidas[UNA], pedida(true, "series"));
        assert_eq!(suyo.categorias["series"], "/d/series");
        assert_eq!(s.de_programa("radarr").expect("lee"), DePrograma::default());
        std::fs::remove_dir_all(carpeta).expect("limpia");
    }

    #[test]
    fn solo_es_de_quien_la_anadio_primero() {
        let s = Store::en_memoria().expect("base");
        let es_suya = |de: &str| s.de_programa(de).expect("lee").pedidas[UNA].suya;
        s.apuntar_de_programa("sonarr", UNA, &pedida(true, ""))
            .expect("suya");
        s.apuntar_de_programa("radarr", UNA, &pedida(true, ""))
            .expect("repetida");
        assert!(es_suya("sonarr") && !es_suya("radarr"));
        // Pedirla otra vez no le quita lo que ya era suyo.
        s.apuntar_de_programa("sonarr", UNA, &pedida(false, ""))
            .expect("otra vez");
        assert!(es_suya("sonarr"));
        s.soltar_de_programa("sonarr", UNA).expect("suelta");
        assert!(s.de_programa("sonarr").expect("lee").pedidas.is_empty());
        assert!(!es_suya("radarr"), "no la hereda");
    }

    /// Da igual desde dónde se quite: todo acaba aquí.
    #[test]
    fn al_quitar_la_descarga_deja_de_ser_de_nadie() {
        let s = Store::en_memoria().expect("base");
        for de in ["sonarr", "radarr"] {
            s.apuntar_de_programa(de, UNA, &pedida(true, ""))
                .expect("apunta");
        }
        s.quitar(UNA).expect("quita");
        for de in ["sonarr", "radarr"] {
            assert!(s.de_programa(de).expect("lee").pedidas.is_empty());
        }
    }

    #[test]
    fn al_cambiar_la_clave_no_queda_nada_de_nadie() {
        let s = Store::en_memoria().expect("base");
        s.apuntar_de_programa("sonarr", UNA, &pedida(true, ""))
            .expect("apunta");
        s.crear_categoria_de_programa("sonarr", "series", "/d")
            .expect("categoría");
        s.olvidar_programas().expect("olvida");
        assert_eq!(s.de_programa("sonarr").expect("lee"), DePrograma::default());
    }
}
