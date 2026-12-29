//! ZIP, RAR, 7z y TAR con la libarchive de macOS, sin sacar nada al disco.
//!
//! Solo se puede leer hacia delante. En un ZIP saltarse lo de antes no cuesta nada; en un 7z o en un RAR
//! seguido hay que descomprimirlo, así que lo que se va pasando se deja en un archivo sin nombre que presta
//! la app, y volver atrás es leerlo de ahí.

use std::collections::HashMap;
use std::ffi::{CStr, CString, c_char, c_void};
use std::fs::File;
use std::io::{Seek as _, SeekFrom};
use std::os::fd::AsRawFd as _;
use std::os::unix::fs::FileExt as _;
use std::path::Path;
use std::ptr::{NonNull, null, null_mut};
use std::sync::{Arc, Mutex, PoisonError};

use rune_objc::cf::{CFString, CfRef};

use super::Paro;
use super::sistema::*;
use crate::mensajes::{Entrada, Fallo, MAX_ENTRADA, MAX_ENTRADAS};

/// Lo que se lee de una vez.
const TROZO: usize = 256 << 10;
/// Lo que se guarda en memoria de lo ya descomprimido, si no hay dónde dejarlo.
const EN_MEMORIA: usize = 96 << 20;
/// Lo que se deja como mucho en el archivo prestado.
const PRESTADO: u64 = 3 << 30;

/// ¿Empieza como un comprimido? El segundo dice si leer algo obliga a descomprimir lo de antes.
pub(super) fn lo_es(principio: &[u8]) -> Option<bool> {
    let empieza = |marca: &[u8]| principio.starts_with(marca);
    if empieza(b"PK\x03\x04") || empieza(b"PK\x05\x06") || empieza(b"PK\x07\x08") {
        Some(false)
    } else if empieza(b"Rar!\x1a\x07")
        || empieza(b"7z\xbc\xaf\x27\x1c")
        || empieza(b"\x1f\x8b")
        || empieza(b"BZh")
        || empieza(b"\xfd7zXZ\0")
    {
        Some(true)
    } else if principio.get(257..262) == Some(b"ustar") {
        Some(false)
    } else {
        None
    }
}

/// Un comprimido abierto por el principio.
struct Lector {
    suyo: NonNull<Archive>,
    /// Número de lo próximo que saldrá.
    siguiente: u32,
    /// Se le ha dado una contraseña.
    con_clave: bool,
}

// SAFETY: libarchive no ata un lector a su hilo; siempre lo usa uno a la vez, con el cerrojo de `Estado`.
unsafe impl Send for Lector {}

impl Drop for Lector {
    fn drop(&mut self) {
        // SAFETY: lo creó `abrir` y no se ha soltado.
        unsafe { archive_read_free(self.suyo.as_ptr()) };
    }
}

fn texto(t: *const c_char) -> Option<String> {
    // SAFETY: libarchive da un texto acabado en cero que vale hasta la siguiente llamada, o nada.
    (!t.is_null()).then(|| unsafe { CStr::from_ptr(t) }.to_string_lossy().into_owned())
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFStringConvertWindowsCodepageToEncoding(pagina: u32) -> u32;
    fn CFStringCreateWithBytes(
        donde: *const c_void,
        bytes: *const u8,
        cuantos: isize,
        letras: u32,
        con_marca: u8,
    ) -> *const CFString;
}

/// Un nombre escrito en otras letras, si se entiende entero en ellas.
fn en_las_suyas(crudo: &[u8], pagina: u32) -> Option<String> {
    // SAFETY: los bytes son los que se dicen y macOS los copia; lo que devuelve es nuevo y solo de aquí, o nada.
    let suyo = unsafe {
        let letras = CFStringConvertWindowsCodepageToEncoding(pagina);
        CfRef::from_create_rule(CFStringCreateWithBytes(
            null(),
            crudo.as_ptr(),
            crudo.len() as isize,
            letras,
            0,
        ))
    }?;
    Some(suyo.to_string_utf8())
}

/// Las tildes, en la misma letra: libarchive las separa.
fn con_tildes_juntas(nombre: String) -> String {
    if nombre.is_ascii() {
        return nombre;
    }
    let suyo = CFString::from_str(&nombre);
    // SAFETY: el texto está vivo; la copia es nueva, solo de aquí y se puede cambiar.
    unsafe {
        let Some(copia) =
            CfRef::from_create_rule(CFStringCreateMutableCopy(null(), 0, suyo.as_ptr()))
        else {
            return nombre;
        };
        CFStringNormalize(copia.as_ptr(), JUNTAS);
        copia.to_string_utf8()
    }
}

impl Lector {
    fn abrir(archivo: &File, clave: Option<&CStr>) -> Result<Self, Fallo> {
        let mut suelto = archivo;
        // Otro lector, o el taller de antes, lo dejó por donde iba.
        suelto.seek(SeekFrom::Start(0)).map_err(|_| Fallo::Danado)?;
        // SAFETY: el lector recién creado es válido, y el archivo vive tanto como el documento.
        unsafe {
            let suyo = NonNull::new(archive_read_new()).ok_or(Fallo::Demasiado)?;
            let lector = Self {
                suyo,
                siguiente: 0,
                con_clave: clave.is_some(),
            };
            let a = suyo.as_ptr();
            archive_read_support_filter_gzip(a);
            archive_read_support_filter_bzip2(a);
            archive_read_support_filter_xz(a);
            archive_read_support_format_zip_seekable(a);
            archive_read_support_format_zip_streamable(a);
            archive_read_support_format_rar(a);
            archive_read_support_format_rar5(a);
            archive_read_support_format_7zip(a);
            archive_read_support_format_tar(a);
            // Copia la contraseña: no hace falta que siga viva.
            if let Some(clave) = clave
                && archive_read_add_passphrase(a, clave.as_ptr()) != BIEN
            {
                return Err(Fallo::ConClave);
            }
            if archive_read_open_fd(a, archivo.as_raw_fd(), TROZO) != BIEN {
                return Err(lector.fallo());
            }
            Ok(lector)
        }
    }

    /// Lo que ha pasado, según lo cuenta libarchive.
    fn fallo(&self) -> Fallo {
        // SAFETY: el lector está vivo.
        let motivo = texto(unsafe { archive_error_string(self.suyo.as_ptr()) })
            .unwrap_or_default()
            .to_lowercase();
        let dice = |cosas: &[&str]| cosas.iter().any(|c| motivo.contains(c));
        // Con contraseña puesta, que siga cifrado es que no se sabe descifrar: les pasa a los 7z y a los RAR.
        if dice(&["passphrase", "password"]) || !self.con_clave && dice(&["encrypt"]) {
            Fallo::ConClave
        } else if dice(&["unsupported", "unavailable", "not supported", "encrypt"]) {
            Fallo::SinSoporte
        } else if dice(&["unrecognized archive format"]) {
            Fallo::Desconocido
        } else {
            Fallo::Danado
        }
    }

    /// Lo siguiente que trae, con su número.
    fn avanzar(&mut self) -> Result<Option<(u32, Cosa)>, Fallo> {
        let mut suya = null_mut();
        // SAFETY: el lector está vivo; lo que da vale hasta la siguiente llamada y se copia aquí mismo.
        unsafe {
            match archive_read_next_header(self.suyo.as_ptr(), &raw mut suya) {
                BIEN | CON_REPAROS => {}
                FIN => return Ok(None),
                _ => return Err(self.fallo()),
            }
            let numero = self.siguiente;
            self.siguiente += 1;
            let bien = texto(archive_entry_pathname_utf8(suya));
            // Los de antes no dicen en qué letras están: se sabrá al verlos todos.
            let crudo = archive_entry_pathname(suya);
            let crudo = (bien.is_none() && !crudo.is_null())
                .then(|| CStr::from_ptr(crudo).to_bytes().to_vec());
            let nombre = bien
                .or_else(|| Some(String::from_utf8_lossy(crudo.as_deref()?).into_owned()))
                // Dice que va en UTF-8 y no es verdad: algo hay que enseñar, y que no sea otra vacía.
                .unwrap_or_else(|| format!("\u{fffd}{}", numero + 1));
            Ok(Some((
                numero,
                Cosa {
                    nombre: con_tildes_juntas(nombre),
                    crudo,
                    tamano: u64::try_from(archive_entry_size(suya)).unwrap_or(0),
                    es_archivo: u32::from(archive_entry_filetype(suya)) == ES_ARCHIVO,
                    con_clave: archive_entry_is_encrypted(suya) != 0,
                },
            )))
        }
    }

    /// Descomprime lo último que ha salido, hasta `tope`.
    fn datos(&mut self, cosa: &Cosa, tope: Tope, paro: &Paro) -> Result<Vec<u8>, Fallo> {
        if cosa.con_clave && !self.con_clave {
            return Err(Fallo::ConClave);
        }
        let limite = match tope {
            Tope::Entero => MAX_ENTRADA,
            Tope::Principio(n) => n as u64,
        };
        if matches!(tope, Tope::Entero) && cosa.tamano > limite {
            return Err(Fallo::Demasiado);
        }
        // Lo que dice que mide no obliga a nada: solo ahorra crecer de poco en poco.
        let mut hay = Vec::with_capacity(cosa.tamano.min(limite).min(32 << 20) as usize);
        loop {
            paro.seguir()?;
            let desde = hay.len();
            hay.resize(desde + TROZO, 0);
            // SAFETY: el hueco mide `TROZO` bytes desde `desde`.
            let leidos = unsafe {
                archive_read_data(
                    self.suyo.as_ptr(),
                    hay.as_mut_ptr().add(desde).cast(),
                    TROZO,
                )
            };
            let Ok(leidos) = usize::try_from(leidos) else {
                return Err(self.fallo());
            };
            hay.truncate(desde + leidos);
            if leidos == 0 {
                return Ok(hay);
            }
            if hay.len() as u64 > limite {
                return match tope {
                    Tope::Entero => Err(Fallo::Demasiado),
                    Tope::Principio(_) => Ok(hay),
                };
            }
        }
    }
}

/// Lo que dice la cabecera de algo de dentro.
struct Cosa {
    nombre: String,
    /// Como está escrito, si no es en Unicode.
    crudo: Option<Vec<u8>>,
    tamano: u64,
    es_archivo: bool,
    con_clave: bool,
}

/// Cuánto se quiere de algo.
#[derive(Clone, Copy)]
pub(super) enum Tope {
    Entero,
    /// Con el principio basta.
    Principio(usize),
}

/// Lo ya descomprimido.
#[derive(Default)]
struct Visto {
    en_memoria: HashMap<u32, Arc<Vec<u8>>>,
    /// Del que hace más que no se usa al último.
    orden: Vec<u32>,
    ocupan: usize,
    /// Dónde está cada uno en el archivo prestado.
    prestado: HashMap<u32, (u64, usize)>,
    fin: u64,
}

pub(super) struct Comprimido {
    archivo: Arc<File>,
    /// Donde dejar lo que se va pasando, si leer algo obliga a descomprimir lo de antes.
    prestado: Option<File>,
    lector: Mutex<Option<Lector>>,
    /// La contraseña, una vez que se sabe que es esa.
    clave: Mutex<Option<CString>>,
    visto: Mutex<Visto>,
}

impl Comprimido {
    pub fn nuevo(archivo: Arc<File>, seguido: bool, prestado: Option<File>) -> Self {
        Self {
            archivo,
            prestado: prestado.filter(|_| seguido),
            lector: Mutex::default(),
            clave: Mutex::default(),
            visto: Mutex::default(),
        }
    }

    /// Prueba una contraseña con lo primero que va cifrado y, si es, se queda con ella.
    pub fn probar(&self, clave: &str, paro: &Paro) -> Result<(), Fallo> {
        let clave = CString::new(clave).map_err(|_| Fallo::ConClave)?;
        if clave.is_empty() {
            return Err(Fallo::ConClave);
        }
        let mut suyo = self.lector.lock().unwrap_or_else(PoisonError::into_inner);
        let mut lector = Lector::abrir(&self.archivo, Some(&clave))?;
        while let Some((_, cosa)) = lector.avanzar()? {
            paro.seguir()?;
            if cosa.es_archivo && cosa.con_clave {
                // Entero: la marca con la que se comprueba al empezar acierta por azar una de cada 256 veces.
                match lector.datos(&cosa, Tope::Entero, paro) {
                    Ok(_) => break,
                    Err(Fallo::Danado) => return Err(Fallo::ConClave),
                    Err(e) => return Err(e),
                }
            }
        }
        *suyo = None;
        *self.clave.lock().unwrap_or_else(PoisonError::into_inner) = Some(clave);
        Ok(())
    }

    fn otro_lector(&self) -> Result<Lector, Fallo> {
        let clave = self.clave.lock().unwrap_or_else(PoisonError::into_inner);
        Lector::abrir(&self.archivo, clave.as_deref())
    }

    /// Los archivos que trae.
    pub fn entradas(&self, paro: &Paro) -> Result<Vec<Entrada>, Fallo> {
        // Uno aparte, para no perder por dónde va el otro.
        let mut lector = self.otro_lector()?;
        let mut hay = Vec::new();
        let mut crudos: Vec<(usize, Vec<u8>)> = Vec::new();
        let mut con_clave = 0;
        loop {
            paro.seguir()?;
            let (numero, cosa) = match lector.avanzar() {
                Ok(Some(suya)) => suya,
                Ok(None) => break,
                // Cortado a medias: se enseña lo que haya llegado.
                Err(Fallo::Danado) if !hay.is_empty() => break,
                Err(e) => return Err(e),
            };
            if numero as usize >= MAX_ENTRADAS {
                return Err(Fallo::Demasiado);
            }
            if cosa.es_archivo {
                con_clave += usize::from(cosa.con_clave);
                crudos.extend(cosa.crudo.map(|c| (hay.len(), c)));
                hay.push(Entrada {
                    numero,
                    nombre: cosa.nombre,
                    tamano: cosa.tamano,
                });
            }
        }
        if !lector.con_clave && !hay.is_empty() && con_clave == hay.len() {
            return Err(Fallo::ConClave);
        }
        let juntos: Vec<&[u8]> = crudos.iter().map(|(_, c)| c.as_slice()).collect();
        let suya = undaload_lectura::nombres::codificacion(&juntos);
        for (i, crudo) in &crudos {
            if let Some(nombre) = en_las_suyas(crudo, suya.pagina) {
                hay[*i].nombre = con_tildes_juntas(nombre);
            }
        }
        Ok(hay)
    }

    /// Lo que lleva dentro la entrada `cual`.
    pub fn leer(&self, cual: u32, tope: Tope, paro: &Paro) -> Result<Arc<Vec<u8>>, Fallo> {
        if let Some(ya) = self.ya_visto(cual) {
            return Ok(ya);
        }
        let mut suyo = self.lector.lock().unwrap_or_else(PoisonError::into_inner);
        // Mientras se esperaba el turno lo puede haber pasado otro.
        if let Some(ya) = self.ya_visto(cual) {
            return Ok(ya);
        }
        if suyo.as_ref().is_none_or(|l| l.siguiente > cual) {
            *suyo = None;
            *suyo = Some(self.otro_lector()?);
        }
        let Some(lector) = suyo.as_mut() else {
            return Err(Fallo::Danado);
        };
        let fin = self.hasta(lector, cual, tope, paro);
        if fin.is_err() {
            // Tras un fallo libarchive no sabe seguir.
            *suyo = None;
        }
        fin
    }

    fn hasta(
        &self,
        lector: &mut Lector,
        cual: u32,
        tope: Tope,
        paro: &Paro,
    ) -> Result<Arc<Vec<u8>>, Fallo> {
        loop {
            paro.seguir()?;
            let Some((numero, cosa)) = lector.avanzar()? else {
                return Err(Fallo::NoEsta);
            };
            if numero == cual {
                if !cosa.es_archivo {
                    return Err(Fallo::NoEsta);
                }
                // Si luego hay que volver, entero sale gratis.
                let tope = if self.prestado.is_some() {
                    Tope::Entero
                } else {
                    tope
                };
                let datos = Arc::new(lector.datos(&cosa, tope, paro)?);
                if matches!(tope, Tope::Entero) {
                    self.guardar(numero, &datos);
                }
                return Ok(datos);
            }
            if self.prestado.is_some()
                && cosa.es_archivo
                && se_vuelve_a_pedir(&cosa.nombre)
                && !self.esta(numero)
                && cosa.tamano <= MAX_ENTRADA
            {
                // Uno roto por el camino no impide llegar al que se busca.
                match lector.datos(&cosa, Tope::Entero, paro) {
                    Ok(datos) => self.guardar(numero, &Arc::new(datos)),
                    Err(Fallo::Cancelado) => return Err(Fallo::Cancelado),
                    Err(_) => {}
                }
            }
        }
    }

    fn esta(&self, cual: u32) -> bool {
        let visto = self.visto.lock().unwrap_or_else(PoisonError::into_inner);
        visto.prestado.contains_key(&cual)
    }

    fn ya_visto(&self, cual: u32) -> Option<Arc<Vec<u8>>> {
        let mut visto = self.visto.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(datos) = visto.en_memoria.get(&cual).cloned() {
            visto.orden.retain(|n| *n != cual);
            visto.orden.push(cual);
            return Some(datos);
        }
        let (desde, largo) = *visto.prestado.get(&cual)?;
        drop(visto);
        let mut datos = vec![0; largo];
        self.prestado
            .as_ref()?
            .read_exact_at(&mut datos, desde)
            .ok()?;
        Some(Arc::new(datos))
    }

    fn guardar(&self, cual: u32, datos: &Arc<Vec<u8>>) {
        let mut visto = self.visto.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(prestado) = &self.prestado {
            let desde = visto.fin;
            if desde + datos.len() as u64 <= PRESTADO && prestado.write_all_at(datos, desde).is_ok()
            {
                visto.fin += datos.len() as u64;
                visto.prestado.insert(cual, (desde, datos.len()));
                return;
            }
        }
        if datos.len() > EN_MEMORIA {
            return;
        }
        visto.ocupan += datos.len();
        visto.en_memoria.insert(cual, Arc::clone(datos));
        visto.orden.push(cual);
        while visto.ocupan > EN_MEMORIA {
            let primero = visto.orden.remove(0);
            if let Some(fuera) = visto.en_memoria.remove(&primero) {
                visto.ocupan -= fuera.len();
            }
        }
    }
}

/// Lo que merece guardarse al pasar: páginas, y lo que cuenta de qué van.
fn se_vuelve_a_pedir(nombre: &str) -> bool {
    const PAGINAS: [&str; 16] = [
        "jpg", "jpeg", "jpe", "png", "webp", "gif", "avif", "heic", "heif", "jxl", "bmp", "tif",
        "tiff", "svg", "xml", "txt",
    ];
    Path::new(nombre)
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| PAGINAS.iter().any(|p| p.eq_ignore_ascii_case(e)))
}
