//! «¿Dónde salía aquello?»: lo que dicen los libros, los PDF, los subtítulos, las fotos y las conversaciones guardadas,
//! en trozos, para buscarlo por palabras y por lo que significa.
//!
//! Va en su propia base, que se rehace si se daña. Los significados se guardan a un byte por número: ocupan cuatro
//! veces menos y se parecen igual. Lo que falta por entender se retoma en el trozo en que se dejó.

pub mod partir;
#[cfg(test)]
mod pruebas;

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::{Mutex, MutexGuard, PoisonError};

use rusqlite::{Connection, ErrorCode, OptionalExtension as _, params};

use crate::Result;
use crate::textos;
pub use partir::TrozoNuevo;

/// Cambia cuando cambia el esquema: lo anterior se rehace.
const VERSION: i64 = 2;
/// La que copiaba las conversaciones con las claves que llevaran. De ella solo se rehacen las conversaciones: volver a
/// entender los libros son horas.
const CON_CLAVES: i64 = 1;
/// Umbral mínimo de similitud coseno para enseñar resultados puramente semánticos (sin coincidencia literal).
/// Calibrado con EmbeddingGemma 2 (`i8`) sobre 40 consultas reales + 8 consultas ajenas:
/// positivas top-1 ∈ [0,673..0,850], ruido ajeno top-1 ∈ [0,587..0,645].
pub const UMBRAL_SEMANTICO: f32 = 0.66;
/// Diferencia máxima respecto al mejor acierto semántico para evitar rellenar con ruido flojo.
pub const CAIDA_RELATIVA: f32 = 0.10;
/// Máximo de candidatos literales leídos de FTS5 por consulta.
const MAX_CANDIDATOS_FTS: usize = 500;

/// Qué clase de recuerdo es.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[repr(i64)]
pub enum TipoFuente {
    Libro = 0,
    Pdf = 1,
    Subtitulo = 2,
    Foto = 3,
    Conversacion = 4,
}

impl TipoFuente {
    #[must_use]
    pub const fn desde_codigo(codigo: i64) -> Option<Self> {
        match codigo {
            0 => Some(Self::Libro),
            1 => Some(Self::Pdf),
            2 => Some(Self::Subtitulo),
            3 => Some(Self::Foto),
            4 => Some(Self::Conversacion),
            _ => None,
        }
    }

    /// Cómo se nombra en la interfaz.
    #[must_use]
    pub const fn nombre(self) -> &'static str {
        match self {
            Self::Libro => "Libro",
            Self::Pdf => "PDF",
            Self::Subtitulo => "Subtítulos",
            Self::Foto => "Foto",
            Self::Conversacion => "Conversación",
        }
    }
}

/// Identificador estable de una fuente indexada.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ClaveFuente {
    pub tipo: TipoFuente,
    /// `elemento_id` en decimal para Biblioteca, o `id` del archivo para conversaciones.
    pub clave: String,
}

/// Metadatos de una fuente al registrarla o actualizarla.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RegistroFuente {
    pub tipo: TipoFuente,
    pub clave: String,
    pub elemento: Option<i64>,
    pub modificado: i64,
    pub tamano: u64,
    pub marca: String,
}

/// Un trozo sin vector todavía, listo para pedir su embedding.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pendiente {
    pub trozo_id: i64,
    pub texto: String,
}

/// Un resultado unificado con su sitio exacto y el fragmento que lo explica.
#[derive(Clone, Debug, PartialEq)]
pub struct HalladoRecuerdo {
    pub tipo: TipoFuente,
    pub clave: String,
    pub elemento: Option<i64>,
    /// Página (0..), parte de libro (0..), segundo (0..), 0 en foto o índice de mensaje.
    pub sitio: u32,
    /// Fragmento corto que explica por qué sale.
    pub trozo: String,
    /// `true` cuando todas las palabras buscadas aparecen literalmente en el trozo.
    pub literal: bool,
    /// Puntuación de afinidad (`0.0..=1.0` en semántico; mayor = mejor).
    pub afinidad: f32,
    /// Otros sitios del mismo elemento que también encajan.
    pub mas_sitios: usize,
}

/// Estadísticas breves para Ajustes y pruebas.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ResumenRecuerdos {
    pub fuentes: usize,
    pub trozos: usize,
    pub pendientes: usize,
    pub bytes_en_disco: u64,
}

/// Base de datos SQLite del índice semántico local.
pub struct Recuerdos(Mutex<Connection>);

impl std::fmt::Debug for Recuerdos {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Recuerdos")
    }
}

impl Recuerdos {
    /// Abre la base. Si está dañada, la rehace.
    ///
    /// # Errors
    /// Si no se puede abrir o la tiene ocupada otro. Entonces se queda como está.
    pub fn abrir(ruta: &Path) -> Result<Self> {
        undaload_sistema::ventana::aqui_no("abrir los recuerdos");
        match Connection::open(ruta).and_then(Self::con) {
            Ok(suyo) => return Ok(suyo),
            Err(e) if !esta_danada(&e) => return Err(e.into()),
            Err(_) => {}
        }
        for detras in ["", "-wal", "-shm"] {
            let mut nombre = ruta.as_os_str().to_owned();
            nombre.push(detras);
            match std::fs::remove_file(&nombre) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.into()),
                _ => {}
            }
        }
        Ok(Connection::open(ruta).and_then(Self::con)?)
    }

    /// Índice en memoria para pruebas.
    ///
    /// # Errors
    /// Si SQLite no arranca.
    pub fn en_memoria() -> Result<Self> {
        Ok(Connection::open_in_memory().and_then(Self::con)?)
    }

    fn con(db: Connection) -> rusqlite::Result<Self> {
        db.pragma_update(None, "journal_mode", "WAL")?;
        // Lo borrado se machaca: no puede quedar en el archivo lo que decía una conversación que ya no está.
        db.pragma_update(None, "secure_delete", true)?;
        db.pragma_update(None, "synchronous", "NORMAL")?;
        let version: i64 = db.query_row("PRAGMA user_version", [], |f| f.get(0))?;
        if version == CON_CLAVES {
            let conversaciones = TipoFuente::Conversacion as i64;
            db.execute_batch(&format!(
                "BEGIN;
                 DELETE FROM trozos_fts WHERE rowid IN (SELECT t.id FROM trozos t JOIN fuentes f ON f.id = t.fuente
                    WHERE f.tipo = {conversaciones});
                 DELETE FROM trozos WHERE fuente IN (SELECT id FROM fuentes WHERE tipo = {conversaciones});
                 DELETE FROM fuentes WHERE tipo = {conversaciones};
                 INSERT INTO trozos_fts (trozos_fts) VALUES ('optimize');
                 COMMIT;
                 VACUUM;"
            ))?;
            sin_rastro(&db)?;
        } else if version != VERSION {
            db.execute_batch(
                "DROP TABLE IF EXISTS trozos_fts;
                 DROP TABLE IF EXISTS trozos;
                 DROP TABLE IF EXISTS fuentes;",
            )?;
        }
        db.execute_batch(
            "CREATE TABLE IF NOT EXISTS fuentes (
                id INTEGER PRIMARY KEY,
                tipo INTEGER NOT NULL,
                clave TEXT NOT NULL,
                elemento INTEGER,
                modificado INTEGER NOT NULL,
                tamano INTEGER NOT NULL,
                marca TEXT NOT NULL DEFAULT '',
                estado INTEGER NOT NULL DEFAULT 0,
                UNIQUE(tipo, clave)
            );
            CREATE TABLE IF NOT EXISTS trozos (
                id INTEGER PRIMARY KEY,
                fuente INTEGER NOT NULL,
                sitio INTEGER NOT NULL,
                orden INTEGER NOT NULL,
                muestra TEXT NOT NULL,
                vector BLOB,
                dim INTEGER NOT NULL DEFAULT 0
            );
            CREATE INDEX IF NOT EXISTS trozos_por_fuente ON trozos(fuente, orden);
            CREATE INDEX IF NOT EXISTS trozos_pendientes ON trozos(fuente) WHERE vector IS NULL;
            CREATE VIRTUAL TABLE IF NOT EXISTS trozos_fts USING fts5(
                texto,
                fuente UNINDEXED,
                tokenize = 'unicode61 remove_diacritics 2'
            );",
        )?;
        db.execute(
            "INSERT INTO trozos_fts (trozos_fts, rank) VALUES ('secure-delete', 1)",
            [],
        )?;
        db.pragma_update(None, "user_version", VERSION)?;
        // Una base corrupta puede abrirse bien y fallar al consultar.
        db.query_row(
            "SELECT count(*) FROM trozos_fts WHERE rowid = 0",
            [],
            |_| Ok(()),
        )?;
        Ok(Self(Mutex::new(db)))
    }

    fn db(&self) -> MutexGuard<'_, Connection> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// ¿Está ya registrada y al día esa fuente (con todos sus trozos o sabiendo que no tiene texto)?
    ///
    /// # Errors
    /// Si falla la lectura.
    pub fn al_dia(&self, reg: &RegistroFuente) -> Result<bool> {
        let suyo = self
            .db()
            .query_row(
                "SELECT modificado, tamano, marca FROM fuentes WHERE tipo = ?1 AND clave = ?2",
                params![reg.tipo as i64, reg.clave],
                |f| {
                    Ok((
                        f.get::<_, i64>(0)?,
                        f.get::<_, i64>(1)?,
                        f.get::<_, String>(2)?,
                    ))
                },
            )
            .optional()?;
        Ok(suyo.is_some_and(|(m, t, mk)| {
            m == reg.modificado && t == reg.tamano.cast_signed() && mk == reg.marca
        }))
    }

    /// Guarda los trozos de una fuente (sin vectores todavía, listos para reanudarse por lotes).
    /// Reemplaza cualquier versión anterior de la misma fuente en una sola transacción.
    ///
    /// # Errors
    /// Si falla la escritura.
    pub fn guardar_fuente(&self, reg: &RegistroFuente, trozos: &[TrozoNuevo]) -> Result<()> {
        let mut db = self.db();
        let tx = db.transaction()?;
        borrar_si_existe(&tx, reg.tipo, &reg.clave)?;
        let fuente_id: i64 =
            tx.query_row("SELECT COALESCE(MAX(id), 0) + 1 FROM fuentes", [], |f| {
                f.get(0)
            })?;
        let estado = if trozos.is_empty() { 2_i64 } else { 0_i64 };
        tx.execute(
            "INSERT INTO fuentes (id, tipo, clave, elemento, modificado, tamano, marca, estado)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                fuente_id,
                reg.tipo as i64,
                reg.clave,
                reg.elemento,
                reg.modificado,
                reg.tamano.cast_signed(),
                reg.marca,
                estado
            ],
        )?;
        let mut siguiente_id: i64 =
            tx.query_row("SELECT COALESCE(MAX(id), 0) + 1 FROM trozos", [], |f| {
                f.get(0)
            })?;
        {
            let mut ins_trozo = tx.prepare(
                "INSERT INTO trozos (id, fuente, sitio, orden, muestra, vector, dim)
                 VALUES (?1, ?2, ?3, ?4, ?5, NULL, 0)",
            )?;
            let mut ins_fts =
                tx.prepare("INSERT INTO trozos_fts (rowid, texto, fuente) VALUES (?1, ?2, ?3)")?;
            for (orden, t) in trozos.iter().enumerate() {
                let id = siguiente_id;
                siguiente_id += 1;
                ins_trozo.execute(params![
                    id,
                    fuente_id,
                    t.sitio,
                    i64::try_from(orden).unwrap_or(i64::MAX),
                    t.muestra
                ])?;
                ins_fts.execute(params![id, t.contenido, fuente_id])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    /// Devuelve el siguiente lote de trozos pendientes de vector, en orden de inserción (reanudación exacta).
    ///
    /// # Errors
    /// Si falla la consulta.
    pub fn pendientes(&self, limite: usize) -> Result<Vec<Pendiente>> {
        let db = self.db();
        let mut stmt = db.prepare(
            "SELECT t.id, f.texto
             FROM trozos t
             JOIN trozos_fts f ON f.rowid = t.id
             WHERE t.vector IS NULL
             ORDER BY t.id
             LIMIT ?1",
        )?;
        let filas = stmt.query_map(params![i64::try_from(limite).unwrap_or(i64::MAX)], |r| {
            Ok(Pendiente {
                trozo_id: r.get(0)?,
                texto: r.get(1)?,
            })
        })?;
        Ok(filas.collect::<rusqlite::Result<_>>()?)
    }

    /// Guarda un lote de vectores ya normalizados (cuantizados en `i8` simétrico) y marca fuentes completas.
    ///
    /// # Errors
    /// Si falla la escritura.
    pub fn guardar_vectores(&self, pares: &[(i64, Vec<f32>)]) -> Result<()> {
        if pares.is_empty() {
            return Ok(());
        }
        let mut db = self.db();
        let tx = db.transaction()?;
        let mut tocadas = HashSet::new();
        {
            let mut upd = tx.prepare("UPDATE trozos SET vector = ?1, dim = ?2 WHERE id = ?3")?;
            let mut q_fuente = tx.prepare("SELECT fuente FROM trozos WHERE id = ?1")?;
            for (trozo_id, vec) in pares {
                if vec.is_empty() {
                    continue;
                }
                let (blob, dim) = cuantizar_i8(vec);
                upd.execute(params![blob, i64::try_from(dim).unwrap_or(0), trozo_id])?;
                if let Some(f_id) = q_fuente
                    .query_row(params![trozo_id], |r| r.get::<_, i64>(0))
                    .optional()?
                {
                    tocadas.insert(f_id);
                }
            }
        }
        for fuente_id in tocadas {
            let quedan: i64 = tx.query_row(
                "SELECT count(*) FROM trozos WHERE fuente = ?1 AND vector IS NULL",
                params![fuente_id],
                |r| r.get(0),
            )?;
            if quedan == 0 {
                tx.execute(
                    "UPDATE fuentes SET estado = 1 WHERE id = ?1",
                    params![fuente_id],
                )?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    /// Olvida una fuente, sin dejar rastro de lo que decía. Dice si estaba.
    ///
    /// # Errors
    /// Si falla la escritura.
    pub fn olvidar(&self, tipo: TipoFuente, clave: &str) -> Result<bool> {
        let mut db = self.db();
        let tx = db.transaction()?;
        let estaba = borrar_si_existe(&tx, tipo, clave)?;
        tx.commit()?;
        if estaba {
            sin_rastro(&db)?;
        }
        Ok(estaba)
    }

    /// De las clases de `sabidas`, deja solo las fuentes de `quedan`: lo borrado, lo de adultos, lo escondido y lo
    /// privado salen. De las demás aún no se sabe qué hay, y no se tocan.
    ///
    /// # Errors
    /// Si falla la escritura.
    pub fn dejar_solo(
        &self,
        quedan: &HashSet<ClaveFuente>,
        sabidas: &[TipoFuente],
    ) -> Result<usize> {
        let mut db = self.db();
        let hay: Vec<(i64, i64, String)> = {
            let mut consulta = db.prepare("SELECT id, tipo, clave FROM fuentes")?;
            let filas = consulta.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
            filas.collect::<rusqlite::Result<_>>()?
        };
        let tx = db.transaction()?;
        let mut quitadas = 0;
        for (id, codigo, clave) in hay {
            let sobra = match TipoFuente::desde_codigo(codigo) {
                Some(tipo) => {
                    sabidas.contains(&tipo) && !quedan.contains(&ClaveFuente { tipo, clave })
                }
                None => true,
            };
            if sobra {
                borrar_por_id(&tx, id)?;
                quitadas += 1;
            }
        }
        tx.commit()?;
        if quitadas > 0 {
            sin_rastro(&db)?;
        }
        Ok(quitadas)
    }

    /// Vacía el índice entero y recupera el espacio en disco.
    ///
    /// # Errors
    /// Si falla la escritura.
    pub fn vaciar(&self) -> Result<()> {
        self.db().execute_batch(
            "DELETE FROM trozos_fts;
             DELETE FROM trozos;
             DELETE FROM fuentes;
             VACUUM;
             PRAGMA wal_checkpoint(TRUNCATE);",
        )?;
        Ok(())
    }

    /// Resumen ligero de tamaño y trabajo pendiente.
    ///
    /// # Errors
    /// Si falla la lectura.
    pub fn resumen(&self, ruta_db: Option<&Path>) -> Result<ResumenRecuerdos> {
        let db = self.db();
        let fuentes: i64 = db.query_row("SELECT count(*) FROM fuentes", [], |r| r.get(0))?;
        let trozos: i64 = db.query_row("SELECT count(*) FROM trozos", [], |r| r.get(0))?;
        let pendientes: i64 = db.query_row(
            "SELECT count(*) FROM trozos WHERE vector IS NULL",
            [],
            |r| r.get(0),
        )?;
        drop(db);
        let bytes_en_disco = ruta_db.map_or(0, tamano_db);
        Ok(ResumenRecuerdos {
            fuentes: usize::try_from(fuentes).unwrap_or(0),
            trozos: usize::try_from(trozos).unwrap_or(0),
            pendientes: usize::try_from(pendientes).unwrap_or(0),
            bytes_en_disco,
        })
    }

    /// Busca combinando coincidencia literal (siempre primero) y significado (si se pasa `vector_consulta`).
    ///
    /// # Errors
    /// Si falla la lectura.
    pub fn buscar(
        &self,
        texto: &str,
        vector_consulta: Option<&[f32]>,
        cuantos: usize,
    ) -> Result<Vec<HalladoRecuerdo>> {
        let umbral = UMBRAL_SEMANTICO;
        if cuantos == 0 || texto.trim().is_empty() {
            return Ok(Vec::new());
        }
        let db = self.db();

        // 1. Coincidencias literales exactas (FTS5 BM25).
        let mut literales: Vec<(i64, i64, u32, String, f32)> = Vec::new();
        let mut afinidad_por_trozo: HashMap<i64, f32> = HashMap::new();
        if let Some(q) = textos::consulta(texto) {
            let mut stmt = db.prepare(
                "SELECT t.id, t.fuente, t.sitio, t.muestra, bm25(trozos_fts), t.vector
                 FROM trozos_fts
                 JOIN trozos t ON t.id = trozos_fts.rowid
                 WHERE trozos_fts MATCH ?1
                 ORDER BY rank
                 LIMIT ?2",
            )?;
            let filas = stmt.query_map(params![q, MAX_CANDIDATOS_FTS as i64], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, i64>(1)?,
                    r.get::<_, u32>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, f64>(4)?,
                    r.get::<_, Option<Vec<u8>>>(5)?,
                ))
            })?;
            for fila in filas {
                let (tid, fid, sitio, muestra, bm25, vec_opt) = fila?;
                let cos = match (vector_consulta, vec_opt.as_deref()) {
                    (Some(vc), Some(blob)) => coseno_cuantizado(vc, blob),
                    _ => 0.0,
                };
                afinidad_por_trozo.insert(tid, cos);
                // bm25() es negativo (más negativo = mejor).
                let rank_lit = (-bm25 as f32).max(0.0);
                literales.push((tid, fid, sitio, muestra, rank_lit));
            }
        }
        // Desempate suave con significado dentro de lo literal, sin alterar el dominio literal.
        literales.sort_by(|a, b| {
            let sa = a.4 + afinidad_por_trozo.get(&a.0).copied().unwrap_or(0.0) * 0.8;
            let sb = b.4 + afinidad_por_trozo.get(&b.0).copied().unwrap_or(0.0) * 0.8;
            sb.total_cmp(&sa)
        });

        // 2. Coincidencias puramente semánticas (solo si hay vector de consulta).
        // No se lee `muestra` hasta elegir las ganadoras: evita miles de asignaciones.
        let mut semanticos: Vec<(i64, i64, u32, f32)> = Vec::new();
        if let Some(vc) = vector_consulta.filter(|v| !v.is_empty()) {
            let mut stmt = db
                .prepare("SELECT id, fuente, sitio, vector FROM trozos WHERE vector IS NOT NULL")?;
            let filas = stmt.query_map([], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, i64>(1)?,
                    r.get::<_, u32>(2)?,
                    r.get::<_, Vec<u8>>(3)?,
                ))
            })?;
            for fila in filas {
                let (tid, fid, sitio, blob) = fila?;
                if afinidad_por_trozo.contains_key(&tid) {
                    continue;
                }
                let cos = coseno_cuantizado(vc, &blob);
                if cos >= umbral {
                    semanticos.push((tid, fid, sitio, cos));
                }
            }
            semanticos.sort_by(|a, b| b.3.total_cmp(&a.3));
            if let Some(mejor) = semanticos.first().map(|x| x.3) {
                let corte = umbral.max(mejor - CAIDA_RELATIVA);
                semanticos.retain(|x| x.3 >= corte);
            }
        }

        // 3. Metadatos de las fuentes ganadoras y deduplicación por fuente.
        let mut meta_cache: HashMap<i64, (TipoFuente, String, Option<i64>)> = HashMap::new();
        let mut q_fuente = db.prepare("SELECT tipo, clave, elemento FROM fuentes WHERE id = ?1")?;
        let mut q_muestra = db.prepare("SELECT muestra FROM trozos WHERE id = ?1")?;
        let mut resolver = |fid: i64| -> Option<(TipoFuente, String, Option<i64>)> {
            if let Some(m) = meta_cache.get(&fid) {
                return Some(m.clone());
            }
            let raw = q_fuente
                .query_row(params![fid], |r| {
                    Ok((
                        r.get::<_, i64>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, Option<i64>>(2)?,
                    ))
                })
                .optional()
                .ok()??;
            let tipo = TipoFuente::desde_codigo(raw.0)?;
            let val = (tipo, raw.1, raw.2);
            meta_cache.insert(fid, val.clone());
            Some(val)
        };

        let mut salida: Vec<HalladoRecuerdo> = Vec::new();
        let mut puesto: HashMap<i64, usize> = HashMap::new();

        for (tid, fid, sitio, muestra, _) in literales {
            if let Some(&idx) = puesto.get(&fid) {
                salida[idx].mas_sitios += 1;
                continue;
            }
            let Some((tipo, clave, elemento)) = resolver(fid) else {
                continue;
            };
            puesto.insert(fid, salida.len());
            salida.push(HalladoRecuerdo {
                tipo,
                clave,
                elemento,
                sitio,
                trozo: muestra,
                literal: true,
                afinidad: afinidad_por_trozo.get(&tid).copied().unwrap_or(1.0),
                mas_sitios: 0,
            });
        }
        for (tid, fid, sitio, cos) in semanticos {
            if let Some(&idx) = puesto.get(&fid) {
                salida[idx].mas_sitios += 1;
                continue;
            }
            if salida.len() >= cuantos {
                break;
            }
            let Some((tipo, clave, elemento)) = resolver(fid) else {
                continue;
            };
            let muestra: String = q_muestra
                .query_row(params![tid], |r| r.get(0))
                .optional()?
                .unwrap_or_default();
            puesto.insert(fid, salida.len());
            salida.push(HalladoRecuerdo {
                tipo,
                clave,
                elemento,
                sitio,
                trozo: muestra,
                literal: false,
                afinidad: cos,
                mas_sitios: 0,
            });
        }
        salida.truncate(cuantos);
        Ok(salida)
    }

    /// Lo que más se parece a la consulta de un solo libro o PDF: en qué sitio está y qué dice, entero. Nada si aún no
    /// se ha entendido.
    ///
    /// # Errors
    /// Si falla la lectura.
    pub fn parecidos_en(
        &self,
        elemento: i64,
        consulta: &[f32],
        cuantos: usize,
    ) -> Result<Vec<(u32, String)>> {
        let db = self.db();
        let mut suyos = db.prepare(
            "SELECT t.id, t.sitio, t.vector FROM trozos t JOIN fuentes f ON f.id = t.fuente
             WHERE f.elemento = ?1 AND f.tipo IN (?2, ?3) AND t.vector IS NOT NULL",
        )?;
        let (libro, pdf) = (TipoFuente::Libro as i64, TipoFuente::Pdf as i64);
        let filas = suyos.query_map(params![elemento, libro, pdf], |f| {
            Ok((f.get::<_, i64>(0)?, f.get(1)?, f.get::<_, Vec<u8>>(2)?))
        })?;
        let mut hay: Vec<(i64, u32, f32)> = Vec::new();
        for fila in filas {
            let (id, sitio, vector) = fila?;
            let cerca = coseno_cuantizado(consulta, &vector);
            if cerca >= UMBRAL_SEMANTICO {
                hay.push((id, sitio, cerca));
            }
        }
        hay.sort_by(|a, b| b.2.total_cmp(&a.2));
        hay.truncate(cuantos);
        let mut dice = db.prepare("SELECT texto FROM trozos_fts WHERE rowid = ?1")?;
        hay.into_iter()
            .map(|(id, sitio, _)| Ok((sitio, dice.query_row(params![id], |f| f.get(0))?)))
            .collect()
    }
}

/// Cuantiza un vector normalizado en `f32` a escala `f32` (LE) + pesos `i8` simétricos.
#[must_use]
pub fn cuantizar_i8(vec: &[f32]) -> (Vec<u8>, usize) {
    let max_abs = vec
        .iter()
        .map(|x| if x.is_finite() { x.abs() } else { 0.0 })
        .fold(0.0_f32, f32::max);
    let escala = if max_abs > 0.0 { max_abs / 127.0 } else { 1.0 };
    let inv = 1.0 / escala;
    let mut blob = Vec::with_capacity(4 + vec.len());
    blob.extend_from_slice(&escala.to_le_bytes());
    for &x in vec {
        let v = if x.is_finite() {
            (x * inv).round().clamp(-127.0, 127.0) as i8
        } else {
            0
        };
        blob.push(v.cast_unsigned());
    }
    (blob, vec.len())
}

/// Calcula la similitud coseno directa entre una consulta en `f32` y un vector cuantizado en `i8`.
#[must_use]
pub fn coseno_cuantizado(consulta: &[f32], blob: &[u8]) -> f32 {
    if blob.len() < 5 {
        return 0.0;
    }
    let escala_bytes: [u8; 4] = [blob[0], blob[1], blob[2], blob[3]];
    let escala = f32::from_le_bytes(escala_bytes);
    if !escala.is_finite() || escala <= 0.0 {
        return 0.0;
    }
    let datos = &blob[4..];
    if datos.len() != consulta.len() {
        return 0.0;
    }
    let mut dot = 0.0_f32;
    let mut norm_q = 0.0_f32;
    let mut norm_b = 0.0_f32;
    for (&q, &b) in consulta.iter().zip(datos.iter()) {
        let w = f32::from(b.cast_signed());
        dot += q * w;
        norm_q += q * q;
        norm_b += w * w;
    }
    if norm_q <= 0.0 || norm_b <= 0.0 {
        return 0.0;
    }
    let denom = (norm_q * norm_b).sqrt();
    if denom <= 0.0 || !denom.is_finite() {
        return 0.0;
    }
    (dot / denom).clamp(-1.0, 1.0)
}

fn esta_danada(e: &rusqlite::Error) -> bool {
    matches!(
        e.sqlite_error_code(),
        Some(ErrorCode::NotADatabase | ErrorCode::DatabaseCorrupt)
    )
}

/// Lo que se acaba de borrar tampoco queda en el registro de cambios.
fn sin_rastro(db: &Connection) -> rusqlite::Result<()> {
    db.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()))
}

fn borrar_si_existe(tx: &Connection, tipo: TipoFuente, clave: &str) -> Result<bool> {
    let id: Option<i64> = tx
        .query_row(
            "SELECT id FROM fuentes WHERE tipo = ?1 AND clave = ?2",
            params![tipo as i64, clave],
            |r| r.get(0),
        )
        .optional()?;
    if let Some(id) = id {
        borrar_por_id(tx, id)?;
        return Ok(true);
    }
    Ok(false)
}

fn borrar_por_id(tx: &Connection, fuente_id: i64) -> Result<()> {
    // Por su número: buscarlos por la fuente recorrería el índice entero.
    tx.execute(
        "DELETE FROM trozos_fts WHERE rowid IN (SELECT id FROM trozos WHERE fuente = ?1)",
        params![fuente_id],
    )?;
    tx.execute("DELETE FROM trozos WHERE fuente = ?1", params![fuente_id])?;
    tx.execute("DELETE FROM fuentes WHERE id = ?1", params![fuente_id])?;
    Ok(())
}

fn tamano_db(ruta: &Path) -> u64 {
    ["", "-wal", "-shm"]
        .iter()
        .map(|suf| {
            let mut p = ruta.as_os_str().to_owned();
            p.push(suf);
            std::fs::metadata(p).map_or(0, |m| m.len())
        })
        .sum()
}
