//! Lo que se recuerda de cada obra, y no de cada descarga: por dónde se iba, cómo se veía, si es para
//! adultos y qué programas ha puesto la app en Aplicaciones. Sobrevive a quitar la descarga, porque el
//! episodio siguiente llega en otra y un programa sigue instalado.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use rusqlite::{Connection, OptionalExtension as _, Row, params};
use serde::{Deserialize, Serialize};

use super::{De, Store, salidas};
use crate::Result;

/// Lo último que se vio de una obra.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Mirada {
    /// Con qué se reconoce la obra, venga en la descarga que venga.
    pub obra: String,
    /// La descarga en la que se vio; nada si ya se quitó.
    pub descarga: Option<String>,
    /// Número del archivo dentro de ella.
    pub indice: usize,
    /// Ruta del archivo, como la da su motor: con ella se sabe qué episodio era.
    pub ruta: String,
    /// Título visible.
    pub titulo: String,
    /// Segundo por el que iba.
    pub segundo: f64,
    /// Cuánto dura; las posiciones de versiones anteriores no lo guardaban.
    pub duracion: Option<f64>,
    /// Solo suena.
    pub de_audio: bool,
    /// Es para adultos: no se enseña fuera de su sitio.
    pub adulta: bool,
    /// Cuándo se vio, en segundos Unix.
    pub cuando: i64,
    /// La persona la quitó de «Continuar viendo»; vuelve si la ve otra vez.
    pub oculta: bool,
}

/// Un programa que la app puso en Aplicaciones.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Instalada {
    /// Dónde está.
    pub ruta: PathBuf,
    /// Identificador que declara la app.
    pub identificador: String,
    /// Nombre visible.
    pub nombre: String,
    /// Versión que se instaló.
    pub version: Option<String>,
    /// Equipo de quien la firma; nada si no la firma nadie identificado.
    pub equipo: Option<String>,
    /// La descarga de la que salió.
    pub descarga: Option<String>,
}

/// Por dónde se dejó algo que se lee o se mira: una página, un capítulo, una imagen.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Marca {
    /// Por cuál va, desde cero.
    pub parte: u32,
    /// Cuántas hay; cero si no se sabe.
    pub de: u32,
    /// El sitio exacto, escrito como lo entienda su visor.
    pub donde: String,
}

impl Marca {
    /// De 0 a 1, lo que se lleva.
    #[must_use]
    pub fn avance(&self) -> f32 {
        if self.de == 0 {
            return 0.0;
        }
        ((self.parte + 1) as f32 / self.de as f32).min(1.0)
    }
}

pub(super) fn crear(destino: &Connection) -> Result<()> {
    destino.execute_batch(
        "CREATE TABLE IF NOT EXISTS miradas (
            obra TEXT PRIMARY KEY,
            infohash TEXT,
            indice INTEGER NOT NULL,
            ruta TEXT NOT NULL,
            titulo TEXT NOT NULL,
            segundo REAL NOT NULL,
            duracion REAL,
            de_audio INTEGER NOT NULL,
            adulta INTEGER NOT NULL,
            cuando INTEGER NOT NULL,
            oculta INTEGER NOT NULL DEFAULT 0
        );
        CREATE TABLE IF NOT EXISTS como_se_ve (
            obra TEXT PRIMARY KEY,
            ajustes TEXT NOT NULL
        );
        CREATE TABLE IF NOT EXISTS de_adultos (clave TEXT PRIMARY KEY, deducida INTEGER);
        CREATE TABLE IF NOT EXISTS instaladas (
            ruta TEXT PRIMARY KEY,
            identificador TEXT NOT NULL,
            nombre TEXT NOT NULL,
            version TEXT,
            equipo TEXT,
            infohash TEXT
        );
        CREATE TABLE IF NOT EXISTS lecturas (
            clave TEXT PRIMARY KEY,
            parte INTEGER NOT NULL,
            de INTEGER NOT NULL,
            donde TEXT NOT NULL,
            cuando INTEGER NOT NULL
        );
        CREATE TABLE IF NOT EXISTS apuntes (
            clave TEXT PRIMARY KEY,
            datos TEXT NOT NULL,
            cuando INTEGER NOT NULL
        );",
    )?;
    super::anadir_columna(destino, "de_adultos", "deducida")?;
    Ok(())
}

/// La descarga se quita: lo que se recuerda de su obra se queda, sin apuntar a ella.
pub(super) fn soltar(cambios: &Connection, infohash: &str) -> rusqlite::Result<()> {
    for tabla in ["miradas", "instaladas", "vistos"] {
        cambios.execute(
            &format!("UPDATE {tabla} SET infohash = NULL WHERE infohash = ?1"),
            params![infohash],
        )?;
    }
    // Sus archivos siguen siendo lo que eran, aunque ya no se sepa de qué descarga salieron.
    super::reservadas::al_quitar(cambios, infohash)?;
    for tabla in ["de_adultos", "privadas"] {
        cambios.execute(
            &format!("DELETE FROM {tabla} WHERE clave = ?1"),
            params![infohash],
        )?;
    }
    cambios.execute(
        "DELETE FROM de_adultos WHERE clave = ?1 || ?2",
        params![super::claves::DE_CIVITAI, infohash],
    )?;
    Ok(())
}

const COLUMNAS: &str =
    "obra, infohash, indice, ruta, titulo, segundo, duracion, de_audio, adulta, cuando, oculta";

fn leer_mirada(f: &Row<'_>) -> rusqlite::Result<Mirada> {
    Ok(Mirada {
        obra: f.get(0)?,
        descarga: f.get(1)?,
        indice: usize::try_from(f.get::<_, i64>(2)?).unwrap_or_default(),
        ruta: f.get(3)?,
        titulo: f.get(4)?,
        segundo: f.get(5)?,
        duracion: f.get(6)?,
        de_audio: f.get(7)?,
        adulta: f.get(8)?,
        cuando: f.get(9)?,
        oculta: f.get(10)?,
    })
}

/// Lo último que se vio de una obra.
pub(super) fn mirada(db: &Connection, obra: &str) -> Result<Option<Mirada>> {
    Ok(db
        .prepare_cached(&format!("SELECT {COLUMNAS} FROM miradas WHERE obra = ?1"))?
        .query_row(params![obra], leer_mirada)
        .optional()?)
}

/// Lo apunta, si no es más antiguo que lo que hay.
pub(super) fn poner_mirada(db: &Connection, m: &Mirada) -> Result<()> {
    db.execute(
        &format!(
            "INSERT INTO miradas ({COLUMNAS})
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
             ON CONFLICT(obra) DO UPDATE SET
                infohash = excluded.infohash, indice = excluded.indice, ruta = excluded.ruta,
                titulo = excluded.titulo, segundo = excluded.segundo,
                duracion = excluded.duracion, de_audio = excluded.de_audio,
                adulta = excluded.adulta, cuando = excluded.cuando, oculta = excluded.oculta
             WHERE excluded.cuando >= miradas.cuando"
        ),
        params![
            m.obra,
            m.descarga,
            m.indice as i64,
            m.ruta,
            m.titulo,
            m.segundo,
            m.duracion,
            m.de_audio,
            m.adulta,
            m.cuando,
            m.oculta
        ],
    )?;
    Ok(())
}

impl Store {
    /// Por dónde se dejó cada cosa que se lee, por la clave de su archivo.
    ///
    /// # Errors
    /// Si no se puede leer la base.
    pub fn lecturas(&self) -> Result<HashMap<String, Marca>> {
        let db = self.db();
        let mut consulta = db.prepare("SELECT clave, parte, de, donde FROM lecturas")?;
        let filas = consulta.query_map([], |f| {
            let marca = Marca {
                parte: f.get(1)?,
                de: f.get(2)?,
                donde: f.get(3)?,
            };
            Ok((f.get(0)?, marca))
        })?;
        Ok(filas.collect::<rusqlite::Result<_>>()?)
    }

    /// Apunta por dónde se deja algo.
    ///
    /// # Errors
    /// Si no se puede escribir en la base.
    pub fn guardar_lectura(&self, clave: &str, marca: &Marca, cuando: i64) -> Result<()> {
        let db = self.db();
        db.execute(
            "INSERT OR REPLACE INTO lecturas (clave, parte, de, donde, cuando)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![clave, marca.parte, marca.de, marca.donde, cuando],
        )?;
        salidas::limpia(&db, De::Lecturas, clave.as_bytes())
    }

    /// Las señales, los subrayados y las notas de algo que se lee, como los escribió su visor.
    ///
    /// # Errors
    /// Si no se puede leer la base.
    pub fn apuntes(&self, clave: &str) -> Result<Option<String>> {
        Ok(self
            .db()
            .query_row(
                "SELECT datos FROM apuntes WHERE clave = ?1",
                params![clave],
                |f| f.get(0),
            )
            .optional()?)
    }

    /// Los de todos los libros que dicen de cuál son, los últimos primero: por si uno se abre ahora en otra edición.
    ///
    /// # Errors
    /// Si no se puede leer la base.
    pub fn apuntes_de_libros(&self) -> Result<Vec<(String, String)>> {
        /// Con más, lo que se busque será otro libro.
        const MIRADOS: u32 = 2_000;
        let db = self.db();
        let mut consulta = db.prepare(
            "SELECT clave, datos FROM apuntes WHERE instr(datos, '\"obra\":{') > 0
             ORDER BY cuando DESC, rowid DESC LIMIT ?1",
        )?;
        let filas = consulta.query_map(params![MIRADOS], |f| Ok((f.get(0)?, f.get(1)?)))?;
        Ok(filas.collect::<rusqlite::Result<_>>()?)
    }

    /// Los de todo lo que se ha leído, lo último primero: para verlos juntos.
    ///
    /// # Errors
    /// Si no se puede leer la base.
    pub fn todos_los_apuntes(&self) -> Result<Vec<(String, String)>> {
        /// Nadie anota tantos libros.
        const TOPE: u32 = 10_000;
        let db = self.db();
        let mut consulta = db.prepare(
            "SELECT clave, datos FROM apuntes ORDER BY cuando DESC, rowid DESC LIMIT ?1",
        )?;
        let filas = consulta.query_map(params![TOPE], |f| Ok((f.get(0)?, f.get(1)?)))?;
        Ok(filas.collect::<rusqlite::Result<_>>()?)
    }

    /// Guarda las señales, los subrayados y las notas de algo; sin nada, lo olvida.
    ///
    /// # Errors
    /// Si no se puede escribir en la base.
    pub fn guardar_apuntes(&self, clave: &str, datos: Option<&str>, cuando: i64) -> Result<()> {
        let db = self.db();
        let Some(datos) = datos else {
            db.execute("DELETE FROM apuntes WHERE clave = ?1", params![clave])?;
            return salidas::olvidada(&db, De::Apuntes, clave.as_bytes());
        };
        let habia: bool = db.query_row(
            "SELECT EXISTS (SELECT 1 FROM apuntes WHERE clave = ?1)",
            params![clave],
            |f| f.get(0),
        )?;
        db.execute(
            "INSERT OR REPLACE INTO apuntes (clave, datos, cuando) VALUES (?1, ?2, ?3)",
            params![clave, datos, cuando],
        )?;
        // Las que ya hubiera siguen dentro: si de ellas no se sabía, sigue sin saberse.
        if !habia {
            salidas::limpia(&db, De::Apuntes, clave.as_bytes())?;
        }
        Ok(())
    }

    /// Todo lo que se ha visto, lo último primero.
    ///
    /// # Errors
    /// Si no se puede leer la base.
    pub fn miradas(&self) -> Result<Vec<Mirada>> {
        let db = self.db();
        let mut consulta = db.prepare(&format!(
            "SELECT {COLUMNAS} FROM miradas ORDER BY cuando DESC, rowid DESC"
        ))?;
        let filas = consulta.query_map([], leer_mirada)?;
        Ok(filas.collect::<rusqlite::Result<_>>()?)
    }

    /// Apunta lo último que se ha visto de cada obra. Uno más antiguo que llegue tarde no pisa al último.
    ///
    /// # Errors
    /// Si no se puede escribir; entonces no se apunta ninguna.
    pub fn guardar_miradas(&self, miradas: &[Mirada]) -> Result<()> {
        let mut db = self.db();
        let cambios = db.transaction()?;
        for m in miradas {
            let antes = mirada(&cambios, &m.obra)?;
            poner_mirada(&cambios, m)?;
            // Ocultarla o cambiarle el nombre también la escribe, y no es haberla visto otra vez.
            if antes.is_none_or(|a| m.cuando > a.cuando) {
                salidas::limpia(&cambios, De::Miradas, m.obra.as_bytes())?;
            }
        }
        cambios.commit()?;
        Ok(())
    }

    /// Olvida hasta dónde se vio una obra. Cómo se veía se queda.
    ///
    /// # Errors
    /// Si no se puede escribir.
    pub fn quitar_mirada(&self, obra: &str) -> Result<()> {
        let db = self.db();
        db.execute("DELETE FROM miradas WHERE obra = ?1", params![obra])?;
        salidas::olvidada(&db, De::Miradas, obra.as_bytes())
    }

    /// Olvida que se vieron estas obras y cómo se veían.
    ///
    /// # Errors
    /// Si no se puede escribir.
    pub fn olvidar_miradas(&self, obras: &[String]) -> Result<()> {
        let mut db = self.db();
        let cambios = db.transaction()?;
        for obra in obras {
            for tabla in ["miradas", "como_se_ve"] {
                cambios.execute(
                    &format!("DELETE FROM {tabla} WHERE obra = ?1"),
                    params![obra],
                )?;
            }
            salidas::olvidada(&cambios, De::Miradas, obra.as_bytes())?;
        }
        cambios.commit()?;
        Ok(())
    }

    /// Cómo se veía cada obra, como lo escribió la interfaz.
    ///
    /// # Errors
    /// Si no se puede leer la base.
    pub fn como_se_ven(&self) -> Result<HashMap<String, String>> {
        let db = self.db();
        let mut consulta = db.prepare("SELECT obra, ajustes FROM como_se_ve")?;
        let filas = consulta.query_map([], |f| Ok((f.get(0)?, f.get(1)?)))?;
        Ok(filas.collect::<rusqlite::Result<_>>()?)
    }

    /// Recuerda cómo se ve una obra.
    ///
    /// # Errors
    /// Si no se puede escribir.
    pub fn guardar_como_se_ve(&self, obra: &str, ajustes: &str) -> Result<()> {
        self.db().execute(
            "INSERT OR REPLACE INTO como_se_ve (obra, ajustes) VALUES (?1, ?2)",
            params![obra, ajustes],
        )?;
        Ok(())
    }

    /// Apunta que algo es para adultos: una descarga o, hasta que el motor la acepte, lo que se le pidió.
    ///
    /// # Errors
    /// Si no se puede escribir.
    pub fn marcar_adulta(&self, clave: &str) -> Result<()> {
        self.db().execute(
            "INSERT INTO de_adultos (clave) VALUES (?1)
             ON CONFLICT (clave) DO UPDATE SET deducida = NULL",
            params![clave],
        )?;
        Ok(())
    }

    /// Lo mismo cuando no consta: su búsqueda daba sobre todo cosas de adultos.
    ///
    /// # Errors
    /// Si no se puede escribir.
    pub fn deducir_adulta(&self, clave: &str) -> Result<()> {
        self.db().execute(
            "INSERT OR IGNORE INTO de_adultos (clave, deducida) VALUES (?1, 1)",
            params![clave],
        )?;
        Ok(())
    }

    /// Lo que se sabe que es para adultos.
    ///
    /// # Errors
    /// Si no se puede leer la base.
    pub fn adultas(&self) -> Result<HashSet<String>> {
        let db = self.db();
        let mut consulta = db.prepare("SELECT clave FROM de_adultos")?;
        let filas = consulta.query_map([], |f| f.get(0))?;
        Ok(filas.collect::<rusqlite::Result<_>>()?)
    }

    /// Los programas que ha instalado la app y no consta que se hayan quitado.
    ///
    /// # Errors
    /// Si no se puede leer la base.
    pub fn instaladas(&self) -> Result<Vec<Instalada>> {
        let db = self.db();
        let mut consulta = db.prepare(
            "SELECT ruta, identificador, nombre, version, equipo, infohash
             FROM instaladas ORDER BY nombre COLLATE NOCASE",
        )?;
        let filas = consulta.query_map([], |f| {
            Ok(Instalada {
                ruta: PathBuf::from(f.get::<_, String>(0)?),
                identificador: f.get(1)?,
                nombre: f.get(2)?,
                version: f.get(3)?,
                equipo: f.get(4)?,
                descarga: f.get(5)?,
            })
        })?;
        Ok(filas.collect::<rusqlite::Result<_>>()?)
    }

    /// Apunta un programa recién instalado.
    ///
    /// # Errors
    /// Si no se puede escribir.
    pub fn apuntar_instalada(&self, app: &Instalada) -> Result<()> {
        self.db().execute(
            "INSERT OR REPLACE INTO instaladas
                (ruta, identificador, nombre, version, equipo, infohash)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                app.ruta.to_string_lossy(),
                app.identificador,
                app.nombre,
                app.version,
                app.equipo,
                app.descarga
            ],
        )?;
        Ok(())
    }

    /// Ese programa ya no está.
    ///
    /// # Errors
    /// Si no se puede escribir.
    pub fn olvidar_instalada(&self, ruta: &Path) -> Result<()> {
        self.db().execute(
            "DELETE FROM instaladas WHERE ruta = ?1",
            params![ruta.to_string_lossy()],
        )?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mirada(obra: &str, cuando: i64, segundo: f64) -> Mirada {
        Mirada {
            obra: obra.to_owned(),
            descarga: Some("aa".to_owned()),
            ruta: "Silo.S01E01.mkv".to_owned(),
            titulo: "Silo · T1 · E1".to_owned(),
            segundo,
            duracion: Some(3_000.0),
            cuando,
            ..Mirada::default()
        }
    }

    #[test]
    fn lo_visto_sobrevive_a_quitar_la_descarga_y_a_reabrir() {
        let ruta = std::env::temp_dir().join(format!("undaload-miradas-{}.db", std::process::id()));
        let _ = std::fs::remove_file(&ruta);
        let store = Store::abrir(&ruta).expect("store");
        store
            .guardar_miradas(&[
                mirada("serie:silo", 20, 900.0),
                mirada("cine:dune", 10, 60.0),
            ])
            .expect("guardar");
        // Uno anterior que llega tarde no pisa al último.
        store
            .guardar_miradas(&[mirada("serie:silo", 5, 1.0)])
            .expect("guardar");
        store.marcar_adulta("aa").expect("marcar");
        store.guardar_como_se_ve("serie:silo", "{}").expect("cómo");
        store.quitar("aa").expect("quitar");
        drop(store);

        let store = Store::abrir(&ruta).expect("reabrir");
        let quedan = store.miradas().expect("leer");
        assert_eq!(
            quedan
                .iter()
                .map(|m| (m.obra.as_str(), m.segundo, m.descarga.is_some()))
                .collect::<Vec<_>>(),
            [("serie:silo", 900.0, false), ("cine:dune", 60.0, false)]
        );
        assert!(store.adultas().expect("leer").is_empty());
        assert_eq!(store.como_se_ven().expect("leer").len(), 1);
        store
            .olvidar_miradas(&["serie:silo".to_owned()])
            .expect("olvidar");
        assert_eq!(store.miradas().expect("leer").len(), 1);
        drop(store);
        let _ = std::fs::remove_file(&ruta);
    }

    #[test]
    fn un_programa_sigue_constando_aunque_se_quite_su_descarga() {
        let store = Store::en_memoria().expect("store");
        let app = Instalada {
            ruta: "/Applications/VLC.app".into(),
            identificador: "org.videolan.vlc".to_owned(),
            nombre: "VLC".to_owned(),
            version: Some("3.0".to_owned()),
            equipo: Some("75GAHG3SZQ".to_owned()),
            descarga: Some("d1".to_owned()),
        };
        store.apuntar_instalada(&app).expect("apuntar");
        store.quitar("d1").expect("quitar");
        assert_eq!(
            store.instaladas().expect("leer"),
            [Instalada {
                descarga: None,
                ..app.clone()
            }]
        );
        store.olvidar_instalada(&app.ruta).expect("olvidar");
        assert!(store.instaladas().expect("leer").is_empty());
    }
}
