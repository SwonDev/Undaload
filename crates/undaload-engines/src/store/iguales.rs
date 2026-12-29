//! Las carpetas que la persona tiene iguales en varios de sus Mac: qué hay en la de aquí y qué falta por traer.
//!
//! De lo de aquí se lleva un número por sitio, que sube cada vez que cambia: con él se sabe qué le falta por saber a cada
//! Mac. De lo de los otros solo se guarda lo que aún no se ha hecho.

use std::collections::BTreeMap;
use std::path::PathBuf;

use rusqlite::{Connection, OptionalExtension as _, Transaction, params};
use serde::{Deserialize, Serialize};

use super::Store;
use crate::Result;
use crate::iguales::disco::Apunte;
use crate::iguales::{Cosa, Entrada, POR_ENVIO};

/// Una carpeta de este Mac que es igual a la de otros.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Carpeta {
    /// El mismo en todos los Mac.
    pub id: String,
    pub ruta: PathBuf,
    /// Con cuáles, por la huella de su certificado.
    pub aparatos: Vec<String>,
    /// Copias que se han quedado al lado porque los dos cambiaron lo mismo.
    #[serde(default)]
    pub dobles: Vec<String>,
    /// La persona la ha parado.
    #[serde(default)]
    pub en_pausa: bool,
}

pub(super) fn crear(destino: &Connection) -> Result<()> {
    destino.execute_batch(
        "CREATE TABLE IF NOT EXISTS iguales (
            id TEXT PRIMARY KEY,
            ultimo INTEGER NOT NULL DEFAULT 0,
            datos TEXT NOT NULL
        );
        CREATE TABLE IF NOT EXISTS iguales_mia (
            id TEXT NOT NULL,
            ruta TEXT NOT NULL,
            numero INTEGER NOT NULL,
            suma TEXT,
            datos TEXT NOT NULL,
            PRIMARY KEY (id, ruta)
        );
        CREATE INDEX IF NOT EXISTS iguales_mia_numero ON iguales_mia (id, numero);
        CREATE INDEX IF NOT EXISTS iguales_mia_suma ON iguales_mia (id, suma);
        CREATE TABLE IF NOT EXISTS iguales_suya (
            id TEXT NOT NULL,
            aparato TEXT NOT NULL,
            ruta TEXT NOT NULL,
            datos TEXT NOT NULL,
            PRIMARY KEY (id, aparato, ruta)
        );
        CREATE TABLE IF NOT EXISTS iguales_tengo (
            id TEXT NOT NULL,
            aparato TEXT NOT NULL,
            tengo INTEGER NOT NULL,
            PRIMARY KEY (id, aparato)
        );
        CREATE TABLE IF NOT EXISTS iguales_no (id TEXT PRIMARY KEY);",
    )?;
    Ok(())
}

fn numero(n: i64) -> u64 {
    u64::try_from(n).unwrap_or_default()
}

fn ultimo(db: &Connection, id: &str) -> Result<i64> {
    let dado = db.query_row(
        "SELECT ultimo FROM iguales WHERE id = ?1",
        params![id],
        |f| f.get::<_, i64>(0),
    );
    let hay: i64 = db.query_row(
        "SELECT COALESCE(MAX(numero), 0) FROM iguales_mia WHERE id = ?1",
        params![id],
        |f| f.get(0),
    )?;
    Ok(dado.optional()?.unwrap_or_default().max(hay))
}

fn seguir_desde(db: &Connection, id: &str, ultimo: i64) -> Result<()> {
    db.execute(
        "UPDATE iguales SET ultimo = ?2 WHERE id = ?1",
        params![id, ultimo],
    )?;
    Ok(())
}

fn leer_una(db: &Connection, id: &str, ruta: &str) -> Result<Option<Apunte>> {
    let datos = db
        .prepare_cached("SELECT datos FROM iguales_mia WHERE id = ?1 AND ruta = ?2")?
        .query_row(params![id, ruta], |f| f.get::<_, String>(0))
        .optional()?;
    Ok(datos.and_then(|d| serde_json::from_str(&d).ok()))
}

/// Lo apunta. Solo lo que otro no sabría lleva número nuevo.
fn poner(cambios: &Transaction<'_>, id: &str, apuntes: &[Apunte]) -> Result<bool> {
    let mut n = ultimo(cambios, id)?;
    let antes = n;
    for a in apuntes {
        let ruta = &a.entrada.ruta;
        let habia = leer_una(cambios, id, ruta)?;
        let datos = serde_json::to_string(a)?;
        if habia.is_some_and(|h| h.entrada == a.entrada) {
            cambios.execute(
                "UPDATE iguales_mia SET datos = ?3 WHERE id = ?1 AND ruta = ?2",
                params![id, ruta, datos],
            )?;
            continue;
        }
        n += 1;
        cambios.execute(
            "INSERT OR REPLACE INTO iguales_mia (id, ruta, numero, suma, datos)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![id, ruta, n, a.entrada.cosa.suma(), datos],
        )?;
    }
    seguir_desde(cambios, id, n)?;
    Ok(n != antes)
}

impl Store {
    /// Las que hay.
    ///
    /// # Errors
    /// Si no se puede leer la base.
    pub fn carpetas_iguales(&self) -> Result<Vec<Carpeta>> {
        let db = self.db();
        let todas = db
            .prepare("SELECT datos FROM iguales ORDER BY rowid")?
            .query_map([], |f| f.get::<_, String>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(todas
            .iter()
            .filter_map(|d| serde_json::from_str(d).ok())
            .collect())
    }

    /// Una de ellas.
    ///
    /// # Errors
    /// Si no se puede leer la base.
    pub fn carpeta_igual(&self, id: &str) -> Result<Option<Carpeta>> {
        let db = self.db();
        let datos = db.query_row(
            "SELECT datos FROM iguales WHERE id = ?1",
            params![id],
            |f| f.get::<_, String>(0),
        );
        Ok(datos
            .optional()?
            .and_then(|d| serde_json::from_str(&d).ok()))
    }

    /// La guarda, nueva o cambiada.
    ///
    /// # Errors
    /// Si no se puede escribir.
    pub fn guardar_carpeta_igual(&self, carpeta: &Carpeta) -> Result<()> {
        let mut db = self.db();
        let cambios = db.transaction()?;
        cambios.execute(
            "INSERT INTO iguales (id, datos) VALUES (?1, ?2)
             ON CONFLICT (id) DO UPDATE SET datos = excluded.datos",
            params![carpeta.id, serde_json::to_string(carpeta)?],
        )?;
        cambios.execute("DELETE FROM iguales_no WHERE id = ?1", params![carpeta.id])?;
        cambios.commit()?;
        Ok(())
    }

    /// Deja de ser igual a ninguna. Los archivos no se tocan. Se recuerda que no, para decírselo a los otros.
    ///
    /// # Errors
    /// Si no se puede escribir; entonces no cambia nada.
    pub fn soltar_carpeta_igual(&self, id: &str) -> Result<()> {
        let mut db = self.db();
        let cambios = db.transaction()?;
        for tabla in ["iguales", "iguales_mia", "iguales_suya", "iguales_tengo"] {
            cambios.execute(&format!("DELETE FROM {tabla} WHERE id = ?1"), params![id])?;
        }
        cambios.execute(
            "INSERT OR IGNORE INTO iguales_no (id) VALUES (?1)",
            params![id],
        )?;
        cambios.commit()?;
        Ok(())
    }

    /// ¿Se dijo que no a esa carpeta, o se dejó?
    ///
    /// # Errors
    /// Si no se puede leer la base.
    pub fn no_quiso_carpeta_igual(&self, id: &str) -> Result<bool> {
        let hay = self
            .db()
            .query_row(
                "SELECT 1 FROM iguales_no WHERE id = ?1",
                params![id],
                |_| Ok(()),
            )
            .optional()?;
        Ok(hay.is_some())
    }

    /// Lo que se sabe de la de aquí. Con `dentro`, solo lo que cuelga de ahí.
    ///
    /// # Errors
    /// Si no se puede leer la base.
    pub fn iguales_de_aqui(&self, id: &str, dentro: &str) -> Result<BTreeMap<String, Apunte>> {
        let db = self.db();
        // `0` es la letra que va detrás de `/`.
        let (desde, hasta) = (format!("{dentro}/"), format!("{dentro}0"));
        let hay = db
            .prepare(
                "SELECT ruta, datos FROM iguales_mia
                 WHERE id = ?1 AND (?2 = '/' OR ruta = ?4 OR (ruta >= ?2 AND ruta < ?3))",
            )?
            .query_map(params![id, desde, hasta, dentro], |f| {
                Ok((f.get(0)?, f.get::<_, String>(1)?))
            })?
            .collect::<rusqlite::Result<Vec<(String, String)>>>()?;
        let leidas = hay.into_iter();
        Ok(leidas
            .filter_map(|(ruta, d)| Some((ruta, serde_json::from_str(&d).ok()?)))
            .collect())
    }

    /// Lo que se sabe de un solo sitio.
    ///
    /// # Errors
    /// Si no se puede leer la base.
    pub fn igual_de_aqui(&self, id: &str, ruta: &str) -> Result<Option<Apunte>> {
        leer_una(&self.db(), id, ruta)
    }

    /// Los de aquí que llevan eso dentro.
    ///
    /// # Errors
    /// Si no se puede leer la base.
    pub fn iguales_con_suma(&self, id: &str, suma: &str) -> Result<Vec<Apunte>> {
        let db = self.db();
        let hay = db
            .prepare_cached("SELECT datos FROM iguales_mia WHERE id = ?1 AND suma = ?2 LIMIT 8")?
            .query_map(params![id, suma], |f| f.get::<_, String>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(hay
            .iter()
            .filter_map(|d| serde_json::from_str(d).ok())
            .collect())
    }

    /// Apunta lo que hay aquí. Dice si hay algo que contar a los otros.
    ///
    /// # Errors
    /// Si no se puede escribir; entonces no cambia nada.
    pub fn apuntar_iguales(&self, id: &str, apuntes: &[Apunte]) -> Result<bool> {
        let mut db = self.db();
        let cambios = db.transaction()?;
        let hay = poner(&cambios, id, apuntes)?;
        cambios.commit()?;
        Ok(hay)
    }

    /// Lo que le falta por saber a otro, que dice tener hasta `desde`. Como mucho, un envío.
    ///
    /// # Errors
    /// Si no se puede leer la base.
    pub fn iguales_para(&self, id: &str, desde: u64) -> Result<Vec<(u64, Entrada)>> {
        let mut db = self.db();
        let cambios = db.transaction()?;
        let tiene = i64::try_from(desde).unwrap_or(i64::MAX);
        // Sabe de mí más que yo: esta base es una copia de antes. Lo de aquí se le cuenta entero otra vez, por encima.
        if tiene > ultimo(&cambios, id)? {
            let base = tiene.min(i64::MAX / 2);
            cambios.execute(
                "UPDATE iguales_mia SET numero = numero + ?2 WHERE id = ?1",
                params![id, base],
            )?;
            let ahora = ultimo(&cambios, id)?.max(base);
            seguir_desde(&cambios, id, ahora)?;
        }
        let hay = cambios
            .prepare(
                "SELECT numero, datos FROM iguales_mia WHERE id = ?1 AND numero > ?2
                 ORDER BY numero LIMIT ?3",
            )?
            .query_map(params![id, tiene, POR_ENVIO as i64], |f| {
                Ok((f.get(0)?, f.get::<_, String>(1)?))
            })?
            .collect::<rusqlite::Result<Vec<(i64, String)>>>()?;
        cambios.commit()?;
        let leidas = hay.into_iter();
        Ok(leidas
            .filter_map(|(n, d)| {
                Some((numero(n), serde_json::from_str::<Apunte>(&d).ok()?.entrada))
            })
            .collect())
    }

    /// Hasta qué número se ha guardado lo de ese aparato.
    ///
    /// # Errors
    /// Si no se puede leer la base.
    pub fn iguales_tengo_de(&self, id: &str, aparato: &str) -> Result<u64> {
        let db = self.db();
        let tengo = db.query_row(
            "SELECT tengo FROM iguales_tengo WHERE id = ?1 AND aparato = ?2",
            params![id, aparato],
            |f| f.get(0),
        );
        Ok(numero(tengo.optional()?.unwrap_or_default()))
    }

    /// Guarda lo que cuenta otro, para hacerlo después. Cuando vuelve ya está en el disco: solo entonces se le puede decir
    /// hasta dónde se tiene, que es lo que devuelve.
    ///
    /// # Errors
    /// Si no se puede escribir; entonces no cambia nada, y volverá a mandarlo.
    pub fn iguales_llega_de(
        &self,
        id: &str,
        aparato: &str,
        suyas: &[(u64, Entrada)],
    ) -> Result<u64> {
        let mut tengo = self.iguales_tengo_de(id, aparato)?;
        let mut db = self.db();
        let cambios = db.transaction()?;
        for (n, entrada) in suyas.iter().take(POR_ENVIO) {
            if *n <= tengo || *n > i64::MAX as u64 {
                continue;
            }
            // Aunque no valga, ya se ha visto: si no, la mandaría siempre.
            tengo = *n;
            if !entrada.vale() {
                continue;
            }
            cambios.execute(
                "INSERT OR REPLACE INTO iguales_suya (id, aparato, ruta, datos)
                 VALUES (?1, ?2, ?3, ?4)",
                params![id, aparato, entrada.ruta, serde_json::to_string(entrada)?],
            )?;
        }
        cambios.execute(
            "INSERT OR REPLACE INTO iguales_tengo (id, aparato, tengo) VALUES (?1, ?2, ?3)",
            params![id, aparato, i64::try_from(tengo).unwrap_or(i64::MAX)],
        )?;
        cambios.commit()?;
        Ok(tengo)
    }

    /// Lo que han contado los otros y aún no se ha hecho aquí.
    ///
    /// # Errors
    /// Si no se puede leer la base.
    pub fn iguales_por_hacer(&self, id: &str) -> Result<Vec<(String, Entrada)>> {
        let db = self.db();
        let hay = db
            .prepare(
                "SELECT aparato, datos FROM iguales_suya WHERE id = ?1 ORDER BY ruta, aparato",
            )?
            .query_map(params![id], |f| Ok((f.get(0)?, f.get::<_, String>(1)?)))?
            .collect::<rusqlite::Result<Vec<(String, String)>>>()?;
        let leidas = hay.into_iter();
        Ok(leidas
            .filter_map(|(de, d)| Some((de, serde_json::from_str(&d).ok()?)))
            .collect())
    }

    /// Unas de otro ya están hechas, y así ha quedado lo de aquí. Todo a la vez: si se corta, se repiten, y repetirlas no
    /// cambia nada. Lo que haya contado mientras tanto de esos sitios se queda.
    ///
    /// # Errors
    /// Si no se puede escribir; entonces no cambia nada.
    pub fn iguales_hechas(
        &self,
        id: &str,
        hechas: &[(String, Entrada)],
        quedan: &[Apunte],
    ) -> Result<bool> {
        let mut db = self.db();
        let cambios = db.transaction()?;
        let hay = poner(&cambios, id, quedan)?;
        for (aparato, entrada) in hechas {
            cambios.execute(
                "DELETE FROM iguales_suya WHERE id = ?1 AND aparato = ?2 AND ruta = ?3 AND datos = ?4",
                params![id, aparato, entrada.ruta, serde_json::to_string(entrada)?],
            )?;
        }
        cambios.commit()?;
        Ok(hay)
    }

    /// Cuántos archivos hay aquí.
    ///
    /// # Errors
    /// Si no se puede leer la base.
    pub fn cuantos_iguales(&self, id: &str) -> Result<usize> {
        let hay: i64 = self.db().query_row(
            "SELECT COUNT(*) FROM iguales_mia WHERE id = ?1 AND suma IS NOT NULL",
            params![id],
            |f| f.get(0),
        )?;
        Ok(usize::try_from(hay).unwrap_or_default())
    }

    /// Lo que hay aquí manda sobre lo que otro quitó: en su Mac vuelve a aparecer.
    ///
    /// # Errors
    /// Si no se puede escribir; entonces no cambia nada.
    pub fn iguales_que_vuelvan(&self, id: &str, aparato_mio: &str, ahora: u64) -> Result<()> {
        let fuera: Vec<(String, Entrada)> = self
            .iguales_por_hacer(id)?
            .into_iter()
            .filter(|(_, e)| e.cosa == Cosa::Nada)
            .collect();
        let mut quedan = Vec::new();
        for (_, suya) in &fuera {
            if let Some(mut mia) = self.igual_de_aqui(id, &suya.ruta)?
                && mia.entrada.cosa != Cosa::Nada
            {
                let junta = mia.entrada.version.con(&suya.version);
                mia.entrada.version = junta.cambiada_en(aparato_mio, ahora);
                quedan.push(mia);
            }
        }
        self.iguales_hechas(id, &fuera, &quedan).map(|_| ())
    }
}
