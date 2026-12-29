//! Lo que se sabe de cada obra de la Biblioteca, y no de sus archivos: con cuál va de verdad si la persona la ha
//! corregido, su ficha y las estrellas. Sobrevive a quitar el archivo y a volver a bajarlo.

use rusqlite::{Connection, Row, params};

use super::Store;
use crate::Result;

/// Una obra, una parte suya o un archivo que no es de ninguna.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Apuntada {
    /// «serie:silo», «serie:silo#1x3», «archivo:apuntes.pdf:1200».
    pub clave: String,
    /// La que es de verdad, dicho por la persona. Vacío es que no es ninguna.
    pub va_con: Option<String>,
    /// Cómo la llama la persona.
    pub titulo: Option<String>,
    pub año: Option<u16>,
    /// De una a cinco.
    pub estrellas: Option<u8>,
    /// De un libro, un cómic o un disco que el archivo dice mal: quién lo hizo, con qué serie o disco va y qué número es.
    pub autor: Option<String>,
    pub saga: Option<String>,
    pub numero: Option<u32>,
    /// Lo averiguado, como lo guarda quien lo pregunta.
    pub ficha: Option<String>,
    /// La ficha que ha elegido la persona.
    pub elegida: Option<String>,
    /// Cuándo se preguntó por última vez.
    pub preguntada: i64,
}

impl Apuntada {
    /// ¿Dice cómo se llama o de quién es lo que el archivo dice mal?
    #[must_use]
    pub fn corrige_lo_suyo(&self) -> bool {
        self.va_con.is_none()
            && (self.titulo.is_some()
                || self.autor.is_some()
                || self.saga.is_some()
                || self.numero.is_some())
    }

    /// ¿No dice nada? Entonces no hace falta recordarla.
    fn sobra(&self) -> bool {
        *self
            == Self {
                clave: self.clave.clone(),
                ..Self::default()
            }
    }
}

pub(super) fn crear(destino: &Connection) -> Result<()> {
    destino.execute(
        "CREATE TABLE IF NOT EXISTS obras (
            clave TEXT PRIMARY KEY,
            preguntada INTEGER NOT NULL DEFAULT 0,
            estrellas INTEGER,
            anio INTEGER,
            va_con TEXT,
            titulo TEXT,
            elegida TEXT,
            ficha TEXT,
            autor TEXT,
            saga TEXT,
            numero INTEGER
        )",
        [],
    )?;
    for columna in ["autor", "saga", "numero"] {
        super::anadir_columna(destino, "obras", columna)?;
    }
    Ok(())
}

const COLUMNAS: &str =
    "clave, preguntada, estrellas, anio, va_con, titulo, elegida, ficha, autor, saga,
    CAST(numero AS INTEGER)";
const PUESTAS: &str =
    "clave, preguntada, estrellas, anio, va_con, titulo, elegida, ficha, autor, saga, numero";

fn leer(f: &Row<'_>) -> rusqlite::Result<Apuntada> {
    Ok(Apuntada {
        clave: f.get(0)?,
        preguntada: f.get(1)?,
        estrellas: f.get(2)?,
        año: f.get(3)?,
        va_con: f.get(4)?,
        titulo: f.get(5)?,
        elegida: f.get(6)?,
        ficha: f.get(7)?,
        autor: f.get(8)?,
        saga: f.get(9)?,
        numero: f.get(10)?,
    })
}

impl Store {
    /// Todo lo apuntado.
    ///
    /// # Errors
    /// Si no se puede leer la base.
    pub fn obras(&self) -> Result<Vec<Apuntada>> {
        let db = self.db();
        let mut consulta = db.prepare(&format!("SELECT {COLUMNAS} FROM obras"))?;
        Ok(consulta
            .query_map([], leer)?
            .collect::<rusqlite::Result<_>>()?)
    }

    /// Guarda unas cuantas como quedan; las que ya no dicen nada, se borran. Todas o ninguna.
    ///
    /// # Errors
    /// Si no se puede escribir en la base.
    pub fn guardar_obras(&self, cuales: &[Apuntada]) -> Result<()> {
        let mut db = self.db();
        let cambios = db.transaction()?;
        for o in cuales {
            if o.sobra() {
                cambios.execute("DELETE FROM obras WHERE clave = ?1", params![o.clave])?;
                continue;
            }
            cambios.execute(
                &format!(
                    "INSERT OR REPLACE INTO obras ({PUESTAS})
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)"
                ),
                params![
                    o.clave,
                    o.preguntada,
                    o.estrellas,
                    o.año,
                    o.va_con,
                    o.titulo,
                    o.elegida,
                    o.ficha,
                    o.autor,
                    o.saga,
                    o.numero
                ],
            )?;
        }
        cambios.commit()?;
        Ok(())
    }

    /// Olvida lo averiguado en internet; lo que ha dicho la persona se queda.
    ///
    /// # Errors
    /// Si no se puede escribir en la base.
    pub fn olvidar_fichas(&self) -> Result<()> {
        self.db().execute_batch(
            "UPDATE obras SET ficha = NULL, preguntada = 0;
             DELETE FROM obras WHERE estrellas IS NULL AND va_con IS NULL
                AND titulo IS NULL AND anio IS NULL AND elegida IS NULL AND autor IS NULL AND saga IS NULL
                AND numero IS NULL;",
        )?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn se_guarda_lo_dicho_y_se_olvida_lo_averiguado() {
        let s = Store::en_memoria().expect("almacén");
        let silo = Apuntada {
            clave: "serie:silo".into(),
            estrellas: Some(5),

            ficha: Some("{}".into()),
            preguntada: 9,
            ..Apuntada::default()
        };
        let dune = Apuntada {
            clave: "cine:dune".into(),
            ficha: Some("{}".into()),
            preguntada: 9,
            ..Apuntada::default()
        };
        s.guardar_obras(&[silo.clone(), dune]).expect("guardar");
        assert_eq!(s.obras().expect("leer").len(), 2);
        s.olvidar_fichas().expect("olvidar");
        let queda = s.obras().expect("leer");
        assert_eq!(queda.len(), 1);
        assert_eq!((queda[0].estrellas, &queda[0].ficha), (Some(5), &None));
        s.guardar_obras(&[Apuntada {
            clave: silo.clave,
            ..Apuntada::default()
        }])
        .expect("vaciar");
        assert!(s.obras().expect("leer").is_empty(), "no dice nada");
    }
}
