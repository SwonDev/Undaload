//! Rehace una base SQLite dañada con todo lo que aún se puede leer de ella.
//!
//! SQLite deja de leer una tabla en cuanto pisa una página rota, aunque las demás estén bien. Aquí se
//! leen las páginas una a una: se pierde lo que había en las rotas y nada más. La base original no se
//! cambia por la rehecha hasta tener una copia suya comprobada y la nueva completa y sana.
//!
//! No hay una lista de tablas: se recupera lo que diga la propia base, también lo que añadan otras
//! versiones.

use std::collections::{BTreeMap, HashSet};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use rusqlite::Connection;
use rusqlite::types::Value;

use crate::Result;
use crate::salud::nombre_libre;
use crate::store::{VERSION, crear_esquema};

/// Lo que se ha podido salvar.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rescate {
    /// Dónde queda la base dañada; nada si había desaparecido.
    pub copia: Option<PathBuf>,
    /// Filas recuperadas entre todas las tablas.
    pub filas: usize,
    /// De ellas, las que ya solo estaban en la última copia sana.
    pub de_la_copia: usize,
    /// No falta nada de lo que había.
    pub entera: bool,
}

/// Los archivos que SQLite deja junto a la base mientras escribe en ella.
const LATERALES: [&str; 3] = ["-journal", "-wal", "-shm"];

fn lateral(ruta: &Path, sufijo: &str) -> PathBuf {
    let mut nombre = OsString::from(ruta);
    nombre.push(sufijo);
    nombre.into()
}

/// La última copia sana de la base de `ruta`.
pub(crate) fn copia_sana(ruta: &Path) -> PathBuf {
    ruta.with_extension("copia.db")
}

/// Quien haga una copia sana o cambie la que hay lo coge: una hecha a la vez que se borra algo lo traería de vuelta.
pub(crate) static COPIANDO: Mutex<()> = Mutex::new(());

/// Hace lo mismo en la última copia sana, si la hay. Si no se puede cambiar, se quita: la siguiente sale de la
/// base, donde ya no estará.
///
/// # Errors
/// Si ni se puede cambiar ni quitar.
pub(crate) fn tambien_en_la_copia(
    ruta: &Path,
    hacer: impl FnOnce(&mut Connection) -> Result<()>,
) -> Result<()> {
    let copia = copia_sana(ruta);
    // La que se quedó a medio hacer en un corte.
    drop(Provisional(copia.with_extension("nueva")));
    let Ok(ficha) = copia.symlink_metadata() else {
        return Ok(());
    };
    let hecho = Connection::open(&copia)
        .map_err(Into::into)
        .and_then(|mut db| hacer(&mut db));
    if hecho.is_ok() {
        // Sigue siendo de cuando era: hoy toca otra igual que si no se hubiera tocado.
        if let (Ok(era), Ok(abierta)) = (
            ficha.modified(),
            std::fs::File::options().append(true).open(&copia),
        ) {
            let _ = abierta.set_modified(era);
        }
        return Ok(());
    }
    for sufijo in LATERALES {
        let _ = std::fs::remove_file(lateral(&copia, sufijo));
    }
    match std::fs::remove_file(&copia) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
        _ => Ok(()),
    }
}

/// Borra al salir los archivos a medio hacer.
struct Provisional(PathBuf);

impl Provisional {
    fn nuevo(ruta: PathBuf) -> Self {
        let provisional = Self(ruta);
        provisional.borrar();
        provisional
    }

    fn borrar(&self) {
        let _ = std::fs::remove_file(&self.0);
        for sufijo in LATERALES {
            let _ = std::fs::remove_file(lateral(&self.0, sufijo));
        }
    }
}

impl Drop for Provisional {
    fn drop(&mut self) {
        self.borrar();
    }
}

/// Copia la base si la sesión anterior se cortó mientras escribía. Solo con abrirla, SQLite aplica lo
/// que quedó en el diario y lo borra: si además está dañada, no habría con qué volver atrás.
pub(crate) fn copia_previa(ruta: &Path) -> Option<PathBuf> {
    let cortada = tiene_pendiente(ruta);
    cortada.then(|| apartar_copia(ruta).ok()).flatten()
}

/// Borra una [`copia_previa`] que no ha hecho falta.
pub(crate) fn sobra(copia: PathBuf) {
    drop(Provisional(copia));
}

fn tiene_pendiente(ruta: &Path) -> bool {
    ["-journal", "-wal"]
        .iter()
        .any(|s| std::fs::metadata(lateral(ruta, s)).is_ok_and(|m| m.len() > 0))
}

/// Rehace la base de `ruta`, que nadie puede tener abierta. `previa` es una copia suya ya hecha.
///
/// # Errors
/// Si no se puede copiar, escribir o comprobar algo. La original sigue entonces como estaba.
pub(crate) fn rehacer(ruta: &Path, previa: Option<PathBuf>) -> Result<Rescate> {
    if previa.is_some() {
        return rehacer_con(ruta, previa.as_deref());
    }
    let copia = if ruta.symlink_metadata().is_ok() {
        Some(apartar_copia(ruta)?)
    } else {
        None
    };
    rehacer_con(ruta, copia.as_deref()).inspect_err(|_| {
        // La original no se ha tocado: esta copia sobra, y al reintentarlo se haría otra.
        if let Some(copia) = copia {
            sobra(copia);
        }
    })
}

fn rehacer_con(ruta: &Path, copia: Option<&Path>) -> Result<Rescate> {
    let sana = std::fs::read(copia_sana(ruta)).ok().map(|b| leer(&b, None));
    let danada = match copia {
        Some(copia) => leer(&asentada(ruta, copia)?, sana.as_ref()),
        None => Leida::default(),
    };

    let nueva = Provisional::nuevo(ruta.with_extension("rehecha.db"));
    let hecho = escribir(&nueva.0, &danada, sana.as_ref())?;
    std::fs::File::open(&nueva.0)?.sync_all()?;

    // El diario de la dañada se aplicaría a la nueva: se quita antes de cambiarla.
    let cambiar = || -> std::io::Result<()> {
        for sufijo in LATERALES {
            quitar_si_esta(&lateral(ruta, sufijo))?;
        }
        std::fs::rename(&nueva.0, ruta)
    };
    cambiar().inspect_err(|_| {
        for (copia, sufijo) in copia.iter().flat_map(|c| LATERALES.map(|s| (c, s))) {
            let _ = std::fs::copy(lateral(copia, sufijo), lateral(ruta, sufijo));
        }
    })?;
    if let Some(carpeta) = ruta.parent() {
        let _ = std::fs::File::open(carpeta).and_then(|c| c.sync_all());
    }
    Ok(Rescate {
        copia: copia.map(Path::to_path_buf),
        ..hecho
    })
}

fn quitar_si_esta(ruta: &Path) -> std::io::Result<()> {
    match std::fs::remove_file(ruta) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

/// Copia la base y su diario con un nombre que no use nadie, y comprueba que son iguales.
fn apartar_copia(ruta: &Path) -> Result<PathBuf> {
    let copia = nombre_libre(ruta, "danada");
    let copiar = || -> Result<()> {
        for sufijo in std::iter::once("").chain(LATERALES) {
            let (de, a) = (lateral(ruta, sufijo), lateral(&copia, sufijo));
            if !sufijo.is_empty() && !de.exists() {
                continue;
            }
            std::fs::copy(&de, &a)?;
            std::fs::File::open(&a)?.sync_all()?;
            if crate::hash::sha256_archivo(&de)? != crate::hash::sha256_archivo(&a)? {
                return Err("la copia de la base no salió igual".into());
            }
        }
        Ok(())
    };
    copiar().inspect_err(|_| drop(Provisional(copia.clone())))?;
    Ok(copia)
}

/// El contenido de la base con lo que tuviera pendiente en su diario. SQLite lo aplica al abrirla, así
/// que se hace en otra copia: la apartada se queda como estaba.
fn asentada(ruta: &Path, copia: &Path) -> Result<Vec<u8>> {
    if !tiene_pendiente(copia) {
        return Ok(std::fs::read(copia)?);
    }
    let trabajo = Provisional::nuevo(ruta.with_extension("asentada.db"));
    std::fs::copy(copia, &trabajo.0)?;
    for sufijo in ["-journal", "-wal"] {
        let suyo = lateral(copia, sufijo);
        if suyo.exists() {
            std::fs::copy(suyo, lateral(&trabajo.0, sufijo))?;
        }
    }
    if let Ok(db) = Connection::open(&trabajo.0) {
        // Puede fallar por el propio daño: se lee lo que haya quedado.
        let _ = db.query_row("SELECT count(*) FROM sqlite_master", [], |_| Ok(()));
        let _ = db.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()));
    }
    Ok(std::fs::read(&trabajo.0)?)
}

/// Escribe en `nueva` lo leído de la dañada y, de las tablas a las que les falte algo, lo que
/// conserve la copia sana.
fn escribir(nueva: &Path, danada: &Leida, sana: Option<&Leida>) -> Result<Rescate> {
    let mut db = Connection::open(nueva)?;
    crear_esquema(&db)?;
    let mut hecho = Rescate {
        copia: None,
        filas: 0,
        de_la_copia: 0,
        entera: danada.entera(),
    };
    let mut puestas: BTreeMap<&str, usize> = BTreeMap::new();
    let cambios = db.transaction()?;
    for tabla in danada.tablas.values() {
        let filas = meter(&cambios, tabla)?;
        *puestas.entry(&tabla.nombre).or_default() += filas;
        hecho.filas += filas;
        // Dos con la misma clave: una no ha entrado.
        hecho.entera &= filas == tabla.filas.len();
    }
    for tabla in sana.iter().flat_map(|s| s.tablas.values()) {
        // Un cambio a medias de ayer ya acabó: deshacerlo hoy movería lo que está bien.
        if tabla.nombre == "cambios_a_medias"
            || danada.tablas.get(&tabla.nombre).is_some_and(|t| t.entera)
        {
            continue;
        }
        let filas = meter(&cambios, tabla)?;
        *puestas.entry(&tabla.nombre).or_default() += filas;
        hecho.filas += filas;
        hecho.de_la_copia += filas;
    }
    // Las filas son de la versión de la que vienen: se actualizan como las de cualquier base de antes.
    let version = danada
        .version
        .or(sana.and_then(|s| s.version))
        .unwrap_or_default();
    if hecho.filas > 0 {
        cambios.pragma_update(None, "user_version", version)?;
    }
    cambios.commit()?;

    for (tabla, filas) in puestas {
        let hay: i64 = db.query_row(
            &format!("SELECT count(*) FROM {}", entre_comillas(tabla)),
            [],
            |f| f.get(0),
        )?;
        if usize::try_from(hay) != Ok(filas) {
            return Err(format!("la tabla {tabla} no se copió entera").into());
        }
    }
    if version < VERSION {
        crear_esquema(&db)?;
    }
    let estado: String = db.query_row("PRAGMA integrity_check", [], |f| f.get(0))?;
    if estado != "ok" {
        return Err(format!("la base rehecha no está sana: {estado}").into());
    }
    db.close().map_err(|(_, e)| e)?;
    Ok(hecho)
}

/// Mete las filas de `tabla` que no estén ya. Crea la tabla o las columnas que falten: serán de una
/// versión posterior.
fn meter(db: &Connection, tabla: &Tabla) -> Result<usize> {
    let nombre = entre_comillas(&tabla.nombre);
    let mut hay = columnas_en(db, &tabla.nombre)?;
    if hay.is_empty() {
        db.execute_batch(&tabla.sql)?;
        hay = columnas_en(db, &tabla.nombre)?;
    }
    for columna in &tabla.columnas {
        if !hay.iter().any(|c| c.nombre == columna.nombre) {
            db.execute_batch(&format!(
                "ALTER TABLE {nombre} ADD COLUMN {} {}",
                entre_comillas(&columna.nombre),
                columna.tipo
            ))?;
        }
    }
    let mut metidas = 0;
    for fila in &tabla.filas {
        // Una fila de antes de añadir la última columna no la trae: vale lo de fábrica.
        let columnas: Vec<String> = tabla.columnas[..fila.len()]
            .iter()
            .map(|c| entre_comillas(&c.nombre))
            .collect();
        let huecos = vec!["?"; fila.len()].join(",");
        let mut orden = db.prepare_cached(&format!(
            "INSERT OR IGNORE INTO {nombre} ({}) VALUES ({huecos})",
            columnas.join(",")
        ))?;
        metidas += orden.execute(rusqlite::params_from_iter(fila))?;
    }
    Ok(metidas)
}

fn entre_comillas(nombre: &str) -> String {
    format!("\"{}\"", nombre.replace('"', "\"\""))
}

#[derive(Clone, Debug)]
struct Columna {
    nombre: String,
    tipo: String,
    obligatoria: bool,
    /// Es el número de fila, que no se guarda con las demás.
    es_rowid: bool,
}

impl Columna {
    fn admite(&self, valor: &Value) -> bool {
        if self.es_rowid {
            return *valor == Value::Null;
        }
        match valor {
            Value::Null => !self.obligatoria,
            Value::Integer(_) => self.tipo != "TEXT",
            Value::Real(_) => self.tipo != "TEXT",
            Value::Text(_) => self.tipo != "INTEGER" && self.tipo != "REAL",
            Value::Blob(_) => !["TEXT", "INTEGER", "REAL"].contains(&self.tipo.as_str()),
        }
    }
}

fn columnas_en(db: &Connection, tabla: &str) -> Result<Vec<Columna>> {
    let mut consulta =
        db.prepare("SELECT name, upper(type), \"notnull\", pk FROM pragma_table_info(?1)")?;
    let leidas = consulta
        .query_map([tabla], |f| {
            Ok((
                Columna {
                    nombre: f.get(0)?,
                    tipo: f.get(1)?,
                    obligatoria: f.get(2)?,
                    es_rowid: false,
                },
                f.get::<_, i64>(3)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let claves = leidas.iter().filter(|(_, pk)| *pk > 0).count();
    Ok(leidas
        .into_iter()
        .map(|(c, pk)| Columna {
            es_rowid: pk > 0 && claves == 1 && c.tipo == "INTEGER",
            ..c
        })
        .collect())
}

fn columnas_de(sql: &str, tabla: &str) -> Option<Vec<Columna>> {
    let db = Connection::open_in_memory().ok()?;
    db.execute_batch(sql).ok()?;
    columnas_en(&db, tabla).ok().filter(|c| !c.is_empty())
}

#[derive(Clone, Debug)]
struct Tabla {
    nombre: String,
    sql: String,
    /// Primera página, si se sabe.
    raiz: Option<u32>,
    columnas: Vec<Columna>,
    filas: Vec<Vec<Value>>,
    entera: bool,
}

/// Una base leída página a página.
#[derive(Debug, Default)]
struct Leida {
    tablas: BTreeMap<String, Tabla>,
    /// `user_version`, si la cabecera se entiende.
    version: Option<i64>,
    /// Hay páginas con filas que no se sabe de qué tabla son, o falta la lista de tablas.
    con_huecos: bool,
}

impl Leida {
    fn entera(&self) -> bool {
        !self.con_huecos && !self.tablas.is_empty() && self.tablas.values().all(|t| t.entera)
    }
}

/// Lee `bytes`. De `guia`, una copia anterior de la misma base, solo se toma qué tablas hay y dónde
/// empiezan, si eso ya no se puede leer.
fn leer(bytes: &[u8], guia: Option<&Leida>) -> Leida {
    let paginas = Paginas::de(bytes);
    let mut vistas = HashSet::new();
    let (catalogo, catalogo_entero) = paginas.recorrer(1, &mut vistas);
    let mut leida = Leida {
        version: paginas.version,
        con_huecos: !catalogo_entero,
        ..Leida::default()
    };
    for (_, fila) in catalogo {
        let [
            Value::Text(que),
            Value::Text(nombre),
            _,
            Value::Integer(raiz),
            Value::Text(sql),
        ] = &fila[..]
        else {
            continue;
        };
        if que != "table" || nombre.starts_with("sqlite_") {
            continue;
        }
        let Some(columnas) = columnas_de(sql, nombre) else {
            leida.con_huecos = true;
            continue;
        };
        leida.tablas.insert(
            nombre.clone(),
            Tabla {
                nombre: nombre.clone(),
                sql: sql.clone(),
                raiz: u32::try_from(*raiz).ok(),
                columnas,
                filas: Vec::new(),
                entera: false,
            },
        );
    }
    if !catalogo_entero {
        for tabla in guia.iter().flat_map(|g| g.tablas.values()) {
            leida
                .tablas
                .entry(tabla.nombre.clone())
                .or_insert_with(|| Tabla {
                    filas: Vec::new(),
                    entera: false,
                    ..tabla.clone()
                });
        }
        for tabla in las_de_ahora() {
            leida.tablas.entry(tabla.nombre.clone()).or_insert(tabla);
        }
    }
    for tabla in leida.tablas.values_mut() {
        let Some(raiz) = tabla.raiz else { continue };
        let (filas, entera) = paginas.recorrer(raiz, &mut vistas);
        let leidas = filas.len();
        tabla.filas = filas.into_iter().filter_map(|f| tabla.fila(f)).collect();
        tabla.entera = entera && tabla.filas.len() == leidas;
    }
    leida.recoger_sueltas(&paginas, &vistas);
    leida
}

/// Las tablas de esta versión, para cuando la base ya no dice cuáles tenía.
fn las_de_ahora() -> Vec<Tabla> {
    let leer = || -> Result<Vec<Tabla>> {
        let db = Connection::open_in_memory()?;
        crear_esquema(&db)?;
        let mut consulta = db.prepare(
            "SELECT name, sql FROM sqlite_master WHERE type = 'table' AND name NOT LIKE 'sqlite_%'",
        )?;
        let tablas = consulta
            .query_map([], |f| Ok((f.get(0)?, f.get(1)?)))?
            .collect::<rusqlite::Result<Vec<(String, String)>>>()?;
        tablas
            .into_iter()
            .map(|(nombre, sql)| {
                Ok(Tabla {
                    columnas: columnas_en(&db, &nombre)?,
                    nombre,
                    sql,
                    raiz: None,
                    filas: Vec::new(),
                    entera: false,
                })
            })
            .collect()
    };
    leer().unwrap_or_default()
}

impl Tabla {
    /// Donde se guardan bytes solo se guardan bytes. SQLite dejaría poner otra cosa, y por eso lo que ya se sabe de
    /// quién es no se mira así: solo sirve para no confundir una tabla con otra.
    fn puede_ser_suya(&self, valores: &[Value]) -> bool {
        self.columnas
            .iter()
            .zip(valores)
            .all(|(c, v)| c.tipo != "BLOB" || matches!(v, Value::Blob(_) | Value::Null))
    }

    /// La fila con su número en su sitio, si es de esta tabla.
    fn fila(&self, (numero, mut valores): (i64, Vec<Value>)) -> Option<Vec<Value>> {
        let suyas = self.columnas.get(..valores.len())?;
        if valores.is_empty() || !suyas.iter().zip(&valores).all(|(c, v)| c.admite(v)) {
            return None;
        }
        for (columna, valor) in suyas.iter().zip(&mut valores) {
            if columna.es_rowid {
                *valor = Value::Integer(numero);
            }
        }
        Some(valores)
    }
}

impl Leida {
    /// Páginas con filas a las que no lleva ninguna tabla, porque la página que las apuntaba es una de
    /// las rotas. Se devuelven a su tabla si solo pueden ser de una.
    fn recoger_sueltas(&mut self, paginas: &Paginas, vistas: &HashSet<u32>) {
        let libres = paginas.libres();
        for numero in 2..=paginas.cuantas() {
            if vistas.contains(&numero) || libres.contains(&numero) {
                continue;
            }
            let Some(Pagina::Hoja(filas)) = paginas.pagina(numero) else {
                continue;
            };
            let leidas: Vec<_> = filas.into_iter().flatten().collect();
            if leidas.is_empty() {
                continue;
            }
            // Una fila puede traer menos columnas que su tabla, si es de antes de añadirlas; pero antes
            // se mira cuál tiene justo esas.
            let suya = |justas: bool| {
                let mut posibles = self.tablas.values().filter(|t| {
                    !t.entera
                        && leidas.iter().all(|f| {
                            (!justas || f.1.len() == t.columnas.len())
                                && t.puede_ser_suya(&f.1)
                                && t.fila(f.clone()).is_some()
                        })
                });
                match (posibles.next(), posibles.next()) {
                    (Some(tabla), None) => Ok(tabla.nombre.clone()),
                    (varias, _) => Err(varias.is_some()),
                }
            };
            // Si justo esas las tienen varias, ninguna de más columnas es mejor: sería inventarse la fila.
            let suya = match suya(true) {
                Err(false) => suya(false).ok(),
                fin => fin.ok(),
            };
            match suya.and_then(|nombre| self.tablas.get_mut(&nombre)) {
                Some(tabla) => {
                    let suyas: Vec<_> = leidas.into_iter().filter_map(|f| tabla.fila(f)).collect();
                    tabla.filas.extend(suyas);
                }
                None => self.con_huecos = true,
            }
        }
    }
}

/// Número de fila y valores.
type Fila = (i64, Vec<Value>);

enum Pagina {
    /// Páginas de debajo; `None` donde no se entiende.
    Rama(Vec<Option<u32>>),
    Hoja(Vec<Option<Fila>>),
}

/// El formato está descrito en <https://sqlite.org/fileformat2.html>.
struct Paginas<'a> {
    bytes: &'a [u8],
    tamano: usize,
    /// Lo que aprovecha SQLite de cada una.
    util: usize,
    version: Option<i64>,
    /// Primera página de la lista de las libres.
    primera_libre: u32,
}

impl<'a> Paginas<'a> {
    fn de(bytes: &'a [u8]) -> Self {
        let tamano = match entero(bytes, 16, 2) {
            Some(1) => 65_536,
            Some(n) => n as usize,
            None => 0,
        };
        let sana = bytes.starts_with(b"SQLite format 3\0")
            && tamano.is_power_of_two()
            && (512..=65_536).contains(&tamano)
            && entero(bytes, 56, 4) == Some(1);
        if !sana {
            // Con la cabecera rota se cuenta con lo que usa SQLite de fábrica, que es lo de la app.
            return Self {
                bytes,
                tamano: 4096,
                util: 4096,
                version: None,
                primera_libre: 0,
            };
        }
        Self {
            bytes,
            tamano,
            util: tamano - usize::from(bytes[20]),
            version: entero(bytes, 60, 4).map(|v| v as i64),
            primera_libre: entero(bytes, 32, 4).unwrap_or(0) as u32,
        }
    }

    fn cuantas(&self) -> u32 {
        (self.bytes.len() / self.tamano) as u32
    }

    fn bytes_de(&self, numero: u32) -> Option<&'a [u8]> {
        let desde = (numero.checked_sub(1)? as usize).checked_mul(self.tamano)?;
        self.bytes.get(desde..desde.checked_add(self.util)?)
    }

    /// Todas las filas a las que se llega desde `raiz` y si se ha podido leer todo por el camino.
    fn recorrer(&self, raiz: u32, vistas: &mut HashSet<u32>) -> (Vec<Fila>, bool) {
        let (mut filas, mut entera) = (Vec::new(), true);
        let mut por_ver = vec![Some(raiz)];
        while let Some(numero) = por_ver.pop() {
            let pagina = numero
                .filter(|n| vistas.insert(*n))
                .and_then(|n| self.pagina(n));
            match pagina {
                Some(Pagina::Rama(debajo)) => por_ver.extend(debajo.into_iter().rev()),
                Some(Pagina::Hoja(suyas)) => {
                    for fila in suyas {
                        entera &= fila.is_some();
                        filas.extend(fila);
                    }
                }
                None => entera = false,
            }
        }
        (filas, entera)
    }

    /// Una página de una tabla; nada si no lo es o no se entiende.
    fn pagina(&self, numero: u32) -> Option<Pagina> {
        let p = self.bytes_de(numero)?;
        // La primera empieza con la cabecera del archivo.
        let c = if numero == 1 { 100 } else { 0 };
        let celdas = entero(p, c + 3, 2)? as usize;
        let sitio = |i: usize, tras: usize| {
            let en = entero(p, c + tras + 2 * i, 2)? as usize;
            (en >= c + tras + 2 * celdas).then_some(en)
        };
        match *p.get(c)? {
            0x05 => {
                let mut debajo: Vec<_> = (0..celdas)
                    .map(|i| entero(p, sitio(i, 12)?, 4).map(|n| n as u32))
                    .collect();
                debajo.push(entero(p, c + 8, 4).map(|n| n as u32));
                Some(Pagina::Rama(debajo))
            }
            0x0d => Some(Pagina::Hoja(
                (0..celdas).map(|i| self.fila(p, sitio(i, 8)?)).collect(),
            )),
            _ => None,
        }
    }

    fn fila(&self, p: &[u8], en: usize) -> Option<Fila> {
        let (largo, n) = varint(p, en)?;
        let (numero, m) = varint(p, en + n)?;
        let largo = usize::try_from(largo).ok()?;
        let datos = en + n + m;
        if largo > self.bytes.len() {
            return None;
        }
        let maximo = self.util - 35;
        let aqui = if largo <= maximo {
            largo
        } else {
            let minimo = (self.util - 12) * 32 / 255 - 23;
            let justo = minimo + (largo - minimo) % (self.util - 4);
            if justo <= maximo { justo } else { minimo }
        };
        let mut registro = p.get(datos..datos + aqui)?.to_vec();
        if aqui < largo {
            // Lo que no cabe sigue en otras páginas, cada una con el número de la siguiente.
            let mut otra = entero(p, datos + aqui, 4)? as u32;
            while registro.len() < largo {
                let q = self.bytes_de(otra)?;
                let trozo = (largo - registro.len()).min(self.util - 4);
                registro.extend_from_slice(q.get(4..4 + trozo)?);
                otra = entero(q, 0, 4)? as u32;
            }
            // Tras la última no va ninguna: si dice que sí, esa página está pisada y lo leído no era suyo.
            if otra != 0 {
                return None;
            }
        }
        Some((numero, valores(&registro)?))
    }

    /// Las páginas que SQLite tiene por vacías: llevan filas ya borradas.
    fn libres(&self) -> HashSet<u32> {
        let mut libres = HashSet::new();
        let mut tronco = self.primera_libre;
        while tronco != 0 && libres.insert(tronco) {
            let Some(p) = self.bytes_de(tronco) else {
                break;
            };
            let cuantas = entero(p, 4, 4).unwrap_or(0) as usize;
            libres.extend(
                (0..cuantas.min(self.util / 4))
                    .filter_map(|i| Some(entero(p, 8 + 4 * i, 4)? as u32)),
            );
            tronco = entero(p, 0, 4).unwrap_or(0) as u32;
        }
        libres
    }
}

/// Entero sin signo de `n` bytes, el más alto primero.
fn entero(b: &[u8], en: usize, n: usize) -> Option<u64> {
    let trozo = b.get(en..en.checked_add(n)?)?;
    Some(trozo.iter().fold(0, |v, x| v << 8 | u64::from(*x)))
}

/// Entero de largo variable y los bytes que ocupa.
fn varint(b: &[u8], en: usize) -> Option<(i64, usize)> {
    let mut v = 0_u64;
    for i in 0..9 {
        let x = u64::from(*b.get(en + i)?);
        if i == 8 {
            return Some(((v << 8 | x) as i64, 9));
        }
        v = v << 7 | (x & 0x7f);
        if x < 0x80 {
            return Some((v as i64, i + 1));
        }
    }
    None
}

/// Los valores de un registro, si su cabecera y su contenido cuadran al byte.
fn valores(r: &[u8]) -> Option<Vec<Value>> {
    let (cabecera, mut en) = varint(r, 0)?;
    let cabecera = usize::try_from(cabecera).ok()?;
    let mut dato = cabecera;
    let mut valores = Vec::new();
    while en < cabecera {
        let (tipo, n) = varint(r, en)?;
        en += n;
        let con_signo = |n: usize| {
            let v = entero(r, dato, n)?;
            let sobra = 64 - 8 * n as u32;
            Some((v << sobra) as i64 >> sobra)
        };
        let (valor, largo) = match tipo {
            0 => (Value::Null, 0),
            1..=4 => (Value::Integer(con_signo(tipo as usize)?), tipo as usize),
            5 => (Value::Integer(con_signo(6)?), 6),
            6 => (Value::Integer(con_signo(8)?), 8),
            7 => (Value::Real(f64::from_bits(entero(r, dato, 8)?)), 8),
            8 | 9 => (Value::Integer(tipo - 8), 0),
            12.. => {
                let largo = usize::try_from((tipo - 12) / 2).ok()?;
                let bytes = r.get(dato..dato.checked_add(largo)?)?.to_vec();
                let valor = if tipo % 2 == 0 {
                    Value::Blob(bytes)
                } else {
                    // La app no guarda textos con ceros: es un trozo borrado.
                    Value::Text(
                        String::from_utf8(bytes)
                            .ok()
                            .filter(|t| !t.contains('\0'))?,
                    )
                };
                (valor, largo)
            }
            _ => return None,
        };
        dato += largo;
        valores.push(valor);
    }
    (en == cabecera && dato == r.len()).then_some(valores)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::os::unix::fs::PermissionsExt;

    use super::*;
    use crate::manager::pruebas::Disco;
    use crate::store::{Apertura, Store};

    const PAGINA: usize = 4096;

    struct Banco(PathBuf);

    impl Banco {
        fn nuevo(nombre: &str) -> Self {
            let c = std::env::temp_dir()
                .join(format!("undaload-rescate-{nombre}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&c);
            std::fs::create_dir_all(&c).expect("carpeta");
            Self(c)
        }

        fn base(&self) -> PathBuf {
            self.0.join("undaload.db")
        }

        fn archivos(&self) -> Vec<String> {
            let mut n: Vec<_> = std::fs::read_dir(&self.0)
                .expect("listar")
                .flatten()
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect();
            n.sort();
            n
        }
    }

    impl Drop for Banco {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// Todas menos la que no vuelve de la copia, que tiene su prueba.
    fn tablas(db: &Connection) -> Vec<String> {
        db.prepare("SELECT name FROM sqlite_master WHERE type = 'table' AND name <> 'cambios_a_medias' ORDER BY rowid")
            .expect("tablas")
            .query_map([], |f| f.get(0))
            .expect("tablas")
            .map(|t| t.expect("tabla"))
            .collect()
    }

    /// Llena todas las tablas que haya, sin saber cuáles son: una que se añada mañana entra sola.
    fn llenar(db: &Connection, filas: i64) {
        for tabla in tablas(db) {
            let columnas = columnas_en(db, &tabla).expect("columnas");
            let huecos = vec!["?"; columnas.len()].join(",");
            for i in 1..=filas {
                let valores = columnas
                    .iter()
                    .enumerate()
                    .map(|(n, c)| match c.tipo.as_str() {
                        "INTEGER" => {
                            Value::Integer(i * 3_600 * if i % 7 == 0 { 1 << 30 } else { 1 })
                        }
                        "REAL" => Value::Real(i as f64 + if i % 5 == 0 { 0.0 } else { 0.25 }),
                        // La app solo guarda bytes donde la columna es de bytes.
                        "BLOB" if c.obligatoria || i % 3 != 0 || n == 0 => {
                            // Una ruta siempre cabe en una página.
                            let largo = if i % 40 == 0 && c.nombre != "ruta" {
                                500
                            } else {
                                1
                            };
                            Value::Blob(
                                format!("{tabla} {} {i} é", c.nombre)
                                    .repeat(largo)
                                    .into_bytes(),
                            )
                        }
                        // Alguno no cabe en una página.
                        _ if i % 40 == 0 => {
                            Value::Text(format!("{tabla} {} {i} ñ", c.nombre).repeat(500))
                        }
                        _ if !c.obligatoria && i % 3 == 0 && n > 0 => Value::Null,
                        _ => Value::Text(format!("{tabla} {} {i} é", c.nombre)),
                    });
                db.execute(
                    &format!("INSERT INTO {tabla} VALUES ({huecos})"),
                    rusqlite::params_from_iter(valores),
                )
                .expect("fila");
            }
        }
    }

    type Volcado = BTreeMap<String, BTreeSet<String>>;

    fn volcado(ruta: &Path) -> Volcado {
        let db = Connection::open(ruta).expect("abrir");
        tablas(&db)
            .into_iter()
            .map(|tabla| {
                let mut consulta = db.prepare(&format!("SELECT * FROM {tabla}")).expect("leer");
                let cuantas = consulta.column_count();
                let filas = consulta
                    .query_map([], |f| {
                        (0..cuantas)
                            .map(|i| f.get::<_, Value>(i).map(|v| format!("{v:?}")))
                            .collect::<rusqlite::Result<Vec<_>>>()
                    })
                    .expect("leer")
                    .map(|f| f.expect("fila").join("|"))
                    .collect();
                (tabla, filas)
            })
            .collect()
    }

    fn llena(banco: &Banco, filas: i64) -> (Vec<u8>, Volcado) {
        drop(Store::abrir(&banco.base()).expect("crear"));
        let mut db = Connection::open(banco.base()).expect("abrir");
        let cambios = db.transaction().expect("transacción");
        llenar(&cambios, filas);
        cambios.commit().expect("llenar");
        db.close().expect("cerrar");
        (
            std::fs::read(banco.base()).expect("leer"),
            volcado(&banco.base()),
        )
    }

    fn cuantas(v: &Volcado) -> usize {
        v.values().map(BTreeSet::len).sum()
    }

    /// De cada tabla, la primera fila que no estaba.
    fn inventadas(todo: &Volcado, parte: &Volcado) -> Vec<(String, String)> {
        let nueva = |tabla: &String, filas: &BTreeSet<String>| {
            let antes = todo.get(tabla);
            let una = filas
                .iter()
                .find(|f| antes.is_none_or(|a| !a.contains(*f)))?;
            Some((tabla.clone(), una.chars().take(400).collect()))
        };
        parte.iter().filter_map(|(t, f)| nueva(t, f)).collect()
    }

    fn contiene(todo: &Volcado, parte: &Volcado) -> bool {
        parte
            .iter()
            .all(|(tabla, filas)| todo.get(tabla).is_some_and(|t| t.is_superset(filas)))
    }

    #[test]
    fn se_recuperan_todas_las_tablas_del_esquema() {
        let banco = Banco::nuevo("todas");
        let (bytes, antes) = llena(&banco, 200);
        assert!(antes.values().all(|f| f.len() == 200), "todas llenas");
        let rescate = rehacer(&banco.base(), None).expect("rehacer");
        assert_eq!(volcado(&banco.base()), antes);
        assert_eq!((rescate.filas, rescate.de_la_copia), (cuantas(&antes), 0));
        assert!(rescate.entera);
        let copia = rescate.copia.expect("copia");
        assert_eq!(std::fs::read(copia).expect("copia"), bytes);
        assert_eq!(banco.archivos().len(), 2, "{:?}", banco.archivos());
    }

    /// Se pisa cada página de la base, de una en una: solo se pierde lo que había en ella, y con la
    /// copia del día, nada.
    #[test]
    fn una_pagina_pisada_solo_pierde_lo_suyo() {
        let banco = Banco::nuevo("pisadas");
        let (bytes, antes) = llena(&banco, 41);
        let store = Store::abrir(&banco.base()).expect("abrir");
        store.copiar_si_toca().expect("copiar");
        drop(store);
        let copia = std::fs::read(copia_sana(&banco.base())).expect("copia");
        // Sin la lista de tablas ni una copia, las que se parecen no se pueden distinguir.
        let de_la_lista: HashSet<usize> = Connection::open(banco.base())
            .expect("abrir")
            .prepare("SELECT pageno FROM dbstat WHERE name LIKE 'sqlite_%schema' OR name = 'sqlite_master'")
            .expect("dbstat")
            .query_map([], |f| f.get::<_, i64>(0))
            .expect("dbstat")
            .map(|p| p.expect("página") as usize)
            .collect();
        assert!(de_la_lista.contains(&1));
        for (con_copia, basura, cada) in [(false, 0xAA_u8, 1), (false, 0, 3), (true, 0xAA, 3)] {
            for numero in (2..=bytes.len() / PAGINA).step_by(cada) {
                let mut rota = bytes.clone();
                rota[(numero - 1) * PAGINA..numero * PAGINA].fill(basura);
                std::fs::write(banco.base(), &rota).expect("dañar");
                if con_copia {
                    std::fs::write(copia_sana(&banco.base()), &copia).expect("copia");
                } else {
                    let _ = std::fs::remove_file(copia_sana(&banco.base()));
                }
                let (store, apertura) = Store::abrir_reparando(&banco.base()).expect("abrir");
                assert_eq!(store.dano().expect("mirar"), None);
                drop(store);
                let despues = volcado(&banco.base());
                // SQLite no nota que un trozo de un texto largo se ha quedado a cero.
                assert!(
                    apertura == Apertura::Sana || contiene(&antes, &despues),
                    "página {numero}: hay filas inventadas: {:?}",
                    inventadas(&antes, &despues)
                );
                let perdidas = cuantas(&antes) - cuantas(&despues);
                if con_copia {
                    assert_eq!(perdidas, 0, "página {numero}");
                } else if !de_la_lista.contains(&numero) {
                    assert!(perdidas <= 41, "página {numero}: se pierden {perdidas}");
                }
                match apertura {
                    Apertura::Sana => assert_eq!(perdidas, 0),
                    Apertura::Reparada(r) => {
                        assert!(perdidas == 0 || !r.entera, "página {numero}: no se dice");
                        assert_eq!(r.filas, cuantas(&despues));
                        std::fs::remove_file(r.copia.expect("copia")).expect("copia");
                    }
                    Apertura::DeCero(_) => panic!("página {numero}: de cero"),
                }
            }
        }
    }

    #[test]
    fn con_la_cabecera_rota_no_se_pierde_nada() {
        let banco = Banco::nuevo("cabecera");
        let (mut bytes, antes) = llena(&banco, 100);
        bytes[..100].fill(0);
        std::fs::write(banco.base(), &bytes).expect("dañar");
        assert!(Store::abrir(&banco.base()).is_err());
        let (_, apertura) = Store::abrir_reparando(&banco.base()).expect("abrir");
        assert!(matches!(apertura, Apertura::Reparada(r) if r.filas == cuantas(&antes)));
        // Sin saber de qué versión era, lo dado por limpio se vuelve a mirar.
        let mut despues = volcado(&banco.base());
        for cambia in ["veredictos", "cache_veredictos"] {
            despues.insert(cambia.into(), antes[cambia].clone());
        }
        assert_eq!(despues, antes);
    }

    #[test]
    fn truncada_se_salva_lo_que_queda_y_lo_demas_sale_de_la_copia() {
        let banco = Banco::nuevo("truncada");
        let (bytes, antes) = llena(&banco, 150);
        let store = Store::abrir(&banco.base()).expect("abrir");
        store.copiar_si_toca().expect("copiar");
        drop(store);
        let copia = std::fs::read(copia_sana(&banco.base())).expect("copia diaria");
        for (parte, con_copia) in [(3, false), (2, false), (1, false), (2, true), (0, true)] {
            let queda = bytes.len() / 4 * parte + if parte > 0 { 777 } else { 0 };
            std::fs::write(banco.base(), &bytes[..queda]).expect("cortar");
            if con_copia {
                std::fs::write(copia_sana(&banco.base()), &copia).expect("copia");
            } else {
                let _ = std::fs::remove_file(copia_sana(&banco.base()));
            }
            let (_, apertura) = Store::abrir_reparando(&banco.base()).expect("abrir");
            let Apertura::Reparada(r) = apertura else {
                panic!("{parte}: {apertura:?}");
            };
            let despues = volcado(&banco.base());
            assert!(!r.entera && contiene(&antes, &despues));
            if con_copia {
                assert_eq!(despues, antes, "la copia de hoy lo tiene todo");
                assert!(r.de_la_copia > 0);
            } else {
                assert!(cuantas(&despues) > 0 && r.de_la_copia == 0);
            }
        }
    }

    #[test]
    fn sin_la_primera_pagina_la_copia_dice_que_tablas_habia() {
        let banco = Banco::nuevo("primera");
        let (_, antes) = llena(&banco, 150);
        let store = Store::abrir(&banco.base()).expect("abrir");
        store.copiar_si_toca().expect("copiar");
        store.elegir("nueva", &[7]).expect("después");
        drop(store);
        let ahora = std::fs::read(banco.base()).expect("leer");
        let bytes = [&vec![0xAA; PAGINA][..], &ahora[PAGINA..]].concat();
        std::fs::write(banco.base(), &bytes).expect("dañar");
        let (store, apertura) = Store::abrir_reparando(&banco.base()).expect("abrir");
        assert!(matches!(apertura, Apertura::Reparada(r) if !r.entera));
        assert_eq!(store.seleccion("nueva").expect("leer"), Some(vec![7]));
        store.quitar("nueva").expect("quitar");
        drop(store);
        assert_eq!(volcado(&banco.base()), antes);

        // Sin copia se reconocen las tablas que no se confunden con otra.
        std::fs::remove_file(copia_sana(&banco.base())).expect("copia");
        std::fs::write(banco.base(), &bytes).expect("dañar");
        drop(Store::abrir_reparando(&banco.base()).expect("abrir"));
        let despues = volcado(&banco.base());
        for tabla in ["downloads", "ajustes_torrent", "veredictos", "vistas"] {
            assert!(
                despues[tabla].len() >= 149,
                "{tabla}: {}",
                despues[tabla].len()
            );
        }
    }

    #[test]
    fn sin_nada_legible_se_empieza_de_cero_y_se_guarda_la_danada() {
        let banco = Banco::nuevo("cero");
        for basura in [vec![], vec![0x5A; 100_000], b"<html>no</html>".to_vec()] {
            std::fs::write(banco.base(), &basura).expect("basura");
            let (store, apertura) = Store::abrir_reparando(&banco.base()).expect("abrir");
            let Apertura::DeCero(Some(copia)) = apertura else {
                panic!("{apertura:?}");
            };
            assert_eq!(std::fs::read(copia).expect("copia"), basura);
            store.elegir("x", &[1]).expect("se puede usar");
        }
        // La primera vez no hay nada que contar.
        std::fs::remove_file(banco.base()).expect("quitar");
        let (_, apertura) = Store::abrir_reparando(&banco.base()).expect("abrir");
        assert_eq!(apertura, Apertura::Sana);
    }

    #[test]
    fn si_desaparece_vuelve_de_la_copia() {
        let banco = Banco::nuevo("desaparece");
        let (_, antes) = llena(&banco, 50);
        let store = Store::abrir(&banco.base()).expect("abrir");
        store.copiar_si_toca().expect("copiar");
        drop(store);
        std::fs::remove_file(banco.base()).expect("quitar");
        let (_, apertura) = Store::abrir_reparando(&banco.base()).expect("abrir");
        assert!(matches!(
            apertura,
            Apertura::Reparada(Rescate { copia: None, .. })
        ));
        assert_eq!(volcado(&banco.base()), antes);
    }

    /// Lo escrito en el diario de una sesión que se cortó también cuenta, aunque su final esté roto.
    #[test]
    fn un_wal_danado_da_lo_que_tenia_bien() {
        let banco = Banco::nuevo("wal");
        let (_, antes) = llena(&banco, 100);
        let db = Connection::open(banco.base()).expect("abrir");
        db.query_row("PRAGMA journal_mode = WAL", [], |_| Ok(()))
            .expect("wal");
        db.pragma_update(None, "wal_autocheckpoint", 0)
            .expect("wal");
        for i in 0..40 {
            db.execute(
                "INSERT INTO selecciones VALUES (?1, '[1]')",
                [format!("en el diario {i}")],
            )
            .expect("fila");
        }
        // Como si la app se cortara ahora.
        let otro = Banco::nuevo("wal-cortado");
        let mut wal = std::fs::read(lateral(&banco.base(), "-wal")).expect("wal");
        let mut bytes = std::fs::read(banco.base()).expect("base");
        drop(db);
        let largo = wal.len();
        wal[largo / 2..].fill(0xAA);
        let mitad = bytes.len() / PAGINA / 2 * PAGINA;
        bytes[mitad..mitad + PAGINA].fill(0xAA);
        std::fs::write(otro.base(), &bytes).expect("base");
        std::fs::write(lateral(&otro.base(), "-wal"), &wal).expect("wal");

        let (_, apertura) = Store::abrir_reparando(&otro.base()).expect("abrir");
        let Apertura::Reparada(r) = apertura else {
            panic!("{apertura:?}");
        };
        let despues = volcado(&otro.base());
        let del_diario = despues["selecciones"]
            .iter()
            .filter(|f| f.contains("en el diario"))
            .count();
        assert!((10..40).contains(&del_diario), "{del_diario}");
        assert!(cuantas(&despues) + 60 > cuantas(&antes) + del_diario);
        let copia = r.copia.expect("copia");
        assert_eq!(
            std::fs::read(lateral(&copia, "-wal")).expect("su diario"),
            wal
        );
        assert!(
            !lateral(&otro.base(), "-wal").exists(),
            "no se aplica a la nueva"
        );
    }

    /// Un corte a mitad de escribir deja la base a medias y un diario para deshacerlo: no es un daño.
    #[test]
    fn un_corte_a_mitad_se_deshace_solo() {
        let banco = Banco::nuevo("corte");
        let (_, antes) = llena(&banco, 100);
        let mut db = Connection::open(banco.base()).expect("abrir");
        // Con tan poca memoria escribe en la base antes de terminar.
        db.pragma_update(None, "cache_size", 1).expect("caché");
        let cambios = db.transaction().expect("transacción");
        cambios
            .execute("UPDATE downloads SET nombre = nombre || ' a medias'", [])
            .expect("cambiar");
        let otro = Banco::nuevo("corte-cortado");
        std::fs::copy(banco.base(), otro.base()).expect("base");
        std::fs::copy(
            lateral(&banco.base(), "-journal"),
            lateral(&otro.base(), "-journal"),
        )
        .expect("diario");
        drop(cambios);
        let (_, apertura) = Store::abrir_reparando(&otro.base()).expect("abrir");
        assert_eq!(apertura, Apertura::Sana);
        assert_eq!(volcado(&otro.base()), antes);
    }

    #[test]
    fn si_no_se_puede_copiar_la_original_queda_intacta() {
        let banco = Banco::nuevo("sincopia");
        let (mut bytes, _) = llena(&banco, 60);
        // La de una tabla que los totales no leen: la del medio cambia con cada tabla que se añade.
        let pagina: u32 = Connection::open(banco.base())
            .and_then(|db| {
                let raiz = "SELECT rootpage FROM sqlite_master WHERE name = 'veredictos'";
                db.query_row(raiz, [], |f| f.get(0))
            })
            .expect("página");
        let desde = (pagina as usize - 1) * PAGINA;
        bytes[desde..desde + PAGINA].fill(0xAA);
        std::fs::write(banco.base(), &bytes).expect("dañar");
        let permiso = |modo| {
            std::fs::set_permissions(&banco.0, std::fs::Permissions::from_mode(modo))
                .expect("chmod");
        };
        let en_uso = Store::abrir(&banco.base()).expect("abre aunque esté dañada");
        permiso(0o500);
        assert!(Store::abrir_reparando(&banco.base()).is_err());
        assert!(en_uso.recuperar_base().is_err());
        assert_eq!(std::fs::read(banco.base()).expect("leer"), bytes);
        assert_eq!(banco.archivos(), ["undaload.db"]);
        // La que estaba en uso sigue siendo la suya, no una vacía.
        assert!(en_uso.totales().is_ok());
        permiso(0o700);
        assert!(matches!(
            en_uso.recuperar_base().expect("ahora sí"),
            Some(Apertura::Reparada(_))
        ));
        assert_eq!(en_uso.dano().expect("mirar"), None);
    }

    #[test]
    fn con_el_disco_lleno_la_original_queda_intacta() {
        let banco = Banco::nuevo("lleno");
        let (mut bytes, _) = llena(&banco, 400);
        let mitad = bytes.len() / PAGINA / 2 * PAGINA;
        bytes[mitad..mitad + PAGINA].fill(0xAA);
        let imagen = banco.0.join("disco.dmg");
        let volumen = format!("UndaloadLleno{}", std::process::id());
        let hdiutil = |argumentos: &[&str]| {
            std::process::Command::new("/usr/bin/hdiutil")
                .args(argumentos)
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .status()
                .is_ok_and(|s| s.success())
        };
        let imagen_texto = imagen.to_string_lossy();
        let megas = format!("{}m", bytes.len() * 3 / 1_000_000 + 8);
        assert!(hdiutil(&[
            "create",
            "-size",
            &megas,
            "-fs",
            "HFS+",
            "-volname",
            &volumen,
            &imagen_texto
        ]));
        assert!(hdiutil(&["attach", "-nobrowse", &imagen_texto]));
        let disco = Path::new("/Volumes").join(&volumen);
        let visto = std::panic::catch_unwind(|| {
            let base = disco.join("undaload.db");
            std::fs::write(&base, &bytes).expect("base");
            // Cabe la copia, pero no la nueva; y después, ni la copia.
            let relleno = |libre: u64| {
                let hay = crate::salud::espacio_libre_bytes(&disco).expect("espacio");
                let ruta = disco.join(format!("relleno{libre}"));
                std::fs::write(ruta, vec![1; (hay.saturating_sub(libre)) as usize])
            };
            let mut dichos = Vec::new();
            for libre in [bytes.len() as u64 + 150_000, 60_000] {
                relleno(libre).expect("llenar");
                dichos.push(Store::abrir_reparando(&base).map(drop).is_err());
                dichos.push(std::fs::read(&base).expect("leer") == bytes);
                let restos = std::fs::read_dir(&disco)
                    .expect("listar")
                    .flatten()
                    .filter(|e| e.file_name().to_string_lossy().starts_with("undaload."))
                    .count();
                dichos.push(restos == 1);
            }
            dichos
        });
        assert!(hdiutil(&["detach", "-force", &disco.to_string_lossy()]));
        assert_eq!(visto.expect("prueba"), [true; 6]);
    }

    #[test]
    fn lo_de_otra_version_se_conserva() {
        let banco = Banco::nuevo("version");
        drop(Store::abrir(&banco.base()).expect("crear"));
        let db = Connection::open(banco.base()).expect("abrir");
        db.execute_batch(
            "CREATE TABLE \"del futuro\" (clave TEXT PRIMARY KEY, dato BLOB);
             INSERT INTO \"del futuro\" VALUES ('a', x'0102');
             ALTER TABLE vistas ADD COLUMN brillo REAL NOT NULL DEFAULT 1;
             INSERT INTO vistas VALUES ('h', 1, 2.5, 0, 3, 0.5);
             PRAGMA user_version = 9;",
        )
        .expect("futuro");
        drop(db);
        let r = rehacer(&banco.base(), None).expect("rehacer");
        assert!(r.entera && r.filas == 2, "{r:?}");
        let db = Connection::open(banco.base()).expect("abrir");
        let leido: (Vec<u8>, f64, i64) = db
            .query_row(
                "SELECT (SELECT dato FROM \"del futuro\"), (SELECT brillo FROM vistas),
                 (SELECT user_version FROM pragma_user_version)",
                [],
                |f| Ok((f.get(0)?, f.get(1)?, f.get(2)?)),
            )
            .expect("leer");
        assert_eq!(leido, (vec![1, 2], 0.5, 9));
    }

    #[test]
    fn de_la_copia_no_vuelve_un_cambio_a_medias() {
        let b =
            std::env::temp_dir().join(format!("undaload-rescate-medias-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&b);
        std::fs::create_dir_all(&b).expect("base");
        let ruta = b.join("undaload.db");
        let store = Store::abrir(&ruta).expect("abrir");
        store.elegir("a", &[1]).expect("algo que volver a tener");
        store.empezar_cambio("a", "{}").expect("a medias");
        store.copiar_si_toca().expect("copia");
        drop(store);
        std::fs::remove_file(&ruta).expect("perdida");
        let (store, _) = Store::abrir_reparando(&ruta).expect("rehecha");
        assert_eq!(store.seleccion("a").expect("leer"), Some(vec![1]));
        assert!(store.cambios_a_medias().expect("leer").is_empty());
        let _ = std::fs::remove_dir_all(b);
    }

    /// Bases que creó la app de entonces, con algo en todas sus tablas.
    const DE_ANTES: [(i64, &str); 2] = [
        (0, include_str!("../tests/fixtures/base-version-0.sql")),
        (2, include_str!("../tests/fixtures/base-version-2.sql")),
    ];

    /// Lo que hay en una base, con su esquema.
    fn como_esta(base: &Path) -> (i64, Vec<String>) {
        let db = Connection::open(base).expect("abrir");
        let version = db
            .query_row("PRAGMA user_version", [], |f| f.get(0))
            .expect("versión");
        let mut consulta = db
            .prepare("SELECT sql FROM sqlite_master WHERE sql IS NOT NULL ORDER BY name")
            .expect("esquema");
        let sql = consulta
            .query_map([], |f| f.get(0))
            .expect("esquema")
            .map(|s| s.expect("sql"))
            .collect();
        (version, sql)
    }

    /// Abrirla la actualiza sin perder una fila, y abrirla otra vez no cambia nada más.
    #[test]
    fn una_base_de_verdad_de_antes_se_actualiza_y_lo_conserva_todo() {
        for (version, sql) in DE_ANTES {
            for rehecha in [false, true] {
                let banco = Banco::nuevo(&format!("version-{version}-{rehecha}"));
                let base = banco.base();
                Connection::open(&base)
                    .expect("crear")
                    .execute_batch(sql)
                    .expect("de antes");
                let antes = volcado(&base);
                assert!(antes.values().all(|filas| !filas.is_empty()));
                if rehecha {
                    rehacer(&base, None).expect("rehacer");
                }
                let (store, como) = Store::abrir_reparando(&base).expect("abrir");
                assert_eq!(como, Apertura::Sana);
                assert_eq!(store.dano().expect("mirar"), None);
                let sintel = store.listar().expect("lista").remove(0);
                assert_eq!(sintel.nombre, "Sintel (2010) ñ");
                assert_eq!(sintel.estado, crate::EstadoDescarga::Completada);
                let ajustes = store.ajustes_torrent(&sintel.infohash).expect("ajustes");
                assert_eq!(ajustes.subido, 777);
                assert_eq!(
                    ajustes.regla,
                    crate::store::ReglaCompartir::Propia {
                        ratio: Some(2.0),
                        tiempo: Some(std::time::Duration::from_secs(3_600)),
                    }
                );
                assert_eq!(ajustes.publicos, ["udp://publico.ejemplo.org:80/announce"]);
                assert!(ajustes.nombre.is_none() && ajustes.renombres.is_empty());
                let elegidos = store.seleccion(&sintel.infohash).expect("selección");
                assert_eq!(elegidos, Some(vec![0, 2]));
                // Las columnas de después se pueden usar.
                store
                    .guardar_nombre(&sintel.infohash, "Sintel")
                    .expect("nombre");
                store
                    .empezar_cambio(&sintel.infohash, "{}")
                    .expect("apunte");
                store.olvidar_cambio(&sintel.infohash).expect("olvidar");
                store.guardar_nombre(&sintel.infohash, "").expect("nombre");
                drop(store);

                let despues = volcado(&base);
                for (tabla, filas) in &antes {
                    let ahora = &despues[tabla];
                    match (tabla.as_str(), version) {
                        // Entonces ClamAV daba por limpio sin mirarlo lo que pasaba de 100 MB.
                        ("cache_veredictos", 0) => assert_eq!(ahora.len(), 1, "solo el malware"),
                        ("veredictos", 0) => assert_eq!(ahora.len(), 2, "lo terminado, a repasar"),
                        _ => assert_eq!(ahora.len(), filas.len(), "versión {version}: {tabla}"),
                    }
                }
                let hecha = (como_esta(&base), despues);
                assert_eq!(hecha.0.0, VERSION);
                drop(Store::abrir(&base).expect("otra vez"));
                assert!(
                    (como_esta(&base), volcado(&base)) == hecha,
                    "otra vez, igual"
                );
                let por_repasar = Store::abrir(&base).expect("abrir").por_repasar();
                let repasa = por_repasar.expect("leer").contains(&sintel.infohash);
                assert_eq!(repasa, version == 0);
            }
        }
    }

    /// Una base de antes que no se puede actualizar entera se queda como estaba.
    #[test]
    fn sin_sitio_para_actualizarla_la_base_se_queda_como_estaba() {
        let banco = Banco::nuevo("lleno-antes");
        let disco = Disco::montar(&banco.0);
        for (version, sql) in DE_ANTES {
            let mut faltaba = 0;
            for libre in (0..30).map(|n| n * 4_096) {
                let base = disco.0.join("base.db");
                Connection::open(&base)
                    .expect("crear")
                    .execute_batch(sql)
                    .expect("de antes");
                let antes = como_esta(&base);
                let relleno = disco.llenar(libre);
                let abierta = Store::abrir(&base).is_ok();
                if !abierta {
                    faltaba += 1;
                    assert_eq!(como_esta(&base), antes, "versión {version}, {libre} libres");
                }
                disco.vaciar(&relleno);
                drop(Store::abrir(&base).expect("con sitio"));
                assert_eq!(como_esta(&base).0, VERSION);
                std::fs::remove_file(&base).expect("quitar");
            }
            assert!(
                faltaba > 0,
                "versión {version}: no ha llegado a faltar sitio"
            );
        }
    }

    /// Lo que se espera al abrir la app con 40.000 archivos en la Biblioteca, con la base sana y con una dañada.
    #[test]
    #[ignore = "es una medida: --release y --nocapture"]
    fn cuanto_tarda_en_abrirse_una_base_grande() {
        let base = std::env::temp_dir().join(format!("undaload-abrir-{}", std::process::id()));
        std::fs::create_dir_all(&base).expect("base");
        let ruta = base.join("undaload.db");
        drop(crate::store::Store::abrir(&ruta).expect("crear"));
        let mut db = Connection::open(&ruta).expect("abrir");
        let cambios = db.transaction().expect("cambios");
        for i in 0..40_000 {
            cambios
                .execute(
                    "INSERT INTO elementos (id, ruta, tamano, modificado, anadido, inodo, lectura)
                     VALUES (?1, ?2, 1000, 1700000000, 1700000000, ?1, ?3)",
                    rusqlite::params![
                        i,
                        format!("/yo/Undaload/Series/Serie {}/Capítulo {i} 1080p.mkv", i % 311),
                        format!("{{\"titulo\":\"Capítulo {i}\",\"clase\":\"series\",\"grupo\":\"Serie {}\"}}", i % 311),
                    ],
                )
                .expect("elemento");
        }
        cambios.commit().expect("guardar");
        drop(db);
        for (como, danar) in [("sana", false), ("dañada", true)] {
            if danar {
                use std::os::unix::fs::FileExt as _;
                let f = std::fs::File::options()
                    .write(true)
                    .open(&ruta)
                    .expect("base");
                let medio = f.metadata().expect("mide").len() / 2 / 4096 * 4096;
                f.write_all_at(&[0xA5; 4096], medio).expect("dañar");
            }
            let desde = std::time::Instant::now();
            let (_, como_estaba) = crate::store::Store::abrir_reparando(&ruta).expect("abrir");
            println!("ABRIR: {como}: {:?} ({como_estaba:?})", desde.elapsed());
        }
        let _ = std::fs::remove_dir_all(&base);
    }
}
