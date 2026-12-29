//! El texto de los libros y documentos de la Biblioteca, para encontrarlos por lo que dicen. Va en su propia base,
//! aparte de la de la app: se puede rehacer entera, así que si se daña se tira y se empieza de nuevo.

use std::path::Path;
use std::sync::{Mutex, MutexGuard, PoisonError};

use rusqlite::{Connection, OptionalExtension as _, params};

use crate::Result;

/// Cambia cuando cambia cómo se guarda: lo de antes se tira.
const VERSION: i64 = 1;
/// Lo que rodea en un fragmento a las palabras buscadas. No salen en un texto.
pub const ABRE: char = '\u{2}';
pub const CIERRA: char = '\u{3}';
/// Palabras de un fragmento.
const LARGO: i64 = 18;

/// Un pedazo de un documento y dónde está: la página de un PDF o la parte de un libro, desde cero.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Trozo {
    pub sitio: u32,
    pub texto: String,
}

/// Un documento en el que sale lo buscado.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hallado {
    /// Su número en la Biblioteca.
    pub elemento: i64,
    /// Dónde está lo que mejor responde.
    pub sitio: u32,
    /// Lo que pone allí, con lo buscado entre [`ABRE`] y [`CIERRA`].
    pub fragmento: String,
    /// En cuántos sitios suyos sale.
    pub veces: usize,
}

/// El índice.
pub struct Textos(Mutex<Connection>);

impl std::fmt::Debug for Textos {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Textos")
    }
}

impl Textos {
    /// Lo abre, o lo empieza si no está o no se puede leer.
    ///
    /// # Errors
    /// Si no se puede escribir en esa carpeta.
    pub fn abrir(ruta: &Path) -> Result<Self> {
        undaload_sistema::ventana::aqui_no("abrir los textos");
        if let Ok(suyo) = Connection::open(ruta)
            .map_err(Into::into)
            .and_then(Self::con)
        {
            return Ok(suyo);
        }
        for detras in ["", "-wal", "-shm"] {
            let mut nombre = ruta.as_os_str().to_owned();
            nombre.push(detras);
            match std::fs::remove_file(&nombre) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.into()),
                _ => {}
            }
        }
        Self::con(Connection::open(ruta)?)
    }

    /// Uno que solo dura lo que la prueba.
    ///
    /// # Errors
    /// Si SQLite no arranca.
    pub fn en_memoria() -> Result<Self> {
        Self::con(Connection::open_in_memory()?)
    }

    fn con(db: Connection) -> Result<Self> {
        db.pragma_update(None, "journal_mode", "WAL")?;
        db.pragma_update(None, "synchronous", "NORMAL")?;
        let version: i64 = db.query_row("PRAGMA user_version", [], |f| f.get(0))?;
        if version != VERSION {
            db.execute_batch("DROP TABLE IF EXISTS archivos; DROP TABLE IF EXISTS texto;")?;
        }
        db.execute_batch(
            "CREATE TABLE IF NOT EXISTS archivos (
                id INTEGER PRIMARY KEY,
                modificado INTEGER NOT NULL,
                tamano INTEGER NOT NULL,
                primero INTEGER NOT NULL,
                ultimo INTEGER NOT NULL
            );
            CREATE VIRTUAL TABLE IF NOT EXISTS texto USING fts5(
                contenido, elemento UNINDEXED, sitio UNINDEXED,
                tokenize = 'unicode61 remove_diacritics 2'
            );",
        )?;
        db.pragma_update(None, "user_version", VERSION)?;
        // Una base dañada puede abrirse bien y fallar al leerla.
        db.query_row("SELECT count(*) FROM texto WHERE rowid = 0", [], |_| Ok(()))?;
        Ok(Self(Mutex::new(db)))
    }

    fn db(&self) -> MutexGuard<'_, Connection> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// ¿Se ha leído ya, tal como está ahora?
    ///
    /// # Errors
    /// Si no se puede leer el índice.
    pub fn al_dia(&self, elemento: i64, modificado: i64, tamano: u64) -> Result<bool> {
        let suyo = self
            .db()
            .query_row(
                "SELECT modificado, tamano FROM archivos WHERE id = ?1",
                params![elemento],
                |f| Ok((f.get::<_, i64>(0)?, f.get::<_, i64>(1)?)),
            )
            .optional()?;
        Ok(suyo == Some((modificado, tamano.cast_signed())))
    }

    /// Guarda lo que dice uno, en lugar de lo que decía. Sin nada, queda apuntado que no hay qué leer.
    ///
    /// # Errors
    /// Si no se puede escribir; entonces sigue como estaba.
    pub fn guardar(
        &self,
        elemento: i64,
        modificado: i64,
        tamano: u64,
        trozos: &[Trozo],
    ) -> Result<()> {
        let mut db = self.db();
        let cambios = db.transaction()?;
        borrar(&cambios, elemento)?;
        let ultimo: i64 =
            cambios.query_row("SELECT COALESCE(MAX(ultimo), 0) FROM archivos", [], |f| {
                f.get(0)
            })?;
        {
            let mut poner = cambios.prepare(
                "INSERT INTO texto (rowid, contenido, elemento, sitio) VALUES (?1, ?2, ?3, ?4)",
            )?;
            for (n, t) in (ultimo + 1..).zip(trozos) {
                poner.execute(params![n, t.texto, elemento, t.sitio])?;
            }
        }
        let cuantos = i64::try_from(trozos.len()).unwrap_or(i64::MAX);
        cambios.execute(
            "INSERT INTO archivos (id, modificado, tamano, primero, ultimo) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![elemento, modificado, tamano.cast_signed(), ultimo + 1, ultimo + cuantos],
        )?;
        cambios.commit()?;
        Ok(())
    }

    /// Olvida los que ya no están en `quedan`.
    ///
    /// # Errors
    /// Si no se puede escribir.
    pub fn dejar_solo(&self, quedan: &std::collections::HashSet<i64>) -> Result<()> {
        let mut db = self.db();
        let hay: Vec<i64> = {
            let mut consulta = db.prepare("SELECT id FROM archivos")?;
            let filas = consulta.query_map([], |f| f.get(0))?;
            filas.collect::<rusqlite::Result<_>>()?
        };
        let cambios = db.transaction()?;
        for id in hay.iter().filter(|id| !quedan.contains(id)) {
            borrar(&cambios, *id)?;
        }
        cambios.commit()?;
        Ok(())
    }

    /// Los documentos que llevan todo lo buscado en un mismo sitio, los que mejor responden primero.
    ///
    /// # Errors
    /// Si no se puede leer el índice.
    pub fn buscar(&self, texto: &str, cuantos: usize) -> Result<Vec<Hallado>> {
        let Some(consulta) = consulta(texto) else {
            return Ok(Vec::new());
        };
        let db = self.db();
        // El fragmento cuesta: solo se saca de lo que se va a enseñar.
        let mut mejores = db.prepare(
            "SELECT rowid, elemento, sitio FROM texto WHERE texto MATCH ?1 ORDER BY rank LIMIT 5000",
        )?;
        let filas = mejores.query_map(params![consulta], |f| {
            Ok((
                f.get::<_, i64>(0)?,
                f.get::<_, i64>(1)?,
                f.get::<_, u32>(2)?,
            ))
        })?;
        let mut hallados: Vec<(i64, Hallado)> = Vec::new();
        let mut puestos = std::collections::HashMap::new();
        for fila in filas {
            let (rowid, elemento, sitio) = fila?;
            if let Some(i) = puestos.get(&elemento) {
                let (_, suyo): &mut (i64, Hallado) = &mut hallados[*i];
                suyo.veces += 1;
                continue;
            }
            puestos.insert(elemento, hallados.len());
            let suyo = Hallado {
                elemento,
                sitio,
                fragmento: String::new(),
                veces: 1,
            };
            hallados.push((rowid, suyo));
        }
        hallados.truncate(cuantos);
        let mut fragmento = db.prepare(
            "SELECT snippet(texto, 0, ?3, ?4, '…', ?5) FROM texto WHERE texto MATCH ?1 AND rowid = ?2",
        )?;
        hallados
            .into_iter()
            .map(|(rowid, mut h)| {
                let (abre, cierra) = (ABRE.to_string(), CIERRA.to_string());
                let suyo = params![consulta, rowid, abre, cierra, LARGO];
                h.fragmento = fragmento.query_row(suyo, |f| f.get(0))?;
                Ok(h)
            })
            .collect()
    }

    /// Lee los trozos ya extraídos de un documento para reutilizarlos sin volver a abrirlo.
    ///
    /// # Errors
    /// Si no se puede leer el índice.
    pub fn leer_trozos(&self, elemento: i64) -> Result<Vec<Trozo>> {
        let db = self.db();
        let rango = db
            .query_row(
                "SELECT primero, ultimo FROM archivos WHERE id = ?1",
                params![elemento],
                |f| Ok((f.get::<_, i64>(0)?, f.get::<_, i64>(1)?)),
            )
            .optional()?;
        let Some((primero, ultimo)) = rango else {
            return Ok(Vec::new());
        };
        if ultimo < primero {
            return Ok(Vec::new());
        }
        let mut consulta = db.prepare(
            "SELECT sitio, contenido FROM texto WHERE rowid BETWEEN ?1 AND ?2 ORDER BY rowid",
        )?;
        let filas = consulta.query_map(params![primero, ultimo], |f| {
            Ok(Trozo {
                sitio: f.get(0)?,
                texto: f.get(1)?,
            })
        })?;
        Ok(filas.collect::<rusqlite::Result<_>>()?)
    }

    /// Lo tira todo: la persona ha apagado buscar por dentro.
    ///
    /// # Errors
    /// Si no se puede escribir.
    pub fn vaciar(&self) -> Result<()> {
        self.db()
            .execute_batch("DELETE FROM archivos; DELETE FROM texto; VACUUM;")?;
        Ok(())
    }
}

fn borrar(cambios: &Connection, elemento: i64) -> Result<()> {
    let suyos = cambios
        .query_row(
            "SELECT primero, ultimo FROM archivos WHERE id = ?1",
            params![elemento],
            |f| Ok((f.get::<_, i64>(0)?, f.get::<_, i64>(1)?)),
        )
        .optional()?;
    if let Some((primero, ultimo)) = suyos {
        cambios.execute(
            "DELETE FROM texto WHERE rowid BETWEEN ?1 AND ?2",
            params![primero, ultimo],
        )?;
        cambios.execute("DELETE FROM archivos WHERE id = ?1", params![elemento])?;
    }
    Ok(())
}

/// Lo escrito, como lo entiende el buscador: todas las palabras, y la última puede estar a medias. Entre comillas, la
/// frase tal cual. Los signos no se le pasan: para él son órdenes.
#[must_use]
pub fn consulta(texto: &str) -> Option<String> {
    let mut partes: Vec<String> = Vec::new();
    for (i, trozo) in texto.split(['"', '«', '»', '“', '”']).enumerate() {
        let palabras: Vec<&str> = trozo
            .split(|c: char| !c.is_alphanumeric())
            .filter(|p| !p.is_empty())
            .collect();
        if i % 2 == 1 && !palabras.is_empty() {
            partes.push(format!("\"{}\"", palabras.join(" ")));
        } else {
            partes.extend(palabras.iter().map(|p| format!("\"{p}\"")));
        }
    }
    let acaba_en_palabra = texto.chars().last().is_some_and(char::is_alphanumeric);
    if acaba_en_palabra && let Some(ultima) = partes.last_mut() {
        ultima.push('*');
    }
    let letras = texto.chars().filter(|c| c.is_alphanumeric()).count();
    (letras >= 3).then(|| partes.join(" "))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn trozos(textos: &[&str]) -> Vec<Trozo> {
        (0..)
            .zip(textos)
            .map(|(sitio, t)| Trozo {
                sitio,
                texto: (*t).to_owned(),
            })
            .collect()
    }

    fn ids(d: &Textos, texto: &str) -> Vec<i64> {
        let hay = d.buscar(texto, 10).expect("buscar");
        hay.iter().map(|h| h.elemento).collect()
    }

    #[test]
    fn se_encuentra_por_lo_que_dice_y_se_sabe_donde() {
        let d = Textos::en_memoria().expect("índice");
        let uno = [
            "Portada",
            "El farero subió la escalera del faro.",
            "El faro se apagó.",
        ];
        d.guardar(1, 5, 100, &trozos(&uno)).expect("guardar");
        d.guardar(2, 5, 100, &trozos(&["Actas de la comunidad: la escalera"]))
            .expect("guardar");
        let hay = d.buscar("FARO", 10).expect("buscar");
        assert_eq!((hay.len(), hay[0].elemento, hay[0].veces), (1, 1, 2));
        assert!(
            hay[0].fragmento.contains(&format!("{ABRE}faro{CIERRA}")),
            "{hay:?}"
        );
        assert!([1, 2].contains(&hay[0].sitio));
        assert_eq!(ids(&d, "subio escal"), [1], "sin tildes y a medias");
        assert_eq!(ids(&d, "«la escalera del faro»"), [1]);
        assert!(ids(&d, "«faro escalera»").is_empty(), "no es esa frase");
        assert_eq!(ids(&d, "actas comunidad"), [2]);
        for raro in [
            "",
            "a",
            "\"",
            "faro AND",
            "NEAR(",
            "faro* OR -x",
            "col:umna ^",
        ] {
            d.buscar(raro, 10).expect("no es una orden");
        }
    }

    #[test]
    fn lo_que_cambia_se_vuelve_a_leer_y_lo_que_se_va_se_olvida() {
        let d = Textos::en_memoria().expect("índice");
        d.guardar(1, 5, 100, &trozos(&["mareas vivas", "bajamar"]))
            .expect("guardar");
        d.guardar(2, 5, 100, &trozos(&["mareas muertas"]))
            .expect("guardar");
        d.guardar(3, 5, 100, &[]).expect("guardar");
        assert!(d.al_dia(1, 5, 100).expect("leer") && d.al_dia(3, 5, 100).expect("leer"));
        assert!(!d.al_dia(1, 6, 100).expect("leer") && !d.al_dia(9, 5, 100).expect("leer"));
        d.guardar(1, 6, 120, &trozos(&["corrientes"]))
            .expect("guardar");
        assert_eq!(ids(&d, "mareas"), [2]);
        assert!(ids(&d, "bajamar").is_empty());
        d.dejar_solo(&[1].into()).expect("olvidar");
        assert!(ids(&d, "mareas").is_empty());
        assert_eq!(ids(&d, "corrientes"), [1]);
        d.vaciar().expect("vaciar");
        assert!(ids(&d, "corrientes").is_empty() && !d.al_dia(1, 6, 120).expect("leer"));
    }

    #[test]
    fn si_se_dana_se_empieza_de_nuevo() {
        let ruta = std::env::temp_dir().join(format!("undaload-textos-{}.db", std::process::id()));
        std::fs::write(
            &ruta,
            b"esto no es una base de datos, ni de lejos lo parece",
        )
        .expect("escribir");
        let d = Textos::abrir(&ruta).expect("se rehace");
        d.guardar(1, 5, 100, &trozos(&["mareas"])).expect("guardar");
        drop(d);
        let d = Textos::abrir(&ruta).expect("abrir");
        assert_eq!(ids(&d, "mareas"), [1], "y sigue ahí al volver");
        drop(d);
        for detras in ["", "-wal", "-shm"] {
            let _ = std::fs::remove_file(format!("{}{detras}", ruta.display()));
        }
    }
}
