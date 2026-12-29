//! Lo que la persona ha hecho con lo suyo, para llevarlo a otro Mac: favoritos, colecciones, correcciones, lo visto,
//! por dónde iba, subrayados y listas. Los archivos no van. Al traerlo se suma: donde aquí ya consta algo, se queda.
//!
//! De un archivo que aquí no está se recuerda cómo se llama y lo que mide, y en cuanto aparece, esté en la carpeta que
//! esté, lo suyo va con él.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::ffi::OsStr;
use std::os::unix::ffi::OsStrExt as _;
use std::path::{Path, PathBuf};

use rusqlite::{Connection, OptionalExtension as _, params};
use serde::{Deserialize, Serialize};

use super::biblioteca::{numero_nuevo, rutas_en};
use super::{De, Mirada, Store, Visto, claves, salidas};
use crate::Result;
use crate::biblioteca::Visto as EnDisco;
use crate::musica::{Cambios, Reglas};
use crate::nombre_de;

/// Todo lo suyo.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LoSuyo {
    /// Los archivos de los que se recuerda algo.
    pub archivos: Vec<Archivo>,
    pub colecciones: Vec<Grupo>,
    /// Las carpetas que se han añadido a la Biblioteca.
    pub carpetas: Vec<PathBuf>,
    /// Lo que es para adultos, y si se dedujo.
    pub de_adultos: Vec<(String, bool)>,
    /// Lo que se pidió en privado, y si es dudoso: allí tampoco puede salir de la app.
    pub privadas: Vec<(String, bool)>,
    pub vistos: Vec<(String, Visto)>,
    pub miradas: Vec<Mirada>,
    pub como_se_ve: BTreeMap<String, String>,
    /// Por dónde se dejó cada libro, cómic o documento.
    pub lecturas: Vec<Leida>,
    /// Señales, subrayados y notas, como los escribió su visor.
    pub apuntes: Vec<Apunte>,
    /// En cuáles de ellos se escribió algo en privado: allí tampoco se cuentan a nadie.
    pub apuntes_privados: Vec<String>,
    pub obras: Vec<Dicha>,
    pub canciones: Vec<Audio>,
    pub listas: Vec<DeMusica>,
}

/// Un archivo del que se recuerda algo.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Archivo {
    pub ruta: PathBuf,
    pub tamano: u64,
    pub modificado: i64,
    pub anadido: i64,
    pub paquete: bool,
    /// Desde cuándo es favorito.
    pub favorito: Option<i64>,
    /// 1, es para adultos; 2, se dedujo; 0, la persona ha dicho que no.
    pub adulto: Option<u8>,
    /// 1, se pidió en privado; 2, no se sabe.
    pub privado: Option<u8>,
}

/// Una colección.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Grupo {
    /// Su número en el Mac del que sale: solo para saber cuál es antes de escribirla.
    #[serde(skip)]
    pub id: i64,
    pub nombre: String,
    pub regla: Option<String>,
    /// Es la de «Quiero ver».
    pub quiero_ver: bool,
    pub rutas: Vec<PathBuf>,
}

/// Por dónde se dejó algo que se lee.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Leida {
    pub clave: String,
    pub parte: u32,
    pub de: u32,
    pub donde: String,
    pub cuando: i64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Apunte {
    pub clave: String,
    pub datos: String,
    pub cuando: i64,
}

/// Lo que la persona ha dicho de una obra. Lo averiguado en internet se vuelve a preguntar.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Dicha {
    pub clave: String,
    pub va_con: Option<String>,
    pub titulo: Option<String>,
    pub anio: Option<u16>,
    pub autor: Option<String>,
    pub saga: Option<String>,
    pub numero: Option<u32>,
    pub elegida: Option<String>,
    pub estrellas: Option<u8>,
}

impl Dicha {
    fn corrige(&self) -> bool {
        self.va_con.is_some()
            || self.titulo.is_some()
            || self.anio.is_some()
            || self.autor.is_some()
            || self.saga.is_some()
            || self.numero.is_some()
            || self.elegida.is_some()
    }
}

/// Una canción o un audiolibro.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Audio {
    pub ruta: PathBuf,
    pub tamano: u64,
    pub modificado: i64,
    pub anadida: i64,
    /// Lo que se le ha cambiado sin tocar el archivo.
    pub propio: Option<Cambios>,
    pub veces: u32,
    pub ultima: i64,
    pub segundo: f64,
    pub velocidad: Option<f64>,
    pub libro: Option<bool>,
}

impl Audio {
    fn oida(&self) -> bool {
        self.veces > 0
            || self.ultima > 0
            || self.segundo > 0.0
            || self.velocidad.is_some()
            || self.libro.is_some()
    }
}

/// Una lista de música.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DeMusica {
    pub nombre: String,
    pub reglas: Option<Reglas>,
    pub rutas: Vec<PathBuf>,
}

/// Lo que solo sabe decidir la interfaz al juntar lo que llega con lo que hay.
pub struct Como<'a> {
    /// ¿Lo que llega de una obra va más lejos que lo de aquí?
    pub aporta: &'a dyn Fn(&Mirada, Option<&Mirada>) -> bool,
    /// Los apuntes de un libro con los que llegan. Nada, si no añaden nada o no se entienden.
    pub juntar: &'a dyn Fn(Option<&str>, &str) -> Option<String>,
    /// Con qué colección se junta la de «Quiero ver».
    pub quiero_ver: Option<i64>,
}

/// Lo que se ha sumado, o lo que se sumaría.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Sumado {
    pub favoritos: usize,
    pub colecciones: usize,
    pub en_colecciones: usize,
    pub obras: usize,
    pub vistos: usize,
    pub miradas: usize,
    pub lecturas: usize,
    pub libros: usize,
    pub canciones: usize,
    pub listas: usize,
    pub en_listas: usize,
    /// Archivos que aquí no están: lo suyo queda guardado.
    pub esperan: usize,
    /// Cuál es aquí la de «Quiero ver», si venía.
    pub quiero_ver: Option<i64>,
}

/// Un archivo que se esperaba y ya está.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Aparecido {
    /// Dónde se creía que estaba y dónde está.
    pub de: PathBuf,
    pub a: PathBuf,
    /// Con qué se apuntaba por dónde iba, y con qué se apunta ahora.
    pub antes: String,
    pub ahora: String,
}

pub(super) fn crear(destino: &Connection) -> Result<()> {
    destino.execute_batch(
        "CREATE TABLE IF NOT EXISTS por_aparecer (
            ruta TEXT PRIMARY KEY,
            nombre TEXT NOT NULL,
            tamano INTEGER NOT NULL,
            modificado INTEGER NOT NULL,
            adulto INTEGER,
            privado INTEGER
        );
        CREATE INDEX IF NOT EXISTS por_aparecer_tamano ON por_aparecer (tamano);
        CREATE INDEX IF NOT EXISTS miradas_ruta ON miradas (ruta);
        CREATE INDEX IF NOT EXISTS vistos_ruta ON vistos (ruta);
        CREATE INDEX IF NOT EXISTS musica_en_lista_ruta ON musica_en_lista (ruta);",
    )?;
    Ok(())
}

/// Con qué se recuerda por dónde se iba en un archivo. Renombrarlo, moverlo o clonarlo no cambia ni lo que mide ni su
/// fecha.
#[must_use]
pub fn clave_de_lectura(ruta: &Path, tamano: u64, modificado: i64) -> String {
    let extension = ruta.extension().unwrap_or_default().to_string_lossy();
    format!("{}:{tamano}:{modificado}", extension.to_ascii_lowercase())
}

fn en_ruta(bytes: &[u8]) -> PathBuf {
    PathBuf::from(OsStr::from_bytes(bytes))
}

fn en_bytes(ruta: &Path) -> &[u8] {
    ruta.as_os_str().as_bytes()
}

impl LoSuyo {
    /// Cada ruta que lleva, también las que van dentro de una clave, pasa a ser la que diga `a`.
    pub fn mudar(&mut self, a: &dyn Fn(&Path) -> Option<PathBuf>) {
        let ruta = |r: &mut PathBuf| {
            if let Some(nueva) = a(r) {
                *r = nueva;
            }
        };
        let clave = |c: &mut String| {
            // En lo reservado, una ruta es la clave entera.
            let nueva = match c.starts_with('/') {
                true => a(Path::new(c.as_str())).map(|r| r.to_string_lossy().into_owned()),
                false => claves::ruta_de(c)
                    .and_then(a)
                    .and_then(|r| claves::con_ruta(c, &r)),
            };
            if let Some(nueva) = nueva {
                *c = nueva;
            }
        };
        self.archivos.iter_mut().for_each(|x| ruta(&mut x.ruta));
        self.carpetas.iter_mut().for_each(ruta);
        self.canciones.iter_mut().for_each(|x| ruta(&mut x.ruta));
        let grupos = self.colecciones.iter_mut().flat_map(|g| &mut g.rutas);
        let listas = self.listas.iter_mut().flat_map(|l| &mut l.rutas);
        grupos.chain(listas).for_each(ruta);
        for (c, v) in &mut self.vistos {
            clave(c);
            ruta(&mut v.ruta);
        }
        for m in &mut self.miradas {
            clave(&mut m.obra);
            if let Some(nueva) = a(Path::new(&m.ruta)) {
                m.ruta = nueva.to_string_lossy().into_owned();
            }
        }
        let reservadas = self.de_adultos.iter_mut().chain(&mut self.privadas);
        reservadas.for_each(|(c, _)| clave(c));
        self.como_se_ve = std::mem::take(&mut self.como_se_ve)
            .into_iter()
            .map(|(mut c, v)| {
                clave(&mut c);
                (c, v)
            })
            .collect();
    }

    /// Todas las rutas que lleva.
    pub fn rutas(&self) -> impl Iterator<Item = &Path> {
        let sueltas = (self.archivos.iter().map(|x| &x.ruta))
            .chain(self.canciones.iter().map(|x| &x.ruta))
            .chain(self.colecciones.iter().flat_map(|g| &g.rutas))
            .chain(self.listas.iter().flat_map(|l| &l.rutas))
            .chain(&self.carpetas);
        sueltas.map(PathBuf::as_path)
    }

    /// Todos los textos que lleva, para mirar que ninguno es disparatado.
    pub fn textos(&self) -> impl Iterator<Item = &str> {
        let de_obras = self.obras.iter().flat_map(|o| {
            let sueltos = [&o.va_con, &o.titulo, &o.autor, &o.saga, &o.elegida];
            [o.clave.as_str()]
                .into_iter()
                .chain(sueltos.into_iter().filter_map(Option::as_deref))
        });
        (self.colecciones.iter().map(|g| g.nombre.as_str()))
            .chain(self.listas.iter().map(|l| l.nombre.as_str()))
            .chain((self.vistos.iter()).flat_map(|(c, v)| [c.as_str(), v.titulo.as_str()]))
            .chain((self.miradas.iter()).flat_map(|m| [m.obra.as_str(), &m.titulo, &m.ruta]))
            .chain(self.lecturas.iter().map(|x| x.clave.as_str()))
            .chain(self.apuntes.iter().map(|x| x.clave.as_str()))
            .chain((self.de_adultos.iter().chain(&self.privadas)).map(|(c, _)| c.as_str()))
            .chain(self.como_se_ve.keys().map(String::as_str))
            .chain(de_obras)
    }

    /// Cuántas cosas lleva la lista más larga.
    #[must_use]
    pub fn mas_larga(&self) -> usize {
        let listas = self.listas.iter().map(|l| l.rutas.len());
        let grupos = self.colecciones.iter().map(|g| g.rutas.len());
        [
            self.archivos.len(),
            self.colecciones.len(),
            self.carpetas.len(),
            self.de_adultos.len(),
            self.privadas.len(),
            self.vistos.len(),
            self.miradas.len(),
            self.como_se_ve.len(),
            self.lecturas.len(),
            self.apuntes.len(),
            self.obras.len(),
            self.canciones.len(),
            self.listas.len(),
        ]
        .into_iter()
        .chain(listas)
        .chain(grupos)
        .max()
        .unwrap_or_default()
    }
}

/// Las de una consulta con dos columnas.
fn pares<A, B>(db: &Connection, consulta: &str) -> Result<Vec<(A, B)>>
where
    A: rusqlite::types::FromSql,
    B: rusqlite::types::FromSql,
{
    let hay = db
        .prepare(consulta)?
        .query_map([], |f| Ok((f.get(0)?, f.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    Ok(hay)
}

impl Store {
    /// Lo que la persona ha hecho con lo suyo, entero.
    ///
    /// # Errors
    /// Si no se puede leer la base.
    pub fn lo_suyo(&self) -> Result<LoSuyo> {
        let mut suyo = LoSuyo {
            vistos: self.vistos()?.into_iter().collect(),
            miradas: self.miradas()?,
            como_se_ve: self.como_se_ven()?.into_iter().collect(),
            carpetas: self.raices()?.into_iter().map(|r| r.ruta).collect(),
            ..LoSuyo::default()
        };
        suyo.vistos.sort_by(|(a, _), (b, _)| a.cmp(b));
        let db = self.db();
        suyo.de_adultos = pares(&db, "SELECT clave, deducida IS NOT NULL FROM de_adultos")?;
        suyo.privadas = pares(&db, "SELECT clave, dudosa FROM privadas")?;
        suyo.lecturas = db
            .prepare("SELECT clave, parte, de, donde, cuando FROM lecturas")?
            .query_map([], |f| {
                Ok(Leida {
                    clave: f.get(0)?,
                    parte: f.get(1)?,
                    de: f.get(2)?,
                    donde: f.get(3)?,
                    cuando: f.get(4)?,
                })
            })?
            .collect::<rusqlite::Result<_>>()?;
        suyo.apuntes = db
            .prepare("SELECT clave, datos, cuando FROM apuntes ORDER BY cuando, rowid")?
            .query_map([], |f| {
                Ok(Apunte {
                    clave: f.get(0)?,
                    datos: f.get(1)?,
                    cuando: f.get(2)?,
                })
            })?
            .collect::<rusqlite::Result<_>>()?;
        suyo.apuntes_privados = salidas::las_privadas(&db, De::Apuntes)?;
        suyo.obras = db
            .prepare(
                "SELECT clave, va_con, titulo, anio, autor, saga, CAST(numero AS INTEGER), elegida, estrellas
                 FROM obras",
            )?
            .query_map([], |f| {
                Ok(Dicha {
                    clave: f.get(0)?,
                    va_con: f.get(1)?,
                    titulo: f.get(2)?,
                    anio: f.get(3)?,
                    autor: f.get(4)?,
                    saga: f.get(5)?,
                    numero: f.get(6)?,
                    elegida: f.get(7)?,
                    estrellas: f.get(8)?,
                })
            })?
            .collect::<rusqlite::Result<_>>()?;
        suyo.obras.retain(|o| o.corrige() || o.estrellas.is_some());
        suyo.colecciones = db
            .prepare("SELECT id, nombre, regla FROM colecciones ORDER BY puesto, id")?
            .query_map([], |f| {
                Ok(Grupo {
                    id: f.get(0)?,
                    nombre: f.get(1)?,
                    regla: f.get(2)?,
                    ..Grupo::default()
                })
            })?
            .collect::<rusqlite::Result<_>>()?;
        let mut dentro = db.prepare(
            "SELECT e.ruta FROM en_coleccion c JOIN elementos e ON e.id = c.elemento
             WHERE c.coleccion = ?1 AND e.tirado = 0 ORDER BY c.puesto",
        )?;
        for g in &mut suyo.colecciones {
            g.rutas = dentro
                .query_map(params![g.id], |f| f.get::<_, String>(0).map(PathBuf::from))?
                .collect::<rusqlite::Result<_>>()?;
        }
        suyo.archivos = los_archivos(&db, &suyo)?;
        suyo.canciones = las_canciones(&db)?;
        suyo.listas = las_listas(&db)?;
        Ok(suyo)
    }

    /// Cómo se llaman todas las tablas.
    ///
    /// # Errors
    /// Si no se puede leer la base.
    pub fn tablas(&self) -> Result<std::collections::BTreeSet<String>> {
        let db = self.db();
        let mut consulta = db.prepare(
            "SELECT name FROM sqlite_master WHERE type = 'table' AND name NOT LIKE 'sqlite_%'",
        )?;
        let hay = consulta.query_map([], |f| f.get(0))?;
        Ok(hay.collect::<rusqlite::Result<_>>()?)
    }

    /// Lo que cambiaría al traer eso. No cambia nada: se hace y se deshace.
    ///
    /// # Errors
    /// Si no se puede leer o escribir en la base.
    pub fn que_sumaria(&self, suyo: &LoSuyo, como: &Como<'_>, ahora: i64) -> Result<Sumado> {
        let mut db = self.db();
        let ensayo = db.transaction()?;
        let sumado = sumar_en(&ensayo, suyo, como, ahora)?;
        ensayo.rollback()?;
        Ok(sumado)
    }

    /// Suma lo de otro Mac a lo de aquí. Traerlo dos veces no cambia nada más, y nada de lo que hay se quita.
    ///
    /// # Errors
    /// Si no se puede escribir en la base. Entonces no se suma nada.
    pub fn sumar_lo_suyo(&self, suyo: &LoSuyo, como: &Como<'_>, ahora: i64) -> Result<Sumado> {
        let mut db = self.db();
        let cambios = db.transaction()?;
        let sumado = sumar_en(&cambios, suyo, como, ahora)?;
        cambios.commit()?;
        Ok(sumado)
    }

    /// Lo visto que apunta a una de estas descargas y no está en la lista se queda sin ella: aún se reconoce por su obra.
    ///
    /// # Errors
    /// Si no se puede escribir en la base.
    pub fn soltar_las_que_faltan(&self, descargas: &HashSet<String>) -> Result<()> {
        let mut db = self.db();
        let cambios = db.transaction()?;
        for id in descargas {
            for tabla in ["miradas", "vistos"] {
                cambios.execute(
                    &format!(
                        "UPDATE {tabla} SET infohash = NULL
                         WHERE infohash = ?1 AND NOT EXISTS (SELECT 1 FROM downloads WHERE infohash = ?1)"
                    ),
                    params![id],
                )?;
            }
        }
        cambios.commit()?;
        Ok(())
    }

    /// Avisa de los archivos que se esperaban y ya están. Cuando avisa, la base ya lo dice.
    #[must_use]
    pub fn aparecidos(&self) -> tokio::sync::broadcast::Receiver<Vec<Aparecido>> {
        self.aparecidos.subscribe()
    }

    pub(super) fn avisar_de_aparecidos(&self, cuales: Vec<Aparecido>) {
        if !cuales.is_empty() {
            // Sin nadie escuchando no hay a quién avisar.
            let _ = self.aparecidos.send(cuales);
        }
    }

    /// Se va a abrir un archivo: si se esperaba, lo suyo pasa a él.
    ///
    /// # Errors
    /// Si no se puede leer o escribir en la base.
    pub fn se_abre(&self, ruta: &Path, tamano: u64, modificado: i64) -> Result<Option<Aparecido>> {
        let mut db = self.db();
        let suyo = EnDisco {
            ruta: ruta.to_owned(),
            tamano,
            modificado,
            ..EnDisco::default()
        };
        // Lo han cambiado por fuera, y la Biblioteca aún no lo ha vuelto a mirar.
        let era: Option<(i64, i64)> = db
            .query_row(
                "SELECT tamano, modificado FROM elementos WHERE ruta = ?1 AND NOT paquete",
                params![ruta.to_string_lossy()],
                |f| Ok((f.get(0)?, f.get(1)?)),
            )
            .optional()?;
        if let Some((tamano, modificado)) = era
            && let Some(cambiado) = cambiar(&db, &suyo, tamano.cast_unsigned(), modificado)?
        {
            return Ok(Some(cambiado));
        }
        if !se_espera_algo(&db)? {
            return Ok(None);
        }
        let cambios = db.transaction()?;
        // Lo que ya conoce la Biblioteca sigue en su sitio: aquí solo se le pasa lo suyo.
        let hay: bool = cambios.query_row(
            "SELECT EXISTS (SELECT 1 FROM elementos WHERE ruta = ?1)",
            params![ruta.to_string_lossy()],
            |f| f.get(0),
        )?;
        let puesto = aparecer_uno(&cambios, &suyo, !hay)?;
        if let Some(p) = &puesto {
            poner_senas(&cambios, p)?;
        }
        cambios.commit()?;
        Ok(puesto.map(|p| p.quien))
    }
}

/// Los archivos de los que hay algo apuntado, y los que aún se esperaban de otra copia.
fn los_archivos(db: &Connection, suyo: &LoSuyo) -> Result<Vec<Archivo>> {
    let mut con_clave: HashSet<PathBuf> = (suyo.vistos.iter().map(|(c, _)| c))
        .chain(suyo.miradas.iter().map(|m| &m.obra))
        .chain(suyo.como_se_ve.keys())
        .filter_map(|c| claves::ruta_de(c).map(Path::to_owned))
        .collect();
    let leidos: HashSet<&str> = (suyo.lecturas.iter().map(|x| x.clave.as_str()))
        .chain(suyo.apuntes.iter().map(|x| x.clave.as_str()))
        // Los de una enciclopedia van artículo por artículo.
        .map(|c| c.split_once('#').map_or(c, |(archivo, _)| archivo))
        .collect();
    let en_grupo: HashSet<&PathBuf> = suyo.colecciones.iter().flat_map(|g| &g.rutas).collect();
    let mut consulta = db.prepare(
        // `privado` se añadió como texto: sin decir que es un número, no se lee.
        "SELECT ruta, tamano, modificado, anadido, paquete, adulto, CAST(privado AS INTEGER),
             (SELECT cuando FROM favoritos WHERE elemento = elementos.id)
         FROM elementos WHERE tirado = 0",
    )?;
    let filas = consulta.query_map([], |f| {
        Ok(Archivo {
            ruta: PathBuf::from(f.get::<_, String>(0)?),
            tamano: f.get::<_, i64>(1)?.cast_unsigned(),
            modificado: f.get(2)?,
            anadido: f.get(3)?,
            paquete: f.get(4)?,
            adulto: f.get(5)?,
            privado: f.get(6)?,
            favorito: f.get(7)?,
        })
    })?;
    let mut hay = Vec::new();
    for fila in filas {
        let x = fila?;
        let clave = clave_de_lectura(&x.ruta, x.tamano, x.modificado);
        let suya = con_clave.remove(&x.ruta);
        if suya
            || x.favorito.is_some()
            || x.adulto.is_some()
            || x.privado.is_some()
            || en_grupo.contains(&x.ruta)
            || leidos.contains(clave.as_str())
        {
            hay.push(x);
        }
    }
    let mut esperados = db.prepare(
        "SELECT ruta, tamano, modificado, adulto, privado FROM por_aparecer
         WHERE ruta NOT IN (SELECT ruta FROM elementos)",
    )?;
    let esperados = esperados.query_map([], |f| {
        Ok(Archivo {
            ruta: PathBuf::from(f.get::<_, String>(0)?),
            tamano: f.get::<_, i64>(1)?.cast_unsigned(),
            modificado: f.get(2)?,
            adulto: f.get(3)?,
            privado: f.get(4)?,
            ..Archivo::default()
        })
    })?;
    for x in esperados {
        let x = x?;
        con_clave.remove(&x.ruta);
        hay.push(x);
    }
    // Lo que se abrió desde el Finder sin estar en la Biblioteca.
    for ruta in con_clave {
        if crate::salud::volumen_ausente(&ruta).is_some() {
            continue;
        }
        let Ok(datos) = ruta.symlink_metadata() else {
            continue;
        };
        use std::os::unix::fs::MetadataExt as _;
        hay.push(Archivo {
            tamano: datos.len(),
            modificado: datos.mtime(),
            paquete: datos.is_dir(),
            ruta,
            ..Archivo::default()
        });
    }
    // Una ruta que no es texto no cabe en la copia, y macOS no las crea.
    hay.retain(|x| x.ruta.to_str().is_some());
    hay.sort_by(|a, b| a.ruta.cmp(&b.ruta));
    Ok(hay)
}

fn las_canciones(db: &Connection) -> Result<Vec<Audio>> {
    let mut hay: Vec<Audio> = db
        .prepare(
            "SELECT r.ruta, m.tamano, m.modificado, m.anadida, m.propio,
                 o.veces, o.ultima, o.segundo, o.velocidad, o.libro
             FROM (SELECT ruta FROM musica WHERE propio IS NOT NULL
                   UNION SELECT ruta FROM musica_oida UNION SELECT ruta FROM musica_en_lista) r
             LEFT JOIN musica m ON m.ruta = r.ruta LEFT JOIN musica_oida o ON o.ruta = r.ruta",
        )?
        .query_map([], |f| {
            let propio: Option<String> = f.get(4)?;
            Ok(Audio {
                ruta: en_ruta(&f.get::<_, Vec<u8>>(0)?),
                tamano: f
                    .get::<_, Option<i64>>(1)?
                    .unwrap_or_default()
                    .cast_unsigned(),
                modificado: f.get::<_, Option<i64>>(2)?.unwrap_or_default(),
                anadida: f.get::<_, Option<i64>>(3)?.unwrap_or_default(),
                propio: propio
                    .and_then(|p| serde_json::from_str(&p).ok())
                    .filter(|p: &Cambios| !p.vacio()),
                veces: f.get::<_, Option<u32>>(5)?.unwrap_or_default(),
                ultima: f.get::<_, Option<i64>>(6)?.unwrap_or_default(),
                segundo: f.get::<_, Option<f64>>(7)?.unwrap_or_default(),
                velocidad: f.get(8)?,
                libro: f.get(9)?,
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    hay.retain(|x| x.ruta.to_str().is_some());
    Ok(hay)
}

fn las_listas(db: &Connection) -> Result<Vec<DeMusica>> {
    let suyas: Vec<(i64, String, Option<String>)> = db
        .prepare("SELECT id, nombre, reglas FROM musica_lista ORDER BY nombre COLLATE NOCASE, id")?
        .query_map([], |f| Ok((f.get(0)?, f.get(1)?, f.get(2)?)))?
        .collect::<rusqlite::Result<_>>()?;
    let mut dentro =
        db.prepare("SELECT ruta FROM musica_en_lista WHERE lista = ?1 ORDER BY puesto")?;
    let mut hay = Vec::with_capacity(suyas.len());
    for (id, nombre, reglas) in suyas {
        let rutas = dentro
            .query_map([id], |f| Ok(en_ruta(&f.get::<_, Vec<u8>>(0)?)))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        hay.push(DeMusica {
            nombre,
            reglas: reglas.and_then(|r| serde_json::from_str(&r).ok()),
            rutas: rutas.into_iter().filter(|r| r.to_str().is_some()).collect(),
        });
    }
    Ok(hay)
}

fn vale(ruta: &Path) -> bool {
    use std::path::Component;
    ruta.is_absolute()
        && ruta.file_name().is_some()
        && !ruta.components().any(|c| c == Component::ParentDir)
}

/// Lo mismo se escribe miles de veces: se prepara una.
fn hacer(db: &Connection, que: &str, con: &[&dyn rusqlite::ToSql]) -> Result<usize> {
    Ok(db.prepare_cached(que)?.execute(con)?)
}

fn sumar_en(db: &Connection, suyo: &LoSuyo, como: &Como<'_>, ahora: i64) -> Result<Sumado> {
    let mut suyo = suyo.clone();
    suyo.archivos.retain(|x| vale(&x.ruta));
    suyo.canciones.retain(|x| vale(&x.ruta));
    // Lo que aquí está en otra carpeta es lo mismo: lo suyo va con él.
    let aqui = donde_estan(db, &suyo)?;
    if !aqui.is_empty() {
        suyo.mudar(&|r| aqui.get(r).cloned());
    }
    let mut sumado = Sumado::default();
    // Antes que los archivos: dice cuáles son los de por medio.
    for (tabla, marca, suyas) in [
        ("de_adultos", "deducida", &suyo.de_adultos),
        ("privadas", "dudosa", &suyo.privadas),
    ] {
        for (clave, dudosa) in suyas {
            // Una duda de allí no vale para lo que aquí ya se conoce.
            if *dudosa && se_conoce(db, clave)? {
                continue;
            }
            // Sin duda, una columna va vacía y la otra a cero.
            let dicha = match (tabla, dudosa) {
                (_, true) => Some(1),
                ("privadas", false) => Some(0),
                _ => None,
            };
            hacer(
                db,
                &format!("INSERT OR IGNORE INTO {tabla} (clave, {marca}) VALUES (?1, ?2)"),
                params![clave, dicha],
            )?;
        }
    }
    sumar_archivos(db, &suyo, ahora, &mut sumado)?;
    sumar_grupos(db, &suyo, como, &mut sumado)?;
    sumar_lo_visto(db, &suyo, como, &mut sumado)?;
    sumar_lo_leido(db, &suyo, como, &mut sumado)?;
    sumar_obras(db, &suyo, &mut sumado)?;
    sumar_musica(db, &suyo, ahora, &mut sumado)?;
    super::reservadas::pasar_a_los_archivos(db)?;
    Ok(sumado)
}

/// Dónde está aquí lo que en el otro Mac estaba en otra carpeta: se llama igual y mide lo mismo.
fn donde_estan(db: &Connection, suyo: &LoSuyo) -> Result<HashMap<PathBuf, PathBuf>> {
    let mut rutas: HashSet<PathBuf> = HashSet::new();
    let mut por_senas: HashMap<(String, u64), PathBuf> = HashMap::new();
    let mut consulta =
        db.prepare("SELECT ruta, tamano, falta = 0 AND tirado = 0 FROM elementos ORDER BY id")?;
    let filas = consulta.query_map([], |f| {
        let ruta = PathBuf::from(f.get::<_, String>(0)?);
        Ok((ruta, f.get::<_, i64>(1)?.cast_unsigned(), f.get(2)?))
    })?;
    for fila in filas {
        let (ruta, tamano, esta): (PathBuf, u64, bool) = fila?;
        if esta && tamano > 0 {
            por_senas
                .entry((nombre_de(&ruta), tamano))
                .or_insert_with(|| ruta.clone());
        }
        rutas.insert(ruta);
    }
    let sueltos = (suyo.archivos.iter().map(|x| (&x.ruta, x.tamano)))
        .chain(suyo.canciones.iter().map(|x| (&x.ruta, x.tamano)));
    Ok(sueltos
        .filter(|(ruta, _)| !rutas.contains(*ruta))
        .filter_map(|(ruta, tamano)| {
            let a = por_senas.get(&(nombre_de(ruta), tamano))?;
            Some((ruta.clone(), a.clone()))
        })
        .collect())
}

/// ¿Es una descarga o un archivo de los de aquí?
fn se_conoce(db: &Connection, clave: &str) -> Result<bool> {
    Ok(db.query_row(
        "SELECT EXISTS (SELECT 1 FROM downloads WHERE infohash = ?1)
             OR EXISTS (SELECT 1 FROM elementos WHERE ruta = ?1)",
        params![clave],
        |f| f.get(0),
    )?)
}

fn numero_de(db: &Connection, ruta: &Path) -> Result<Option<i64>> {
    Ok(db
        .prepare_cached("SELECT id FROM elementos WHERE ruta = ?1")?
        .query_row(params![ruta.to_string_lossy()], |f| f.get(0))
        .optional()?)
}

fn sumar_archivos(db: &Connection, suyo: &LoSuyo, ahora: i64, sumado: &mut Sumado) -> Result<()> {
    let en_grupo: HashSet<&PathBuf> = suyo.colecciones.iter().flat_map(|g| &g.rutas).collect();
    for x in &suyo.archivos {
        let ruta = x.ruta.to_string_lossy();
        let mut id = numero_de(db, &x.ruta)?;
        let adulto = x.adulto.filter(|a| *a <= 2);
        // De lo que aquí ya se conoce, solo lo que consta.
        let nuevo_aqui = id.is_none();
        let privado = x.privado.filter(|p| *p == 1 || nuevo_aqui && *p == 2);
        if nuevo_aqui {
            hacer(
                db,
                "INSERT INTO por_aparecer (ruta, nombre, tamano, modificado, adulto, privado)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)
                 ON CONFLICT (ruta) DO UPDATE SET adulto = COALESCE(adulto, excluded.adulto),
                     privado = COALESCE(privado, excluded.privado)",
                params![
                    ruta,
                    nombre_de(&x.ruta),
                    x.tamano.cast_signed(),
                    x.modificado,
                    adulto,
                    privado
                ],
            )?;
            // Lo que alguien eligió se enseña aunque falte, como cuando desaparece de este Mac.
            if x.favorito.is_some() || en_grupo.contains(&x.ruta) {
                let nuevo = numero_nuevo(db, "elementos")?;
                hacer(db,
                    "INSERT INTO elementos (id, ruta, paquete, tamano, modificado, anadido, inodo, falta)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, 0, 1)",
                    params![
                        nuevo,
                        ruta,
                        x.paquete,
                        x.tamano.cast_signed(),
                        x.modificado,
                        x.anadido.min(ahora)
                    ],
                )?;
                id = Some(nuevo);
            }
        }
        let espera: bool = db.query_row(
            "SELECT EXISTS (SELECT 1 FROM por_aparecer WHERE ruta = ?1)",
            params![ruta],
            |f| f.get(0),
        )?;
        sumado.esperan += usize::from(espera);
        let Some(id) = id else { continue };
        hacer(
            db,
            "UPDATE elementos SET adulto = COALESCE(adulto, ?2), privado = COALESCE(privado, ?3)
             WHERE id = ?1",
            params![id, adulto, privado],
        )?;
        if let Some(cuando) = x.favorito {
            sumado.favoritos += hacer(
                db,
                "INSERT OR IGNORE INTO favoritos (elemento, cuando) VALUES (?1, ?2)",
                params![id, cuando.min(ahora)],
            )?;
        }
    }
    Ok(())
}

fn sumar_grupos(
    db: &Connection,
    suyo: &LoSuyo,
    como: &Como<'_>,
    sumado: &mut Sumado,
) -> Result<()> {
    for g in &suyo.colecciones {
        let quiere = como.quiero_ver.filter(|_| g.quiero_ver);
        let hay: Option<i64> = db
            .query_row(
                "SELECT id FROM colecciones WHERE id = ?1 OR (nombre = ?2 AND regla IS ?3)
                 ORDER BY id = ?1 DESC, puesto LIMIT 1",
                params![quiere, g.nombre, g.regla],
                |f| f.get(0),
            )
            .optional()?;
        let id = match hay {
            Some(id) => id,
            None => {
                let id = numero_nuevo(db, "colecciones")?;
                hacer(
                    db,
                    "INSERT INTO colecciones (id, nombre, regla, puesto)
                     VALUES (?1, ?2, ?3, (SELECT COALESCE(MAX(puesto), 0) + 1 FROM colecciones))",
                    params![id, g.nombre, g.regla],
                )?;
                sumado.colecciones += 1;
                id
            }
        };
        if g.quiero_ver {
            sumado.quiero_ver = Some(id);
        }
        for ruta in &g.rutas {
            let Some(elemento) = numero_de(db, ruta)? else {
                continue;
            };
            sumado.en_colecciones += hacer(db,
                "INSERT OR IGNORE INTO en_coleccion (coleccion, elemento, puesto)
                 VALUES (?1, ?2, (SELECT COALESCE(MAX(puesto), -1) + 1 FROM en_coleccion WHERE coleccion = ?1))",
                params![id, elemento],
            )?;
        }
    }
    Ok(())
}

fn sumar_lo_visto(
    db: &Connection,
    suyo: &LoSuyo,
    como: &Como<'_>,
    sumado: &mut Sumado,
) -> Result<()> {
    for (clave, v) in &suyo.vistos {
        sumado.vistos += hacer(
            db,
            "INSERT OR IGNORE INTO vistos (clave, visto, cuando, titulo, ruta, infohash, adulto)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                clave,
                v.visto,
                v.cuando,
                v.titulo,
                v.ruta.to_string_lossy(),
                v.descarga,
                v.adulto
            ],
        )?;
    }
    for m in &suyo.miradas {
        if !m.segundo.is_finite() || m.segundo < 0.0 {
            continue;
        }
        let aqui = super::recuerdos::mirada(db, &m.obra)?;
        if (como.aporta)(m, aqui.as_ref()) {
            super::recuerdos::poner_mirada(db, m)?;
            salidas::dudosa(db, De::Miradas, m.obra.as_bytes())?;
            sumado.miradas += 1;
        }
    }
    for (obra, ajustes) in &suyo.como_se_ve {
        hacer(
            db,
            "INSERT OR IGNORE INTO como_se_ve (obra, ajustes) VALUES (?1, ?2)",
            params![obra, ajustes],
        )?;
    }
    Ok(())
}

fn sumar_lo_leido(
    db: &Connection,
    suyo: &LoSuyo,
    como: &Como<'_>,
    sumado: &mut Sumado,
) -> Result<()> {
    for x in &suyo.lecturas {
        // De lo mismo, lo último si no va hacia atrás.
        let puesta = hacer(
            db,
            "INSERT INTO lecturas (clave, parte, de, donde, cuando) VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT (clave) DO UPDATE SET parte = excluded.parte, de = excluded.de,
                 donde = excluded.donde, cuando = excluded.cuando
             WHERE excluded.cuando > lecturas.cuando AND excluded.parte >= lecturas.parte",
            params![x.clave, x.parte, x.de, x.donde, x.cuando],
        )?;
        if puesta > 0 {
            salidas::dudosa(db, De::Lecturas, x.clave.as_bytes())?;
        }
        sumado.lecturas += puesta;
    }
    for x in &suyo.apuntes {
        let aqui: Option<String> = db
            .query_row(
                "SELECT datos FROM apuntes WHERE clave = ?1",
                params![x.clave],
                |f| f.get(0),
            )
            .optional()?;
        let Some(junto) = (como.juntar)(aqui.as_deref(), &x.datos) else {
            continue;
        };
        hacer(
            db,
            "INSERT INTO apuntes (clave, datos, cuando) VALUES (?1, ?2, ?3)
             ON CONFLICT (clave) DO UPDATE SET datos = excluded.datos,
                 cuando = MAX(apuntes.cuando, excluded.cuando)",
            params![x.clave, junto, x.cuando],
        )?;
        salidas::dudosa(db, De::Apuntes, x.clave.as_bytes())?;
        sumado.libros += 1;
    }
    for clave in &suyo.apuntes_privados {
        salidas::privada(db, De::Apuntes, clave.as_bytes())?;
    }
    Ok(())
}

/// Lo que corrige una obra va junto: media corrección de cada Mac diría otra cosa. Las estrellas, aparte.
fn sumar_obras(db: &Connection, suyo: &LoSuyo, sumado: &mut Sumado) -> Result<()> {
    for o in &suyo.obras {
        hacer(
            db,
            "INSERT OR IGNORE INTO obras (clave, preguntada) VALUES (?1, 0)",
            params![o.clave],
        )?;
        let mut puestas = 0;
        if o.corrige() {
            puestas += hacer(
                db,
                "UPDATE obras SET va_con = ?2, titulo = ?3, anio = ?4, autor = ?5, saga = ?6,
                     numero = ?7, elegida = ?8
                 WHERE clave = ?1 AND va_con IS NULL AND titulo IS NULL AND anio IS NULL
                     AND autor IS NULL AND saga IS NULL AND numero IS NULL AND elegida IS NULL",
                params![
                    o.clave, o.va_con, o.titulo, o.anio, o.autor, o.saga, o.numero, o.elegida
                ],
            )?;
        }
        if let Some(estrellas) = o.estrellas.filter(|e| (1..=5).contains(e)) {
            puestas += hacer(
                db,
                "UPDATE obras SET estrellas = ?2 WHERE clave = ?1 AND estrellas IS NULL",
                params![o.clave, estrellas],
            )?;
        }
        sumado.obras += usize::from(puestas > 0);
    }
    Ok(())
}

fn sumar_musica(db: &Connection, suyo: &LoSuyo, ahora: i64, sumado: &mut Sumado) -> Result<()> {
    for x in &suyo.canciones {
        let ruta = en_bytes(&x.ruta);
        // La que aquí no está queda como las que faltan: cuando llegue, sigue siendo ella.
        hacer(
            db,
            "INSERT OR IGNORE INTO musica (ruta, id, tamano, modificado, anadida, falta)
             VALUES (?1, 0, ?2, ?3, ?4, 1)",
            params![
                ruta,
                x.tamano.cast_signed(),
                x.modificado,
                x.anadida.min(ahora)
            ],
        )?;
        let mut puestas = 0;
        if let Some(propio) = &x.propio {
            puestas += hacer(
                db,
                "UPDATE musica SET propio = ?2 WHERE ruta = ?1 AND propio IS NULL",
                params![ruta, serde_json::to_string(propio)?],
            )?;
        }
        if x.oida() && x.segundo.is_finite() && x.velocidad.is_none_or(f64::is_finite) {
            let oidas = hacer(
                db,
                "INSERT INTO musica_oida (ruta, veces, ultima, segundo, velocidad, libro)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)
                 ON CONFLICT (ruta) DO UPDATE SET
                     segundo = CASE WHEN excluded.ultima > musica_oida.ultima
                         AND excluded.segundo > musica_oida.segundo
                         THEN excluded.segundo ELSE musica_oida.segundo END,
                     veces = MAX(musica_oida.veces, excluded.veces),
                     ultima = MAX(musica_oida.ultima, excluded.ultima),
                     velocidad = COALESCE(musica_oida.velocidad, excluded.velocidad),
                     libro = COALESCE(musica_oida.libro, excluded.libro)
                 WHERE excluded.veces > musica_oida.veces OR excluded.ultima > musica_oida.ultima
                     OR (musica_oida.velocidad IS NULL AND excluded.velocidad IS NOT NULL)
                     OR (musica_oida.libro IS NULL AND excluded.libro IS NOT NULL)",
                params![
                    ruta,
                    x.veces,
                    x.ultima.min(ahora),
                    x.segundo,
                    x.velocidad,
                    x.libro
                ],
            )?;
            if oidas > 0 {
                salidas::dudosa(db, De::Oidas, ruta)?;
            }
            puestas += oidas;
        }
        sumado.canciones += usize::from(puestas > 0);
    }
    for l in &suyo.listas {
        let reglas = l.reglas.as_ref().map(serde_json::to_string).transpose()?;
        let hay: Option<i64> = db
            .query_row(
                "SELECT id FROM musica_lista WHERE nombre = ?1 AND reglas IS ?2 ORDER BY id LIMIT 1",
                params![l.nombre, reglas],
                |f| f.get(0),
            )
            .optional()?;
        let id = match hay {
            Some(id) => id,
            None => {
                let id = numero_nuevo(db, "musica_lista")?;
                hacer(
                    db,
                    "INSERT INTO musica_lista (id, nombre, reglas) VALUES (?1, ?2, ?3)",
                    params![id, l.nombre, reglas],
                )?;
                sumado.listas += 1;
                id
            }
        };
        // Una lista puede llevar la misma dos veces: se añaden las que falten de cada una.
        let mut quedan: HashMap<Vec<u8>, usize> = HashMap::new();
        let mut dentro = db.prepare_cached("SELECT ruta FROM musica_en_lista WHERE lista = ?1")?;
        for ruta in dentro.query_map([id], |f| f.get::<_, Vec<u8>>(0))? {
            *quedan.entry(ruta?).or_default() += 1;
        }
        for ruta in l.rutas.iter().filter(|r| vale(r)) {
            let suyas = quedan.entry(en_bytes(ruta).to_vec()).or_default();
            if *suyas > 0 {
                *suyas -= 1;
                continue;
            }
            sumado.en_listas += hacer(db,
                "INSERT INTO musica_en_lista (lista, puesto, ruta)
                 VALUES (?1, (SELECT COALESCE(MAX(puesto), -1) + 1 FROM musica_en_lista WHERE lista = ?1), ?2)",
                params![id, en_bytes(ruta)],
            )?;
        }
    }
    Ok(())
}

/// Uno que se esperaba, con lo que hay que ponerle cuando esté en el índice.
pub(super) struct Puesto {
    pub(super) quien: Aparecido,
    adulto: Option<u8>,
    privado: Option<u8>,
}

fn se_espera_algo(db: &Connection) -> Result<bool> {
    Ok(
        db.query_row("SELECT EXISTS (SELECT 1 FROM por_aparecer)", [], |f| {
            f.get(0)
        })?,
    )
}

/// De lo que se acaba de ver en el disco, lo que se esperaba: lo suyo pasa a su ruta y a su fecha de aquí. `sabido`
/// dice si el índice ya lo tenía. Va antes de apuntarlos.
pub(super) fn aparecer(
    db: &Connection,
    vistos: &[EnDisco],
    sabido: impl Fn(&Path) -> bool,
) -> Result<Vec<Puesto>> {
    if !se_espera_algo(db)? {
        return Ok(Vec::new());
    }
    let mut puestos = Vec::new();
    for v in vistos {
        puestos.extend(aparecer_uno(db, v, !sabido(&v.ruta))?);
    }
    Ok(puestos)
}

fn aparecer_uno(db: &Connection, v: &EnDisco, nuevo: bool) -> Result<Option<Puesto>> {
    type Fila = (String, i64, i64, Option<u8>, Option<u8>);
    let leer = |f: &rusqlite::Row<'_>| -> rusqlite::Result<Fila> {
        Ok((f.get(0)?, f.get(1)?, f.get(2)?, f.get(3)?, f.get(4)?))
    };
    let mut suya: Option<Fila> = db
        .prepare_cached(
            "SELECT ruta, tamano, modificado, adulto, privado FROM por_aparecer WHERE ruta = ?1",
        )?
        .query_row(params![v.ruta.to_string_lossy()], leer)
        .optional()?;
    if suya.is_none() && nuevo && v.tamano > 0 {
        suya = db
            .prepare_cached(
                "SELECT ruta, tamano, modificado, adulto, privado FROM por_aparecer
                 WHERE tamano = ?1 AND nombre = ?2 ORDER BY rowid LIMIT 1",
            )?
            .query_row(params![v.tamano.cast_signed(), nombre_de(&v.ruta)], leer)
            .optional()?
            // Si el de su sitio también está, este es otro igual.
            .filter(|f| Path::new(&f.0).symlink_metadata().is_err());
    }
    let Some((de, tamano, modificado, adulto, privado)) = suya else {
        return Ok(None);
    };
    let de = PathBuf::from(de);
    if de != v.ruta {
        rutas_en(db, &de, &v.ruta)?;
        if v.paquete {
            claves::mover(db, &de, &v.ruta)?;
        } else {
            claves::mover_archivo(db, &de, &v.ruta)?;
        }
        for tabla in ["de_adultos", "privadas"] {
            hacer(
                db,
                &format!("UPDATE OR REPLACE {tabla} SET clave = ?2 WHERE clave = ?1"),
                params![de.to_string_lossy(), v.ruta.to_string_lossy()],
            )?;
        }
    }
    let antes = clave_de_lectura(&de, tamano.cast_unsigned(), modificado);
    let mut ahora = antes.clone();
    // Con otro tamaño es otro archivo en su sitio: por dónde iba el de antes no vale.
    if tamano.cast_unsigned() == v.tamano && modificado != v.modificado {
        ahora = clave_de_lectura(&v.ruta, v.tamano, v.modificado);
        for tabla in ["lecturas", "apuntes"] {
            hacer(
                db,
                &format!(
                    "UPDATE OR IGNORE {tabla} SET clave = ?2 || substr(clave, length(?1) + 1)
                     WHERE clave = ?1 OR (clave >= ?1 || '#' AND clave < ?1 || '$')"
                ),
                params![antes, ahora],
            )?;
        }
    }
    hacer(
        db,
        "DELETE FROM por_aparecer WHERE ruta = ?1",
        params![de.to_string_lossy()],
    )?;
    Ok(Some(Puesto {
        quien: Aparecido {
            de,
            a: v.ruta.clone(),
            antes,
            ahora,
        },
        adulto,
        privado,
    }))
}

/// Un archivo que ha cambiado sin moverse de su sitio, como un libro al que se le corrige la ficha o un PDF en el que se
/// escribe con otra app: por dónde se iba y lo marcado pasan a como es ahora. Los apuntes de un libro no, que van por su
/// texto: se ponen en su sitio al abrirlo. `tamano` y `modificado` son los de antes.
pub(super) fn cambiar(
    db: &Connection,
    v: &EnDisco,
    tamano: u64,
    modificado: i64,
) -> Result<Option<Aparecido>> {
    if (tamano, modificado) == (v.tamano, v.modificado) || v.tamano == 0 {
        return Ok(None);
    }
    let antes = clave_de_lectura(&v.ruta, tamano, modificado);
    let ahora = clave_de_lectura(&v.ruta, v.tamano, v.modificado);
    let sitio = hacer(
        db,
        "UPDATE OR IGNORE lecturas SET clave = ?2 WHERE clave = ?1",
        params![antes, ahora],
    )?;
    let marcas = hacer(
        db,
        "UPDATE OR IGNORE apuntes SET clave = ?2, datos = json_set(datos, '$.mudado', json('true'))
         WHERE clave = ?1 AND json_valid(datos) AND instr(datos, '\"marcas\":') > 0",
        params![antes, ahora],
    )?;
    Ok((sitio + marcas > 0).then(|| Aparecido {
        de: v.ruta.clone(),
        a: v.ruta.clone(),
        antes,
        ahora,
    }))
}

/// Lo que se sabía de él, ahora que está en el índice. Lo que ya conste aquí manda.
pub(super) fn poner_senas(db: &Connection, p: &Puesto) -> Result<()> {
    hacer(
        db,
        "UPDATE elementos SET adulto = COALESCE(adulto, ?2), privado = COALESCE(privado, ?3)
         WHERE ruta = ?1",
        params![p.quien.a.to_string_lossy(), p.adulto, p.privado],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests;
