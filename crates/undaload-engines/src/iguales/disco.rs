//! Lo que se lee y se escribe en una carpeta igual a otra.
//!
//! Nada se escribe a medias a la vista: lo nuevo se prepara en [`DE_PASO`] y se pone de una vez. Lo que había se mira
//! después de quitarlo de su sitio, no antes: si alguien lo cambió en ese instante, se queda al lado con otro nombre.

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::{CStr, CString};
use std::fs::{File, Metadata};
use std::io::{self, ErrorKind, Read as _};
use std::os::fd::{AsRawFd as _, FromRawFd as _, OwnedFd};
use std::os::macos::fs::MetadataExt as _;
use std::os::unix::ffi::OsStrExt as _;
use std::os::unix::fs::PermissionsExt as _;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};
use undaload_compartir::raiz::EN_LA_NUBE;
pub use undaload_compartir::raiz::{Huella, Raiz};
use undaload_idioma::{t, tf};
use unicode_normalization::UnicodeNormalization as _;

use super::{Cosa, Entrada, Version, enlace_vale, ruta_vale, se_pasa};
use crate::salud::Tirado;

/// Donde se prepara lo que llega, escondida dentro de la propia carpeta para poder ponerlo de una vez.
pub const DE_PASO: &str = ".undaload-iguales";
/// Lo que está bajando, con lo que tiene que dar al sumarlo.
const BAJA: &str = "baja-";
/// Lo que se está poniendo. Si se corta en medio puede ser lo que había antes: no se borra sin más.
const PONE: &str = "pone-";
/// Con qué se reconoce la carpeta: si se vacía el sitio donde se monta un disco, ahí no está.
const MARCA: &CStr = c"es.undaload.iguales";
const DE_INTERNET: &CStr = c"com.apple.quarantine";
/// Lo que se acaba de tocar puede seguir escribiéndose.
const REPOSO: Duration = Duration::from_secs(2);

/// Lo que hay aquí, y con qué se sabe si sigue igual sin volver a leerlo.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Apunte {
    pub entrada: Entrada,
    pub huella: Option<Huella>,
}

/// Este Mac.
#[derive(Clone, Debug)]
pub struct Yo {
    pub aparato: String,
    pub nombre: String,
}

/// Por qué algo se queda solo en este Mac.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NoPasa {
    /// Está en la nube y habría que bajarlo.
    EnLaNube,
    /// Un enlace que lleva fuera de la carpeta.
    Enlace,
    /// El nombre es demasiado largo o no se puede leer.
    Nombre,
    /// No es un archivo ni una carpeta, o macOS no deja leerlo.
    NoSeLee,
    /// Lo que no se comparte.
    Vetado,
}

/// Dónde mirar.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Donde {
    Todo,
    /// Solo lo que cuelga directamente de estas, y lo nuevo que haya en ellas.
    Estas(BTreeSet<String>),
}

/// Lo que se ha visto.
#[derive(Debug, Default)]
pub struct Visto {
    /// Lo que hay que apuntar. Si la versión es la de antes, solo ha cambiado su ficha.
    pub cambios: Vec<Apunte>,
    /// Algo se está escribiendo: hay que volver a mirar enseguida.
    pub luego: bool,
    pub no_pasan: BTreeMap<String, NoPasa>,
}

pub(super) fn ahora() -> u64 {
    let hoy = SystemTime::now().duration_since(UNIX_EPOCH);
    hoy.unwrap_or_default().as_secs()
}

fn fecha(h: &Huella) -> i64 {
    i64::try_from(h.cambiado).unwrap_or_default()
}

fn en_c(ruta: &Path) -> io::Result<CString> {
    CString::new(ruta.as_os_str().as_bytes()).map_err(|_| ErrorKind::InvalidInput.into())
}

/// ¿Lo tiene macOS marcado como venido de Internet?
fn marcado(archivo: &File) -> bool {
    // SAFETY: el nombre acaba en cero; sin sitio donde escribir, solo dice cuánto mide.
    let mide = unsafe {
        let nada = std::ptr::null_mut();
        libc::fgetxattr(archivo.as_raw_fd(), DE_INTERNET.as_ptr(), nada, 0, 0, 0)
    };
    mide >= 0
}

/// Lee un archivo entero y dice qué lleva. Nada si alguien lo ha cambiado mientras.
fn sumar(archivo: &mut File, seguir: &dyn Fn() -> bool) -> io::Result<Option<String>> {
    // Una carpeta grande no tiene por qué echar de la memoria lo que están usando los demás programas.
    // SAFETY: el descriptor está abierto, y esto solo cambia cómo se lee.
    unsafe { libc::fcntl(archivo.as_raw_fd(), libc::F_NOCACHE, 1) };
    let mut suma = Sha256::new();
    let mut trozo = vec![0; 1 << 20];
    loop {
        if !seguir() {
            return Ok(None);
        }
        match archivo.read(&mut trozo) {
            Ok(0) => break,
            Ok(n) => suma.update(&trozo[..n]),
            Err(e) if e.kind() == ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
    let suma = suma.finalize();
    Ok(Some(suma.iter().map(|b| format!("{b:02x}")).collect()))
}

struct Mirando<'a> {
    raiz: &'a Raiz,
    sabido: &'a BTreeMap<String, Apunte>,
    yo: &'a Yo,
    seguir: &'a dyn Fn() -> bool,
    visto: Visto,
    /// Lo que está, aunque no se haya podido leer.
    estan: BTreeSet<String>,
    /// De ello, lo que no puede tener nada dentro.
    sueltos: BTreeSet<String>,
    /// Carpetas en las que no se ha podido mirar: de lo de dentro no se sabe nada.
    a_ciegas: BTreeSet<String>,
    /// En las que se ha mirado.
    miradas: BTreeSet<String>,
}

/// Mira la carpeta y dice qué ha cambiado desde lo `sabido`, que tiene que traer todo lo que cuelgue de `donde`.
///
/// # Errors
/// Si la carpeta no está o no se puede abrir. De un fallo más adentro no se deduce que se haya quitado nada.
pub fn mirar(
    raiz: &Raiz,
    sabido: &BTreeMap<String, Apunte>,
    donde: &Donde,
    yo: &Yo,
    seguir: &dyn Fn() -> bool,
) -> io::Result<Visto> {
    mirar_asi(raiz, sabido, (donde, false), yo, seguir)
}

/// Mira unas carpetas con todo lo que tienen dentro.
///
/// # Errors
/// Si la carpeta no está o no se puede abrir.
pub(super) fn mirar_entera(
    raiz: &Raiz,
    sabido: &BTreeMap<String, Apunte>,
    donde: &Donde,
    yo: &Yo,
) -> io::Result<Visto> {
    mirar_asi(raiz, sabido, (donde, true), yo, &|| true)
}

fn mirar_asi(
    raiz: &Raiz,
    sabido: &BTreeMap<String, Apunte>,
    (donde, enteras): (&Donde, bool),
    yo: &Yo,
    seguir: &dyn Fn() -> bool,
) -> io::Result<Visto> {
    std::fs::read_dir(raiz.ruta())?;
    let mut m = Mirando {
        raiz,
        sabido,
        yo,
        seguir,
        visto: Visto::default(),
        estan: BTreeSet::new(),
        sueltos: BTreeSet::new(),
        a_ciegas: BTreeSet::new(),
        miradas: BTreeSet::new(),
    };
    match donde {
        Donde::Todo => m.carpeta("", true),
        Donde::Estas(cuales) => {
            for una in cuales {
                m.carpeta(una, enteras);
            }
        }
    }
    if !seguir() {
        // A medias no se sabe qué falta: vale lo que se ha visto, y nada se da por quitado.
        m.visto.luego = true;
        return Ok(m.visto);
    }
    m.lo_que_falta();
    Ok(m.visto)
}

impl Mirando<'_> {
    fn carpeta(&mut self, dentro: &str, honda: bool) {
        if !(self.seguir)() || !self.miradas.insert(dentro.to_owned()) {
            return;
        }
        let sitio = self.raiz.ruta().join(dentro);
        // Un enlace que lleve a otra carpeta no se recorre.
        let es_suya = dentro.is_empty() || sitio.symlink_metadata().is_ok_and(|m| m.is_dir());
        if !es_suya {
            self.miradas.remove(dentro);
            return;
        }
        let Ok(hay) = std::fs::read_dir(&sitio) else {
            self.a_ciegas.insert(dentro.to_owned());
            return;
        };
        for uno in hay {
            let Ok(uno) = uno else {
                self.a_ciegas.insert(dentro.to_owned());
                return;
            };
            let nombre = uno.file_name();
            let Some(nombre) = nombre.to_str() else {
                let ruta = Path::new(dentro).join(&nombre).display().to_string();
                self.visto.no_pasan.insert(ruta, NoPasa::Nombre);
                continue;
            };
            let nombre: String = nombre.nfc().collect();
            let ruta = if dentro.is_empty() {
                nombre
            } else {
                format!("{dentro}/{nombre}")
            };
            self.uno(ruta, &uno.path(), honda);
        }
    }

    fn uno(&mut self, ruta: String, sitio: &Path, honda: bool) {
        if !se_pasa(&ruta) {
            return;
        }
        // Lo que está, está, aunque no se pueda leer: no se dará por quitado.
        self.estan.insert(ruta.clone());
        let no = if !ruta_vale(&ruta) {
            Some(NoPasa::Nombre)
        } else if crate::veto::alguno([ruta.as_str()]) {
            Some(NoPasa::Vetado)
        } else {
            None
        };
        if let Some(no) = no {
            self.visto.no_pasan.insert(ruta, no);
            return;
        }
        let datos = match sitio.symlink_metadata() {
            Ok(datos) => datos,
            Err(e) if e.kind() == ErrorKind::NotFound => {
                self.estan.remove(&ruta);
                return;
            }
            Err(_) => {
                self.visto.no_pasan.insert(ruta, NoPasa::NoSeLee);
                return;
            }
        };
        if !datos.is_dir() {
            self.sueltos.insert(ruta.clone());
        }
        let conocida = self.sabido.get(&ruta);
        let hecho = if datos.is_dir() {
            // Lo de una carpeta nueva no lo ha contado nadie; lo de una que ya estaba, sus propios avisos.
            let nueva = conocida.is_none_or(|c| c.entrada.cosa != Cosa::Carpeta);
            self.apuntar(&ruta, Cosa::Carpeta, None, false);
            if honda || nueva {
                self.carpeta(&ruta, true);
            }
            Ok(())
        } else if datos.is_symlink() {
            self.enlace(&ruta, sitio)
        } else if datos.st_flags() & EN_LA_NUBE != 0 {
            Err(NoPasa::EnLaNube)
        } else if datos.is_file() {
            self.archivo(&ruta, sitio, &datos)
        } else {
            Err(NoPasa::NoSeLee)
        };
        if let Err(no) = hecho {
            self.visto.no_pasan.insert(ruta, no);
        }
    }

    fn enlace(&mut self, ruta: &str, sitio: &Path) -> Result<(), NoPasa> {
        let a = std::fs::read_link(sitio).map_err(|_| NoPasa::NoSeLee)?;
        let a = a.to_str().filter(|a| enlace_vale(ruta, a));
        let a = a.ok_or(NoPasa::Enlace)?.to_owned();
        self.apuntar(ruta, Cosa::Enlace(a), None, false);
        Ok(())
    }

    fn archivo(&mut self, ruta: &str, sitio: &Path, datos: &Metadata) -> Result<(), NoPasa> {
        let ahora_es = Huella::en(sitio, datos);
        let ejecuta = datos.permissions().mode() & 0o100 != 0;
        let conocida = self.sabido.get(ruta);
        if let Some(Apunte { entrada, huella }) = conocida
            && huella.is_some_and(|h| h.es_igual(&ahora_es))
            && matches!(entrada.cosa, Cosa::Archivo { ejecuta: e, .. } if e == ejecuta)
        {
            return Ok(());
        }
        let hace = datos.modified().ok().and_then(|m| m.elapsed().ok());
        if hace.is_some_and(|h| h < REPOSO) {
            self.visto.luego = true;
            return Ok(());
        }
        let mut abierto = self.raiz.abrir(ruta).map_err(|_| NoPasa::NoSeLee)?;
        let antes = Huella::de(&abierto).map_err(|_| NoPasa::NoSeLee)?;
        let suma = sumar(&mut abierto, self.seguir).map_err(|_| NoPasa::NoSeLee)?;
        let despues = Huella::de(&abierto).map_err(|_| NoPasa::NoSeLee)?;
        let (Some(suma), true) = (suma, antes.es_igual(&despues)) else {
            self.visto.luego = true;
            return Ok(());
        };
        let cosa = Cosa::Archivo {
            tamano: antes.tamano,
            suma,
            ejecuta,
        };
        self.apuntar(ruta, cosa, Some(antes), marcado(&abierto));
        Ok(())
    }

    /// Lo que hay ahora en un sitio. Si es lo de antes, solo se renueva su ficha.
    fn apuntar(&mut self, ruta: &str, cosa: Cosa, huella: Option<Huella>, marcado: bool) {
        let conocida = self.sabido.get(ruta);
        if let Some(c) = conocida.filter(|c| c.entrada.cosa == cosa) {
            if c.huella != huella {
                self.visto.cambios.push(Apunte {
                    entrada: c.entrada.clone(),
                    huella,
                });
            }
            return;
        }
        let version = conocida.map_or_else(Version::default, |c| c.entrada.version.clone());
        self.visto.cambios.push(Apunte {
            entrada: Entrada {
                ruta: ruta.to_owned(),
                cosa,
                version: version.cambiada_en(&self.yo.aparato, ahora()),
                fecha: huella.as_ref().map_or(0, fecha),
                marcado,
                quien: self.yo.nombre.clone(),
                antes: conocida.and_then(|c| c.entrada.cosa.suma().map(str::to_owned)),
            },
            huella,
        });
    }

    fn lo_que_falta(&mut self) {
        let alguna_de = |ruta: &str, carpetas: &BTreeSet<String>| {
            let mut encima = ruta.match_indices('/').map(|(i, _)| &ruta[..i]);
            encima.any(|c| carpetas.contains(c))
        };
        let mut faltan = BTreeSet::new();
        // Una carpeta va siempre antes que lo que tiene dentro.
        for (ruta, c) in self.sabido {
            if c.entrada.cosa == Cosa::Nada || self.estan.contains(ruta) {
                continue;
            }
            let encima = ruta.rsplit_once('/').map_or("", |(c, _)| c);
            // Falta de una carpeta en la que se ha mirado, o ha faltado la que la tenía, o ya no es una carpeta.
            let mirada = self.miradas.contains(encima)
                || alguna_de(ruta, &faltan)
                || alguna_de(ruta, &self.sueltos);
            let a_ciegas = self.a_ciegas.contains("") || alguna_de(ruta, &self.a_ciegas);
            if mirada && !a_ciegas {
                faltan.insert(ruta.clone());
            }
        }
        for ruta in faltan {
            self.apuntar(&ruta, Cosa::Nada, None, false);
        }
    }
}

/// Deja la carpeta marcada como la que es, para no tomar por ella otra que aparezca en su sitio.
///
/// # Errors
/// Si no se puede escribir en ella.
pub fn marcar(raiz: &Raiz, id: &str) -> io::Result<()> {
    let ruta = en_c(raiz.ruta())?;
    // SAFETY: los dos textos acaban en cero, y del valor se dice lo que mide.
    let fin = unsafe {
        let valor = id.as_ptr().cast();
        libc::setxattr(ruta.as_ptr(), MARCA.as_ptr(), valor, id.len(), 0, 0)
    };
    if fin == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

/// ¿Es la misma que se marcó?
#[must_use]
pub fn es_ella(raiz: &Raiz, id: &str) -> bool {
    let Ok(ruta) = en_c(raiz.ruta()) else {
        return false;
    };
    let mut valor = [0_u8; 128];
    // SAFETY: la ruta y el nombre acaban en cero, y se dice cuánto cabe en `valor`.
    let mide = unsafe {
        let donde = valor.as_mut_ptr().cast();
        libc::getxattr(ruta.as_ptr(), MARCA.as_ptr(), donde, valor.len(), 0, 0)
    };
    raiz.esta() && usize::try_from(mide).is_ok_and(|n| valor.get(..n) == Some(id.as_bytes()))
}

/// Quita la marca y lo que quedara de paso, menos lo que era de la persona y no se ha podido recoger.
pub(super) fn soltar(raiz: &Raiz) {
    if de_antes(raiz).is_empty() {
        let _ = std::fs::remove_dir_all(raiz.ruta().join(DE_PASO));
    }
    if let Ok(ruta) = en_c(raiz.ruta()) {
        // SAFETY: los dos textos acaban en cero.
        unsafe { libc::removexattr(ruta.as_ptr(), MARCA.as_ptr(), 0) };
    }
}

/// Abre una carpeta de dentro sin seguir ningún enlace.
fn abrir_carpeta(raiz: &Raiz, dentro: &str) -> io::Result<OwnedFd> {
    let ruta = en_c(&raiz.ruta().join(dentro))?;
    let como = libc::O_RDONLY | libc::O_CLOEXEC | libc::O_NOFOLLOW_ANY | libc::O_DIRECTORY;
    // SAFETY: la ruta acaba en cero.
    let fd = unsafe { libc::open(ruta.as_ptr(), como) };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: `open` acaba de devolverlo y no lo tiene nadie más.
    Ok(unsafe { OwnedFd::from_raw_fd(fd) })
}

fn hacer_carpeta(en: &OwnedFd, nombre: &str) -> io::Result<()> {
    let nombre = CString::new(nombre)?;
    // SAFETY: el nombre acaba en cero y el descriptor está abierto.
    if unsafe { libc::mkdirat(en.as_raw_fd(), nombre.as_ptr(), 0o755) } == 0 {
        return Ok(());
    }
    Err(io::Error::last_os_error())
}

/// Donde se prepara lo que llega, creada si no estaba.
fn de_paso(raiz: &Raiz) -> io::Result<OwnedFd> {
    match hacer_carpeta(&abrir_carpeta(raiz, "")?, DE_PASO) {
        Err(e) if e.kind() != ErrorKind::AlreadyExists => return Err(e),
        _ => {}
    }
    abrir_carpeta(raiz, DE_PASO)
}

/// Un nombre dentro de una carpeta abierta.
#[derive(Clone, Copy)]
struct En<'a>(&'a OwnedFd, &'a str);

impl En<'_> {
    fn mover_a(self, a: En<'_>, como: libc::c_uint) -> io::Result<()> {
        let (de, hasta) = (CString::new(self.1)?, CString::new(a.1)?);
        // SAFETY: los nombres acaban en cero y los descriptores están abiertos.
        let fin = unsafe {
            let (en, otra) = (self.0.as_raw_fd(), a.0.as_raw_fd());
            libc::renameatx_np(en, de.as_ptr(), otra, hasta.as_ptr(), como)
        };
        if fin == 0 {
            Ok(())
        } else {
            Err(io::Error::last_os_error())
        }
    }

    /// Lo pone ahí si no hay nada. En los discos que no saben hacerlo de una vez, mirando antes.
    fn mover_si_libre(self, a: En<'_>) -> io::Result<()> {
        match self.mover_a(a, libc::RENAME_EXCL) {
            Err(e) if matches!(e.raw_os_error(), Some(libc::ENOTSUP | libc::EINVAL)) => {
                if a.esta() {
                    return Err(ErrorKind::AlreadyExists.into());
                }
                self.mover_a(a, 0)
            }
            fin => fin,
        }
    }

    fn quitar(self, como: libc::c_int) -> io::Result<()> {
        let nombre = CString::new(self.1)?;
        // SAFETY: el nombre acaba en cero y el descriptor está abierto.
        if unsafe { libc::unlinkat(self.0.as_raw_fd(), nombre.as_ptr(), como) } == 0 {
            Ok(())
        } else {
            Err(io::Error::last_os_error())
        }
    }

    fn esta(self) -> bool {
        let Ok(nombre) = CString::new(self.1) else {
            return false;
        };
        let mut datos = std::mem::MaybeUninit::<libc::stat>::uninit();
        // SAFETY: el nombre acaba en cero, y `datos` tiene sitio para lo que se escribe.
        let fin = unsafe {
            let (en, sin_seguir) = (self.0.as_raw_fd(), libc::AT_SYMLINK_NOFOLLOW);
            libc::fstatat(en, nombre.as_ptr(), datos.as_mut_ptr(), sin_seguir)
        };
        fin == 0
    }
}

/// Dónde se va guardando un archivo que llega. Lo que ya haya de otra vez sirve.
///
/// # Errors
/// Si no se puede escribir en la carpeta.
pub fn sitio_de_paso(raiz: &Raiz, suma: &str) -> io::Result<PathBuf> {
    de_paso(raiz)?;
    Ok(raiz.ruta().join(DE_PASO).join(format!("{BAJA}{suma}")))
}

/// Lo trae de otro archivo de la misma carpeta que lleva lo mismo dentro, sin gastar sitio si el disco sabe. Dice si ha
/// podido.
#[must_use]
pub fn traer_de_aqui(raiz: &Raiz, otro: &Apunte, a: &Path) -> bool {
    let Ok(mut abierto) = raiz.abrir(&otro.entrada.ruta) else {
        return false;
    };
    let sigue = |f: &File| {
        Huella::de(f)
            .ok()
            .zip(otro.huella)
            .is_some_and(|(h, o)| h.es_igual(&o))
    };
    if !sigue(&abierto) {
        return false;
    }
    let _ = std::fs::remove_file(a);
    let Ok(ruta) = en_c(a) else {
        return false;
    };
    // SAFETY: el descriptor está abierto y la ruta acaba en cero.
    let clonado =
        unsafe { libc::fclonefileat(abierto.as_raw_fd(), libc::AT_FDCWD, ruta.as_ptr(), 0) == 0 };
    let copiado = clonado
        || File::create_new(a)
            .and_then(|mut nuevo| io::copy(&mut abierto, &mut nuevo))
            .is_ok();
    copiado && sigue(&abierto)
}

/// ¿Ha llegado entero y es lo que tenía que ser? Si no, se borra y se empieza otra vez.
///
/// # Errors
/// Si no se puede leer.
pub fn ha_llegado(de_paso: &Path, suma: &str, seguir: &dyn Fn() -> bool) -> io::Result<bool> {
    let Some(dicha) = sumar(&mut File::open(de_paso)?, seguir)? else {
        return Ok(false);
    };
    if dicha.eq_ignore_ascii_case(suma) {
        return Ok(true);
    }
    std::fs::remove_file(de_paso)?;
    Ok(false)
}

/// Lo que ha pasado al poner o quitar algo.
#[derive(Debug)]
pub enum Hecho {
    Si {
        huella: Option<Huella>,
        /// Dónde se ha quedado lo que había aquí, si no se podía perder.
        apartado: Option<String>,
    },
    /// Aquí ya no hay lo que se creía: hay que volver a mirar.
    HaCambiado,
    /// Aún tiene cosas dentro, que quizá se quiten después.
    NoEstaVacia,
}

/// Pone lo de otro en su sitio. `baja` es el archivo ya comprobado, si lo es. Con `apartar`, lo que hay aquí se conserva
/// al lado; sin él, solo si al quitarlo resulta que no era lo que se creía.
///
/// # Errors
/// Los del disco. Lo de aquí sigue estando, en su sitio o al lado.
pub fn poner(
    raiz: &Raiz,
    mia: Option<&Apunte>,
    suya: &Entrada,
    baja: Option<&Path>,
    apartar: bool,
    yo: &Yo,
) -> io::Result<Hecho> {
    let (encima, nombre) = suya.ruta.rsplit_once('/').unwrap_or(("", &suya.ruta));
    let mia = mia.filter(|m| m.entrada.cosa != Cosa::Nada);
    let carpeta = crear_las_de_encima(raiz, encima).and_then(|()| abrir_carpeta(raiz, encima));
    let carpeta = match carpeta {
        // Por el camino hay un archivo o un enlace donde iba una carpeta.
        Err(e) if matches!(e.raw_os_error(), Some(libc::ENOTDIR | libc::ELOOP)) => {
            return Ok(Hecho::HaCambiado);
        }
        otra => otra?,
    };
    let paso = de_paso(raiz)?;
    let aqui = En(&carpeta, nombre);
    let sitio = raiz.ruta().join(&suya.ruta);
    if !sigue_como(&sitio, mia) {
        return Ok(Hecho::HaCambiado);
    }
    let mut apartado = None;
    // Lo que no es un archivo no se cambia de una vez por otro: se quita antes.
    let cambia = matches!(mia, Some(m) if m.huella.is_some()) && baja.is_some();
    if let Some(m) = mia.filter(|_| !cambia) {
        if apartar {
            apartado = Some(dejar_al_lado(aqui, &m.entrada)?);
        } else {
            match quitar_de_su_sitio(raiz, m)? {
                Hecho::Si { .. } => {}
                otro => return Ok(otro),
            }
        }
    }
    let nuevo = format!("{PONE}{}", ficha_de(&suya.ruta));
    let nuevo = En(&paso, &nuevo);
    // Puede ser lo que había antes de un corte, y no se pisa: lo recoge antes quien llama.
    if nuevo.esta() {
        return Err(ErrorKind::AlreadyExists.into());
    }
    match &suya.cosa {
        Cosa::Nada => return Err(ErrorKind::InvalidInput.into()),
        Cosa::Carpeta => {
            return match hacer_la_suya(raiz, &carpeta, &suya.ruta) {
                Ok(()) => Ok(Hecho::Si {
                    huella: None,
                    apartado,
                }),
                Err(e) if e.kind() == ErrorKind::AlreadyExists => Ok(Hecho::HaCambiado),
                Err(e) => Err(e),
            };
        }
        Cosa::Enlace(a) => {
            let (a, donde) = (CString::new(a.as_str())?, CString::new(nuevo.1)?);
            // SAFETY: los dos textos acaban en cero y el descriptor está abierto.
            if unsafe { libc::symlinkat(a.as_ptr(), paso.as_raw_fd(), donde.as_ptr()) } != 0 {
                return Err(io::Error::last_os_error());
            }
        }
        Cosa::Archivo { ejecuta, .. } => {
            let baja = baja.ok_or(ErrorKind::InvalidInput)?;
            vestir(baja, suya, *ejecuta)?;
            let suyo = baja.file_name().and_then(|n| n.to_str());
            En(&paso, suyo.ok_or(ErrorKind::InvalidInput)?).mover_a(nuevo, 0)?;
        }
    }
    // Si al final no se pone, lo bajado no se pierde.
    let guardar = || {
        let suyo = baja.and_then(|b| b.file_name()?.to_str());
        let vuelve = suyo.map(|s| nuevo.mover_a(En(&paso, s), 0));
        vuelve
            .is_none_or(|v| v.is_ok())
            .then_some(Hecho::HaCambiado)
    };
    if cambia {
        let habia = mia.and_then(|m| m.huella);
        if let Err(e) = cambiar(nuevo, aqui) {
            // Lo han quitado ahora mismo: la próxima vez se verá.
            let guardado = guardar().filter(|_| e.kind() == ErrorKind::NotFound);
            return guardado.ok_or(e);
        }
        let quitado = raiz.ruta().join(DE_PASO).join(nuevo.1);
        let era = quitado
            .symlink_metadata()
            .map(|m| Huella::en(&quitado, &m))?;
        let el_mismo = habia.is_some_and(|h| es_el_que_habia(&era, &h));
        if let Some(m) = mia.filter(|_| apartar || !el_mismo) {
            let mut era = m.entrada.clone();
            if !el_mismo {
                // Se ha cambiado aquí ahora mismo.
                era.quien = yo.nombre.clone();
            }
            apartado = Some(llevar_al_lado(nuevo, aqui, &era)?);
        } else {
            nuevo.quitar(0)?;
        }
    } else {
        if let Err(e) = nuevo.mover_si_libre(aqui) {
            let guardado = guardar().filter(|_| e.kind() == ErrorKind::AlreadyExists);
            return guardado.ok_or(e);
        }
    }
    let huella = match suya.cosa {
        Cosa::Archivo { .. } => Some(Huella::en(&sitio, &sitio.symlink_metadata()?)),
        _ => None,
    };
    Ok(Hecho::Si { huella, apartado })
}

/// Moverlo ya cambia cuándo se tocó: donde el disco no cuenta las veces que se escribe, vale lo demás.
fn es_el_que_habia(era: &Huella, habia: &Huella) -> bool {
    let sin_cuenta = era.escrito == 0 || habia.escrito == 0;
    let lo_demas = |h: &Huella| (h.nodo, h.tamano, h.cambiado);
    lo_demas(era) == lo_demas(habia) && (sin_cuenta || era.escrito == habia.escrito)
}

/// Cambia uno por otro. Donde el disco no sabe hacerlo de una vez, lo de aquí pasa antes a la carpeta de paso.
fn cambiar(nuevo: En<'_>, aqui: En<'_>) -> io::Result<()> {
    match nuevo.mover_a(aqui, libc::RENAME_SWAP) {
        Err(e) if matches!(e.raw_os_error(), Some(libc::ENOTSUP | libc::EINVAL)) => {
            let aparte = format!("{}-antes", nuevo.1);
            let aparte = En(nuevo.0, &aparte);
            aqui.mover_a(aparte, 0)?;
            nuevo.mover_si_libre(aqui)?;
            aparte.mover_a(nuevo, 0)
        }
        fin => fin,
    }
}

/// Un nombre corto y propio de cada sitio, para la carpeta de paso.
fn ficha_de(ruta: &str) -> String {
    let suma = Sha256::digest(ruta.as_bytes());
    suma.iter().take(12).map(|b| format!("{b:02x}")).collect()
}

/// ¿Hay ahí lo que se cree?
fn sigue_como(sitio: &Path, mia: Option<&Apunte>) -> bool {
    let datos = match (sitio.symlink_metadata(), mia) {
        (Err(e), None) => return e.kind() == ErrorKind::NotFound,
        (Err(_), Some(_)) | (Ok(_), None) => return false,
        (Ok(datos), Some(_)) => datos,
    };
    match mia.map(|m| (&m.entrada.cosa, m.huella)) {
        Some((Cosa::Archivo { .. }, Some(h))) => {
            datos.is_file() && Huella::en(sitio, &datos).es_igual(&h)
        }
        Some((Cosa::Carpeta, _)) => datos.is_dir(),
        Some((Cosa::Enlace(a), _)) => {
            datos.is_symlink() && std::fs::read_link(sitio).is_ok_and(|e| e == Path::new(a))
        }
        _ => false,
    }
}

fn crear_las_de_encima(raiz: &Raiz, ruta: &str) -> io::Result<()> {
    let mut hecha = String::new();
    for trozo in ruta.split('/').filter(|t| !t.is_empty()) {
        let encima = abrir_carpeta(raiz, &hecha)?;
        if !hecha.is_empty() {
            hecha.push('/');
        }
        hecha.push_str(trozo);
        match hacer_la_suya(raiz, &encima, &hecha) {
            Err(e) if e.kind() != ErrorKind::AlreadyExists => return Err(e),
            _ => {}
        }
    }
    Ok(())
}

/// La marca de Internet: con ella, macOS pregunta antes de abrirlo por primera vez.
fn marcar_de_internet(ruta: &Path) -> io::Result<()> {
    let quien = crate::cuarentena::Cuarentena::nueva(PathBuf::new());
    quien.marcar(ruta).map_err(io::Error::other)
}

/// Hace una carpeta. Si es un programa, como una `.app`, va marcada; sin poder marcarla, no se queda.
fn hacer_la_suya(raiz: &Raiz, en: &OwnedFd, ruta: &str) -> io::Result<()> {
    let nombre = ruta.rsplit('/').next().unwrap_or(ruta);
    hacer_carpeta(en, nombre)?;
    if !crate::disfraz::corre(ruta, None) {
        return Ok(());
    }
    marcar_de_internet(&raiz.ruta().join(ruta)).inspect_err(|_| {
        // Está vacía: la acaba de hacer la línea de arriba.
        let _ = En(en, nombre).quitar(libc::AT_REMOVEDIR);
    })
}

/// Le pone la fecha, el permiso de ejecutarse y la marca de Internet que tiene en el otro Mac. Lo que se ejecuta la lleva
/// siempre: que allí no la tenga es solo lo que dice quien lo manda.
fn vestir(baja: &Path, suya: &Entrada, ejecuta: bool) -> io::Result<()> {
    let archivo = File::options().read(true).write(true).open(baja)?;
    let modo = if ejecuta { 0o755 } else { 0o644 };
    archivo.set_permissions(std::fs::Permissions::from_mode(modo))?;
    let marca = suya.marcado || ejecuta || crate::disfraz::corre(&suya.ruta, Some(baja));
    if marca && !marcado(&archivo) {
        marcar_de_internet(baja)?;
        archivo.set_permissions(std::fs::Permissions::from_mode(modo))?;
    }
    if let Ok(nanos) = u64::try_from(suya.fecha) {
        archivo.set_modified(UNIX_EPOCH + Duration::from_nanos(nanos))?;
    }
    // Entero en el disco antes de quitar lo que había.
    // SAFETY: el descriptor está abierto.
    if unsafe { libc::fsync(archivo.as_raw_fd()) } == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

/// Cómo se llama la copia que se queda: dice en qué Mac se cambió.
fn nombre_al_lado(e: &Entrada, vez: usize) -> String {
    let nombre = e.ruta.rsplit('/').next().unwrap_or(&e.ruta);
    let (base, extension) = match nombre.rsplit_once('.') {
        Some((base, extension)) if !base.is_empty() && extension.len() <= 12 => {
            (base, format!(".{extension}"))
        }
        _ => (nombre, String::new()),
    };
    let quien: String = e
        .quien
        .chars()
        .filter(|c| !matches!(c, '/' | ':'))
        .collect();
    let quien: String = quien.trim().chars().take(40).collect();
    let mut coletilla = if quien.is_empty() {
        t!(" (otra versión)").to_owned()
    } else {
        tf!(" (cambiado en {quien})")
    };
    if vez > 0 {
        coletilla.push_str(&format!(" {}", vez + 1));
    }
    let cabe = 255_usize.saturating_sub(coletilla.len() + extension.len());
    let mut corte = base.len().min(cabe);
    while !base.is_char_boundary(corte) {
        corte -= 1;
    }
    let junto = format!("{}{coletilla}{extension}", &base[..corte]);
    junto.nfc().filter(|c| !c.is_control()).collect()
}

/// Deja `cosa` junto a `aqui` con un nombre libre, y dice su ruta dentro de la carpeta.
fn llevar_al_lado(cosa: En<'_>, aqui: En<'_>, era: &Entrada) -> io::Result<String> {
    let encima = era.ruta.rsplit_once('/').map(|(c, _)| c);
    for vez in 0..1_000 {
        let nombre = nombre_al_lado(era, vez);
        match cosa.mover_si_libre(En(aqui.0, &nombre)) {
            Err(e) if e.kind() == ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e),
            Ok(()) => return Ok(encima.map_or(nombre.clone(), |c| format!("{c}/{nombre}"))),
        }
    }
    Err(ErrorKind::AlreadyExists.into())
}

fn dejar_al_lado(aqui: En<'_>, era: &Entrada) -> io::Result<String> {
    llevar_al_lado(aqui, aqui, era)
}

/// Quita algo que se ha quitado en el otro Mac. Un archivo va a la Papelera, salvo que con `ya_esta` se sepa que lo mismo
/// sigue en otro sitio de la carpeta: entonces no se ha borrado, se ha movido.
///
/// # Errors
/// Los del disco, y si la Papelera no lo admite.
pub(super) fn quitar(
    raiz: &Raiz,
    mia: &Apunte,
    ya_esta: bool,
) -> io::Result<(Hecho, Option<Tirado>)> {
    let sitio = raiz.ruta().join(&mia.entrada.ruta);
    let hecho = Hecho::Si {
        huella: None,
        apartado: None,
    };
    let ya_no = [ErrorKind::NotFound, ErrorKind::NotADirectory];
    if sitio
        .symlink_metadata()
        .is_err_and(|e| ya_no.contains(&e.kind()))
    {
        return Ok((hecho, None));
    }
    if !sigue_como(&sitio, Some(mia)) {
        return Ok((Hecho::HaCambiado, None));
    }
    if ya_esta || mia.huella.is_none() {
        return Ok((quitar_de_su_sitio(raiz, mia)?, None));
    }
    Ok((hecho, a_la_papelera(raiz, &sitio)?))
}

/// Lleva a la Papelera una carpeta con todo lo que tiene. Quien llama sabe que todo lo de dentro se ha quitado en el otro
/// Mac, y que aquí no ha cambiado. Da dónde ha quedado, para que se apunte y se pueda devolver; nada, si ya no estaba.
///
/// # Errors
/// Si no se puede mover.
pub(super) fn a_la_papelera(raiz: &Raiz, sitio: &Path) -> io::Result<Option<Tirado>> {
    let movidas = crate::salud::mover_a_papelera(&[sitio.to_owned()], raiz.ruta())
        .map_err(io::Error::other)?;
    let a = movidas.first().and_then(|m| crate::salud::adonde_fue(m));
    Ok(a.map(|a| Tirado {
        de: sitio.to_owned(),
        a,
    }))
}

fn quitar_de_su_sitio(raiz: &Raiz, mia: &Apunte) -> io::Result<Hecho> {
    let ruta = &mia.entrada.ruta;
    let (encima, nombre) = ruta.rsplit_once('/').unwrap_or(("", ruta));
    let carpeta = abrir_carpeta(raiz, encima)?;
    let aqui = En(&carpeta, nombre);
    let hecho = Hecho::Si {
        huella: None,
        apartado: None,
    };
    match mia.entrada.cosa {
        Cosa::Nada => Ok(hecho),
        Cosa::Archivo { .. } => {
            // Se aparta y se mira: si no era él, vuelve a su sitio.
            let paso = de_paso(raiz)?;
            let fuera = format!("{PONE}{}", ficha_de(ruta));
            let fuera = En(&paso, &fuera);
            aqui.mover_a(fuera, 0)?;
            let quitado = raiz.ruta().join(DE_PASO).join(fuera.1);
            let era = quitado
                .symlink_metadata()
                .map(|m| Huella::en(&quitado, &m))?;
            if mia.huella.is_some_and(|h| es_el_que_habia(&era, &h)) {
                fuera.quitar(0)?;
            } else {
                fuera.mover_si_libre(aqui)?;
                return Ok(Hecho::HaCambiado);
            }
            Ok(hecho)
        }
        Cosa::Enlace(_) => aqui.quitar(0).map(|()| hecho),
        Cosa::Carpeta => {
            // Lo que deja el Finder no cuenta como tener algo dentro.
            let dentro = abrir_carpeta(raiz, ruta)?;
            let hay = std::fs::read_dir(raiz.ruta().join(ruta))?;
            let nombres: Vec<_> = hay
                .filter_map(|e| e.ok()?.file_name().into_string().ok())
                .collect();
            if nombres
                .iter()
                .all(|n| n == ".DS_Store" || n.starts_with("._"))
            {
                for n in &nombres {
                    En(&dentro, n).quitar(0)?;
                }
            }
            match aqui.quitar(libc::AT_REMOVEDIR) {
                Ok(()) => Ok(hecho),
                Err(e) if e.kind() == ErrorKind::DirectoryNotEmpty => Ok(Hecho::NoEstaVacia),
                Err(e) => Err(e),
            }
        }
    }
}

/// Si la app se cerró de golpe mientras cambiaba un archivo por otro, lo de antes está en la carpeta de paso. Lo que bajaba
/// no cuenta: se queda, para seguir por donde iba.
pub(super) fn de_antes(raiz: &Raiz) -> Vec<PathBuf> {
    let hay = std::fs::read_dir(raiz.ruta().join(DE_PASO));
    let hay = hay.into_iter().flatten().filter_map(Result::ok);
    let suyos = hay.filter(|u| u.file_name().to_string_lossy().starts_with(PONE));
    suyos.map(|u| u.path()).collect()
}

/// ¿Es lo que había en `ruta`?
pub(super) fn es_de(quedado: &Path, ruta: &str) -> bool {
    let nombre = quedado.file_name().unwrap_or_default().to_string_lossy();
    let ficha = nombre.strip_prefix(PONE).unwrap_or_default();
    ficha.trim_end_matches("-antes") == ficha_de(ruta)
}

/// Lo que ocupa de verdad un archivo que llega a medias.
#[must_use]
pub fn va_por(de_paso: &Path) -> u64 {
    de_paso.symlink_metadata().map_or(0, |m| m.len())
}
