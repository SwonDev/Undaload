//! Lo que se recuerda de la Biblioteca. El índice de archivos se puede volver a hacer mirando el disco; los
//! favoritos, las colecciones y lo que se ha cambiado, no: por eso un archivo que alguien eligió no se
//! olvida aunque desaparezca.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use rusqlite::{Connection, OptionalExtension as _, Row, params};

use super::Store;
use super::lo_suyo::{self, Aparecido};
use crate::Result;
use crate::biblioteca::Visto;
use crate::biblioteca::diario::{Apunte, Estado, Paso};

/// Un archivo de la Biblioteca, o una carpeta que cuenta como uno.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Elemento {
    /// No cambia aunque se renombre, se mueva o se quite la descarga de la que salió.
    pub id: i64,
    pub ruta: PathBuf,
    /// Está dentro de una de las carpetas que se miran.
    pub en_carpeta: bool,
    /// La descarga de la que es, si sigue en la lista.
    pub descarga: Option<String>,
    /// Es una carpeta que se trata entera: una app, un juego.
    pub paquete: bool,
    pub tamano: u64,
    /// Segundos Unix.
    pub modificado: i64,
    pub anadido: i64,
    pub inodo: u64,
    /// iCloud lo tiene y aquí solo está su ficha: leerlo lo bajaría.
    pub en_nube: bool,
    /// Lo bajó Undaload alguna vez.
    pub bajado: bool,
    /// Etiquetas del Finder.
    pub etiquetas: Vec<String>,
    /// Si es para adultos, dicho por la persona o por la búsqueda de la que salió. Sin nada, se deduce.
    pub adulto: Option<bool>,
    /// Lo es por parecerse a otros o por lo que daba su búsqueda, sin que conste.
    pub adulto_deducido: bool,
    /// Se pidió con la búsqueda privada, o no se sabe si se pidió así: no sale de la app.
    pub privado: bool,
    /// Qué obra es, leído de su nombre; lo escribe y lo entiende la interfaz.
    pub lectura: Option<String>,
    /// Qué dijo el análisis la última vez que se supo: 1, limpio; 2, sin garantías; 0, no consta.
    pub acceso: u8,
    /// Su SHA-256, si se ha calculado y no ha cambiado desde entonces.
    pub huella: Option<String>,
    pub favorito: bool,
    /// No está donde estaba, y su disco sí.
    pub falta: bool,
    /// Está en la Papelera: el apunte con el que vuelve; cero si no.
    pub tirado: i64,
    /// Su disco no deja cambiarlo.
    pub solo_lectura: bool,
}

/// Una carpeta que la persona ha añadido.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Raiz {
    pub ruta: PathBuf,
    /// Hasta qué aviso de macOS se ha mirado; nada si aún no se ha mirado entera.
    pub aviso: Option<u64>,
}

/// Un grupo que ha hecho la persona. No mueve nada en el disco.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Coleccion {
    pub id: i64,
    pub nombre: String,
    /// Los que tiene, en su orden.
    pub elementos: Vec<i64>,
    /// La búsqueda que la llena sola. Entonces no lleva elementos puestos a mano.
    pub regla: Option<String>,
}

/// Qué parte del índice se acaba de mirar: lo que no se haya visto en ella, ya no está.
#[derive(Clone, Debug)]
pub enum Ambito<'a> {
    /// Una carpeta añadida, o una parte suya, con todo lo que cuelga.
    Carpeta(&'a Path),
    /// Solo lo que hay directamente en una carpeta.
    SoloEn(&'a Path),
    /// Una descarga.
    Descarga(&'a str),
}

pub(super) fn crear(destino: &Connection) -> Result<()> {
    destino.execute_batch(
        "CREATE TABLE IF NOT EXISTS elementos (
            id INTEGER PRIMARY KEY,
            ruta TEXT NOT NULL UNIQUE,
            en_carpeta INTEGER NOT NULL DEFAULT 0,
            infohash TEXT,
            paquete INTEGER NOT NULL DEFAULT 0,
            tamano INTEGER NOT NULL,
            modificado INTEGER NOT NULL,
            anadido INTEGER NOT NULL,
            inodo INTEGER NOT NULL,
            en_nube INTEGER NOT NULL DEFAULT 0,
            bajado INTEGER NOT NULL DEFAULT 0,
            etiquetas TEXT NOT NULL DEFAULT '[]',
            lectura TEXT,
            acceso INTEGER NOT NULL DEFAULT 0,
            huella TEXT,
            falta INTEGER NOT NULL DEFAULT 0,
            tirado INTEGER NOT NULL DEFAULT 0,
            solo_lectura INTEGER NOT NULL DEFAULT 0,
            adulto INTEGER
        );
        CREATE INDEX IF NOT EXISTS elementos_inodo ON elementos (inodo);
        CREATE INDEX IF NOT EXISTS elementos_descarga ON elementos (infohash);
        CREATE TABLE IF NOT EXISTS favoritos (
            elemento INTEGER PRIMARY KEY,
            cuando INTEGER NOT NULL
        );
        CREATE TABLE IF NOT EXISTS colecciones (
            id INTEGER PRIMARY KEY,
            nombre TEXT NOT NULL,
            puesto INTEGER NOT NULL
        );
        CREATE TABLE IF NOT EXISTS en_coleccion (
            coleccion INTEGER NOT NULL,
            elemento INTEGER NOT NULL,
            puesto INTEGER NOT NULL,
            PRIMARY KEY (coleccion, elemento)
        );
        CREATE TABLE IF NOT EXISTS carpetas_biblioteca (
            ruta TEXT PRIMARY KEY,
            aviso INTEGER,
            anadida INTEGER NOT NULL
        );
        CREATE TABLE IF NOT EXISTS diario (
            id INTEGER PRIMARY KEY,
            cuando INTEGER NOT NULL,
            titulo TEXT NOT NULL,
            estado TEXT NOT NULL
        );
        CREATE TABLE IF NOT EXISTS diario_pasos (
            apunte INTEGER NOT NULL,
            puesto INTEGER NOT NULL,
            paso TEXT NOT NULL,
            hecho INTEGER NOT NULL,
            PRIMARY KEY (apunte, puesto)
        );",
    )?;
    super::anadir_columna(destino, "colecciones", "regla")?;
    // De qué disco de la red era una carpeta la última vez que se miró.
    super::anadir_columna(destino, "carpetas_biblioteca", "origen")?;
    Ok(())
}

/// La descarga se quita de la lista: sus archivos siguen siendo de la persona. Si ninguna carpeta los
/// cubre y nadie los eligió, no hay por qué seguir enseñándolos.
pub(super) fn soltar(cambios: &Connection, infohash: &str) -> rusqlite::Result<()> {
    cambios.execute(
        "DELETE FROM elementos WHERE infohash = ?1 AND en_carpeta = 0 AND tirado = 0
         AND id NOT IN (SELECT elemento FROM favoritos)
         AND id NOT IN (SELECT elemento FROM en_coleccion)",
        params![infohash],
    )?;
    cambios.execute(
        "UPDATE elementos SET infohash = NULL WHERE infohash = ?1",
        params![infohash],
    )?;
    Ok(())
}

/// Un número que no ha tenido nadie, aunque ya se haya borrado: deshacer algo de hace un rato no puede acabar
/// tocando lo que vino después. Va por la hora, y no por un contador de SQLite: el suyo está en una tabla
/// interna que el rescate de una base dañada no sabe de quién es.
pub(super) fn numero_nuevo(db: &Connection, tabla: &'static str) -> Result<i64> {
    let ahora = numero_de_ahora();
    Ok(db.query_row(
        &format!("SELECT MAX(COALESCE(MAX(id), 0) + 1, ?1) FROM {tabla}"),
        params![ahora],
        |f| f.get(0),
    )?)
}

fn numero_de_ahora() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_micros()).unwrap_or(i64::MAX - 1))
}

/// Lo mismo sin mirar la base, para quien ya sabe cuáles hay: `mayor` es el último de ellos.
#[must_use]
pub fn numero_tras(mayor: i64) -> i64 {
    numero_de_ahora().max(mayor.saturating_add(1))
}

const COLUMNAS: &str =
    "id, ruta, en_carpeta, infohash, paquete, tamano, modificado, anadido, inodo,
     en_nube, bajado, etiquetas, lectura, acceso, huella, falta, tirado,
     solo_lectura, EXISTS (SELECT 1 FROM favoritos WHERE elemento = elementos.id), adulto,
     privado IS NOT NULL, adulto IS 2";

fn leer(f: &Row<'_>) -> rusqlite::Result<Elemento> {
    let etiquetas: String = f.get(11)?;
    Ok(Elemento {
        id: f.get(0)?,
        ruta: PathBuf::from(f.get::<_, String>(1)?),
        en_carpeta: f.get(2)?,
        descarga: f.get(3)?,
        paquete: f.get(4)?,
        tamano: f.get::<_, i64>(5)?.cast_unsigned(),
        modificado: f.get(6)?,
        anadido: f.get(7)?,
        inodo: f.get::<_, i64>(8)?.cast_unsigned(),
        en_nube: f.get(9)?,
        bajado: f.get(10)?,
        etiquetas: serde_json::from_str(&etiquetas).unwrap_or_default(),
        lectura: f.get(12)?,
        acceso: f.get(13)?,
        huella: f.get(14)?,
        falta: f.get(15)?,
        tirado: f.get(16)?,
        solo_lectura: f.get(17)?,
        favorito: f.get(18)?,
        adulto: f.get(19)?,
        privado: f.get(20)?,
        adulto_deducido: f.get(21)?,
    })
}

/// Lo que cuelga de una carpeta, como lo compara SQLite: entre «carpeta/» y «carpeta0», que es el carácter
/// que va detrás de la barra.
pub(super) fn debajo_de(carpeta: &Path) -> (String, String) {
    let base = carpeta.to_string_lossy();
    let base = base.trim_end_matches('/');
    (format!("{base}/"), format!("{base}0"))
}

impl Store {
    /// Todo el índice.
    ///
    /// # Errors
    /// Si no se puede leer la base.
    pub fn elementos(&self) -> Result<Vec<Elemento>> {
        let db = self.db();
        let mut consulta = db.prepare(&format!("SELECT {COLUMNAS} FROM elementos"))?;
        let filas = consulta.query_map([], leer)?;
        let mut todos: Vec<Elemento> = filas.collect::<rusqlite::Result<_>>()?;
        // Uno que ya no está en el disco puede seguir apuntado, por ser favorito o de una colección.
        todos.retain(|e| !crate::veto::archivo_vetado(&e.ruta));
        Ok(todos)
    }

    /// Un archivo del índice.
    ///
    /// # Errors
    /// Si no se puede leer la base.
    pub fn elemento(&self, id: i64) -> Result<Option<Elemento>> {
        let hay = self
            .db()
            .query_row(
                &format!("SELECT {COLUMNAS} FROM elementos WHERE id = ?1"),
                params![id],
                leer,
            )
            .optional()?;
        Ok(hay.filter(|e| !crate::veto::archivo_vetado(&e.ruta)))
    }

    /// Pone el índice como se acaba de ver el disco en un ámbito: entra lo nuevo, cambia lo que ha cambiado
    /// y sale lo que ya no está, salvo que alguien lo eligiera. Lo que solo ha cambiado de nombre o de
    /// carpeta sigue siendo el mismo. Dice si ha cambiado algo.
    ///
    /// # Errors
    /// Si no se puede escribir en la base. Entonces no cambia nada.
    pub fn poner_vistos(&self, ambito: &Ambito<'_>, vistos: &[Visto], ahora: i64) -> Result<bool> {
        self.poner_vistos_salvo(ambito, vistos, &[], ahora)
    }

    /// Lo mismo cuando no se ha podido leer todo: lo que cuelgue de `sin_leer` se queda como estaba.
    ///
    /// # Errors
    /// Los mismos.
    pub fn poner_vistos_salvo(
        &self,
        ambito: &Ambito<'_>,
        vistos: &[Visto],
        sin_leer: &[PathBuf],
        ahora: i64,
    ) -> Result<bool> {
        let mut db = self.db();
        let cambios = db.transaction()?;
        let antes = del_ambito(&cambios, ambito)?;
        let (cambia, aparecidos) = poner_en(&cambios, &antes, ambito, vistos, sin_leer, ahora)?;
        cambios.commit()?;
        drop(db);
        self.avisar_de_aparecidos(aparecidos);
        Ok(cambia)
    }

    /// Pone en el índice unos cuantos de los que hay en un ámbito, sin decir nada de los demás: así una carpeta con
    /// miles se va viendo mientras se lee, y nadie espera a la base.
    ///
    /// # Errors
    /// Si no se puede escribir en la base. Entonces no cambia nada.
    pub(crate) fn sumar_vistos(
        &self,
        ambito: &Ambito<'_>,
        vistos: &[Visto],
        ahora: i64,
    ) -> Result<()> {
        let mut db = self.db();
        let cambios = db.transaction()?;
        let antes = los_de(&cambios, vistos)?;
        let (_, aparecidos) = poner_en(&cambios, &antes, ambito, vistos, &[], ahora)?;
        cambios.commit()?;
        drop(db);
        self.avisar_de_aparecidos(aparecidos);
        Ok(())
    }

    /// ¿Se sabe de algún archivo que cuelgue de esa carpeta, o de ella misma?
    ///
    /// # Errors
    /// Si no se puede leer la base.
    pub(crate) fn hay_debajo(&self, carpeta: &Path) -> Result<bool> {
        let (desde, hasta) = debajo_de(carpeta);
        Ok(self.db().query_row(
            "SELECT EXISTS (SELECT 1 FROM elementos WHERE ruta = ?1 OR (ruta > ?2 AND ruta < ?3))",
            params![carpeta.to_string_lossy(), desde, hasta],
            |f| f.get(0),
        )?)
    }

    /// Guarda qué obra es cada uno.
    ///
    /// # Errors
    /// Si no se puede escribir en la base.
    pub fn guardar_lecturas_de_obra(&self, lecturas: &[(i64, String)]) -> Result<()> {
        let mut db = self.db();
        let cambios = db.transaction()?;
        for (id, lectura) in lecturas {
            cambios.execute(
                "UPDATE elementos SET lectura = ?2 WHERE id = ?1",
                params![id, lectura],
            )?;
        }
        cambios.commit()?;
        Ok(())
    }

    /// Recuerda qué dijo el análisis de lo de una descarga, para cuando deje de estar en la lista.
    ///
    /// # Errors
    /// Si no se puede escribir en la base.
    pub fn guardar_acceso(&self, infohash: &str, acceso: u8) -> Result<()> {
        self.db().execute(
            "UPDATE elementos SET acceso = ?2 WHERE infohash = ?1",
            params![infohash, acceso],
        )?;
        Ok(())
    }

    /// Dice si unos archivos son para adultos; sin nada, se vuelve a deducir de su nombre.
    ///
    /// # Errors
    /// Si no se puede escribir en la base. Entonces no cambia ninguno.
    pub fn guardar_adultos(&self, cuales: &[(i64, Option<bool>)]) -> Result<()> {
        let mut db = self.db();
        let cambios = db.transaction()?;
        for (id, adulto) in cuales {
            cambios.execute(
                "UPDATE elementos SET adulto = ?2 WHERE id = ?1",
                params![id, adulto],
            )?;
        }
        cambios.commit()?;
        Ok(())
    }

    /// Lleva a Adultos unos cuantos que se parecen a otros de allí. Donde ya consta algo, manda lo que consta.
    ///
    /// # Errors
    /// Si no se puede escribir en la base. Entonces no cambia ninguno.
    pub fn deducir_adultos(&self, cuales: &[i64]) -> Result<()> {
        let mut db = self.db();
        let cambios = db.transaction()?;
        for id in cuales {
            cambios.execute(
                "UPDATE elementos SET adulto = 2 WHERE id = ?1 AND adulto IS NULL",
                params![id],
            )?;
        }
        cambios.commit()?;
        Ok(())
    }

    /// Recuerda qué dijo el análisis de un solo archivo, de los que ya no son de ninguna descarga.
    ///
    /// # Errors
    /// Si no se puede escribir en la base.
    pub fn guardar_acceso_de(&self, id: i64, acceso: u8) -> Result<()> {
        self.db().execute(
            "UPDATE elementos SET acceso = ?2 WHERE id = ?1",
            params![id, acceso],
        )?;
        Ok(())
    }

    /// Lo mismo de varios.
    ///
    /// # Errors
    /// Si no se puede escribir en la base. Entonces no cambia ninguno.
    pub fn guardar_acceso_de_varios(&self, cuales: &[i64], acceso: u8) -> Result<()> {
        let mut db = self.db();
        let cambios = db.transaction()?;
        for id in cuales {
            cambios.execute(
                "UPDATE elementos SET acceso = ?2 WHERE id = ?1",
                params![id, acceso],
            )?;
        }
        cambios.commit()?;
        Ok(())
    }

    /// Guarda la huella de un archivo, si no ha cambiado mientras se calculaba.
    ///
    /// # Errors
    /// Si no se puede escribir en la base.
    pub fn guardar_huella(&self, e: &Elemento, huella: &str) -> Result<()> {
        self.db().execute(
            "UPDATE elementos SET huella = ?2 WHERE id = ?1 AND tamano = ?3 AND modificado = ?4",
            params![e.id, huella, e.tamano.cast_signed(), e.modificado],
        )?;
        Ok(())
    }

    /// Marca o desmarca favoritos.
    ///
    /// # Errors
    /// Si no se puede escribir en la base.
    pub fn poner_favoritos(&self, ids: &[i64], favorito: bool, ahora: i64) -> Result<()> {
        let mut db = self.db();
        let cambios = db.transaction()?;
        for id in ids {
            if favorito {
                cambios.execute(
                    "INSERT OR IGNORE INTO favoritos (elemento, cuando) VALUES (?1, ?2)",
                    params![id, ahora],
                )?;
            } else {
                cambios.execute("DELETE FROM favoritos WHERE elemento = ?1", params![id])?;
            }
        }
        cambios.commit()?;
        Ok(())
    }

    /// Las colecciones, en el orden en que las puso la persona.
    ///
    /// # Errors
    /// Si no se puede leer la base.
    pub fn colecciones(&self) -> Result<Vec<Coleccion>> {
        let db = self.db();
        let mut todas = db
            .prepare("SELECT id, nombre, regla FROM colecciones ORDER BY puesto, id")?
            .query_map([], |f| {
                Ok(Coleccion {
                    id: f.get(0)?,
                    nombre: f.get(1)?,
                    regla: f.get(2)?,
                    elementos: Vec::new(),
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let mut dentro =
            db.prepare("SELECT elemento FROM en_coleccion WHERE coleccion = ?1 ORDER BY puesto")?;
        for c in &mut todas {
            c.elementos = dentro
                .query_map(params![c.id], |f| f.get(0))?
                .collect::<rusqlite::Result<_>>()?;
        }
        Ok(todas)
    }

    /// Crea una colección al final.
    ///
    /// # Errors
    /// Si no se puede escribir en la base.
    pub fn crear_coleccion(&self, nombre: &str) -> Result<i64> {
        let db = self.db();
        let id = numero_nuevo(&db, "colecciones")?;
        db.execute(
            "INSERT INTO colecciones (id, nombre, puesto)
             VALUES (?1, ?2, (SELECT COALESCE(MAX(puesto), 0) + 1 FROM colecciones))",
            params![id, nombre],
        )?;
        Ok(id)
    }

    /// Guarda una colección como ha quedado: su nombre y lo que tiene, en orden. Vale también para devolver
    /// una que se borró.
    ///
    /// # Errors
    /// Si no se puede escribir en la base.
    pub fn guardar_coleccion(&self, c: &Coleccion) -> Result<()> {
        let mut db = self.db();
        let cambios = db.transaction()?;
        cambios.execute(
            "INSERT INTO colecciones (id, nombre, regla, puesto)
             VALUES (?1, ?2, ?3, (SELECT COALESCE(MAX(puesto), 0) + 1 FROM colecciones))
             ON CONFLICT (id) DO UPDATE SET nombre = excluded.nombre, regla = excluded.regla",
            params![c.id, c.nombre, c.regla],
        )?;
        cambios.execute(
            "DELETE FROM en_coleccion WHERE coleccion = ?1",
            params![c.id],
        )?;
        for (puesto, elemento) in c.elementos.iter().enumerate() {
            cambios.execute(
                "INSERT OR IGNORE INTO en_coleccion (coleccion, elemento, puesto) VALUES (?1, ?2, ?3)",
                params![c.id, elemento, i64::try_from(puesto)?],
            )?;
        }
        cambios.commit()?;
        Ok(())
    }

    /// Pone las colecciones en este orden.
    ///
    /// # Errors
    /// Si no se puede escribir en la base.
    pub fn ordenar_colecciones(&self, ids: &[i64]) -> Result<()> {
        let mut db = self.db();
        let cambios = db.transaction()?;
        for (puesto, id) in ids.iter().enumerate() {
            cambios.execute(
                "UPDATE colecciones SET puesto = ?2 WHERE id = ?1",
                params![id, i64::try_from(puesto)?],
            )?;
        }
        cambios.commit()?;
        Ok(())
    }

    /// Borra una colección. Los archivos se quedan donde están.
    ///
    /// # Errors
    /// Si no se puede escribir en la base.
    pub fn borrar_coleccion(&self, id: i64) -> Result<()> {
        let mut db = self.db();
        let cambios = db.transaction()?;
        cambios.execute("DELETE FROM en_coleccion WHERE coleccion = ?1", params![id])?;
        cambios.execute("DELETE FROM colecciones WHERE id = ?1", params![id])?;
        cambios.commit()?;
        Ok(())
    }

    /// Las carpetas que ha añadido la persona.
    ///
    /// # Errors
    /// Si no se puede leer la base.
    pub fn raices(&self) -> Result<Vec<Raiz>> {
        let db = self.db();
        let mut consulta = db.prepare(
            "SELECT ruta, aviso FROM carpetas_biblioteca WHERE anadida > 0 ORDER BY anadida, ruta",
        )?;
        let filas = consulta.query_map([], |f| {
            Ok(Raiz {
                ruta: PathBuf::from(f.get::<_, String>(0)?),
                aviso: f.get::<_, Option<i64>>(1)?.map(i64::cast_unsigned),
            })
        })?;
        Ok(filas.collect::<rusqlite::Result<_>>()?)
    }

    /// Añade una carpeta, o apunta hasta qué aviso se ha mirado una que ya está.
    ///
    /// # Errors
    /// Si no se puede escribir en la base.
    pub fn poner_raiz(&self, raiz: &Raiz, ahora: i64) -> Result<()> {
        self.db().execute(
            "INSERT INTO carpetas_biblioteca (ruta, aviso, anadida) VALUES (?1, ?2, ?3)
             ON CONFLICT (ruta) DO UPDATE SET aviso = excluded.aviso,
                 anadida = MAX(anadida, excluded.anadida)",
            params![
                raiz.ruta.to_string_lossy(),
                raiz.aviso.map(u64::cast_signed),
                ahora
            ],
        )?;
        Ok(())
    }

    /// Hasta qué aviso de macOS se ha mirado una carpeta, sea añadida o la de descargas. Nada si aún no se
    /// ha mirado entera.
    ///
    /// # Errors
    /// Si no se puede leer la base.
    pub fn aviso_de(&self, ruta: &Path) -> Result<Option<u64>> {
        let aviso: Option<Option<i64>> = self
            .db()
            .query_row(
                "SELECT aviso FROM carpetas_biblioteca WHERE ruta = ?1",
                params![ruta.to_string_lossy()],
                |f| f.get(0),
            )
            .optional()?;
        Ok(aviso.flatten().map(i64::cast_unsigned))
    }

    /// Apunta hasta qué aviso se han mirado unas carpetas. La de descargas no la añade nadie, y por eso no
    /// sale entre [`Self::raices`].
    ///
    /// # Errors
    /// Si no se puede escribir en la base.
    pub fn poner_avisos(&self, carpetas: &[PathBuf], aviso: u64) -> Result<()> {
        let mut db = self.db();
        let cambios = db.transaction()?;
        for c in carpetas {
            cambios.execute(
                "INSERT INTO carpetas_biblioteca (ruta, aviso, anadida) VALUES (?1, ?2, 0)
                 ON CONFLICT (ruta) DO UPDATE SET aviso = excluded.aviso",
                params![c.to_string_lossy(), aviso.cast_signed()],
            )?;
        }
        cambios.commit()?;
        Ok(())
    }

    /// De qué disco de la red es una carpeta que ya se ha mirado; nada si es de este Mac o aún no se sabe.
    ///
    /// # Errors
    /// Si no se puede leer la base.
    pub fn origen_de(&self, ruta: &Path) -> Result<Option<String>> {
        let origen: Option<Option<String>> = self
            .db()
            .query_row(
                "SELECT origen FROM carpetas_biblioteca WHERE ruta = ?1",
                params![ruta.to_string_lossy()],
                |f| f.get(0),
            )
            .optional()?;
        Ok(origen.flatten())
    }

    /// Apunta de qué disco de la red es una carpeta de las que se miran.
    ///
    /// # Errors
    /// Si no se puede escribir en la base.
    pub fn poner_origen(&self, ruta: &Path, origen: Option<&str>) -> Result<()> {
        self.db().execute(
            "INSERT INTO carpetas_biblioteca (ruta, anadida, origen) VALUES (?1, 0, ?2)
             ON CONFLICT (ruta) DO UPDATE SET origen = excluded.origen",
            params![ruta.to_string_lossy(), origen],
        )?;
        Ok(())
    }

    /// Deja de mirar una carpeta. Nada cambia en el disco; se olvida lo que solo se conocía por ella y nadie
    /// eligió.
    ///
    /// # Errors
    /// Si no se puede escribir en la base.
    pub fn quitar_raiz(&self, ruta: &Path) -> Result<()> {
        let (desde, hasta) = debajo_de(ruta);
        let mut db = self.db();
        let cambios = db.transaction()?;
        cambios.execute(
            "DELETE FROM carpetas_biblioteca WHERE ruta = ?1",
            params![ruta.to_string_lossy()],
        )?;
        cambios.execute(
            "DELETE FROM elementos WHERE ruta > ?1 AND ruta < ?2 AND infohash IS NULL
             AND id NOT IN (SELECT elemento FROM favoritos)
             AND id NOT IN (SELECT elemento FROM en_coleccion)",
            params![desde, hasta],
        )?;
        cambios.execute(
            "UPDATE elementos SET en_carpeta = 0 WHERE ruta > ?1 AND ruta < ?2",
            params![desde, hasta],
        )?;
        cambios.commit()?;
        Ok(())
    }
}

impl Store {
    /// Abre un apunte de lo que se va a hacer.
    ///
    /// # Errors
    /// Si no se puede escribir en la base: entonces no se hace nada.
    pub(crate) fn abrir_apunte(&self, titulo: &str, ahora: i64) -> Result<i64> {
        abrir_en(&self.db(), titulo, ahora, Estado::AMedias)
    }

    /// Apunta un paso: antes de darlo, lo que se va a intentar, y después, cómo ha quedado.
    ///
    /// # Errors
    /// Si no se puede escribir en la base.
    pub(crate) fn apuntar_paso(
        &self,
        apunte: i64,
        puesto: usize,
        paso: &Paso,
        hecho: bool,
    ) -> Result<()> {
        paso_en(&self.db(), apunte, puesto, paso, hecho)
    }

    /// Dice en qué ha quedado un apunte. Los pasos que no se llegaron a dar se olvidan.
    ///
    /// # Errors
    /// Si no se puede escribir en la base.
    pub(crate) fn cerrar_apunte(&self, id: i64, titulo: &str, estado: Estado) -> Result<()> {
        let mut db = self.db();
        let cambios = db.transaction()?;
        cambios.execute(
            "UPDATE diario SET titulo = ?2, estado = ?3 WHERE id = ?1",
            params![id, titulo, estado.clave()],
        )?;
        cambios.execute(
            "DELETE FROM diario_pasos WHERE apunte = ?1 AND hecho = 0",
            params![id],
        )?;
        cambios.commit()?;
        Ok(())
    }

    /// Cambia los pasos de un apunte por estos, todos dados. O entero o nada: a medias se perdería dónde está lo tirado.
    ///
    /// # Errors
    /// Si no se puede escribir en la base.
    pub(crate) fn poner_pasos(&self, id: i64, pasos: &[Paso]) -> Result<()> {
        let mut db = self.db();
        let cambios = db.transaction()?;
        cambios.execute("DELETE FROM diario_pasos WHERE apunte = ?1", params![id])?;
        for (i, p) in pasos.iter().enumerate() {
            paso_en(&cambios, id, i, p, true)?;
        }
        cambios.commit()?;
        Ok(())
    }

    /// Olvida un apunte del que no queda nada.
    ///
    /// # Errors
    /// Si no se puede escribir en la base.
    pub(crate) fn borrar_apunte(&self, id: i64) -> Result<()> {
        let mut db = self.db();
        let cambios = db.transaction()?;
        cambios.execute("DELETE FROM diario_pasos WHERE apunte = ?1", params![id])?;
        cambios.execute("DELETE FROM diario WHERE id = ?1", params![id])?;
        cambios.commit()?;
        Ok(())
    }

    /// Los apuntes en un estado, el último primero. De los que se cortaron, también los pasos que no consta
    /// que se dieran.
    ///
    /// # Errors
    /// Si no se puede leer la base.
    pub fn cambios_apuntados(&self, estado: Estado) -> Result<Vec<Apunte>> {
        self.los_apuntados(estado, None)
    }

    /// Uno solo, si está en ese estado: leerlos todos por cada uno que se deshace tarda con cientos.
    ///
    /// # Errors
    /// Si no se puede leer la base.
    pub(crate) fn cambio_apuntado(&self, estado: Estado, id: i64) -> Result<Option<Apunte>> {
        Ok(self.los_apuntados(estado, Some(id))?.pop())
    }

    fn los_apuntados(&self, estado: Estado, solo: Option<i64>) -> Result<Vec<Apunte>> {
        let db = self.db();
        let mut todos = db
            .prepare(
                "SELECT id, cuando, titulo FROM diario
                 WHERE estado = ?1 AND (?2 IS NULL OR id = ?2) ORDER BY id DESC",
            )?
            .query_map(params![estado.clave(), solo], |f| {
                Ok(Apunte {
                    id: f.get(0)?,
                    cuando: f.get(1)?,
                    titulo: f.get(2)?,
                    pasos: Vec::new(),
                    estado,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let mut pasos =
            db.prepare("SELECT paso FROM diario_pasos WHERE apunte = ?1 ORDER BY puesto")?;
        for a in &mut todos {
            a.pasos = pasos
                .query_map(params![a.id], |f| f.get::<_, String>(0))?
                .collect::<rusqlite::Result<Vec<_>>>()?
                .iter()
                .map(|p| Ok(serde_json::from_str(p)?))
                .collect::<Result<_>>()?;
        }
        Ok(todos)
    }

    /// Unos cuantos archivos del índice están ahora en la Papelera, con todo lo que se sabía de ellos, y lo está
    /// también en el diario: desde el paso `desde` de `apunte`. O todos o ninguno.
    ///
    /// # Errors
    /// Si no se puede escribir en la base.
    pub(crate) fn tirar_elementos(&self, apunte: i64, desde: usize, pasos: &[Paso]) -> Result<()> {
        let mut db = self.db();
        let cambios = db.transaction()?;
        tirar_en(&cambios, apunte, desde, pasos)?;
        cambios.commit()?;
        Ok(())
    }

    /// Lo mismo, de lo que ya está allí y no tenía apunte. Da el suyo, ya cerrado.
    ///
    /// # Errors
    /// Si no se puede escribir en la base.
    pub(crate) fn apuntar_ya_tirados(
        &self,
        titulo: &str,
        ahora: i64,
        pasos: &[Paso],
    ) -> Result<i64> {
        let mut db = self.db();
        let cambios = db.transaction()?;
        let id = abrir_en(&cambios, titulo, ahora, Estado::Hecho)?;
        tirar_en(&cambios, id, 0, pasos)?;
        cambios.commit()?;
        Ok(id)
    }

    /// Ha salido de la Papelera.
    ///
    /// # Errors
    /// Si no se puede escribir en la base.
    pub(crate) fn destirar_elementos(&self, a: &Path, de: &Path) -> Result<()> {
        self.cambiar_rutas(a, de)?;
        let (desde, hasta) = debajo_de(de);
        self.db().execute(
            "UPDATE elementos SET tirado = 0 WHERE ruta = ?1 OR (ruta > ?2 AND ruta < ?3)",
            params![de.to_string_lossy(), desde, hasta],
        )?;
        Ok(())
    }

    /// Olvida lo que ya no está en la Papelera.
    ///
    /// # Errors
    /// Si no se puede escribir en la base.
    pub(crate) fn olvidar_tirados(&self, apunte: i64) -> Result<()> {
        let mut db = self.db();
        let cambios = db.transaction()?;
        for tabla in ["favoritos", "en_coleccion"] {
            cambios.execute(
                &format!(
                    "DELETE FROM {tabla} WHERE elemento IN (SELECT id FROM elementos WHERE tirado = ?1)"
                ),
                params![apunte],
            )?;
        }
        cambios.execute("DELETE FROM elementos WHERE tirado = ?1", params![apunte])?;
        cambios.commit()?;
        Ok(())
    }

    /// Olvida uno que estaba en la Papelera, con lo que tuviera dentro si era una carpeta.
    ///
    /// # Errors
    /// Si no se puede escribir en la base.
    pub(crate) fn olvidar_tirado(&self, a: &Path) -> Result<()> {
        const SUYOS: &str = "tirado <> 0 AND (ruta = ?1 OR (ruta > ?2 AND ruta < ?3))";
        let (desde, hasta) = debajo_de(a);
        let a = a.to_string_lossy();
        let mut db = self.db();
        let cambios = db.transaction()?;
        for tabla in ["favoritos", "en_coleccion"] {
            cambios.execute(
                &format!(
                    "DELETE FROM {tabla} WHERE elemento IN (SELECT id FROM elementos WHERE {SUYOS})"
                ),
                params![a, desde, hasta],
            )?;
        }
        cambios.execute(
            &format!("DELETE FROM elementos WHERE {SUYOS}"),
            params![a, desde, hasta],
        )?;
        cambios.commit()?;
        Ok(())
    }

    /// Olvida esos archivos, aunque sean favoritos o estén en una colección. Dice cuántos había.
    ///
    /// # Errors
    /// Si no se puede escribir en la base.
    pub(crate) fn olvidar_rutas(&self, rutas: &[&Path]) -> Result<usize> {
        let mut db = self.db();
        let cambios = db.transaction()?;
        let mut idos = 0;
        for ruta in rutas {
            let ruta = ruta.to_string_lossy();
            for tabla in ["favoritos", "en_coleccion"] {
                cambios.execute(
                    &format!(
                        "DELETE FROM {tabla} WHERE elemento IN (SELECT id FROM elementos WHERE ruta = ?1)"
                    ),
                    params![ruta],
                )?;
            }
            idos += cambios.execute("DELETE FROM elementos WHERE ruta = ?1", params![ruta])?;
        }
        cambios.commit()?;
        Ok(idos)
    }

    /// La app ha llevado algo de un sitio a otro: siguen siendo los mismos archivos.
    ///
    /// # Errors
    /// Si no se puede escribir en la base.
    pub(crate) fn cambiar_rutas(&self, de: &Path, a: &Path) -> Result<()> {
        let mut db = self.db();
        let cambios = db.transaction()?;
        rutas_en(&cambios, de, a)?;
        super::claves::mover(&cambios, de, a)?;
        super::seguir::llevar(&cambios, de, a)?;
        cambios.commit()?;
        drop(db);
        self.avisar_de_mudanza(de, a);
        Ok(())
    }

    /// Una copia lleva lo mismo dentro, y lo que se saca de un comprimido se analizó con él: vale para ellos lo
    /// que se sabía del original.
    ///
    /// # Errors
    /// Si no se puede escribir en la base.
    pub(crate) fn heredar_acceso(&self, de: &Path, a: &Path) -> Result<()> {
        let (desde, hasta) = debajo_de(a);
        self.db().execute(
            "UPDATE elementos SET (acceso, bajado, adulto, privado) =
                 (SELECT acceso, bajado, adulto, privado FROM elementos WHERE ruta = ?1)
             WHERE (ruta = ?2 OR ruta > ?3 AND ruta < ?4)
               AND EXISTS (SELECT 1 FROM elementos WHERE ruta = ?1)",
            params![de.to_string_lossy(), a.to_string_lossy(), desde, hasta],
        )?;
        Ok(())
    }
}

fn abrir_en(db: &Connection, titulo: &str, ahora: i64, estado: Estado) -> Result<i64> {
    let id = numero_nuevo(db, "diario")?;
    db.execute(
        "INSERT INTO diario (id, cuando, titulo, estado) VALUES (?1, ?2, ?3, ?4)",
        params![id, ahora, titulo, estado.clave()],
    )?;
    Ok(id)
}

fn paso_en(db: &Connection, apunte: i64, puesto: usize, paso: &Paso, hecho: bool) -> Result<()> {
    db.execute(
        "INSERT OR REPLACE INTO diario_pasos (apunte, puesto, paso, hecho) VALUES (?1, ?2, ?3, ?4)",
        params![
            apunte,
            i64::try_from(puesto)?,
            serde_json::to_string(paso)?,
            hecho
        ],
    )?;
    Ok(())
}

fn tirar_en(db: &Connection, apunte: i64, desde: usize, pasos: &[Paso]) -> Result<()> {
    for (i, p) in pasos.iter().enumerate() {
        rutas_en(db, &p.de, &p.a)?;
        let (primera, ultima) = debajo_de(&p.a);
        db.execute(
            "UPDATE elementos SET tirado = ?4, en_carpeta = 0, infohash = NULL
             WHERE ruta = ?1 OR (ruta > ?2 AND ruta < ?3)",
            params![p.a.to_string_lossy(), primera, ultima, apunte],
        )?;
        paso_en(db, apunte, desde + i, p, true)?;
    }
    Ok(())
}

pub(super) fn rutas_en(db: &Connection, de: &Path, a: &Path) -> Result<()> {
    let (desde, hasta) = debajo_de(de);
    let (de, a) = (de.to_string_lossy(), a.to_string_lossy());
    let suyos: Vec<(i64, String)> = db
        .prepare_cached(
            "SELECT id, ruta FROM elementos WHERE ruta = ?1 OR (ruta > ?2 AND ruta < ?3)",
        )?
        .query_map(params![de, desde, hasta], |f| Ok((f.get(0)?, f.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    for (id, ruta) in suyos {
        let nueva = format!("{a}{}", ruta.strip_prefix(&*de).unwrap_or_default());
        db.execute(
            "DELETE FROM elementos WHERE ruta = ?1 AND id <> ?2",
            params![nueva, id],
        )?;
        db.execute(
            "UPDATE elementos SET ruta = ?2, lectura = NULL WHERE id = ?1",
            params![id, nueva],
        )?;
    }
    Ok(())
}

fn poner_en(
    db: &Connection,
    antes: &HashMap<PathBuf, Elemento>,
    ambito: &Ambito<'_>,
    vistos: &[Visto],
    sin_leer: &[PathBuf],
    ahora: i64,
) -> Result<(bool, Vec<Aparecido>)> {
    let puestos = lo_suyo::aparecer(db, vistos, |r| antes.contains_key(r))?;
    let mut cambia = !puestos.is_empty();
    let rutas: HashSet<&Path> = vistos.iter().map(|v| v.ruta.as_path()).collect();
    // Lo que ya no está en su sitio, por si es que se ha movido.
    let mut perdidos: HashMap<(u64, u64, i64), i64> = HashMap::new();
    let encontrados: HashSet<&Path> = puestos.iter().map(|p| p.quien.de.as_path()).collect();
    let mut cambiados = Vec::new();
    for e in antes
        .values()
        .filter(|e| !rutas.contains(e.ruta.as_path()))
        // Lo que se esperaba y ha aparecido en otra carpeta ya no está en la que se creía.
        .filter(|e| !encontrados.contains(e.ruta.as_path()))
        .filter(|e| !sin_leer.iter().any(|c| e.ruta.starts_with(c)))
    {
        perdidos.insert((e.inodo, e.tamano, e.modificado), e.id);
    }
    {
        let mut por_inodo = db.prepare(
            "SELECT id, ruta FROM elementos WHERE inodo = ?1 AND tamano = ?2 AND modificado = ?3",
        )?;
        for v in vistos {
            let ruta = v.ruta.to_string_lossy();
            if let Some(e) = antes.get(v.ruta.as_path()) {
                if !igual(e, v, ambito) {
                    if !v.paquete {
                        cambiados.extend(lo_suyo::cambiar(db, v, e.tamano, e.modificado)?);
                    }
                    actualizar(
                        db,
                        e.id,
                        v,
                        ambito,
                        e.tamano != v.tamano || e.modificado != v.modificado,
                    )?;
                    cambia = true;
                }
                continue;
            }
            let llave = (v.inodo, v.tamano, v.modificado);
            // De este ámbito, o de otro que aún no se ha vuelto a mirar.
            let movido = perdidos.remove(&llave).or_else(|| {
                let hay = por_inodo
                    .query_map(
                        params![v.inodo.cast_signed(), v.tamano.cast_signed(), v.modificado],
                        |f| Ok((f.get::<_, i64>(0)?, f.get::<_, String>(1)?)),
                    )
                    .ok()?;
                hay.flatten()
                    .find(|(_, r)| crate::salud::ya_no_esta(Path::new(r)))
                    .map(|(id, _)| id)
            });
            cambia = true;
            if let Some(id) = movido {
                db.execute("DELETE FROM elementos WHERE ruta = ?1", params![ruta])?;
                db.execute(
                    "UPDATE elementos SET ruta = ?2, lectura = NULL WHERE id = ?1",
                    params![id, ruta],
                )?;
                actualizar(db, id, v, ambito, false)?;
                continue;
            }
            db.execute(
                "INSERT INTO elementos (id, ruta, tamano, modificado, anadido, inodo)
                 VALUES (?6, ?1, ?2, ?3, ?4, ?5)
                 ON CONFLICT (ruta) DO NOTHING",
                params![
                    ruta,
                    v.tamano.cast_signed(),
                    v.modificado,
                    v.creado.min(ahora),
                    v.inodo.cast_signed(),
                    numero_nuevo(db, "elementos")?
                ],
            )?;
            let id = db.query_row(
                "SELECT id FROM elementos WHERE ruta = ?1",
                params![ruta],
                |f| f.get(0),
            )?;
            actualizar(db, id, v, ambito, false)?;
        }
    }
    for id in perdidos.into_values() {
        cambia |= perder(db, id, ambito)?;
    }
    for p in &puestos {
        lo_suyo::poner_senas(db, p)?;
    }
    cambia |= super::reservadas::pasar_a_los_archivos(db)?;
    cambiados.extend(puestos.into_iter().map(|p| p.quien));
    Ok((cambia, cambiados))
}

/// De esos, los que ya constan.
fn los_de(db: &Connection, vistos: &[Visto]) -> Result<HashMap<PathBuf, Elemento>> {
    let mut uno = db.prepare(&format!("SELECT {COLUMNAS} FROM elementos WHERE ruta = ?1"))?;
    let mut hay = HashMap::new();
    for v in vistos {
        let suyo = uno
            .query_row(params![v.ruta.to_string_lossy()], leer)
            .optional()?;
        hay.extend(suyo.map(|e| (e.ruta.clone(), e)));
    }
    Ok(hay)
}

fn del_ambito(db: &Connection, ambito: &Ambito<'_>) -> Result<HashMap<PathBuf, Elemento>> {
    let todo = format!("SELECT {COLUMNAS} FROM elementos");
    let por_ruta = |f: &Row<'_>| leer(f).map(|e| (e.ruta.clone(), e));
    let hay = match ambito {
        Ambito::Descarga(id) => db
            .prepare(&format!("{todo} WHERE infohash = ?1"))?
            .query_map(params![id], por_ruta)?
            .collect::<rusqlite::Result<_>>()?,
        Ambito::Carpeta(c) | Ambito::SoloEn(c) => {
            let (desde, hasta) = debajo_de(c);
            let mut hay: HashMap<PathBuf, Elemento> = db
                .prepare(&format!("{todo} WHERE ruta > ?1 AND ruta < ?2"))?
                .query_map(params![desde, hasta], por_ruta)?
                .collect::<rusqlite::Result<_>>()?;
            if let Ambito::SoloEn(c) = ambito {
                hay.retain(|r, _| r.parent() == Some(*c));
            }
            hay
        }
    };
    Ok(hay)
}

fn igual(e: &Elemento, v: &Visto, ambito: &Ambito<'_>) -> bool {
    let del_ambito = match ambito {
        Ambito::Descarga(id) => e.descarga.as_deref() == Some(id),
        Ambito::Carpeta(_) | Ambito::SoloEn(_) => e.en_carpeta,
    };
    del_ambito
        && !e.falta
        && (e.tamano, e.modificado, e.inodo) == (v.tamano, v.modificado, v.inodo)
        && (e.paquete, e.en_nube, e.bajado) == (v.paquete, v.en_nube, v.bajado)
        && e.etiquetas == v.etiquetas
        && e.solo_lectura == v.solo_lectura
}

fn actualizar(
    db: &Connection,
    id: i64,
    v: &Visto,
    ambito: &Ambito<'_>,
    otro_contenido: bool,
) -> Result<()> {
    db.execute(
        "UPDATE elementos SET tamano = ?2, modificado = ?3, inodo = ?4, paquete = ?5, en_nube = ?6,
             bajado = ?7, etiquetas = ?8, solo_lectura = ?9, falta = 0 WHERE id = ?1",
        params![
            id,
            v.tamano.cast_signed(),
            v.modificado,
            v.inodo.cast_signed(),
            v.paquete,
            v.en_nube,
            v.bajado,
            serde_json::to_string(&v.etiquetas)?,
            v.solo_lectura
        ],
    )?;
    if otro_contenido {
        db.execute(
            "UPDATE elementos SET huella = NULL, acceso = 0 WHERE id = ?1",
            params![id],
        )?;
    }
    match ambito {
        Ambito::Descarga(de) => db.execute(
            "UPDATE elementos SET infohash = ?2 WHERE id = ?1",
            params![id, de],
        )?,
        Ambito::Carpeta(_) | Ambito::SoloEn(_) => db.execute(
            "UPDATE elementos SET en_carpeta = 1 WHERE id = ?1",
            params![id],
        )?,
    };
    Ok(())
}

/// No se ha visto en su ámbito: se olvida, salvo que siga siendo de otro o alguien lo eligiera.
fn perder(db: &Connection, id: i64, ambito: &Ambito<'_>) -> Result<bool> {
    let columna = match ambito {
        Ambito::Descarga(_) => "infohash = NULL",
        Ambito::Carpeta(_) | Ambito::SoloEn(_) => "en_carpeta = 0",
    };
    let antes: (bool, bool, bool) = db.query_row(
        "SELECT falta, en_carpeta, infohash IS NOT NULL FROM elementos WHERE id = ?1",
        params![id],
        |f| Ok((f.get(0)?, f.get(1)?, f.get(2)?)),
    )?;
    db.execute(
        &format!("UPDATE elementos SET {columna} WHERE id = ?1"),
        params![id],
    )?;
    let borradas = db.execute(
        "DELETE FROM elementos WHERE id = ?1 AND en_carpeta = 0 AND infohash IS NULL
         AND id NOT IN (SELECT elemento FROM favoritos)
         AND id NOT IN (SELECT elemento FROM en_coleccion)",
        params![id],
    )?;
    db.execute(
        "UPDATE elementos SET falta = 1 WHERE id = ?1 AND en_carpeta = 0 AND infohash IS NULL",
        params![id],
    )?;
    Ok(borradas > 0 || !antes.0 || antes.1 || antes.2)
}

#[cfg(test)]
mod tests;
