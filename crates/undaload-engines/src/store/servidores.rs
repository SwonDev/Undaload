//! Los servidores de casa en los que se ha entrado, lo que tiene cada uno y lo que falta por contarle. El testigo no
//! está aquí: va en el Llavero.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use rusqlite::{Connection, OptionalExtension as _, params};

use super::{Elemento, Store};
use crate::Result;
use crate::servidores::{Marca, Pendiente, Pieza, Servidor};

pub(super) fn crear(destino: &Connection) -> Result<()> {
    destino.execute_batch(
        "CREATE TABLE IF NOT EXISTS servidores (
            id TEXT PRIMARY KEY,
            datos TEXT NOT NULL,
            anadido INTEGER NOT NULL
        );
        CREATE TABLE IF NOT EXISTS piezas_de_servidor (
            id INTEGER PRIMARY KEY,
            servidor TEXT NOT NULL,
            item TEXT NOT NULL,
            ruta TEXT NOT NULL,
            datos TEXT NOT NULL
        );
        CREATE INDEX IF NOT EXISTS piezas_por_ruta ON piezas_de_servidor (ruta);
        CREATE INDEX IF NOT EXISTS piezas_por_servidor ON piezas_de_servidor (servidor, item);
        CREATE TABLE IF NOT EXISTS por_contar (
            servidor TEXT NOT NULL,
            item TEXT NOT NULL,
            clase TEXT NOT NULL,
            fuente TEXT NOT NULL,
            aviso TEXT NOT NULL,
            cuando INTEGER NOT NULL,
            PRIMARY KEY (servidor, item, clase)
        );",
    )?;
    Ok(())
}

impl Store {
    /// Los servidores en los que se ha entrado, en el orden en que se añadieron.
    ///
    /// # Errors
    /// Si no se puede leer la base.
    pub fn servidores(&self) -> Result<Vec<Servidor>> {
        let db = self.db();
        let mut consulta = db.prepare("SELECT datos FROM servidores ORDER BY anadido, id")?;
        let filas = consulta.query_map([], |f| f.get::<_, String>(0))?;
        let mut suyos = Vec::new();
        for datos in filas {
            suyos.push(serde_json::from_str(&datos?)?);
        }
        Ok(suyos)
    }

    /// Apunta uno, o cambia lo que se sabe de él.
    ///
    /// # Errors
    /// Si no se puede escribir.
    pub fn guardar_servidor(&self, s: &Servidor) -> Result<()> {
        self.db().execute(
            "INSERT INTO servidores (id, datos, anadido) VALUES (?1, ?2, ?3)
             ON CONFLICT (id) DO UPDATE SET datos = excluded.datos",
            params![s.id, serde_json::to_string(s)?, super::ahora_unix()],
        )?;
        Ok(())
    }

    /// Lo olvida, con todo lo suyo. Lo que se ha visto sigue visto.
    ///
    /// # Errors
    /// Si no se puede escribir; entonces no cambia nada.
    pub fn olvidar_servidor(&self, id: &str) -> Result<()> {
        let mut db = self.db();
        let cambios = db.transaction()?;
        olvidar_elegidas(&cambios, id)?;
        for tabla in ["piezas_de_servidor", "por_contar"] {
            cambios.execute(
                &format!("DELETE FROM {tabla} WHERE servidor = ?1"),
                params![id],
            )?;
        }
        cambios.execute("DELETE FROM servidores WHERE id = ?1", params![id])?;
        cambios.commit()?;
        Ok(())
    }

    /// Lo que tiene un servidor.
    ///
    /// # Errors
    /// Si no se puede leer la base.
    pub fn piezas_de(&self, servidor: &str) -> Result<Vec<Pieza>> {
        let db = self.db();
        let mut consulta =
            db.prepare("SELECT datos FROM piezas_de_servidor WHERE servidor = ?1 ORDER BY ruta")?;
        let filas = consulta.query_map(params![servidor], |f| f.get::<_, String>(0))?;
        let mut suyas = Vec::new();
        for datos in filas {
            suyas.push(serde_json::from_str(&datos?)?);
        }
        Ok(suyas)
    }

    /// Una, por su ruta.
    ///
    /// # Errors
    /// Si no se puede leer la base.
    pub fn pieza(&self, ruta: &Path) -> Result<Option<Pieza>> {
        let datos: Option<String> = self
            .db()
            .query_row(
                "SELECT datos FROM piezas_de_servidor WHERE ruta = ?1 LIMIT 1",
                params![ruta.to_string_lossy()],
                |f| f.get(0),
            )
            .optional()?;
        Ok(datos.map(|d| serde_json::from_str(&d)).transpose()?)
    }

    /// Las que van con esa: los episodios de su serie. La ruta puede ser también la de unos subtítulos.
    ///
    /// # Errors
    /// Si no se puede leer la base.
    pub fn piezas_junto_a(&self, ruta: &Path) -> Result<Vec<Pieza>> {
        let Some(servidor) = crate::servidores::de_que_servidor(ruta) else {
            return Ok(Vec::new());
        };
        let mut suyas = self.piezas_de(servidor)?;
        suyas.retain(|p| {
            crate::servidores::van_juntos(&p.ruta, ruta)
                || p.subtitulos.iter().any(|s| s.ruta == ruta)
        });
        Ok(suyas)
    }

    /// Pone lo que se acaba de leer de un servidor. Si se ha leído entero, lo que no esté ya no lo tiene; que era
    /// favorito o de una colección se recuerda, por si vuelve. Dice si cambia lo que hay, sin contar lo que solo se
    /// ha visto.
    ///
    /// # Errors
    /// Si no se puede escribir; entonces no cambia nada.
    pub fn poner_piezas(&self, servidor: &str, piezas: &[Pieza], entero: bool) -> Result<bool> {
        let antes: HashMap<i64, Pieza> = self
            .piezas_de(servidor)?
            .into_iter()
            .map(|p| (p.id(), p))
            .collect();
        let mut db = self.db();
        let cambios = db.transaction()?;
        // Se ha quitado mientras contestaba.
        let sigue = cambios
            .query_row(
                "SELECT 1 FROM servidores WHERE id = ?1",
                params![servidor],
                |_| Ok(()),
            )
            .optional()?;
        if sigue.is_none() {
            return Ok(false);
        }
        let mut cambia = false;
        {
            let mut poner = cambios.prepare(
                "INSERT INTO piezas_de_servidor (id, servidor, item, ruta, datos)
                 VALUES (?1, ?2, ?3, ?4, ?5)
                 ON CONFLICT (id) DO UPDATE SET ruta = excluded.ruta, datos = excluded.datos",
            )?;
            for p in piezas {
                let vieja = antes.get(&p.id());
                if vieja == Some(p) {
                    continue;
                }
                let igual = vieja.is_some_and(|v| {
                    Pieza {
                        marca: p.marca,
                        ..v.clone()
                    } == *p
                });
                cambia |= !igual;
                poner.execute(params![
                    p.id(),
                    servidor,
                    p.item,
                    p.ruta.to_string_lossy(),
                    serde_json::to_string(p)?
                ])?;
            }
        }
        if entero {
            let siguen: HashSet<i64> = piezas.iter().map(Pieza::id).collect();
            for id in antes.keys().filter(|id| !siguen.contains(id)) {
                cambios.execute("DELETE FROM piezas_de_servidor WHERE id = ?1", params![id])?;
                cambia = true;
            }
        }
        cambios.commit()?;
        Ok(cambia)
    }

    /// Apunta por dónde se va de una, para no confundir lo que hizo este Mac con lo que se hizo en otro sitio.
    ///
    /// # Errors
    /// Si no se puede escribir.
    pub fn marcar_pieza(&self, item: &str, servidor: &str, marca: Marca) -> Result<()> {
        let mut db = self.db();
        let cambios = db.transaction()?;
        let suyas: Vec<(i64, String)> = {
            let mut consulta = cambios.prepare(
                "SELECT id, datos FROM piezas_de_servidor WHERE servidor = ?1 AND item = ?2",
            )?;
            let filas =
                consulta.query_map(params![servidor, item], |f| Ok((f.get(0)?, f.get(1)?)))?;
            filas.collect::<rusqlite::Result<_>>()?
        };
        for (id, datos) in suyas {
            let p = Pieza {
                marca,
                ..serde_json::from_str(&datos)?
            };
            cambios.execute(
                "UPDATE piezas_de_servidor SET datos = ?2 WHERE id = ?1",
                params![id, serde_json::to_string(&p)?],
            )?;
        }
        cambios.commit()?;
        Ok(())
    }

    /// Lo de un servidor, como lo que hay en el Mac.
    ///
    /// # Errors
    /// Si no se puede leer la base.
    pub fn elementos_de_servidor(&self, servidor: &str) -> Result<Vec<Elemento>> {
        let favoritos: HashSet<i64> = {
            let db = self.db();
            let mut consulta = db.prepare("SELECT elemento FROM favoritos WHERE elemento < 0")?;
            let filas = consulta.query_map([], |f| f.get(0))?;
            filas.collect::<rusqlite::Result<_>>()?
        };
        Ok(self
            .piezas_de(servidor)?
            .into_iter()
            .map(|p| Elemento {
                id: p.id(),
                favorito: favoritos.contains(&p.id()),
                ruta: p.ruta,
                en_carpeta: true,
                tamano: p.tamano,
                modificado: p.anadido,
                anadido: p.anadido,
                solo_lectura: true,
                // Sin constar, lo dice su nombre.
                adulto: p.adulta.then_some(true),
                ..Elemento::default()
            })
            .collect())
    }

    /// Deja apuntado algo que contarle cuando conteste. De cada cosa vale lo último: si está visto, y por dónde se iba.
    ///
    /// # Errors
    /// Si no se puede escribir.
    pub fn dejar_por_contar(&self, servidor: &str, p: &Pendiente) -> Result<()> {
        if !p.se_puede_guardar() {
            return Ok(());
        }
        self.db().execute(
            "INSERT OR REPLACE INTO por_contar (servidor, item, clase, fuente, aviso, cuando)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                servidor,
                p.item,
                p.aviso.clase(),
                p.fuente,
                serde_json::to_string(&p.aviso)?,
                p.cuando
            ],
        )?;
        Ok(())
    }

    /// Lo que falta por contarle, lo más antiguo primero.
    ///
    /// # Errors
    /// Si no se puede leer la base.
    pub fn por_contar(&self, servidor: &str) -> Result<Vec<Pendiente>> {
        let db = self.db();
        let mut consulta = db.prepare(
            "SELECT item, fuente, aviso, cuando FROM por_contar WHERE servidor = ?1 ORDER BY cuando, rowid",
        )?;
        let filas = consulta.query_map(params![servidor], |f| {
            Ok((
                f.get::<_, String>(0)?,
                f.get::<_, String>(1)?,
                f.get::<_, String>(2)?,
                f.get::<_, i64>(3)?,
            ))
        })?;
        let mut faltan = Vec::new();
        for fila in filas {
            let (item, fuente, aviso, cuando) = fila?;
            faltan.push(Pendiente {
                item,
                fuente,
                aviso: serde_json::from_str(&aviso)?,
                cuando,
            });
        }
        Ok(faltan)
    }

    /// Ya se le ha contado. Si mientras tanto se ha dejado otra cosa de lo mismo, esa sigue pendiente.
    ///
    /// # Errors
    /// Si no se puede escribir.
    pub fn contado(&self, servidor: &str, p: &Pendiente) -> Result<()> {
        self.db().execute(
            "DELETE FROM por_contar WHERE servidor = ?1 AND item = ?2 AND aviso = ?3 AND cuando = ?4",
            params![servidor, p.item, serde_json::to_string(&p.aviso)?, p.cuando],
        )?;
        Ok(())
    }
}

impl Store {
    /// Se le acaba de contar por dónde se va: lo que quedara por decir de antes ya no vale.
    ///
    /// # Errors
    /// Si no se puede escribir.
    pub fn sitio_contado(&self, servidor: &str, p: &Pendiente) -> Result<()> {
        self.db().execute(
            "DELETE FROM por_contar WHERE servidor = ?1 AND item = ?2 AND clase = 'sitio' AND cuando <= ?3",
            params![servidor, p.item, p.cuando],
        )?;
        Ok(())
    }
}

/// Lo que la persona eligió de un servidor que se quita: ni favorito ni en ninguna colección.
fn olvidar_elegidas(db: &Connection, servidor: &str) -> Result<()> {
    let mut consulta = db.prepare("SELECT id FROM piezas_de_servidor WHERE servidor = ?1")?;
    let suyas = consulta.query_map(params![servidor], |f| f.get::<_, i64>(0))?;
    for id in suyas {
        let id = id?;
        db.execute("DELETE FROM favoritos WHERE elemento = ?1", params![id])?;
        db.execute("DELETE FROM en_coleccion WHERE elemento = ?1", params![id])?;
    }
    Ok(())
}
