//! Lo que se recuerda de la música: qué dice cada canción, cuánto se ha oído, las listas y la cola.

use std::collections::{HashMap, HashSet};
use std::ffi::{OsStr, OsString};
use std::os::unix::ffi::OsStrExt as _;
use std::path::{Path, PathBuf};

use rusqlite::{Connection, OptionalExtension as _, params};

use super::{De, Store, salidas};
use crate::Result;
use crate::musica::{Cambios, Cancion, Etiquetas, Lista, Oida, Pieza};
use crate::onda::Onda;

/// Ondas que se guardan: unos 20 MB.
const MAX_ONDAS: i64 = 1_500;

/// Las veces que se ha oído una canción y cuándo fue la última.
pub type Cuenta = (u32, i64);

pub(super) fn crear(destino: &Connection) -> Result<()> {
    destino.execute_batch(
        "CREATE TABLE IF NOT EXISTS musica (
            ruta BLOB PRIMARY KEY,
            id INTEGER NOT NULL DEFAULT 0,
            descarga TEXT,
            tamano INTEGER NOT NULL,
            modificado INTEGER NOT NULL,
            datos TEXT,
            propio TEXT,
            anadida INTEGER NOT NULL,
            falta INTEGER NOT NULL DEFAULT 0
        );
        CREATE TABLE IF NOT EXISTS musica_oida (
            ruta BLOB PRIMARY KEY,
            veces INTEGER NOT NULL DEFAULT 0,
            ultima INTEGER NOT NULL DEFAULT 0,
            segundo REAL NOT NULL DEFAULT 0,
            velocidad REAL,
            libro INTEGER
        );
        CREATE TABLE IF NOT EXISTS musica_onda (
            ruta BLOB PRIMARY KEY,
            tamano INTEGER NOT NULL,
            modificado INTEGER NOT NULL,
            datos BLOB NOT NULL,
            usada INTEGER NOT NULL
        );
        CREATE TABLE IF NOT EXISTS musica_letra (
            ruta BLOB PRIMARY KEY,
            texto TEXT
        );
        CREATE TABLE IF NOT EXISTS musica_lista (
            id INTEGER PRIMARY KEY,
            nombre TEXT NOT NULL,
            reglas TEXT
        );
        CREATE TABLE IF NOT EXISTS musica_en_lista (
            lista INTEGER NOT NULL,
            puesto INTEGER NOT NULL,
            ruta BLOB NOT NULL,
            PRIMARY KEY (lista, puesto)
        );
        CREATE TABLE IF NOT EXISTS musica_estado (
            clave TEXT PRIMARY KEY,
            valor TEXT NOT NULL
        );",
    )?;
    Ok(())
}

fn en_bytes(ruta: &Path) -> &[u8] {
    ruta.as_os_str().as_bytes()
}

fn en_ruta(bytes: &[u8]) -> PathBuf {
    PathBuf::from(OsStr::from_bytes(bytes))
}

/// Las tablas que llevan la ruta de una canción.
const CON_RUTA: [&str; 5] = [
    "musica",
    "musica_oida",
    "musica_onda",
    "musica_letra",
    "musica_en_lista",
];

impl Store {
    /// Las canciones que hay, con lo que dicen y lo que se han oído.
    ///
    /// # Errors
    /// Si no se puede leer la base.
    pub fn canciones(&self) -> Result<Vec<Cancion>> {
        let db = self.db();
        let mut consulta = db.prepare(
            "SELECT m.ruta, m.id, m.descarga, m.tamano, m.modificado, m.datos, m.propio, m.anadida,
                    o.veces, o.ultima, o.segundo, o.velocidad, o.libro
             FROM musica m LEFT JOIN musica_oida o ON o.ruta = m.ruta
             WHERE m.falta = 0",
        )?;
        let filas = consulta.query_map([], |f| {
            let ruta: Vec<u8> = f.get(0)?;
            let (datos, propio): (Option<String>, Option<String>) = (f.get(5)?, f.get(6)?);
            Ok(Cancion {
                pieza: Pieza {
                    id: f.get(1)?,
                    ruta: en_ruta(&ruta),
                    descarga: f.get(2)?,
                    tamano: f.get::<_, i64>(3)?.cast_unsigned(),
                    modificado: f.get(4)?,
                },
                e: datos.and_then(|d| serde_json::from_str(&d).ok()),
                propio: propio
                    .and_then(|p| serde_json::from_str(&p).ok())
                    .unwrap_or_default(),
                anadida: f.get(7)?,
                oida: Oida {
                    veces: f.get::<_, Option<u32>>(8)?.unwrap_or_default(),
                    ultima: f.get::<_, Option<i64>>(9)?.unwrap_or_default(),
                    segundo: f.get::<_, Option<f64>>(10)?.unwrap_or_default(),
                    velocidad: f.get(11)?,
                    libro: f.get(12)?,
                    favorita: false,
                },
            })
        })?;
        Ok(filas.collect::<rusqlite::Result<_>>()?)
    }

    /// Pone las canciones que hay ahora. Una que se ha movido o renombrado sigue siendo la misma, y las que ya
    /// no están se recuerdan por si vuelven. Dice si ha cambiado algo.
    ///
    /// # Errors
    /// Si no se puede escribir en la base; entonces no cambia nada.
    pub fn poner_canciones(&self, piezas: &[Pieza], ahora: i64) -> Result<bool> {
        let mut db = self.db();
        let tx = db.transaction()?;
        let mut habia: HashMap<PathBuf, (Pieza, bool)> = HashMap::new();
        {
            let mut consulta =
                tx.prepare("SELECT ruta, id, descarga, tamano, modificado, falta FROM musica")?;
            let filas = consulta.query_map([], |f| {
                let ruta = en_ruta(&f.get::<_, Vec<u8>>(0)?);
                let pieza = Pieza {
                    id: f.get(1)?,
                    ruta: ruta.clone(),
                    descarga: f.get(2)?,
                    tamano: f.get::<_, i64>(3)?.cast_unsigned(),
                    modificado: f.get(4)?,
                };
                Ok((ruta, (pieza, f.get::<_, bool>(5)?)))
            })?;
            for fila in filas {
                let (ruta, suya) = fila?;
                habia.insert(ruta, suya);
            }
        }
        let hay: HashSet<&Path> = piezas.iter().map(|p| p.ruta.as_path()).collect();
        // Las que no están donde estaban, por lo que las hace ser ellas.
        let mut perdidas: HashMap<(i64, u64, i64), PathBuf> = HashMap::new();
        // Las que se trajeron de otro Mac y aún no se han visto aquí: el número y la fecha de allí no valen.
        let mut esperadas: HashMap<(OsString, u64), PathBuf> = HashMap::new();
        for (ruta, (p, falta)) in &habia {
            if !hay.contains(ruta.as_path()) {
                if *falta && p.id == 0 && p.tamano > 0 {
                    let nombre = ruta.file_name().unwrap_or_default().to_owned();
                    esperadas.insert((nombre, p.tamano), ruta.clone());
                }
                perdidas.insert((p.id, p.tamano, p.modificado), ruta.clone());
            }
        }
        let mut cambia = false;
        for p in piezas {
            if let Some((antes, falta)) = habia.get(&p.ruta) {
                if !falta && antes == p {
                    continue;
                }
                let otro = (antes.tamano, antes.modificado) != (p.tamano, p.modificado);
                tx.execute(
                    "UPDATE musica SET id = ?2, descarga = ?3, tamano = ?4, modificado = ?5, falta = 0,
                        datos = CASE WHEN ?6 THEN NULL ELSE datos END WHERE ruta = ?1",
                    params![
                        en_bytes(&p.ruta),
                        p.id,
                        p.descarga,
                        p.tamano.cast_signed(),
                        p.modificado,
                        otro
                    ],
                )?;
            } else if let Some(antes) = perdidas
                .remove(&(p.id, p.tamano, p.modificado))
                .filter(|a| habia.contains_key(a))
                .or_else(|| {
                    let nombre = p.ruta.file_name()?.to_owned();
                    let suya = esperadas.remove(&(nombre, p.tamano))?;
                    habia.contains_key(&suya).then_some(suya)
                })
            {
                mover(&tx, &antes, &p.ruta)?;
                habia.remove(&antes);
                tx.execute(
                    "UPDATE musica SET id = ?2, descarga = ?3, modificado = ?4, falta = 0 WHERE ruta = ?1",
                    params![en_bytes(&p.ruta), p.id, p.descarga, p.modificado],
                )?;
            } else {
                tx.execute(
                    "INSERT INTO musica (ruta, id, descarga, tamano, modificado, anadida)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                    params![
                        en_bytes(&p.ruta),
                        p.id,
                        p.descarga,
                        p.tamano.cast_signed(),
                        p.modificado,
                        ahora
                    ],
                )?;
            }
            cambia = true;
        }
        for (ruta, (_, falta)) in &habia {
            if !falta && !hay.contains(ruta.as_path()) {
                tx.execute(
                    "UPDATE musica SET falta = 1 WHERE ruta = ?1",
                    [en_bytes(ruta)],
                )?;
                cambia = true;
            }
        }
        tx.commit()?;
        Ok(cambia)
    }

    /// Guarda lo que dicen unas canciones, con cómo es ahora su archivo. La letra no: ocuparía más que lo demás.
    ///
    /// # Errors
    /// Si no se puede escribir en la base.
    pub fn guardar_etiquetas(&self, leidas: &[(Pieza, Etiquetas)]) -> Result<()> {
        let mut db = self.db();
        let tx = db.transaction()?;
        for (p, e) in leidas {
            let sin_letra = Etiquetas {
                letra: None,
                ..e.clone()
            };
            tx.execute(
                "UPDATE musica SET datos = ?2, tamano = ?3, modificado = ?4 WHERE ruta = ?1",
                params![
                    en_bytes(&p.ruta),
                    serde_json::to_string(&sin_letra)?,
                    p.tamano.cast_signed(),
                    p.modificado
                ],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Guarda lo que la persona ha cambiado de unas canciones sin tocar su archivo.
    ///
    /// # Errors
    /// Si no se puede escribir en la base.
    pub fn guardar_propio(&self, de: &[(PathBuf, Cambios)]) -> Result<()> {
        let mut db = self.db();
        let tx = db.transaction()?;
        for (ruta, propio) in de {
            let texto = (!propio.vacio())
                .then(|| serde_json::to_string(propio))
                .transpose()?;
            tx.execute(
                "UPDATE musica SET propio = ?2 WHERE ruta = ?1",
                params![en_bytes(ruta), texto],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Guarda lo que se ha oído de una canción.
    ///
    /// # Errors
    /// Si no se puede escribir en la base.
    pub fn guardar_oida(&self, ruta: &Path, o: &Oida) -> Result<()> {
        let db = self.db();
        let antes: Option<i64> = db
            .query_row(
                "SELECT ultima FROM musica_oida WHERE ruta = ?1",
                [en_bytes(ruta)],
                |f| f.get(0),
            )
            .optional()?;
        db.execute(
            "INSERT OR REPLACE INTO musica_oida
                (ruta, veces, ultima, segundo, velocidad, libro)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                en_bytes(ruta),
                o.veces,
                o.ultima,
                o.segundo,
                o.velocidad,
                o.libro
            ],
        )?;
        // Decir que es un libro también la escribe, y no es haberla oído.
        if antes.unwrap_or_default() != o.ultima {
            salidas::limpia(&db, De::Oidas, en_bytes(ruta))?;
        }
        Ok(())
    }

    /// Lo que se ha oído de una canción, esté o no en la biblioteca.
    ///
    /// # Errors
    /// Si no se puede leer la base.
    pub fn oida(&self, ruta: &Path) -> Result<Option<Oida>> {
        Ok(self
            .db()
            .query_row(
                "SELECT veces, ultima, segundo, velocidad, libro FROM musica_oida
                 WHERE ruta = ?1",
                [en_bytes(ruta)],
                |f| {
                    Ok(Oida {
                        veces: f.get(0)?,
                        ultima: f.get(1)?,
                        segundo: f.get(2)?,
                        velocidad: f.get(3)?,
                        libro: f.get(4)?,
                        favorita: false,
                    })
                },
            )
            .optional()?)
    }

    /// Lo que se ha oído de cada una, estén o no en la biblioteca.
    ///
    /// # Errors
    /// Si no se puede leer la base.
    pub fn oidas(&self) -> Result<HashMap<PathBuf, Cuenta>> {
        let db = self.db();
        let mut consulta = db.prepare("SELECT ruta, veces, ultima FROM musica_oida")?;
        let filas = consulta.query_map([], |f| {
            let cuenta: Cuenta = (f.get(1)?, f.get(2)?);
            Ok((en_ruta(&f.get::<_, Vec<u8>>(0)?), cuenta))
        })?;
        Ok(filas.collect::<rusqlite::Result<_>>()?)
    }

    /// Cambia de golpe las veces que se han oído unas cuantas: de cada una, cuánto constaba y cuánto pasa a constar.
    /// La que ya no diga lo que constaba se queda como está. Lo demás que se sabe de ella no se toca.
    ///
    /// # Errors
    /// Si no se puede escribir en la base; entonces no cambia ninguna.
    pub fn cambiar_oidas(&self, cuales: &[(PathBuf, Cuenta, Cuenta)]) -> Result<()> {
        let mut db = self.db();
        let tx = db.transaction()?;
        for (ruta, (veces, ultima), (ahora, cuando)) in cuales {
            if (*veces, *ultima) == (0, 0) {
                tx.execute(
                    "INSERT OR IGNORE INTO musica_oida (ruta) VALUES (?1)",
                    [en_bytes(ruta)],
                )?;
                salidas::limpia(&tx, De::Oidas, en_bytes(ruta))?;
            }
            tx.execute(
                "UPDATE musica_oida SET veces = ?4, ultima = ?5
                 WHERE ruta = ?1 AND veces = ?2 AND ultima = ?3",
                params![en_bytes(ruta), veces, ultima, ahora, cuando],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    /// La onda de una canción, si es de cómo está ahora.
    ///
    /// # Errors
    /// Si no se puede leer la base.
    pub fn onda(&self, p: &Pieza) -> Result<Option<Onda>> {
        let datos: Option<Vec<u8>> = self
            .db()
            .query_row(
                "SELECT datos FROM musica_onda WHERE ruta = ?1 AND tamano = ?2 AND modificado = ?3",
                params![en_bytes(&p.ruta), p.tamano.cast_signed(), p.modificado],
                |f| f.get(0),
            )
            .optional()?;
        Ok(datos.and_then(|d| Onda::de_bytes(&d)))
    }

    /// Guarda la onda de una canción. De las que sobran se van las que hace más que no se usan.
    ///
    /// # Errors
    /// Si no se puede escribir en la base.
    pub fn guardar_onda(&self, p: &Pieza, onda: &Onda, ahora: i64) -> Result<()> {
        let db = self.db();
        db.execute(
            "INSERT OR REPLACE INTO musica_onda (ruta, tamano, modificado, datos, usada)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                en_bytes(&p.ruta),
                p.tamano.cast_signed(),
                p.modificado,
                onda.bytes(),
                ahora
            ],
        )?;
        db.execute(
            "DELETE FROM musica_onda WHERE ruta IN
                (SELECT ruta FROM musica_onda ORDER BY usada DESC LIMIT -1 OFFSET ?1)",
            [MAX_ONDAS],
        )?;
        Ok(())
    }

    /// Las listas de la persona, por nombre.
    ///
    /// # Errors
    /// Si no se puede leer la base.
    pub fn listas(&self) -> Result<Vec<Lista>> {
        let db = self.db();
        let mut consulta = db.prepare(
            "SELECT id, nombre, reglas FROM musica_lista ORDER BY nombre COLLATE NOCASE",
        )?;
        let mut listas: Vec<Lista> = consulta
            .query_map([], |f| {
                let reglas: Option<String> = f.get(2)?;
                Ok(Lista {
                    id: f.get(0)?,
                    nombre: f.get(1)?,
                    reglas: reglas.and_then(|r| serde_json::from_str(&r).ok()),
                    rutas: Vec::new(),
                })
            })?
            .collect::<rusqlite::Result<_>>()?;
        let mut dentro =
            db.prepare("SELECT ruta FROM musica_en_lista WHERE lista = ?1 ORDER BY puesto")?;
        for l in &mut listas {
            l.rutas = dentro
                .query_map([l.id], |f| Ok(en_ruta(&f.get::<_, Vec<u8>>(0)?)))?
                .collect::<rusqlite::Result<_>>()?;
        }
        Ok(listas)
    }

    /// Guarda una lista entera; con el identificador en cero, la crea. Dice cuál es.
    ///
    /// # Errors
    /// Si no se puede escribir en la base; entonces queda como estaba.
    pub fn guardar_lista(&self, l: &Lista) -> Result<i64> {
        let mut db = self.db();
        let tx = db.transaction()?;
        let reglas = l.reglas.as_ref().map(serde_json::to_string).transpose()?;
        let id = if l.id == 0 {
            let id = super::biblioteca::numero_nuevo(&tx, "musica_lista")?;
            tx.execute(
                "INSERT INTO musica_lista (id, nombre, reglas) VALUES (?1, ?2, ?3)",
                params![id, l.nombre, reglas],
            )?;
            id
        } else {
            // Con su mismo número, también si se había borrado: así se deshace.
            tx.execute(
                "INSERT OR REPLACE INTO musica_lista (id, nombre, reglas) VALUES (?1, ?2, ?3)",
                params![l.id, l.nombre, reglas],
            )?;
            l.id
        };
        tx.execute("DELETE FROM musica_en_lista WHERE lista = ?1", [id])?;
        for (puesto, ruta) in l.rutas.iter().enumerate() {
            tx.execute(
                "INSERT INTO musica_en_lista (lista, puesto, ruta) VALUES (?1, ?2, ?3)",
                params![id, puesto as i64, en_bytes(ruta)],
            )?;
        }
        tx.commit()?;
        Ok(id)
    }

    /// Borra una lista. Las canciones siguen donde estaban.
    ///
    /// # Errors
    /// Si no se puede escribir en la base.
    pub fn borrar_lista(&self, id: i64) -> Result<()> {
        let mut db = self.db();
        let tx = db.transaction()?;
        tx.execute("DELETE FROM musica_en_lista WHERE lista = ?1", [id])?;
        tx.execute("DELETE FROM musica_lista WHERE id = ?1", [id])?;
        tx.commit()?;
        Ok(())
    }

    /// Algo de la música que se guardó con ese nombre: la cola, lo que se puede deshacer.
    ///
    /// # Errors
    /// Si no se puede leer la base.
    pub fn estado_de_musica(&self, clave: &str) -> Result<Option<String>> {
        Ok(self
            .db()
            .query_row(
                "SELECT valor FROM musica_estado WHERE clave = ?1",
                [clave],
                |f| f.get(0),
            )
            .optional()?)
    }

    /// Lo guarda.
    ///
    /// # Errors
    /// Si no se puede escribir en la base.
    pub fn guardar_estado_de_musica(&self, clave: &str, valor: &str) -> Result<()> {
        self.db().execute(
            "INSERT OR REPLACE INTO musica_estado (clave, valor) VALUES (?1, ?2)",
            [clave, valor],
        )?;
        Ok(())
    }
}

fn mover(db: &Connection, de: &Path, a: &Path) -> rusqlite::Result<()> {
    for tabla in CON_RUTA {
        // Si en el sitio nuevo ya había algo suyo, manda lo que llega.
        db.execute(
            &format!("UPDATE OR REPLACE {tabla} SET ruta = ?2 WHERE ruta = ?1"),
            params![en_bytes(de), en_bytes(a)],
        )?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pieza(ruta: &str, tamano: u64) -> Pieza {
        Pieza {
            ruta: ruta.into(),
            tamano,
            modificado: 7,
            ..Pieza::default()
        }
    }

    fn dice(titulo: &str) -> Etiquetas {
        Etiquetas {
            titulo: Some(titulo.into()),
            letra: Some("La".into()),
            ..Etiquetas::default()
        }
    }

    #[test]
    fn una_cancion_movida_sigue_siendo_la_misma() {
        let s = Store::en_memoria().expect("base");
        let (a, b) = (pieza("/m/a.flac", 10), pieza("/m/b.flac", 20));
        assert!(
            s.poner_canciones(&[a.clone(), b.clone()], 100)
                .expect("pone")
        );
        assert!(
            !s.poner_canciones(&[a.clone(), b.clone()], 200)
                .expect("igual")
        );
        s.guardar_etiquetas(&[(a.clone(), dice("A"))])
            .expect("guarda");
        let oida = Oida {
            veces: 3,
            segundo: 12.5,
            libro: Some(true),
            ..Oida::default()
        };
        s.guardar_oida(&a.ruta, &oida).expect("oída");
        let lista = Lista {
            nombre: "Mía".into(),
            rutas: vec![b.ruta.clone(), a.ruta.clone(), a.ruta.clone()],
            ..Lista::default()
        };
        let id = s.guardar_lista(&lista).expect("lista");
        s.guardar_onda(&a, &Onda::de_muestra(), 1).expect("onda");

        let movida = pieza("/otra/a ñ.flac", 10);
        assert!(
            s.poner_canciones(&[movida.clone(), b.clone()], 300)
                .expect("mueve")
        );
        let hay = s.canciones().expect("lee");
        let suya = hay.iter().find(|c| c.pieza == movida).expect("está");
        assert_eq!((suya.anadida, &suya.oida), (100, &oida));
        let e = suya.e.as_ref().expect("lo que decía");
        assert_eq!((e.titulo.as_deref(), e.letra.as_deref()), (Some("A"), None));
        assert_eq!(hay.len(), 2);
        assert!(s.onda(&movida).expect("onda").is_some());
        let listas = s.listas().expect("listas");
        assert_eq!(listas[0].id, id);
        assert_eq!(
            listas[0].rutas,
            [&b.ruta, &movida.ruta, &movida.ruta].map(Clone::clone)
        );

        // Cambiada por fuera: hay que volver a leerla, y lo oído se queda.
        let cambiada = pieza("/otra/a ñ.flac", 11);
        s.poner_canciones(std::slice::from_ref(&cambiada), 400)
            .expect("cambia");
        let hay = s.canciones().expect("lee");
        assert_eq!(
            (hay.len(), hay[0].e.is_none(), hay[0].oida.veces),
            (1, true, 3)
        );
        assert!(s.onda(&cambiada).expect("onda").is_none());
        // La que faltaba vuelve con lo suyo.
        s.poner_canciones(&[cambiada, b], 500).expect("vuelve");
        let b = s
            .canciones()
            .expect("lee")
            .into_iter()
            .find(|c| c.pieza.tamano == 20);
        assert_eq!(b.map(|b| b.anadida), Some(100));
    }

    #[test]
    fn las_veces_oidas_se_cambian_de_golpe_sin_tocar_lo_demas_ni_lo_que_ya_ha_cambiado() {
        let s = Store::en_memoria().expect("base");
        let [a, b, c] = ["/m/a.mp3", "/m/b.mp3", "/m/c.mp3"].map(PathBuf::from);
        let oida = |veces, ultima| Oida {
            veces,
            ultima,
            segundo: 12.0,
            ..Oida::default()
        };
        s.guardar_oida(&a, &oida(2, 100)).expect("oída");
        s.guardar_oida(&c, &oida(9, 900)).expect("oída");
        s.cambiar_oidas(&[
            (a.clone(), (2, 100), (7, 500)),
            (b.clone(), (0, 0), (3, 0)),
            // Entre tanto se ha oído otra vez.
            (c.clone(), (8, 800), (20, 800)),
        ])
        .expect("cambia");
        let hay = s.oidas().expect("lee");
        assert_eq!((hay[&a], hay[&b], hay[&c]), ((7, 500), (3, 0), (9, 900)));
        assert_eq!(s.oida(&a).expect("lee").map(|o| o.segundo), Some(12.0));
    }

    #[test]
    fn listas_letras_y_lo_propio_van_y_vuelven() {
        let s = Store::en_memoria().expect("base");
        let a = pieza("/m/a.flac", 10);
        s.poner_canciones(std::slice::from_ref(&a), 1)
            .expect("pone");
        let propio = Cambios {
            titulo: Some("Mío".into()),
            ..Cambios::default()
        };
        s.guardar_propio(&[(a.ruta.clone(), propio.clone())])
            .expect("propio");
        assert_eq!(s.canciones().expect("lee")[0].propio, propio);
        s.guardar_propio(&[(a.ruta.clone(), Cambios::default())])
            .expect("quita");
        assert!(s.canciones().expect("lee")[0].propio.vacio());

        let mut sola = Lista {
            nombre: "Sola".into(),
            reglas: Some(crate::musica::Reglas {
                genero: "jazz".into(),
                ..Default::default()
            }),
            ..Lista::default()
        };
        sola.id = s.guardar_lista(&sola).expect("crea");
        assert_eq!(s.listas().expect("lee"), [sola.clone()]);
        s.borrar_lista(sola.id).expect("borra");
        assert!(s.listas().expect("lee").is_empty());
        s.guardar_lista(&sola).expect("deshace");
        assert_eq!(s.listas().expect("lee"), [sola]);
        s.guardar_estado_de_musica("cola", "[]").expect("guarda");
        assert_eq!(
            s.estado_de_musica("cola").expect("lee").as_deref(),
            Some("[]")
        );
    }
}
