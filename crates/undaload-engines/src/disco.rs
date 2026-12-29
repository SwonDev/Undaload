//! Los discos de vídeo que están en el Mac: un DVD o un Blu-ray, en una imagen o en su carpeta.
//!
//! Solo los que no llevan protección. La libmpv que se usa trae con qué quitársela a un DVD, así que se mira
//! antes de dársela: con un solo trozo cifrado, el disco no se abre.

use std::collections::HashSet;
use std::fs::File;
use std::os::unix::fs::FileExt as _;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use crate::Result;

/// Lo que mide un sector.
const SECTOR: usize = 2_048;
/// Sectores que se miran de cada archivo, repartidos por todo él. En un disco cifrado lo están casi todos.
const MUESTRAS: u64 = 1_200;
/// Lo más que ocupa la lista de lo que hay en la raíz de una imagen.
const MAX_RAIZ: usize = 256 * 1024;
/// Trozo del principio de una imagen en el que se busca su índice, si no lo dice de la forma antigua.
const PRINCIPIO: usize = 8 * 1024 * 1024;
/// Imágenes que se recuerdan.
const MAX_SABIDAS: usize = 5_000;

/// De qué es.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Clase {
    Dvd,
    BluRay,
}

/// Un disco que se puede ver.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Disco {
    /// Lo que se le dice a quien lo abre: la imagen, la carpeta `VIDEO_TS` o la que lleva dentro `BDMV`.
    pub ruta: PathBuf,
    /// Lo único que hace falta poder leer. De un Blu-ray en su carpeta es solo `BDMV`: al lado puede haber de todo.
    pub lee: PathBuf,
    pub clase: Clase,
}

const PROTEGIDO: &str = "Este disco está protegido contra copia y aquí no se abre";
const SIN_MONTAR: &str =
    "Esta imagen es de un formato antiguo: móntala desde el Finder y ábrela desde ahí";

/// ¿Es una imagen de disco, por su nombre? Lo que lleva se sabe al mirarla.
#[must_use]
pub fn es_imagen(ruta: &Path) -> bool {
    ruta.extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("iso") || e.eq_ignore_ascii_case("img"))
}

static DE_VIDEO: Mutex<Option<HashSet<String>>> = Mutex::new(None);

fn nombre(ruta: &Path) -> Option<String> {
    Some(ruta.file_name()?.to_string_lossy().to_lowercase())
}

/// ¿Se ha visto ya que una imagen con ese nombre lleva un DVD o un Blu-ray? No lee nada: lo dice
/// [`reconocer`], y al abrirla se mira de verdad.
#[must_use]
pub fn es_de_video(ruta: &Path) -> bool {
    if !es_imagen(ruta) {
        return false;
    }
    let sabidas = DE_VIDEO.lock().unwrap_or_else(PoisonError::into_inner);
    let suya = nombre(ruta);
    sabidas
        .as_ref()
        .is_some_and(|s| suya.is_some_and(|n| s.contains(&n)))
}

/// Mira si una imagen lleva un disco de vídeo y lo recuerda. Lee el disco.
pub fn reconocer(ruta: &Path) {
    if !es_imagen(ruta) || es_de_video(ruta) {
        return;
    }
    let lleva = crate::dentro::abrir_suelto(ruta)
        .is_ok_and(|a| dentro_de(&a).is_ok_and(|d| d.clase().is_some()));
    if lleva && let Some(suya) = nombre(ruta) {
        let mut sabidas = DE_VIDEO.lock().unwrap_or_else(PoisonError::into_inner);
        let sabidas = sabidas.get_or_insert_default();
        if sabidas.len() < MAX_SABIDAS {
            sabidas.insert(suya);
        }
    }
}

/// El disco al que pertenece un archivo: él mismo si es una imagen, o el de su carpeta. `Ok(None)` si no es de
/// ninguno. Lee el disco.
///
/// # Errors
/// Con lo que hay que decir si lo es y no se puede ver: está protegido o no se puede leer sin montarlo.
pub fn mirar(archivo: &Path) -> Result<Option<Disco>> {
    if es_imagen(archivo) {
        return de_imagen(archivo);
    }
    let Some((carpeta, clase)) = archivo.ancestors().skip(1).find_map(|c| {
        let nombre = c.file_name()?;
        let clase = if nombre.eq_ignore_ascii_case("VIDEO_TS") {
            Clase::Dvd
        } else if nombre.eq_ignore_ascii_case("BDMV") {
            Clase::BluRay
        } else {
            return None;
        };
        Some((c, clase))
    }) else {
        return Ok(None);
    };
    let Some(ruta) = carpeta.parent() else {
        return Ok(None);
    };
    let indice = match clase {
        Clase::Dvd => "VIDEO_TS.IFO",
        Clase::BluRay => "index.bdmv",
    };
    // Unos VOB sueltos en una carpeta con ese nombre se ven como lo que son.
    if hay(carpeta, indice).is_none() {
        return Ok(None);
    }
    let protegido = match clase {
        Clase::Dvd => alguno(carpeta, "vob", cifrado_de_dvd)?,
        Clase::BluRay => {
            hay(ruta, "AACS").is_some()
                || match hay(carpeta, "STREAM") {
                    Some(videos) => alguno(&videos, "m2ts", cifrado_de_bluray)?,
                    None => false,
                }
        }
    };
    if protegido {
        return Err(PROTEGIDO.into());
    }
    let suya = match clase {
        Clase::Dvd => carpeta,
        Clase::BluRay => ruta,
    };
    Ok(Some(Disco {
        ruta: suya.to_owned(),
        lee: carpeta.to_owned(),
        clase,
    }))
}

/// Lo que se llama así en una carpeta, escrito como sea.
fn hay(carpeta: &Path, como: &str) -> Option<PathBuf> {
    std::fs::read_dir(carpeta)
        .ok()?
        .flatten()
        .find(|e| e.file_name().eq_ignore_ascii_case(como))
        .map(|e| e.path())
}

fn alguno(carpeta: &Path, extension: &str, cifrado: fn(&[u8]) -> bool) -> Result<bool> {
    for e in std::fs::read_dir(carpeta)?.flatten().take(2_000) {
        let ruta = e.path();
        let suyo = ruta
            .extension()
            .is_some_and(|x| x.eq_ignore_ascii_case(extension));
        if suyo && e.file_type()?.is_file() {
            let archivo = crate::dentro::abrir_suelto(&ruta)?;
            if hay_cifrado(&archivo, cifrado)? {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

fn de_imagen(ruta: &Path) -> Result<Option<Disco>> {
    let archivo = crate::dentro::abrir_suelto(ruta)?;
    let dentro = dentro_de(&archivo)?;
    let Some(clase) = dentro.clase() else {
        return Ok(None);
    };
    let cifrado = match clase {
        Clase::Dvd => cifrado_de_dvd,
        Clase::BluRay => cifrado_de_bluray,
    };
    if dentro.proteccion || hay_cifrado(&archivo, cifrado)? {
        return Err(PROTEGIDO.into());
    }
    if !dentro.udf {
        return Err(SIN_MONTAR.into());
    }
    Ok(Some(Disco {
        ruta: ruta.to_owned(),
        lee: ruta.to_owned(),
        clase,
    }))
}

/// Lo que dice el índice de una imagen.
#[derive(Debug, Default)]
struct Dentro {
    dvd: bool,
    bluray: bool,
    proteccion: bool,
    /// Lleva el índice que entiende quien los lee.
    udf: bool,
}

impl Dentro {
    fn clase(&self) -> Option<Clase> {
        if self.bluray {
            Some(Clase::BluRay)
        } else if self.dvd {
            Some(Clase::Dvd)
        } else {
            None
        }
    }

    fn apuntar(&mut self, nombre: &[u8]) {
        self.dvd |= nombre.eq_ignore_ascii_case(b"VIDEO_TS");
        self.bluray |= nombre.eq_ignore_ascii_case(b"BDMV");
        self.proteccion |= nombre.eq_ignore_ascii_case(b"AACS");
    }
}

fn dentro_de(archivo: &File) -> Result<Dentro> {
    let mut d = Dentro::default();
    let mut raiz = None;
    let mut s = [0_u8; SECTOR];
    for n in 16..48 {
        if archivo.read_exact_at(&mut s, n * SECTOR as u64).is_err() {
            break;
        }
        match &s[1..6] {
            b"CD001" if s[0] == 1 && raiz.is_none() => {
                let numero = |i: usize| u32::from_le_bytes([s[i], s[i + 1], s[i + 2], s[i + 3]]);
                raiz = Some((numero(158), numero(166)));
            }
            b"NSR02" | b"NSR03" => d.udf = true,
            _ => {}
        }
    }
    if let Some((sector, mide)) = raiz {
        let mut lista = vec![0; (mide as usize).min(MAX_RAIZ)];
        if archivo
            .read_exact_at(&mut lista, u64::from(sector) * SECTOR as u64)
            .is_ok()
        {
            de_la_raiz(&lista, &mut d);
        }
    }
    if d.udf && d.clase().is_none() {
        // Un Blu-ray solo lleva el índice moderno: el nombre va escrito tras un 8, que es «una letra, un byte».
        let mide = archivo.metadata()?.len().min(PRINCIPIO as u64) as usize;
        let mut principio = vec![0; mide];
        archivo.read_exact_at(&mut principio, 0)?;
        for nombre in [&b"BDMV"[..], b"VIDEO_TS", b"AACS"] {
            let marca: Vec<u8> = std::iter::once(8).chain(nombre.iter().copied()).collect();
            if principio.windows(marca.len()).any(|w| w == marca) {
                d.apuntar(nombre);
            }
        }
    }
    Ok(d)
}

/// Los nombres de la raíz, en el índice de la forma antigua.
fn de_la_raiz(lista: &[u8], d: &mut Dentro) {
    let mut i = 0;
    while i < lista.len() {
        let largo = usize::from(lista[i]);
        if largo == 0 {
            // Ninguno se parte entre dos sectores.
            i = (i / SECTOR + 1) * SECTOR;
            continue;
        }
        let nombre = lista
            .get(i + 32)
            .and_then(|n| lista.get(i + 33..i + 33 + usize::from(*n)));
        if let Some(nombre) = nombre {
            d.apuntar(nombre);
        }
        i += largo;
    }
}

/// Mira sectores repartidos por todo el archivo.
fn hay_cifrado(archivo: &File, cifrado: fn(&[u8]) -> bool) -> Result<bool> {
    // Tres seguidos: en un Blu-ray la marca va en el primero de cada tres.
    const JUNTOS: usize = 3;
    let sectores = archivo.metadata()?.len() / SECTOR as u64;
    let paso = (sectores / MUESTRAS).max(1);
    let mut trozo = [0_u8; SECTOR * JUNTOS];
    let mut n = 0;
    while n + JUNTOS as u64 <= sectores {
        archivo.read_exact_at(&mut trozo, n * SECTOR as u64)?;
        if trozo.as_chunks::<SECTOR>().0.iter().any(|s| cifrado(s)) {
            return Ok(true);
        }
        n += paso.max(JUNTOS as u64);
    }
    Ok(false)
}

/// Un paquete de un DVD dice en dos de sus bits si lo que lleva va cifrado.
fn cifrado_de_dvd(s: &[u8]) -> bool {
    let paquete = s.starts_with(&[0, 0, 1, 0xBA]) && s[14..17] == [0, 0, 1];
    // De imagen, de sonido o de lo demás. Los del índice nunca se cifran y no tienen esos bits.
    let con_marca = s[17] == 0xBD || (0xC0..=0xEF).contains(&s[17]);
    paquete && con_marca && s[20] & 0xC0 == 0x80 && s[20] & 0x30 != 0
}

/// En un Blu-ray cifrado solo se lee el principio de cada tres sectores, y lo dice en sus dos primeros bits.
fn cifrado_de_bluray(s: &[u8]) -> bool {
    const PAQUETE: usize = 192;
    let sincronia = |i: usize| s[i * PAQUETE + 4] == 0x47;
    s[0] & 0xC0 == 0xC0 && sincronia(0) && !(1..5).any(sincronia)
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Carpeta(PathBuf);

    impl Carpeta {
        fn nueva(como: &str) -> Self {
            let c =
                std::env::temp_dir().join(format!("undaload-disco-{como}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&c);
            std::fs::create_dir_all(&c).expect("carpeta");
            Self(c)
        }

        fn con(&self, ruta: &str, bytes: &[u8]) -> PathBuf {
            let r = self.0.join(ruta);
            std::fs::create_dir_all(r.parent().expect("carpeta")).expect("carpeta");
            std::fs::write(&r, bytes).expect("escribe");
            r
        }
    }

    impl Drop for Carpeta {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// Un sector de vídeo de un DVD.
    fn paquete(cifrado: bool) -> Vec<u8> {
        let mut s = vec![0x55; SECTOR];
        s[..4].copy_from_slice(&[0, 0, 1, 0xBA]);
        s[14..18].copy_from_slice(&[0, 0, 1, 0xE0]);
        s[20] = if cifrado { 0x90 } else { 0x80 };
        s
    }

    /// Una imagen con esas carpetas en la raíz.
    fn imagen(carpetas: &[&str], udf: bool, resto: &[u8]) -> Vec<u8> {
        let mut b = vec![0; 20 * SECTOR];
        let en = |n: usize| n * SECTOR;
        b[en(16)] = 1;
        b[en(16) + 1..en(16) + 6].copy_from_slice(b"CD001");
        b[en(16) + 158..en(16) + 162].copy_from_slice(&19_u32.to_le_bytes());
        b[en(16) + 166..en(16) + 170].copy_from_slice(&(SECTOR as u32).to_le_bytes());
        if udf {
            b[en(18) + 1..en(18) + 6].copy_from_slice(b"NSR02");
        }
        let mut i = en(19);
        for c in carpetas {
            b[i] = (34 + c.len()) as u8;
            b[i + 32] = c.len() as u8;
            b[i + 33..i + 33 + c.len()].copy_from_slice(c.as_bytes());
            i += 34 + c.len();
        }
        b.extend_from_slice(resto);
        b
    }

    #[test]
    fn se_abre_el_que_no_lleva_proteccion_y_el_cifrado_no() {
        let c = Carpeta::nueva("dvd");
        let limpio: Vec<u8> = (0..60).flat_map(|_| paquete(false)).collect();
        c.con("Peli/VIDEO_TS/VIDEO_TS.IFO", b"DVDVIDEO-VMG");
        let vob = c.con("Peli/VIDEO_TS/VTS_01_1.VOB", &limpio);
        let disco = mirar(&vob).expect("mira").expect("es un disco");
        assert_eq!(
            (disco.ruta, disco.clase),
            (c.0.join("Peli/VIDEO_TS"), Clase::Dvd)
        );
        let mut mezcla = limpio.clone();
        mezcla[SECTOR * 30..SECTOR * 31].copy_from_slice(&paquete(true));
        std::fs::write(&vob, mezcla).expect("escribe");
        assert!(
            mirar(&vob)
                .expect_err("no")
                .to_string()
                .contains("protegido")
        );
        // Sin su índice es un vídeo suelto.
        let suelto = c.con("Otra/VIDEO_TS/VTS_01_1.VOB", &limpio);
        assert_eq!(mirar(&suelto).expect("mira"), None);
        assert_eq!(mirar(&c.con("Otra/peli.mkv", b"x")).expect("mira"), None);
    }

    #[test]
    fn de_una_imagen_se_sabe_lo_que_lleva() {
        let c = Carpeta::nueva("iso");
        let limpio: Vec<u8> = (0..30).flat_map(|_| paquete(false)).collect();
        let dvd = c.con(
            "Peli de T142.iso",
            &imagen(&["AUDIO_TS", "VIDEO_TS"], true, &limpio),
        );
        assert!(!es_de_video(&dvd), "aún no se ha mirado");
        reconocer(&dvd);
        assert!(es_de_video(Path::new("otra/peli de t142.ISO")));
        assert_eq!(
            mirar(&dvd).expect("mira").map(|d| d.clase),
            Some(Clase::Dvd)
        );
        let cifrado = c.con(
            "b.iso",
            &imagen(&["VIDEO_TS"], true, &paquete(true).repeat(9)),
        );
        assert!(mirar(&cifrado).is_err());
        let viejo = c.con("c.iso", &imagen(&["VIDEO_TS"], false, &limpio));
        assert!(
            mirar(&viejo)
                .expect_err("no")
                .to_string()
                .contains("móntala")
        );
        let linux = c.con("d.iso", &imagen(&["casper"], true, b""));
        reconocer(&linux);
        assert!(!es_de_video(&linux) && mirar(&linux).expect("mira").is_none());
        // Un Blu-ray solo lleva el índice moderno.
        let mut azul = imagen(&[], true, b"\x08BDMV y luego \x08CERTIFICATE");
        let ruta = c.con("e.iso", &azul);
        assert_eq!(
            mirar(&ruta).expect("mira").map(|d| d.clase),
            Some(Clase::BluRay)
        );
        azul.extend_from_slice(b"\x08AACS");
        assert!(mirar(&c.con("f.iso", &azul)).is_err());
    }

    #[test]
    fn un_bluray_cifrado_se_nota_en_sus_paquetes() {
        let mut limpio = vec![0; SECTOR];
        for i in 0..10 {
            limpio[i * 192 + 4] = 0x47;
        }
        assert!(!cifrado_de_bluray(&limpio));
        let mut malo = vec![0x11; SECTOR];
        (malo[0], malo[4]) = (0xC0, 0x47);
        assert!(cifrado_de_bluray(&malo));
    }
}
