//! Una copia de la Biblioteca en otro disco. Queda como archivos corrientes, que se abren en el Finder sin Undaload.
//!
//! Dentro de su carpeta hay dos: la Biblioteca como está ahora, y las versiones anteriores, por fecha: lo que se ha
//! cambiado o quitado aquí se guarda allí entero, y solo se tira lo más viejo si hace falta sitio y ha pasado un mes.
//!
//! No hay nada apuntado aparte: lo que falta sale de comparar tamaños y fechas, así que la copia vale aunque la app se
//! instale de nuevo o el disco pase por otro Mac. De lo que hoy no se puede mirar, porque su disco no está o macOS no deja,
//! no se deduce que falte.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs::File;
use std::io::{self, ErrorKind, Read as _, Write as _};
use std::os::fd::AsRawFd as _;
use std::os::macos::fs::MetadataExt as _;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use undaload_compartir::raiz::EN_LA_NUBE;
use unicode_normalization::UnicodeNormalization as _;

use crate::abridor::Marcha;
use crate::iguales::{enlace_vale, se_pasa};
use crate::salud::espacio_libre_bytes;

/// Dice de quién es la carpeta y cómo se llaman las de dentro.
const SENAS: &str = ".undaload-copia.json";
/// Lo que se está poniendo. Al acabar se borra; si está al empezar, lo que nombra se comprueba leyéndolo.
const A_MEDIAS: &str = ".undaload-copia-a-medias";
/// Donde se copia cada archivo antes de ponerlo en su sitio.
const DE_PASO: &str = ".undaload-copia-de-paso";
/// Lo que se deja libre en el disco.
const RESPIRO: u64 = 256 << 20;
/// Hay discos que redondean la hora de los archivos a dos segundos.
const REDONDEO: i64 = 2;

/// Algo que se copia: una carpeta con todo lo suyo, o un archivo.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fuente {
    pub de: PathBuf,
    /// Dónde va en la copia, sin salir de ella: «Películas», «Descargas/Sintel.mkv».
    pub a: String,
}

/// Lo que se copia.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Lista {
    pub fuentes: Vec<Fuente>,
    /// De ello, lo que se queda fuera: lo privado y lo que el análisis no ha dado por bueno.
    pub fuera: BTreeSet<PathBuf>,
}

/// Las fechas de una vez, ya escritas: «2026-12-29 07.40».
#[derive(Clone, Copy, Debug)]
pub struct Cuando<'a> {
    pub ahora: &'a str,
    /// Desde aquí no se tira ninguna versión, aunque falte sitio.
    pub guarda_desde: &'a str,
}

/// Por qué no puede ser esa carpeta.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoVale {
    /// Está en el mismo disco que la Biblioteca: si falla, se pierden las dos.
    MismoDisco,
    /// Está dentro de la Biblioteca, o al revés.
    Dentro,
    NoSePuede,
}

/// Por qué algo no se ha copiado. Lo que ya hubiera de ello en la copia se queda.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum NoPasa {
    EnLaNube,
    /// Un enlace que lleva fuera, o un disco que no los admite.
    Enlace,
    /// Ese disco no admite el nombre.
    Nombre,
    /// Ese disco no admite archivos tan grandes.
    Grande,
    NoSeLee,
    /// Hay otro igual que solo cambia en las mayúsculas.
    DosIguales,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Resumen {
    pub nuevos: usize,
    /// De ellos, los que ya estaban y han cambiado.
    pub cambiados: usize,
    /// Solo han cambiado de sitio: no se copian otra vez.
    pub movidos: usize,
    /// Lo que se ha quitado aquí y está en las versiones anteriores.
    pub apartados: usize,
    pub bytes: u64,
    /// Versiones de hace más de un mes que se han tirado para hacer sitio.
    pub tiradas: usize,
    pub no_pasan: BTreeMap<String, NoPasa>,
    /// Algo cambiaba mientras se copiaba: la próxima vez.
    pub luego: usize,
}

/// Cómo ha acabado.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Fin {
    /// Está todo.
    Entera(Resumen),
    /// No cabe todo: faltan esos bytes.
    SinSitio(u64, Resumen),
    /// El disco se ha quitado o ha fallado a mitad. Lo copiado vale.
    SeHaIdo(Resumen),
    /// La ha parado la persona.
    Parada(Resumen),
}

/// La carpeta de la copia.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Copia {
    ruta: PathBuf,
    senas: Senas,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Senas {
    id: String,
    /// La Biblioteca como está ahora.
    actual: String,
    versiones: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Que {
    Archivo { tamano: u64, fecha: i64 },
    Enlace(String),
}

impl Que {
    fn tamano(&self) -> u64 {
        match self {
            Self::Archivo { tamano, .. } => *tamano,
            Self::Enlace(_) => 0,
        }
    }

    fn es_como(&self, otro: &Self) -> bool {
        match (self, otro) {
            (
                Self::Archivo {
                    tamano: a,
                    fecha: x,
                },
                Self::Archivo {
                    tamano: b,
                    fecha: y,
                },
            ) => a == b && x.abs_diff(*y) <= REDONDEO.unsigned_abs(),
            (Self::Enlace(a), Self::Enlace(b)) => a == b,
            _ => false,
        }
    }
}

#[derive(Clone, Debug)]
struct Cosa {
    sitio: PathBuf,
    /// Cómo se llama en la copia, con sus mayúsculas.
    ruta: String,
    que: Que,
}

/// Como lo compara un disco que no distingue mayúsculas ni de cuántas letras es una tilde.
fn clave(ruta: &str) -> String {
    ruta.nfc().collect::<String>().to_lowercase()
}

fn dentro_de(ruta: &str, carpeta: &str) -> bool {
    ruta.strip_prefix(carpeta)
        .is_some_and(|r| r.is_empty() || r.starts_with('/'))
}

/// Lo que se ha visto al recorrer.
#[derive(Default)]
struct Visto<'a> {
    fuera: Option<&'a BTreeSet<PathBuf>>,
    /// Por su clave.
    hay: BTreeMap<String, Cosa>,
    no_pasan: BTreeMap<String, NoPasa>,
    /// De lo de dentro de estas no se sabe nada.
    a_ciegas: Vec<String>,
}

impl Visto<'_> {
    fn recorrer(&mut self, sitio: &Path, ruta: &str, seguir: &dyn Fn() -> bool) {
        if !seguir() {
            self.a_ciegas.push(clave(ruta));
            return;
        }
        let Ok(hay) = std::fs::read_dir(sitio) else {
            self.a_ciegas.push(clave(ruta));
            return;
        };
        for uno in hay {
            let Ok(uno) = uno else {
                self.a_ciegas.push(clave(ruta));
                return;
            };
            let nombre = uno.file_name();
            let Some(nombre) = nombre.to_str() else {
                let suya = format!("{ruta}/{}", nombre.to_string_lossy());
                self.no_pasan.insert(suya, NoPasa::Nombre);
                continue;
            };
            let suya = if ruta.is_empty() {
                nombre.to_owned()
            } else {
                format!("{ruta}/{nombre}")
            };
            self.uno(&uno.path(), suya, seguir);
        }
    }

    fn uno(&mut self, sitio: &Path, ruta: String, seguir: &dyn Fn() -> bool) {
        let fuera = self.fuera.is_some_and(|f| f.contains(sitio));
        if fuera || !se_pasa(&ruta) || crate::veto::alguno([ruta.as_str()]) {
            return;
        }
        let datos = match sitio.symlink_metadata() {
            Ok(datos) => datos,
            Err(e) if e.kind() == ErrorKind::NotFound => return,
            Err(_) => {
                self.no_pasan.insert(ruta, NoPasa::NoSeLee);
                return;
            }
        };
        let que = if datos.is_dir() {
            return self.recorrer(sitio, &ruta, seguir);
        } else if datos.is_symlink() {
            let a = std::fs::read_link(sitio).ok();
            match a.as_deref().and_then(Path::to_str) {
                Some(a) if enlace_vale(&ruta, a) => Ok(Que::Enlace(a.to_owned())),
                _ => Err(NoPasa::Enlace),
            }
        } else if datos.st_flags() & EN_LA_NUBE != 0 {
            Err(NoPasa::EnLaNube)
        } else if datos.is_file() {
            Ok(Que::Archivo {
                tamano: datos.len(),
                fecha: datos.st_mtime(),
            })
        } else {
            Err(NoPasa::NoSeLee)
        };
        match que {
            Ok(que) => {
                let k = clave(&ruta);
                if self.hay.contains_key(&k) {
                    self.no_pasan.insert(ruta, NoPasa::DosIguales);
                    return;
                }
                let sitio = sitio.to_owned();
                self.hay.insert(k, Cosa { sitio, ruta, que });
            }
            Err(no) => {
                self.no_pasan.insert(ruta, no);
            }
        }
    }
}

/// Por qué se deja una copia a mitad.
enum Corta {
    SeHaIdo,
    Parada,
}

impl Copia {
    /// Prepara una nueva dentro de `en`, que es de otro disco. `nombres`: la carpeta, la de ahora y la de las versiones.
    ///
    /// # Errors
    /// Si ahí no puede estar.
    pub fn crear(en: &Path, nombres: [&str; 3], biblioteca: &[PathBuf]) -> Result<Self, NoVale> {
        use std::os::unix::fs::MetadataExt as _;
        let en = en.canonicalize().map_err(|_| NoVale::NoSePuede)?;
        let suyo = en.metadata().map_err(|_| NoVale::NoSePuede)?.dev();
        for b in biblioteca {
            let Ok(b) = b.canonicalize() else { continue };
            if en.starts_with(&b) || b.starts_with(&en) {
                return Err(NoVale::Dentro);
            }
            // Las pruebas no tienen otro disco.
            let el_mismo = b.metadata().is_ok_and(|m| m.dev() == suyo) || mismo_disco(&en, &b);
            if !cfg!(test) && el_mismo {
                return Err(NoVale::MismoDisco);
            }
        }
        let [carpeta, actual, versiones] = nombres;
        let ruta = en.join(carpeta);
        // La de antes, si la persona vuelve a elegir el mismo sitio: se sigue con ella.
        if let Some(copia) = Self::leer(&ruta) {
            return Ok(copia);
        }
        let ruta = libre(ruta);
        let senas = Senas {
            id: al_azar(),
            actual: actual.to_owned(),
            versiones: versiones.to_owned(),
        };
        let copia = Self { ruta, senas };
        copia.estrenar().map_err(|_| NoVale::NoSePuede)?;
        Ok(copia)
    }

    fn estrenar(&self) -> io::Result<()> {
        std::fs::create_dir_all(self.actual())?;
        let senas = serde_json::to_vec_pretty(&self.senas)?;
        let mut a = File::create(self.ruta.join(SENAS))?;
        a.write_all(&senas)?;
        a.sync_all()
    }

    fn leer(ruta: &Path) -> Option<Self> {
        let senas = std::fs::read(ruta.join(SENAS)).ok()?;
        let senas: Senas = serde_json::from_slice(&senas).ok()?;
        // Son nombres de carpeta, y el archivo lo puede haber tocado cualquiera.
        let suelto = |n: &str| !n.is_empty() && !n.contains('/') && !n.starts_with('.');
        (suelto(&senas.actual) && suelto(&senas.versiones) && senas.actual != senas.versiones).then(
            || Self {
                ruta: ruta.to_owned(),
                senas,
            },
        )
    }

    /// La que tiene ese `id`, si su disco está puesto: donde estaba o, si macOS lo ha puesto con otro nombre, en el mismo
    /// sitio de otro disco. Lee del disco.
    #[must_use]
    pub fn buscar(id: &str, donde: &Path, discos: &[PathBuf]) -> Option<Self> {
        let es = |ruta: &Path| Self::leer(ruta).filter(|c| c.senas.id == id);
        es(donde).or_else(|| {
            let dentro: PathBuf = donde
                .strip_prefix("/Volumes")
                .ok()?
                .components()
                .skip(1)
                .collect();
            discos.iter().find_map(|d| es(&d.join(&dentro)))
        })
    }

    #[must_use]
    pub fn id(&self) -> &str {
        &self.senas.id
    }

    #[must_use]
    pub fn ruta(&self) -> &Path {
        &self.ruta
    }

    /// La Biblioteca como está ahora.
    #[must_use]
    pub fn actual(&self) -> PathBuf {
        self.ruta.join(&self.senas.actual)
    }

    #[must_use]
    pub fn versiones(&self) -> PathBuf {
        self.ruta.join(&self.senas.versiones)
    }

    fn esta(&self) -> bool {
        Self::leer(&self.ruta).is_some_and(|c| c.senas.id == self.senas.id)
    }

    /// Pone la copia al día. Bloquea lo que tarde; `marcha` dice cuánto va y deja pararla.
    #[must_use]
    pub fn hacer(&self, lista: &Lista, cuando: Cuando<'_>, marcha: &Marcha) -> Fin {
        let mut r = Resumen::default();
        let mut faltan = 0;
        match self.paso_a_paso(lista, cuando, marcha, (&mut r, &mut faltan)) {
            Ok(()) if faltan > 0 => Fin::SinSitio(faltan, r),
            Ok(()) => Fin::Entera(r),
            Err(Corta::Parada) => Fin::Parada(r),
            Err(Corta::SeHaIdo) => Fin::SeHaIdo(r),
        }
    }

    fn paso_a_paso(
        &self,
        lista: &Lista,
        cuando: Cuando<'_>,
        marcha: &Marcha,
        (r, faltan): (&mut Resumen, &mut u64),
    ) -> Result<(), Corta> {
        if !self.esta() {
            return Err(Corta::SeHaIdo);
        }
        let seguir = || !marcha.parada();
        let _ = std::fs::remove_dir_all(self.ruta.join(DE_PASO));
        let mut aqui = Visto {
            fuera: Some(&lista.fuera),
            ..Visto::default()
        };
        for f in &lista.fuentes {
            match f.de.symlink_metadata() {
                Ok(m) if m.is_dir() => aqui.recorrer(&f.de, &f.a, &seguir),
                Ok(_) => aqui.uno(&f.de, f.a.clone(), &seguir),
                // Su disco no está, o lo acaban de quitar: lo sabrá quien haga la lista la próxima vez.
                Err(_) => aqui.a_ciegas.push(clave(&f.a)),
            }
        }
        let mut alli = Visto::default();
        alli.recorrer(&self.actual(), "", &seguir);
        if !seguir() {
            return Err(Corta::Parada);
        }
        if !alli.a_ciegas.is_empty() && !self.esta() {
            return Err(Corta::SeHaIdo);
        }
        r.no_pasan = std::mem::take(&mut aqui.no_pasan);
        let no_pasan: BTreeSet<String> = r.no_pasan.keys().map(|k| clave(k)).collect();
        let dudosos = self.dudosos();
        let mut por_copiar = Vec::new();
        for (k, c) in &aqui.hay {
            let igual = alli.hay.get(k).is_some_and(|a| {
                a.que.es_como(&c.que) && (!dudosos.contains(k) || lo_mismo(&c.sitio, &a.sitio))
            });
            if !igual {
                por_copiar.push((k, c));
            }
        }
        // Lo que está en la copia y aquí ya no, si aquí se ha podido mirar.
        let mut sobran: BTreeMap<&String, &Cosa> = alli
            .hay
            .iter()
            .filter(|(k, _)| {
                !aqui.hay.contains_key(*k)
                    && !no_pasan.contains(*k)
                    && !aqui.a_ciegas.iter().any(|c| dentro_de(k, c))
            })
            .collect();
        let mut diario = Diario::abrir(&self.ruta).map_err(|_| Corta::SeHaIdo)?;
        por_copiar = self.recolocar(por_copiar, &alli, &mut sobran, r)?;
        let versiones = self.versiones().join(cuando.ahora);
        for c in sobran.values() {
            match guardar(c, &versiones) {
                Ok(()) => r.apartados += 1,
                Err(_) if !self.esta() => return Err(Corta::SeHaIdo),
                Err(e) => {
                    r.no_pasan.insert(c.ruta.clone(), por_que(&e));
                }
            }
        }
        // Donde había una carpeta puede ir ahora un archivo con su nombre.
        self.sin_huecos();
        marcha.empezar(por_copiar.iter().map(|(_, c)| c.que.tamano()).sum());
        for (k, c) in por_copiar {
            if marcha.parada() {
                return Err(Corta::Parada);
            }
            let mide = c.que.tamano();
            let antes = marcha.hecho();
            if !self.hacer_sitio(mide, cuando.guarda_desde, r) {
                *faltan += mide;
                marcha.va_por(antes + mide);
                continue;
            }
            let habia = alli.hay.get(k);
            match self.uno(c, habia, &versiones, &mut diario, marcha) {
                Ok(true) => {
                    r.nuevos += 1;
                    r.cambiados += usize::from(habia.is_some());
                    r.bytes += mide;
                }
                Ok(false) => r.luego += 1,
                Err(_) if marcha.parada() => return Err(Corta::Parada),
                Err(_) if !self.esta() => return Err(Corta::SeHaIdo),
                Err(e) if e.kind() == ErrorKind::StorageFull => *faltan += mide,
                Err(e) => {
                    r.no_pasan.insert(c.ruta.clone(), por_que(&e));
                }
            }
            marcha.va_por(antes + mide);
        }
        self.sin_huecos();
        diario.cerrar().map_err(|_| Corta::SeHaIdo)
    }

    /// Lo que la vez pasada se quedó sin asegurar.
    fn dudosos(&self) -> BTreeSet<String> {
        let dicho = std::fs::read(self.ruta.join(A_MEDIAS)).unwrap_or_default();
        let dicho = String::from_utf8_lossy(&dicho);
        dicho.split('\0').map(clave).collect()
    }

    /// Lo que solo ha cambiado de sitio se mueve también allí. Devuelve lo que sí hay que copiar.
    fn recolocar<'a>(
        &self,
        por_copiar: Vec<(&'a String, &'a Cosa)>,
        alli: &Visto<'_>,
        sobran: &mut BTreeMap<&String, &Cosa>,
        r: &mut Resumen,
    ) -> Result<Vec<(&'a String, &'a Cosa)>, Corta> {
        /// Dos pequeños y del mismo segundo pueden ser distintos.
        const GRANDE: u64 = 1 << 20;
        let nombre = |ruta: &str| clave(ruta.rsplit('/').next().unwrap_or(ruta));
        let mut por_tamano: HashMap<u64, Vec<String>> = HashMap::new();
        for (k, c) in sobran.iter() {
            por_tamano
                .entry(c.que.tamano())
                .or_default()
                .push((*k).clone());
        }
        let mut quedan = Vec::new();
        for (k, c) in por_copiar {
            let suyos = por_tamano.get_mut(&c.que.tamano());
            let cual = suyos.filter(|_| !alli.hay.contains_key(k)).and_then(|s| {
                let i = s.iter().position(|v| {
                    let otro = &alli.hay[v];
                    c.que.es_como(&otro.que)
                        && (c.que.tamano() >= GRANDE || nombre(&c.ruta) == nombre(&otro.ruta))
                })?;
                Some(s.swap_remove(i))
            });
            let Some(cual) = cual else {
                quedan.push((k, c));
                continue;
            };
            let a = self.actual().join(&c.ruta);
            if poner(&alli.hay[&cual].sitio, &a).is_ok() {
                sobran.remove(&cual);
                r.movidos += 1;
            } else if self.esta() {
                quedan.push((k, c));
            } else {
                return Err(Corta::SeHaIdo);
            }
        }
        Ok(quedan)
    }

    /// Copia uno. Dice que no si cambiaba mientras.
    fn uno(
        &self,
        c: &Cosa,
        habia: Option<&Cosa>,
        versiones: &Path,
        diario: &mut Diario,
        marcha: &Marcha,
    ) -> io::Result<bool> {
        let de_paso = self.ruta.join(DE_PASO);
        std::fs::create_dir_all(&de_paso)?;
        let de_paso = de_paso.join("uno");
        let _ = std::fs::remove_file(&de_paso);
        match &c.que {
            Que::Enlace(a) => std::os::unix::fs::symlink(a, &de_paso)?,
            Que::Archivo { .. } => {
                crate::restos::copiar(&c.sitio, &de_paso, Some(marcha))?;
                let hecho = File::open(&de_paso)?;
                // SAFETY: el descriptor está abierto mientras dura la llamada.
                if unsafe { libc::fsync(hecho.as_raw_fd()) } != 0 {
                    return Err(io::Error::last_os_error());
                }
                let ahora = Que::Archivo {
                    tamano: c.sitio.symlink_metadata()?.len(),
                    fecha: c.sitio.symlink_metadata()?.st_mtime(),
                };
                if ahora != c.que || hecho.metadata()?.len() != c.que.tamano() {
                    let _ = std::fs::remove_file(&de_paso);
                    return Ok(false);
                }
            }
        }
        diario.va(&c.ruta)?;
        if let Some(habia) = habia {
            guardar(habia, versiones)?;
        }
        poner(&de_paso, &self.actual().join(&c.ruta))?;
        Ok(true)
    }

    /// ¿Cabe? Si no, tira las versiones más viejas que ya se pueden tirar.
    fn hacer_sitio(&self, hacen_falta: u64, guarda_desde: &str, r: &mut Resumen) -> bool {
        // De un disco que no dice lo que le queda, lo dirá él al llenarse.
        let cabe = || {
            espacio_libre_bytes(&self.ruta).is_none_or(|l| l >= hacen_falta.saturating_add(RESPIRO))
        };
        self.hacer_sitio_hasta(&cabe, guarda_desde, r)
    }

    fn hacer_sitio_hasta(
        &self,
        cabe: &dyn Fn() -> bool,
        guarda_desde: &str,
        r: &mut Resumen,
    ) -> bool {
        if cabe() {
            return true;
        }
        let hay = std::fs::read_dir(self.versiones()).into_iter().flatten();
        let mut viejas: Vec<PathBuf> = hay
            .filter_map(Result::ok)
            .filter(|v| {
                let nombre = v.file_name();
                es_fecha(&nombre.to_string_lossy()) && *nombre.to_string_lossy() < *guarda_desde
            })
            .map(|v| v.path())
            .collect();
        viejas.sort();
        for vieja in viejas {
            if std::fs::remove_dir_all(&vieja).is_ok() {
                r.tiradas += 1;
            }
            if cabe() {
                return true;
            }
        }
        false
    }

    /// Quita las carpetas que se han quedado sin nada.
    fn sin_huecos(&self) {
        fn mirar(carpeta: &Path) {
            for uno in std::fs::read_dir(carpeta).into_iter().flatten().flatten() {
                if uno.file_type().is_ok_and(|t| t.is_dir()) {
                    mirar(&uno.path());
                    // Con algo dentro, macOS no la quita.
                    if std::fs::remove_dir(uno.path()).is_err()
                        && let Some(suya) = juntas(&uno.path())
                    {
                        let _ = std::fs::remove_dir(suya);
                    }
                }
            }
        }
        let _ = std::fs::remove_dir_all(self.ruta.join(DE_PASO));
        mirar(&self.actual());
    }
}

/// Dos partes de un disco también se pierden juntas: «/dev/disk3s1» y «/dev/disk3s5» son del mismo.
fn mismo_disco(uno: &Path, otro: &Path) -> bool {
    let disco = |ruta: &Path| {
        let de = crate::volumenes::de(ruta)?.origen;
        el_disco(&de).map(str::to_owned)
    };
    disco(uno).is_some_and(|d| disco(otro) == Some(d))
}

fn el_disco(origen: &str) -> Option<&str> {
    let n = origen.strip_prefix("/dev/disk")?;
    let n = n.find(|c: char| !c.is_ascii_digit()).unwrap_or(n.len());
    origen.get(.."/dev/disk".len() + n)
}

fn al_azar() -> String {
    let mut suyo = [0_u8; 16];
    // SAFETY: escribe justo lo que mide, y no falla.
    unsafe { libc::arc4random_buf(suyo.as_mut_ptr().cast(), suyo.len()) };
    suyo.iter().map(|b| format!("{b:02x}")).collect()
}

/// «2026-12-29 07.40»: solo se tira lo que ha hecho la app.
fn es_fecha(nombre: &str) -> bool {
    nombre.len() >= 16
        && nombre.bytes().take(16).enumerate().all(|(i, b)| match i {
            4 | 7 => b == b'-',
            10 => b == b' ',
            13 => b == b'.',
            _ => b.is_ascii_digit(),
        })
}

/// Pone algo en un sitio del mismo disco, con las carpetas que haga falta y sin pisar nada.
fn poner(de: &Path, a: &Path) -> io::Result<()> {
    if let Some(carpeta) = a.parent() {
        std::fs::create_dir_all(carpeta)?;
    }
    if a.symlink_metadata().is_ok() {
        return Err(ErrorKind::AlreadyExists.into());
    }
    std::fs::rename(de, a).or_else(|e| match juntas(de) {
        Some(de) if e.kind() == ErrorKind::NotFound => std::fs::rename(de, a),
        _ => Err(e),
    })
}

/// La misma ruta con cada tilde junto a su letra. En un disco FAT, macOS da los nombres con ellas sueltas y así no sabe
/// moverlos ni quitarlos.
fn juntas(ruta: &Path) -> Option<PathBuf> {
    let dicha = ruta.to_str()?;
    let juntas: String = dicha.nfc().collect();
    (juntas != dicha).then(|| juntas.into())
}

/// Lleva algo de la copia a las versiones de hoy. Si en ellas ya hay otra con su nombre, o su carpeta es ahora un archivo,
/// a las siguientes: así conserva su nombre.
fn guardar(c: &Cosa, versiones: &Path) -> io::Result<()> {
    let nombre = versiones.file_name().unwrap_or_default().to_string_lossy();
    for n in 1..1000 {
        let suyas = match n {
            1 => versiones.to_owned(),
            _ => versiones.with_file_name(format!("{nombre} {n}")),
        };
        match poner(&c.sitio, &suyas.join(&c.ruta)) {
            Err(e)
                if matches!(
                    e.kind(),
                    ErrorKind::AlreadyExists | ErrorKind::NotADirectory
                ) => {}
            fin => return fin,
        }
    }
    Err(ErrorKind::AlreadyExists.into())
}

/// Ese sitio, o el primero parecido en el que no hay nada.
fn libre(ruta: PathBuf) -> PathBuf {
    let nombre = ruta.file_name().unwrap_or_default().to_os_string();
    let mut suya = ruta;
    for n in 2.. {
        if suya.symlink_metadata().is_err() {
            break;
        }
        let mut otro = nombre.clone();
        otro.push(format!(" {n}"));
        suya.set_file_name(otro);
    }
    suya
}

fn por_que(e: &io::Error) -> NoPasa {
    match (e.kind(), e.raw_os_error()) {
        (ErrorKind::FileTooLarge, _) => NoPasa::Grande,
        (ErrorKind::InvalidFilename, _) | (_, Some(libc::EILSEQ | libc::EINVAL)) => NoPasa::Nombre,
        (_, Some(libc::ENOTSUP | libc::EPERM)) => NoPasa::Enlace,
        _ => NoPasa::NoSeLee,
    }
}

/// ¿Llevan lo mismo? Los lee enteros.
fn lo_mismo(uno: &Path, otro: &Path) -> bool {
    let leer = || -> io::Result<bool> {
        let (mut a, mut b) = (File::open(uno)?, File::open(otro)?);
        for f in [&a, &b] {
            // SAFETY: el descriptor está abierto, y esto solo cambia cómo se lee: del disco, y no de lo que recuerde macOS.
            unsafe { libc::fcntl(f.as_raw_fd(), libc::F_NOCACHE, 1) };
        }
        let (mut x, mut y) = (vec![0; 1 << 20], vec![0; 1 << 20]);
        loop {
            let n = a.read(&mut x)?;
            if n == 0 {
                return Ok(b.read(&mut y)? == 0);
            }
            b.read_exact(&mut y[..n])?;
            if x[..n] != y[..n] {
                return Ok(false);
            }
        }
    };
    leer().unwrap_or(false)
}

/// Lo que se va poniendo, hasta que el disco asegura que lo tiene.
struct Diario {
    ruta: PathBuf,
    archivo: File,
}

impl Diario {
    fn abrir(carpeta: &Path) -> io::Result<Self> {
        let ruta = carpeta.join(A_MEDIAS);
        let archivo = File::options().create(true).append(true).open(&ruta)?;
        Ok(Self { ruta, archivo })
    }

    fn va(&mut self, cual: &str) -> io::Result<()> {
        self.archivo.write_all(cual.as_bytes())?;
        self.archivo.write_all(b"\0")
    }

    /// `sync_all` hace que el disco escriba lo que tenga pendiente, también de lo demás.
    fn cerrar(self) -> io::Result<()> {
        self.archivo.sync_all()?;
        std::fs::remove_file(&self.ruta)
    }
}

#[cfg(test)]
mod pruebas;
