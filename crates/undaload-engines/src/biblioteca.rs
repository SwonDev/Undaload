//! La Biblioteca: qué archivos hay en las carpetas de la persona y en lo que ha bajado. Aquí se mira el
//! disco; lo que se recuerda está en `store/biblioteca.rs`, y lo que se hace con ellos, en
//! `manager/biblioteca.rs`.
//!
//! Mirar es barato: nombre, tamaño, fechas y marcas. No se abre ningún archivo, así que nada de lo que esté
//! en iCloud se baja por mirarlo.

use std::collections::HashSet;
use std::ffi::{CString, OsStr};
use std::fs::File;
use std::os::macos::fs::MetadataExt as _;
use std::os::unix::ffi::OsStrExt as _;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use crate::Result;
use crate::restos::es_resto;

pub mod datos;
pub mod diario;
pub mod duplicados;
pub mod etiquetas;
pub mod nfo;

/// Más archivos que esto en una sola carpeta añadida no se miran: sería el disco entero.
const MAX_ARCHIVOS: usize = 200_000;
const MAX_HONDO: usize = 32;

/// De `sys/stat.h`: el contenido no está en este Mac.
pub(crate) const SF_DATALESS: u32 = 0x4000_0000;

/// Carpetas que macOS y la persona tratan como un solo archivo.
const PAQUETES: [&str; 22] = [
    "app",
    "bundle",
    "framework",
    "plugin",
    "kext",
    "fcpbundle",
    "logicx",
    "band",
    "rtfd",
    "pages",
    "numbers",
    "key",
    "xcodeproj",
    "playground",
    "sparsebundle",
    "epub",
    "icon",
    "scptd",
    "workflow",
    "prefpane",
    "saver",
    "component",
];
/// Lo que lleva otra app por su cuenta. Ni se entra: macOS preguntaría por las fotos de la persona.
const AJENAS: [&str; 7] = [
    "photoslibrary",
    "musiclibrary",
    "tvlibrary",
    "imovielibrary",
    "aplibrary",
    "download",
    "migratedphotolibrary",
];
/// Carpetas llenas de archivos que no son de nadie.
const DE_MAQUINAS: [&str; 6] = [
    "node_modules",
    "target",
    "DerivedData",
    "venv",
    "__pycache__",
    "$RECYCLE.BIN",
];
/// Lo que acompaña a otro archivo y no es nada por sí solo.
const ACOMPANA: [&str; 18] = [
    "srt", "sub", "ass", "ssa", "vtt", "idx", "nfo", "sfv", "md5", "cue", "m3u", "m3u8", "pls",
    "xspf", "lrc", "log", "url", "torrent",
];
const IMAGENES: [&str; 8] = ["jpg", "jpeg", "png", "webp", "gif", "tif", "tiff", "bmp"];
/// ¿Se ve, se oye o se lee seguido?
fn de_medios(ruta: &Path) -> bool {
    use crate::formatos::Familia;
    crate::formatos::de(ruta)
        .is_some_and(|f| matches!(f.familia, Familia::Video | Familia::Musica | Familia::Libro))
}

/// Con más imágenes que estas al lado de un vídeo o un disco ya no son su carátula: son fotos.
const CARATULAS: usize = 6;

/// Un archivo tal como está ahora en el disco.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Visto {
    pub ruta: PathBuf,
    /// Es una carpeta que cuenta como uno.
    pub paquete: bool,
    pub tamano: u64,
    /// Segundos Unix.
    pub modificado: i64,
    pub creado: i64,
    pub inodo: u64,
    /// Su contenido está en iCloud y no aquí.
    pub en_nube: bool,
    /// Lleva la marca con la que Undaload guarda lo que baja.
    pub bajado: bool,
    pub etiquetas: Vec<String>,
    /// Su carpeta no deja cambiarlo: un disco protegido, o de otra persona.
    pub solo_lectura: bool,
}

/// Lo que hay en una carpeta que ha añadido la persona, sin lo oculto, sin lo que acompaña a otro archivo y
/// sin lo que aún se está bajando (`a_medias`). Con `hondo`, también lo que cuelga de ella. La app usa [`recorrer`],
/// que no pide tener delante todo lo que se está bajando.
///
/// # Errors
/// Si la carpeta no se puede leer: no es que esté vacía.
pub fn mirar_carpeta(
    carpeta: &Path,
    a_medias: &HashSet<PathBuf>,
    hondo: Hondo,
) -> Result<Vec<Visto>> {
    let mut hay = Vec::new();
    recorrer(carpeta, &|r| a_medias.contains(r), hondo, &mut |aqui| {
        hay.extend(aqui);
        Ok(())
    })?;
    Ok(hay)
}

/// Lo mismo, dando lo de cada carpeta según se lee: con miles, lo primero no espera a lo último. Dice a qué no ha
/// podido llegar: no es que ya no esté, es que de ahí no se sabe nada nuevo.
pub(crate) fn recorrer(
    carpeta: &Path,
    a_medias: &dyn Fn(&Path) -> bool,
    hondo: Hondo,
    dar: &mut dyn FnMut(Vec<Visto>) -> Result<()>,
) -> Result<Vec<PathBuf>> {
    let mut cuantos = 0;
    let mut sin_leer = Vec::new();
    // Lo que se borra mientras se mira ya no está; lo demás, no se sabe.
    let ya_no = |e: &std::io::Error| e.kind() == std::io::ErrorKind::NotFound;
    // La primera tiene que dejarse leer; una de dentro a la que no se llega no estropea las demás.
    let mut pendientes = vec![(carpeta.to_owned(), 0_usize)];
    while let Some((donde, nivel)) = pendientes.pop() {
        let entradas = match std::fs::read_dir(&donde) {
            Ok(entradas) => entradas,
            Err(e) if nivel == 0 => return Err(crate::fallos::causa(&e).into()),
            Err(e) => {
                if !ya_no(&e) {
                    sin_leer.push(donde);
                }
                continue;
            }
        };
        let mut aqui = Vec::new();
        let solo_lectura = !se_puede_cambiar(&donde);
        for entrada in entradas {
            let entrada = match entrada {
                Ok(entrada) => entrada,
                Err(e) if nivel == 0 => return Err(crate::fallos::causa(&e).into()),
                // Se ha cortado la lista: lo que falte de ella puede seguir ahí.
                Err(_) => {
                    sin_leer.push(donde.clone());
                    break;
                }
            };
            let nombre = entrada.file_name();
            let ruta = donde.join(&nombre);
            let saltar = nombre.as_bytes().starts_with(b".") || de(&ruta, &AJENAS);
            if saltar || a_medias(&ruta) || crate::recibo::es_de_undaload(&ruta) {
                continue;
            }
            // No sigue enlaces.
            let datos = match entrada.metadata() {
                Ok(datos) => datos,
                Err(e) => {
                    if !ya_no(&e) {
                        sin_leer.push(ruta);
                    }
                    continue;
                }
            };
            if crate::veto::archivo_vetado(&ruta) {
                continue;
            }
            if datos.is_dir() && !es_paquete(&ruta) {
                let de_maquinas = nombre.to_str().is_some_and(|n| DE_MAQUINAS.contains(&n));
                if hondo == Hondo::Todo && nivel < MAX_HONDO && !de_maquinas {
                    pendientes.push((ruta, nivel + 1));
                }
            } else if (datos.is_file() || datos.is_dir()) && !es_resto(&datos) {
                aqui.push(visto(ruta, &datos));
            }
        }
        for v in &mut aqui {
            v.solo_lectura = solo_lectura;
        }
        quitar_acompanantes(&mut aqui);
        cuantos += aqui.len();
        if cuantos > MAX_ARCHIVOS {
            return Err(format!(
                "tiene más de {MAX_ARCHIVOS} archivos: añade una carpeta más pequeña"
            )
            .into());
        }
        dar(aqui)?;
    }
    Ok(sin_leer)
}

/// Hasta dónde se mira.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hondo {
    /// Solo lo que hay directamente en ella.
    Aqui,
    /// También lo que cuelga.
    Todo,
}

/// Lo que cuenta de una descarga terminada. Una que trae sobre todo programas, datos o cientos de archivos
/// sin nada que ver es una sola cosa: su carpeta.
pub fn mirar_descarga(rutas: &[PathBuf]) -> Vec<Visto> {
    let mut hay = Vec::new();
    for ruta in rutas {
        let Ok(datos) = ruta.symlink_metadata() else {
            continue;
        };
        if crate::veto::archivo_vetado(ruta) {
            continue;
        }
        if datos.is_file() || datos.is_dir() && es_paquete(ruta) {
            hay.push(visto(ruta.clone(), &datos));
            continue;
        }
        if !datos.is_dir() {
            continue;
        }
        let dentro = mirar_carpeta(ruta, &HashSet::new(), Hondo::Todo).unwrap_or_default();
        let total: u64 = dentro.iter().map(|v| v.tamano).sum();
        let que_se_abren: u64 = dentro
            .iter()
            .filter(|v| de_medios(&v.ruta) || de(&v.ruta, &IMAGENES) || se_lee(&v.ruta))
            .map(|v| v.tamano)
            .sum();
        // Uno solo es él, sea lo que sea.
        if dentro.len() == 1 || que_se_abren.saturating_mul(2) >= total.max(1) {
            hay.extend(dentro);
        } else {
            let mut entera = visto(ruta.clone(), &datos);
            entera.paquete = true;
            entera.tamano = total;
            hay.push(entera);
        }
    }
    for v in &mut hay {
        v.solo_lectura = v.ruta.parent().is_some_and(|c| !se_puede_cambiar(c));
    }
    hay
}

/// ¿Deja su disco cambiar lo que hay en una carpeta?
fn se_puede_cambiar(carpeta: &Path) -> bool {
    CString::new(carpeta.as_os_str().as_bytes()).is_ok_and(|c| {
        // SAFETY: la cadena acaba en cero y vive durante la llamada.
        unsafe { libc::access(c.as_ptr(), libc::W_OK) == 0 }
    })
}

fn se_lee(ruta: &Path) -> bool {
    de(
        ruta,
        &[
            "pdf", "cbz", "cbr", "cb7", "cbt", "fb2", "mobi", "azw3", "azw", "djvu", "heic",
            "avif", "svg", "dng", "docx", "doc", "odt", "txt", "rtf", "zim",
        ],
    )
}

fn de(ruta: &Path, extensiones: &[&str]) -> bool {
    ruta.extension()
        .and_then(OsStr::to_str)
        .is_some_and(|e| extensiones.iter().any(|x| e.eq_ignore_ascii_case(x)))
}

/// ¿Es una carpeta que cuenta como un solo archivo?
#[must_use]
pub fn es_paquete(ruta: &Path) -> bool {
    de(ruta, &PAQUETES)
}

/// La carpeta que contiene la app, el proyecto o la carpeta de trabajo en la que está `ruta`; si no está en
/// ninguna, ella misma.
pub(crate) fn fuera_del_paquete(ruta: &Path) -> &Path {
    ruta.ancestors()
        .filter(|a| es_paquete(a))
        .last()
        .and_then(Path::parent)
        .unwrap_or(ruta)
}

/// Subtítulos, listas y carátulas van con lo suyo: no son otra obra.
fn quitar_acompanantes(aqui: &mut Vec<Visto>) {
    let con_medios = aqui.iter().any(|v| de_medios(&v.ruta));
    let imagenes = aqui.iter().filter(|v| de(&v.ruta, &IMAGENES)).count();
    let sobran_imagenes = con_medios && imagenes <= CARATULAS;
    aqui.retain(|v| {
        let acompana = con_medios && de(&v.ruta, &ACOMPANA);
        let a_medias = de(&v.ruta, &["parcial", "part", "crdownload"]);
        !acompana && !a_medias && !(sobran_imagenes && de(&v.ruta, &IMAGENES))
    });
}

fn visto(ruta: PathBuf, datos: &std::fs::Metadata) -> Visto {
    let paquete = datos.is_dir();
    Visto {
        paquete,
        tamano: if paquete {
            lo_que_ocupa(&ruta)
        } else {
            datos.len()
        },
        modificado: datos.st_mtime(),
        creado: datos
            .created()
            .ok()
            .and_then(|c| c.duration_since(UNIX_EPOCH).ok())
            .map_or_else(|| datos.st_mtime(), |d| d.as_secs().cast_signed()),
        inodo: datos.st_ino(),
        en_nube: datos.st_flags() & SF_DATALESS != 0,
        bajado: marcado(&ruta),
        etiquetas: etiquetas::leer(&ruta),
        solo_lectura: false,
        ruta,
    }
}

/// Lo que suman los archivos de una carpeta que cuenta como uno.
fn lo_que_ocupa(carpeta: &Path) -> u64 {
    let mut suma = 0;
    let mut pendientes = vec![carpeta.to_owned()];
    while let Some(donde) = pendientes.pop() {
        for e in std::fs::read_dir(donde).into_iter().flatten().flatten() {
            match e.metadata() {
                Ok(m) if m.is_dir() => pendientes.push(e.path()),
                Ok(m) => suma += m.len(),
                Err(_) => {}
            }
        }
    }
    suma
}

/// ¿Lleva la marca de macOS de lo que baja Undaload?
pub(crate) fn marcado(ruta: &Path) -> bool {
    atributo(ruta, "com.apple.quarantine").is_some_and(|m| m.ends_with(b"undaload"))
}

/// Un atributo extendido, sin seguir enlaces.
pub(crate) fn atributo(ruta: &Path, nombre: &str) -> Option<Vec<u8>> {
    let (ruta, nombre) = (
        CString::new(ruta.as_os_str().as_bytes()).ok()?,
        CString::new(nombre).ok()?,
    );
    let pedir = |donde: *mut libc::c_void, cabe: usize| {
        // SAFETY: las dos cadenas acaban en cero y `donde` admite `cabe` bytes, o es nulo con cero.
        let n = unsafe {
            libc::getxattr(
                ruta.as_ptr(),
                nombre.as_ptr(),
                donde,
                cabe,
                0,
                libc::XATTR_NOFOLLOW,
            )
        };
        usize::try_from(n).ok().filter(|n| *n > 0)
    };
    let mut valor = vec![0_u8; pedir(std::ptr::null_mut(), 0)?];
    let leidos = pedir(valor.as_mut_ptr().cast(), valor.len())?;
    valor.truncate(leidos);
    Some(valor)
}

/// Lleva un archivo o una carpeta a otra carpeta, sin pisar nada. Entre discos deja una copia comprobada y
/// el original donde estaba. Dice dónde queda y si es una copia.
pub(crate) fn llevar_todo(origen: &Path, carpeta: &Path, nombre: &str) -> Result<(PathBuf, bool)> {
    if !origen.symlink_metadata()?.is_dir() {
        return crate::manager::carpeta::llevar(origen, carpeta, nombre, None);
    }
    match mover_a_libre(origen, carpeta, nombre) {
        Ok(ruta) => return Ok((ruta, false)),
        Err(e) if e.kind() == std::io::ErrorKind::CrossesDevices => {}
        Err(e) => return Err(crate::fallos::causa(&e).into()),
    }
    copiar_todo(origen, carpeta, nombre).map(|ruta| (ruta, true))
}

/// Una copia de un archivo o una carpeta. En el mismo disco es un clon, que no ocupa; en otro, se comprueba.
pub(crate) fn copiar_todo(origen: &Path, carpeta: &Path, nombre: &str) -> Result<PathBuf> {
    // A un nombre que no puede ser de nadie; el bueno se pone al final.
    let a_medias = carpeta.join(format!(
        ".undaload-copia-{}-{}",
        std::process::id(),
        crate::emision::token_aleatorio()?
    ));
    let hecha = match crate::dentro::clonar(&crate::dentro::abrir_suelto(origen)?, &a_medias) {
        Ok(()) => Ok(()),
        Err(e) if matches!(e.raw_os_error(), Some(libc::ENOTSUP | libc::EXDEV)) => {
            let ocupa = if origen.is_dir() {
                lo_que_ocupa(origen)
            } else {
                origen.metadata()?.len()
            };
            if crate::salud::espacio_libre_bytes(carpeta).is_some_and(|libre| libre < ocupa) {
                return Err("no hay sitio suficiente en el disco de destino".into());
            }
            copiar_entera(origen, &a_medias)
        }
        Err(e) => Err(crate::fallos::causa(&e).into()),
    };
    hecha
        .and_then(|()| Ok(mover_a_libre(&a_medias, carpeta, nombre)?))
        .inspect_err(|_| {
            let _ = borrar(&a_medias);
        })
}

/// Pone un archivo o una carpeta en `carpeta` con ese nombre, o con un número detrás si está cogido. Nunca
/// pisa: lo comprueba el sistema al moverlo.
pub(crate) fn mover_a_libre(
    origen: &Path,
    carpeta: &Path,
    nombre: &str,
) -> std::io::Result<PathBuf> {
    let de = CString::new(origen.as_os_str().as_bytes())?;
    loop {
        let ruta = crate::ordenar::libre(carpeta, nombre);
        let a = CString::new(ruta.as_os_str().as_bytes())?;
        // SAFETY: las dos cadenas acaban en cero y viven durante la llamada.
        if unsafe { libc::renamex_np(de.as_ptr(), a.as_ptr(), libc::RENAME_EXCL) } == 0 {
            return Ok(ruta);
        }
        let e = std::io::Error::last_os_error();
        match e.raw_os_error() {
            Some(libc::EEXIST) => {}
            // Un disco que no sabe negarse (exFAT): se ocupa el nombre antes de mover.
            Some(libc::ENOTSUP | libc::EINVAL) => {
                match crate::directa::mover_a_libre(origen, &ruta) {
                    Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
                    fin => return fin.map(|()| ruta),
                }
            }
            _ => return Err(e),
        }
    }
}

fn copiar_entera(origen: &Path, destino: &Path) -> Result<()> {
    let datos = origen.symlink_metadata()?;
    if datos.is_symlink() {
        std::os::unix::fs::symlink(std::fs::read_link(origen)?, destino)?;
    } else if datos.is_dir() {
        std::fs::create_dir(destino)?;
        for entrada in std::fs::read_dir(origen)? {
            let entrada = entrada?;
            copiar_entera(&entrada.path(), &destino.join(entrada.file_name()))?;
        }
        std::fs::set_permissions(destino, datos.permissions())?;
    } else {
        crate::restos::copiar(origen, destino, None)?;
        File::open(destino)?.sync_all()?;
        if crate::hash::sha256_archivo(origen)? != crate::hash::sha256_archivo(destino)? {
            return Err("la copia no coincide con el original".into());
        }
    }
    Ok(())
}

/// Quita el original de algo que ya está copiado en otro disco. O se va entero o no se toca: una carpeta se
/// aparta de una vez, y lo que luego no se deje borrar va a la Papelera.
///
/// Aquí solo se aparta, que es en el acto. Lo apartado se borra con [`Apartado::borrar`]: puede llevar su rato, y antes
/// hay que decir dónde está lo que se ha movido.
pub(crate) fn retirar(ruta: &Path) -> Result<Apartado> {
    if !ruta.symlink_metadata()?.is_dir() {
        std::fs::remove_file(ruta)?;
        return Ok(Apartado(None));
    }
    let carpeta = ruta.parent().ok_or("no tiene carpeta")?;
    let aparte = crate::de_paso::sitio(carpeta, "mudada", "")?;
    std::fs::rename(ruta, &aparte)?;
    Ok(Apartado(Some(aparte)))
}

/// Un original que ya no está en su sitio y falta por borrar.
#[must_use = "hay que borrarlo"]
#[derive(Debug, Default)]
pub(crate) struct Apartado(Option<PathBuf>);

impl Apartado {
    pub(crate) fn borrar(self) {
        let Some(aparte) = self.0 else { return };
        if std::fs::remove_dir_all(&aparte).is_err()
            && let Err(e) = crate::salud::tirar(&aparte)
        {
            undaload_sistema::diario::anotar("biblioteca", e);
        }
    }
}

pub(crate) fn borrar(ruta: &Path) -> std::io::Result<()> {
    if ruta.symlink_metadata()?.is_dir() {
        std::fs::remove_dir_all(ruta)
    } else {
        std::fs::remove_file(ruta)
    }
}

#[cfg(test)]
mod tests;
