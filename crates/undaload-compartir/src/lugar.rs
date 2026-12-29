//! Quitar de una foto o un vídeo dónde se hizo, y de una foto quién la hizo, el número de serie de la cámara y
//! la miniatura, que puede enseñar lo que se recortó. Sin tocar el original ni hacer una copia: se sabe qué bytes lo
//! dicen y, al dar el archivo, salen cambiados por otros que no dicen nada. El tamaño es el mismo.

use std::fs::File;
use std::io;
use std::ops::Range;

use memchr::memmem;

use crate::raiz::{leer, leer_hasta};

/// Unos bytes que salen distintos de como están en el disco.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Parche {
    pub desde: u64,
    pub bytes: Vec<u8>,
}

/// Las fotos más grandes no se miran: ninguna cámara de la calle las hace.
const FOTO_MAXIMA: u64 = 400 << 20;

/// El índice de un vídeo de horas ronda los 10 MiB.
const INDICE_MAXIMO: u64 = 64 << 20;

/// Lo que se lee de cada punta para saber si una foto lleva el lugar.
const PUNTA: usize = 256 << 10;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Clase {
    Foto,
    /// Como la saca el sensor, o un TIFF: lo del fabricante hace falta para revelarla y no se toca.
    Cruda,
    Png,
    Video,
}

/// Lo que se busca.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Que {
    Lugar,
    Todo,
}

fn clase(nombre: &str) -> Option<Clase> {
    let extension = nombre.rsplit_once('.')?.1.to_ascii_lowercase();
    Some(match extension.as_str() {
        "jpg" | "jpeg" | "jpe" | "heic" | "heif" | "hif" | "avif" | "webp" | "jxl" => Clase::Foto,
        "tif" | "tiff" | "dng" | "nef" | "arw" | "cr2" | "cr3" | "orf" | "rw2" | "pef" | "raf"
        | "srw" => Clase::Cruda,
        "png" => Clase::Png,
        "mov" | "mp4" | "m4v" | "qt" | "3gp" => Clase::Video,
        _ => return None,
    })
}

/// ¿Puede llevarlo un archivo que se llame así?
#[must_use]
pub fn puede_tenerlo(nombre: &str) -> bool {
    clase(nombre).is_some()
}

/// ¿Es una foto sin revelar? Dentro de lo suyo, el fabricante puede poner el número de serie, y ahí se queda.
#[must_use]
pub fn es_cruda(nombre: &str) -> bool {
    clase(nombre) == Some(Clase::Cruda)
}

/// ¿Dice dónde se hizo? Mira solo donde lo ponen las cámaras y los teléfonos: sirve para avisar. Lo que se
/// quita al darlo lo decide [`parches`], que lo recorre entero.
///
/// # Errors
/// Si no se puede leer.
pub fn lo_dice(archivo: &File, nombre: &str, tamano: u64) -> io::Result<bool> {
    let Some(clase) = clase(nombre) else {
        return Ok(false);
    };
    if matches!(clase, Clase::Png | Clase::Video) {
        return Ok(!buscar(archivo, clase, tamano, Que::Lugar)?.is_empty());
    }
    let hay = |datos: &[u8]| !de_foto(datos, clase, Que::Lugar).is_empty();
    if hay(&leer_hasta(archivo, 0, PUNTA)?) {
        return Ok(true);
    }
    if tamano <= PUNTA as u64 {
        return Ok(false);
    }
    let desde = tamano.saturating_sub(PUNTA as u64).max(PUNTA as u64);
    Ok(hay(&leer_hasta(archivo, desde, PUNTA)?))
}

/// Lo que hay que cambiar para que no diga nada de eso. Vacío, si ya no lo dice.
///
/// # Errors
/// Si no se puede leer, o es tan grande que no se puede asegurar.
pub fn parches(archivo: &File, nombre: &str, tamano: u64) -> io::Result<Vec<Parche>> {
    match clase(nombre) {
        Some(clase) => buscar(archivo, clase, tamano, Que::Todo),
        None => Ok(Vec::new()),
    }
}

fn buscar(archivo: &File, clase: Clase, tamano: u64, que: Que) -> io::Result<Vec<Parche>> {
    if clase == Clase::Video {
        return de_video(archivo, tamano);
    }
    if tamano > FOTO_MAXIMA {
        return Err(io::Error::new(
            io::ErrorKind::FileTooLarge,
            "la foto es demasiado grande para quitarle el lugar",
        ));
    }
    let cuanto = usize::try_from(tamano).map_err(|_| io::ErrorKind::FileTooLarge)?;
    let datos = leer(archivo, 0, cuanto)?;
    Ok(if clase == Clase::Png {
        de_png(&datos, que)
    } else {
        de_foto(&datos, clase, que)
    })
}

/// Pone los parches que caen en un trozo que empieza en `desde`.
pub fn aplicar(parches: &[Parche], desde: u64, trozo: &mut [u8]) {
    let hasta = desde + trozo.len() as u64;
    for parche in parches {
        let suyo = parche.desde + parche.bytes.len() as u64;
        let (a, b) = (parche.desde.max(desde), suyo.min(hasta));
        if a < b {
            let (en, de) = ((a - desde) as usize, (a - parche.desde) as usize);
            let largo = (b - a) as usize;
            trozo[en..en + largo].copy_from_slice(&parche.bytes[de..de + largo]);
        }
    }
}

fn ceros(desde: usize, largo: usize) -> Parche {
    Parche {
        desde: desde as u64,
        bytes: vec![0; largo],
    }
}

/// Borra `donde` si queda algo.
fn vaciar(datos: &[u8], donde: Range<usize>, con: u8, fuera: &mut Vec<Parche>) {
    if datos
        .get(donde.clone())
        .is_some_and(|d| d.iter().any(|b| *b != con))
    {
        fuera.push(Parche {
            desde: donde.start as u64,
            bytes: vec![con; donde.len()],
        });
    }
}

/// En una foto: cada ficha EXIF, esté donde esté (hay formatos con varias), los textos XMP y los IPTC.
fn de_foto(datos: &[u8], clase: Clase, que: Que) -> Vec<Parche> {
    let mut fuera = Vec::new();
    let cruda = clase == Clase::Cruda;
    if es_tiff(datos) || es_casi_tiff(datos) {
        de_exif(datos, 0, cruda, que, &mut fuera);
    }
    for i in memmem::find_iter(datos, b"Exif\0\0") {
        if datos.get(i + 6..).is_some_and(es_tiff) {
            de_exif(datos, i + 6, cruda, que, &mut fuera);
        }
    }
    // En WebP la ficha va en un trozo «EXIF» y su tamaño, y puede no llevar la marca de arriba.
    for i in memmem::find_iter(datos, b"EXIF") {
        if datos.get(i + 8..).is_some_and(es_tiff) {
            de_exif(datos, i + 8, cruda, que, &mut fuera);
        }
    }
    // Un CR3 reparte la ficha en cajas: la 1 y la 2 son como las demás; la 4 es solo el lugar.
    for i in memmem::find_iter(datos, b"CMT") {
        let Some(ficha) = datos.get(i + 4..).filter(|d| es_tiff(d)) else {
            continue;
        };
        match datos[i + 3] {
            b'1' | b'2' => de_exif(datos, i + 4, cruda, que, &mut fuera),
            b'4' => {
                let ficha = Ficha(ficha);
                if let Some(gps) = ficha.largo(4) {
                    vaciar_gps(ficha, i + 4, gps, &mut fuera);
                }
            }
            _ => {}
        }
    }
    de_xmp(datos, que, &mut fuera);
    de_iptc(datos, que, &mut fuera);
    fuera
}

fn es_tiff(datos: &[u8]) -> bool {
    datos.starts_with(b"II*\0") || datos.starts_with(b"MM\0*")
}

/// Las de Olympus y Panasonic son un TIFF con otra marca.
fn es_casi_tiff(datos: &[u8]) -> bool {
    [b"IIRO", b"IIRS", b"MMOR", b"IIU\0"]
        .iter()
        .any(|m| datos.starts_with(*m))
}

/// Una ficha EXIF: los números van en el orden que dice su principio, y los sitios se cuentan desde él.
#[derive(Clone, Copy)]
struct Ficha<'a>(&'a [u8]);

impl Ficha<'_> {
    fn grande(self) -> bool {
        self.0.starts_with(b"MM")
    }

    fn corto(self, i: usize) -> Option<u16> {
        let b: [u8; 2] = self.0.get(i..i.checked_add(2)?)?.try_into().ok()?;
        Some(if self.grande() {
            u16::from_be_bytes(b)
        } else {
            u16::from_le_bytes(b)
        })
    }

    fn largo(self, i: usize) -> Option<usize> {
        let b: [u8; 4] = self.0.get(i..i.checked_add(4)?)?.try_into().ok()?;
        Some(if self.grande() {
            u32::from_be_bytes(b)
        } else {
            u32::from_le_bytes(b)
        } as usize)
    }

    /// Dónde está lo que dice una entrada: en ella misma, si cabe en cuatro bytes.
    fn valor(self, entrada: usize) -> Option<Range<usize>> {
        let cada = match self.corto(entrada + 2)? {
            3 | 8 => 2,
            4 | 9 | 11 | 13 => 4,
            5 | 10 | 12 => 8,
            _ => 1,
        };
        let ocupa = self.largo(entrada + 4)?.checked_mul(cada)?;
        let desde = if ocupa <= 4 {
            entrada + 8
        } else {
            self.largo(entrada + 8)?
        };
        let hasta = desde.checked_add(ocupa)?;
        (hasta <= self.0.len()).then_some(desde..hasta)
    }
}

/// Quién la hizo y con qué aparato: autor, derechos, dueño y los números de serie de cámara y objetivo.
const DE_QUIEN: [u16; 9] = [
    0x013b, 0x013c, 0x8298, 0x9c9d, 0xa420, 0xa430, 0xa431, 0xa435, 0xc62f,
];

/// Limpia una ficha que empieza en `base`.
fn de_exif(datos: &[u8], base: usize, cruda: bool, que: Que, fuera: &mut Vec<Parche>) {
    let Some(ficha) = datos.get(base..).map(Ficha) else {
        return;
    };
    let mut suyos = Vec::new();
    let mut pendientes: Vec<usize> = ficha.largo(4).into_iter().collect();
    let mut vistos = Vec::new();
    // Los de una cámara son dos o tres; más, o que se repitan, es una ficha rota.
    while let Some(apartado) = pendientes.pop().filter(|_| vistos.len() < 8) {
        if vistos.contains(&apartado) {
            continue;
        }
        let Some(cuantas) = ficha.corto(apartado).map(usize::from) else {
            continue;
        };
        let el_primero = vistos.is_empty();
        vistos.push(apartado);
        for n in 0..cuantas {
            let entrada = apartado + 2 + n * 12;
            let Some(dato) = ficha.corto(entrada) else {
                break;
            };
            match dato {
                0x8825 => {
                    if let Some(gps) = ficha.largo(entrada + 8) {
                        vaciar_gps(ficha, base, gps, fuera);
                    }
                }
                _ if que == Que::Lugar => {}
                0x8769 => pendientes.extend(ficha.largo(entrada + 8)),
                0x83bb => {
                    if let Some(v) = ficha.valor(entrada) {
                        registros(ficha.0, v, que, &mut suyos);
                    }
                }
                // Lo del fabricante: ahí va también el número de serie. Sin revelar, hace falta.
                0x927c if cruda => {}
                // Lo de Apple no lleva ninguno, y sin ello se pierden el HDR y las Live Photos.
                0x927c
                    if ficha
                        .valor(entrada)
                        .is_some_and(|v| ficha.0[v].starts_with(b"Apple iOS\0")) => {}
                _ if dato == 0x927c || DE_QUIEN.contains(&dato) => {
                    if let Some(v) = ficha.valor(entrada) {
                        vaciar(ficha.0, v, 0, &mut suyos);
                    }
                }
                _ => {}
            }
        }
        let detras = apartado + 2 + cuantas * 12;
        let Some(siguiente) = ficha.largo(detras).filter(|s| *s != 0) else {
            continue;
        };
        // El segundo es la miniatura. En las crudas puede ser la propia foto.
        if que == Que::Todo && el_primero && !cruda {
            sin_miniatura(ficha, siguiente, &mut suyos);
            vaciar(ficha.0, detras..detras + 4, 0, &mut suyos);
        }
        pendientes.push(siguiente);
    }
    fuera.extend(suyos.into_iter().map(|p| Parche {
        desde: p.desde + base as u64,
        ..p
    }));
}

fn sin_miniatura(ficha: Ficha<'_>, apartado: usize, fuera: &mut Vec<Parche>) {
    let cuantas = ficha.corto(apartado).map_or(0, usize::from);
    let dato = |cual: u16| {
        (0..cuantas)
            .map(|n| apartado + 2 + n * 12)
            .find(|e| ficha.corto(*e) == Some(cual))
            .and_then(|e| ficha.largo(e + 8))
    };
    if let (Some(desde), Some(ocupa)) = (dato(0x0201), dato(0x0202)) {
        let hasta = desde.saturating_add(ocupa).min(ficha.0.len());
        if desde < hasta {
            vaciar(ficha.0, desde..hasta, 0, fuera);
        }
    }
}

fn vaciar_gps(ficha: Ficha<'_>, base: usize, gps: usize, fuera: &mut Vec<Parche>) {
    let Some(cuantas) = ficha.corto(gps).filter(|n| (1..=64).contains(n)) else {
        return;
    };
    for n in 0..usize::from(cuantas) {
        let entrada = gps + 2 + n * 12;
        if let Some(v) = ficha.valor(entrada).filter(|v| v.len() <= 64 << 10) {
            fuera.push(ceros(base + v.start, v.len()));
        }
    }
    // Con cero entradas, no hay lugar: nadie lee lo de detrás.
    let ocupa = (2 + usize::from(cuantas) * 12).min(ficha.0.len().saturating_sub(gps));
    fuera.push(ceros(base + gps, ocupa));
}

/// Los nombres con los que XMP dice el lugar. Van como atributo (`exif:GPSLatitude="…"`) o como elemento.
const LUGAR_EN_XMP: &[&[u8]] = &[
    b"exif:GPS",
    b"photoshop:City",
    b"photoshop:State",
    b"photoshop:Country",
    b"Iptc4xmpCore:Location",
    b"Iptc4xmpCore:CountryCode",
    b"Iptc4xmpExt:City",
    b"Iptc4xmpExt:Sublocation",
    b"Iptc4xmpExt:ProvinceState",
    b"Iptc4xmpExt:CountryName",
    b"Iptc4xmpExt:CountryCode",
    b"Iptc4xmpExt:LocationName",
];

/// Y con los que dice quién la hizo, con qué aparato y cómo era antes de recortarla.
const DE_QUIEN_EN_XMP: &[&[u8]] = &[
    b"dc:creator",
    b"dc:rights",
    b"tiff:Artist",
    b"tiff:Copyright",
    b"aux:SerialNumber",
    b"aux:LensSerialNumber",
    b"aux:OwnerName",
    b"exif:ImageUniqueID",
    b"exifEX:BodySerialNumber",
    b"exifEX:LensSerialNumber",
    b"exifEX:CameraOwnerName",
    b"photoshop:AuthorsPosition",
    b"photoshop:CaptionWriter",
    b"photoshop:Credit",
    b"xmpRights:Owner",
    // Cómo dar con quien la hizo: correo, teléfono, calle…
    b"Iptc4xmpCore:Ci",
    b"xmpGImg:image",
];

fn de_xmp(datos: &[u8], que: Que, fuera: &mut Vec<Parche>) {
    /// Lo más largo es una miniatura en texto.
    const VALOR: usize = 2 << 20;
    let quien = if que == Que::Todo {
        DE_QUIEN_EN_XMP
    } else {
        &[]
    };
    for marca in LUGAR_EN_XMP.iter().chain(quien) {
        for i in memmem::find_iter(datos, marca) {
            let antes = i.checked_sub(1).map(|a| datos[a]);
            if antes == Some(b'/') {
                continue;
            }
            let resto = &datos[i..datos.len().min(i + VALOR)];
            // Hasta el final del nombre.
            let Some(n) = resto
                .iter()
                .position(|b| matches!(b, b'=' | b'>' | b'/' | b' ' | b'\n' | b'\r' | b'\t'))
            else {
                continue;
            };
            let valor = if antes == Some(b'<') {
                let Some(abre) = memchr::memchr(b'>', &resto[n..]).map(|a| n + a) else {
                    continue;
                };
                if resto[abre - 1] == b'/' {
                    continue;
                }
                let cierre = [b"</", &resto[..n]].concat();
                let Some(fin) = memmem::find(&resto[abre + 1..], &cierre) else {
                    continue;
                };
                abre + 1..abre + 1 + fin
            } else {
                let Some(abre) = resto[n..].iter().position(|b| matches!(b, b'"' | b'\'')) else {
                    continue;
                };
                let abre = n + abre;
                let Some(fin) = memchr::memchr(resto[abre], &resto[abre + 1..]) else {
                    continue;
                };
                abre + 1..abre + 1 + fin
            };
            let limpio = sin_texto(&resto[valor.clone()]);
            if limpio != resto[valor.clone()] {
                fuera.push(Parche {
                    desde: (i + valor.start) as u64,
                    bytes: limpio,
                });
            }
        }
    }
}

/// El mismo trozo de XMP con el texto en blanco. Se respetan las etiquetas de dentro (`<rdf:Alt>`), y las
/// cabeceras de un JPEG si es tan largo que va en varios trozos.
fn sin_texto(valor: &[u8]) -> Vec<u8> {
    const SIGUE: &[u8] = b"http://ns.adobe.com/xmp/extension/\0";
    /// Marca y largo, el nombre de arriba, y de qué texto es, cuánto mide y por dónde va.
    const CABECERA: usize = 4 + SIGUE.len() + 32 + 4 + 4;
    let mut limpio = Vec::with_capacity(valor.len());
    let mut en_etiqueta = false;
    let mut i = 0;
    while let Some(b) = valor.get(i) {
        if *b == 0xff && valor.get(i + 4..).is_some_and(|v| v.starts_with(SIGUE)) {
            let hasta = valor.len().min(i + CABECERA);
            limpio.extend_from_slice(&valor[i..hasta]);
            i = hasta;
            continue;
        }
        en_etiqueta |= *b == b'<';
        limpio.push(if en_etiqueta { *b } else { b' ' });
        en_etiqueta &= *b != b'>';
        i += 1;
    }
    limpio
}

/// IPTC, el de las agencias de prensa, y la miniatura de Photoshop, que van juntos.
fn de_iptc(datos: &[u8], que: Que, fuera: &mut Vec<Parche>) {
    for i in memmem::find_iter(datos, b"8BIM\x04") {
        // La marca, un nombre con su largo (par) y el tamaño.
        let nombre = usize::from(datos.get(i + 6).copied().unwrap_or(0));
        let tamano_en = i + 6 + (nombre + 2) / 2 * 2;
        let Some(b) = datos.get(tamano_en..tamano_en + 4) else {
            continue;
        };
        let tamano = u32::from_be_bytes([b[0], b[1], b[2], b[3]]) as usize;
        let en = tamano_en + 4;
        let fin = en.saturating_add(tamano).min(datos.len());
        match datos[i + 5] {
            0x04 => registros(datos, en..fin, que, fuera),
            0x09 | 0x0c if que == Que::Todo && en < fin => vaciar(datos, en..fin, 0, fuera),
            _ => {}
        }
    }
}

/// Cada dato de IPTC: ciudad, barrio, provincia y país; autor, derechos, contacto y quién lo escribió.
fn registros(datos: &[u8], donde: Range<usize>, que: Que, fuera: &mut Vec<Parche>) {
    let mut en = donde.start;
    while let Some([0x1c, apartado, dato, a, b]) = datos.get(en..en + 5) {
        let largo = usize::from(u16::from_be_bytes([*a, *b]));
        let valor = en + 5..en + 5 + largo;
        if valor.end > donde.end {
            break;
        }
        let fuera_con_el = matches!(dato, 26 | 27 | 90 | 92 | 95 | 100 | 101)
            || que == Que::Todo && matches!(dato, 80 | 85 | 110 | 116 | 118 | 122);
        en = valor.end;
        if *apartado == 2 && fuera_con_el {
            vaciar(datos, valor, b' ', fuera);
        }
    }
}

/// En un PNG cada trozo lleva su suma: si se cambia, hay que rehacerla.
fn de_png(datos: &[u8], que: Que) -> Vec<Parche> {
    let mut fuera = Vec::new();
    if !datos.starts_with(b"\x89PNG\r\n\x1a\n") {
        return fuera;
    }
    let mut en = 8;
    while let Some(cabecera) = datos.get(en..en + 8) {
        let largo =
            u32::from_be_bytes([cabecera[0], cabecera[1], cabecera[2], cabecera[3]]) as usize;
        let cuerpo = en + 8;
        let Some(suma) = cuerpo
            .checked_add(largo)
            .filter(|s| s.checked_add(4).is_some_and(|f| f <= datos.len()))
        else {
            break;
        };
        let dentro = &datos[cuerpo..suma];
        let mut suyos = Vec::new();
        // Lo que no se puede cambiar por dentro y que mida igual se vacía entero, con un nombre que nadie lee.
        let mut entero = false;
        let clave = dentro.split(|b| *b == 0).next().unwrap_or_default();
        let de_quien = que == Que::Todo
            && (matches!(clave, b"Author" | b"Copyright")
                || clave.starts_with(b"Raw profile type"));
        match &cabecera[4..8] {
            b"eXIf" if es_tiff(dentro) => de_exif(dentro, 0, false, que, &mut suyos),
            b"zTXt" => entero = de_quien,
            b"iTXt" if dentro.get(clave.len() + 1) == Some(&1) => {
                entero = de_quien || que == Que::Todo && clave == b"XML:com.adobe.xmp";
            }
            b"iTXt" | b"tEXt" if de_quien => entero = true,
            b"iTXt" | b"tEXt" => de_xmp(dentro, que, &mut suyos),
            _ => {}
        }
        if entero {
            let nuevo = [b"udNa".as_slice(), &vec![0; largo]].concat();
            fuera.push(Parche {
                desde: suma as u64,
                bytes: crc32fast::hash(&nuevo).to_be_bytes().to_vec(),
            });
            fuera.push(Parche {
                desde: en as u64 + 4,
                bytes: nuevo,
            });
        }
        if !suyos.is_empty() {
            let mut nuevo = datos[en + 4..suma].to_vec();
            aplicar(&suyos, 0, &mut nuevo[4..]);
            fuera.push(Parche {
                desde: suma as u64,
                bytes: crc32fast::hash(&nuevo).to_be_bytes().to_vec(),
            });
            fuera.push(Parche {
                desde: cuerpo as u64,
                bytes: nuevo.split_off(4),
            });
        }
        en = suma + 4;
    }
    fuera
}

/// En un vídeo el lugar es un texto como «+43.3859-008.4065+012.3/» dentro del índice.
fn de_video(archivo: &File, tamano: u64) -> io::Result<Vec<Parche>> {
    let mut fuera = Vec::new();
    let mut en = 0;
    // Los hay con miles de trozos (los fragmentados): el índice va entre los primeros o es el último.
    for _ in 0..100_000 {
        if en + 8 > tamano {
            break;
        }
        let cabecera = leer_hasta(archivo, en, 16)?;
        if cabecera.len() < 8 {
            break;
        }
        let corto = u32::from_be_bytes([cabecera[0], cabecera[1], cabecera[2], cabecera[3]]);
        let largo = match corto {
            0 => tamano - en,
            1 if cabecera.len() == 16 => {
                let mut b = [0; 8];
                b.copy_from_slice(&cabecera[8..]);
                u64::from_be_bytes(b)
            }
            n => u64::from(n),
        };
        if largo < 8 || en.checked_add(largo).is_none_or(|f| f > tamano) {
            break;
        }
        if matches!(&cabecera[4..8], b"moov" | b"meta" | b"udta" | b"uuid") {
            if largo > INDICE_MAXIMO {
                return Err(io::Error::new(
                    io::ErrorKind::FileTooLarge,
                    "el índice del vídeo es demasiado grande para quitarle el lugar",
                ));
            }
            let indice = leer(archivo, en, largo as usize)?;
            for (i, n) in coordenadas(&indice) {
                let bytes = indice[i..i + n]
                    .iter()
                    .map(|b| if b.is_ascii_digit() { b'0' } else { *b })
                    .collect();
                fuera.push(Parche {
                    desde: en + i as u64,
                    bytes,
                });
            }
            let mut textos = Vec::new();
            de_xmp(&indice, Que::Lugar, &mut textos);
            fuera.extend(textos.into_iter().map(|p| Parche {
                desde: p.desde + en,
                ..p
            }));
        }
        en += largo;
    }
    Ok(fuera)
}

/// Dónde hay unas coordenadas escritas como manda la ISO 6709, y cuánto ocupan.
fn coordenadas(datos: &[u8]) -> Vec<(usize, usize)> {
    let mut hay = Vec::new();
    let mut i = 0;
    while let Some(salto) = memchr::memchr2(b'+', b'-', &datos[i..]) {
        i += salto;
        let numero = |desde: usize, enteras: usize| -> Option<usize> {
            let resto = datos.get(desde..)?;
            if !matches!(resto.first(), Some(b'+' | b'-')) {
                return None;
            }
            let cifras = resto[1..].iter().take_while(|b| b.is_ascii_digit()).count();
            if cifras != enteras || resto.get(1 + cifras) != Some(&b'.') {
                return None;
            }
            let decimales = resto[2 + cifras..]
                .iter()
                .take_while(|b| b.is_ascii_digit())
                .count();
            (decimales > 0).then_some(2 + cifras + decimales)
        };
        let largo = numero(i, 2).and_then(|a| Some(a + numero(i + a, 3)?));
        match largo {
            Some(mut largo) => {
                // Detrás puede ir la altura.
                if matches!(datos.get(i + largo), Some(b'+' | b'-')) {
                    largo += 1 + datos[i + largo + 1..]
                        .iter()
                        .take_while(|b| b.is_ascii_digit() || **b == b'.')
                        .count();
                }
                let ya = datos[i..i + largo]
                    .iter()
                    .all(|b| !b.is_ascii_digit() || *b == b'0');
                if !ya {
                    hay.push((i, largo));
                }
                i += largo;
            }
            None => i += 1,
        }
    }
    hay
}

#[cfg(test)]
pub(crate) mod ejemplos {
    /// Una ficha EXIF mínima con GPS: 43° 23′ 11,4″ N.
    pub fn exif() -> Vec<u8> {
        let mut t = b"II*\0\x08\0\0\0".to_vec();
        t.extend(1u16.to_le_bytes());
        t.extend(0x8825u16.to_le_bytes());
        t.extend(4u16.to_le_bytes());
        t.extend(1u32.to_le_bytes());
        t.extend(26u32.to_le_bytes());
        t.extend(0u32.to_le_bytes());
        assert_eq!(t.len(), 26);
        t.extend(2u16.to_le_bytes());
        t.extend(1u16.to_le_bytes());
        t.extend(2u16.to_le_bytes());
        t.extend(2u32.to_le_bytes());
        t.extend(b"N\0\0\0");
        t.extend(2u16.to_le_bytes());
        t.extend(5u16.to_le_bytes());
        t.extend(3u32.to_le_bytes());
        t.extend(56u32.to_le_bytes());
        t.extend(0u32.to_le_bytes());
        assert_eq!(t.len(), 56);
        for (a, b) in [(43u32, 1u32), (23, 1), (114, 10)] {
            t.extend(a.to_le_bytes());
            t.extend(b.to_le_bytes());
        }
        t
    }

    pub fn jpeg() -> Vec<u8> {
        let mut j = b"\xff\xd8".to_vec();
        let mut trozo = |marca: &[u8], dentro: &[u8]| {
            j.extend(b"\xff\xe1");
            j.extend(((marca.len() + dentro.len() + 2) as u16).to_be_bytes());
            j.extend(marca);
            j.extend(dentro);
        };
        trozo(b"Exif\0\0", &exif());
        trozo(
            b"http://ns.adobe.com/xap/1.0/\0",
            br#"<x exif:GPSLatitude="43,23.19N" dc:title="Playa"><photoshop:City>Marea</photoshop:City></x>"#,
        );
        j.extend(b"\xff\xda\0\0imagen\xff\xd9");
        j
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pruebas::Taller;

    fn limpiar(nombre: &str, datos: &[u8]) -> (bool, Vec<u8>) {
        let t = Taller::nuevo("lugar");
        t.poner(nombre, datos);
        let archivo = File::open(t.ruta(nombre)).unwrap();
        let dice = lo_dice(&archivo, nombre, datos.len() as u64).unwrap();
        let parches = parches(&archivo, nombre, datos.len() as u64).unwrap();
        assert_eq!(
            dice,
            !parches.is_empty(),
            "lo que se avisa es lo que se quita"
        );
        let mut limpio = datos.to_vec();
        aplicar(&parches, 0, &mut limpio);
        // A trozos sale lo mismo que de una vez.
        let mut a_trozos = datos.to_vec();
        for (n, trozo) in a_trozos.chunks_mut(7).enumerate() {
            aplicar(&parches, n as u64 * 7, trozo);
        }
        assert_eq!(limpio, a_trozos);
        assert_eq!(
            std::fs::read(t.ruta(nombre)).unwrap(),
            datos,
            "el original no se toca"
        );
        (dice, limpio)
    }

    #[test]
    fn una_foto_deja_de_decir_donde_se_hizo() {
        let (dice, limpio) = limpiar("playa.JPG", &ejemplos::jpeg());
        assert!(dice);
        assert!(memmem::find(&limpio, b"43,23").is_none());
        assert!(memmem::find(&limpio, b"Marea").is_none());
        assert!(
            memmem::find(&limpio, b"Playa").is_some(),
            "lo demás se queda"
        );
        assert!(memmem::find(&limpio, &[43, 0, 0, 0, 1, 0, 0, 0]).is_none());
        assert!(limpio.ends_with(b"imagen\xff\xd9"));
        // Lo limpio ya no dice nada.
        assert!(!limpiar("otra.jpg", &limpio).0);
    }

    /// Una ficha con sus apartados. Cada dato, con su número y su texto; los enlaces van aparte.
    struct Hoja {
        datos: Vec<(u16, Vec<u8>)>,
        dentro: Option<Box<Hoja>>,
    }

    /// Escribe la hoja en `t` y devuelve dónde queda el «siguiente», para enlazar otra.
    fn escribir(t: &mut Vec<u8>, hoja: &Hoja) -> (usize, usize) {
        let en = t.len();
        let cuantas = hoja.datos.len() + usize::from(hoja.dentro.is_some());
        t.extend((cuantas as u16).to_le_bytes());
        let entradas = t.len();
        t.resize(entradas + cuantas * 12 + 4, 0);
        for (n, (dato, texto)) in hoja.datos.iter().enumerate() {
            let donde = t.len() as u32;
            let entrada = entradas + n * 12;
            // Los dos de la miniatura son números; lo demás, texto.
            let numero = matches!(dato, 0x0201 | 0x0202);
            let mut e = dato.to_le_bytes().to_vec();
            e.extend(if numero { 4u16 } else { 2 }.to_le_bytes());
            e.extend(if numero { 1 } else { texto.len() as u32 }.to_le_bytes());
            if texto.len() <= 4 {
                e.extend(texto);
                e.resize(12, 0);
            } else {
                e.extend(donde.to_le_bytes());
                t.extend(texto);
            }
            t[entrada..entrada + 12].copy_from_slice(&e);
        }
        if let Some(dentro) = &hoja.dentro {
            let (suya, _) = escribir(t, dentro);
            let entrada = entradas + (cuantas - 1) * 12;
            let mut e = 0x8769u16.to_le_bytes().to_vec();
            e.extend(4u16.to_le_bytes());
            e.extend(1u32.to_le_bytes());
            e.extend((suya as u32).to_le_bytes());
            t[entrada..entrada + 12].copy_from_slice(&e);
        }
        (en, entradas + cuantas * 12)
    }

    fn con_dueno(fabricante: &[u8]) -> Vec<u8> {
        let texto = |t: &str| t.as_bytes().to_vec();
        let mut t = b"II*\0\x08\0\0\0".to_vec();
        let (_, siguiente) = escribir(
            &mut t,
            &Hoja {
                datos: vec![
                    (0x010f, texto("Canon\0")),
                    (0x013b, texto("Marta Ruiz\0")),
                    (0x8298, texto("(c) Marta\0")),
                ],
                dentro: Some(Box::new(Hoja {
                    datos: vec![
                        (0x9003, texto("2026:08:01 10:00:00\0")),
                        (0xa431, texto("SERIE-4471\0")),
                        (0xa435, texto("77\0")),
                        (0x927c, [fabricante, b"serie 4471"].concat()),
                    ],
                    dentro: None,
                })),
            },
        );
        let miniatura = t.len() as u32;
        t.extend(b"\xff\xd8LO RECORTADO\xff\xd9");
        let (otra, _) = escribir(
            &mut t,
            &Hoja {
                datos: vec![
                    (0x0201, miniatura.to_le_bytes().to_vec()),
                    (0x0202, 16u32.to_le_bytes().to_vec()),
                ],
                dentro: None,
            },
        );
        t[siguiente..siguiente + 4].copy_from_slice(&(otra as u32).to_le_bytes());
        t
    }

    fn jpeg_con(trozos: &[&[u8]]) -> Vec<u8> {
        let mut j = b"\xff\xd8".to_vec();
        for t in trozos {
            j.extend(b"\xff\xe1");
            j.extend((t.len() as u16 + 2).to_be_bytes());
            j.extend(*t);
        }
        j.extend(b"\xff\xda\0\0imagen\xff\xd9");
        j
    }

    fn sin_nada(nombre: &str, datos: &[u8]) -> Vec<u8> {
        let t = Taller::nuevo("dueno");
        t.poner(nombre, datos);
        let limpia = |t: &Taller, n: &str, d: &[u8]| {
            let archivo = File::open(t.ruta(n)).unwrap();
            assert!(
                !lo_dice(&archivo, n, d.len() as u64).unwrap(),
                "no hay lugar"
            );
            let mut limpio = d.to_vec();
            aplicar(
                &parches(&archivo, n, d.len() as u64).unwrap(),
                0,
                &mut limpio,
            );
            limpio
        };
        let limpio = limpia(&t, nombre, datos);
        assert_eq!(limpio.len(), datos.len());
        let otra = format!("otra-{nombre}");
        t.poner(&otra, &limpio);
        assert_eq!(limpia(&t, &otra, &limpio), limpio, "limpia, no cambia más");
        limpio
    }

    fn esta(datos: &[u8], que: &str) -> bool {
        memmem::find(datos, que.as_bytes()).is_some()
    }

    #[test]
    fn una_foto_no_dice_quien_la_hizo_ni_ensena_lo_recortado() {
        let exif = [b"Exif\0\0", con_dueno(b"Canon").as_slice()].concat();
        let xmp = br#"http://ns.adobe.com/xap/1.0/ <rdf:RDF aux:SerialNumber="4471" xmp:Rating="5">
            <dc:creator rdf:parseType="x"><rdf:Seq><rdf:li>Marta Ruiz</rdf:li><rdf:li>Luis</rdf:li></rdf:Seq></dc:creator>
            <dc:title>Playa</dc:title><dc:creator/><xmpGImg:image>/9j/4AAQ</xmpGImg:image></rdf:RDF>"#;
        let mut photoshop = b"Photoshop 3.0\08BIM\x04\x0c\0\0\0\0\0\x08RECORTE!".to_vec();
        photoshop.extend(b"8BIM\x04\x04\0\0\0\0\0\x0a\x1c\x02\x50\0\x05Marta");
        let limpio = sin_nada("retrato.jpg", &jpeg_con(&[&exif, xmp, &photoshop]));
        for fuera in ["Marta", "4471", "RECORT", "Luis", "4AAQ", "77\0"] {
            assert!(!esta(&limpio, fuera), "sigue «{fuera}»");
        }
        for queda in [
            "Canon\0",
            "2026:08:01",
            "Playa",
            "Rating=\"5\"",
            "<rdf:li>",
            "parseType=\"x\"",
        ] {
            assert!(esta(&limpio, queda), "falta «{queda}»");
        }
    }

    #[test]
    fn de_una_cruda_y_de_un_iphone_se_respeta_lo_del_fabricante() {
        let cruda = sin_nada("DSC_1.NEF", &con_dueno(b"Nikon"));
        assert!(!esta(&cruda, "Marta") && !esta(&cruda, "SERIE-4471"));
        assert!(esta(&cruda, "Nikonserie 4471") && esta(&cruda, "RECORTADO"));
        let exif = [b"Exif\0\0", con_dueno(b"Apple iOS\0").as_slice()].concat();
        let movil = sin_nada("IMG_1.jpg", &jpeg_con(&[&exif]));
        assert!(!esta(&movil, "Marta") && !esta(&movil, "RECORTADO"));
        assert!(esta(&movil, "Apple iOS\0serie"));
    }

    #[test]
    fn una_miniatura_en_varios_trozos_se_va_entera_y_el_jpeg_sigue_bien() {
        let parte = |texto: &str| {
            let mut p = b"http://ns.adobe.com/xmp/extension/\0".to_vec();
            p.extend([b'A'; 32]);
            p.extend([0xff; 8]);
            p.extend(texto.as_bytes());
            p
        };
        let (a, b) = (
            parte("<xmpGImg:image>AAAA1111"),
            parte("BBBB2222</xmpGImg:image>"),
        );
        let jpeg = jpeg_con(&[&a, &b]);
        let limpio = sin_nada("larga.jpg", &jpeg);
        assert!(!esta(&limpio, "1111") && !esta(&limpio, "2222"));
        assert_eq!(
            limpio,
            jpeg_con(&[
                &parte("<xmpGImg:image>        "),
                &parte("        </xmpGImg:image>")
            ])
        );
    }

    #[test]
    fn las_de_canon_olympus_y_panasonic_tampoco_dicen_el_lugar() {
        let mut cr3 = b"\0\0\0\x18ftypcrx \0\0\0\x90CMT4".to_vec();
        // En su caja, el lugar es el primer apartado de la ficha.
        let mut gps = ejemplos::exif();
        gps[4..8].copy_from_slice(&26u32.to_le_bytes());
        cr3.extend(gps);
        for (nombre, marca, datos) in [
            ("a.cr3", b"", cr3),
            ("a.orf", b"IIRO", ejemplos::exif()),
            ("a.rw2", b"IIU\0", ejemplos::exif()),
        ] as [(&str, &[u8], Vec<u8>); 3]
        {
            let mut datos = datos;
            datos[..marca.len()].copy_from_slice(marca);
            let (dice, limpio) = limpiar(nombre, &datos);
            assert!(dice, "{nombre}");
            assert!(memmem::find(&limpio, &[43, 0, 0, 0, 1, 0, 0, 0]).is_none());
        }
    }

    #[test]
    fn un_png_tampoco_dice_quien_lo_hizo() {
        let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
        for (tipo, dentro) in [
            (b"tEXt", b"Author\0Marta Ruiz".as_slice()),
            (b"zTXt", b"Raw profile type exif\0\0comprimido"),
            (b"iTXt", b"XML:com.adobe.xmp\0\x01\0\0\0comprimido"),
            (b"tEXt", b"Title\0Playa"),
        ] {
            png.extend((dentro.len() as u32).to_be_bytes());
            let suyo = [tipo.as_slice(), dentro].concat();
            png.extend(&suyo);
            png.extend(crc32fast::hash(&suyo).to_be_bytes());
        }
        let limpio = sin_nada("captura.png", &png);
        assert!(!esta(&limpio, "Marta") && !esta(&limpio, "comprimido"));
        assert!(esta(&limpio, "Title\0Playa"));
        let mut en = 8;
        while en < limpio.len() {
            let largo = u32::from_be_bytes(limpio[en..en + 4].try_into().unwrap()) as usize;
            let suma = en + 8 + largo;
            let dice = u32::from_be_bytes(limpio[suma..suma + 4].try_into().unwrap());
            assert_eq!(dice, crc32fast::hash(&limpio[en + 4..suma]));
            en = suma + 4;
        }
    }

    #[test]
    fn un_png_conserva_sus_sumas() {
        let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
        for (tipo, dentro) in [(b"eXIf", ejemplos::exif()), (b"IEND", Vec::new())] {
            png.extend((dentro.len() as u32).to_be_bytes());
            let mut suyo = tipo.to_vec();
            suyo.extend(&dentro);
            png.extend(&suyo);
            png.extend(crc32fast::hash(&suyo).to_be_bytes());
        }
        let (dice, limpio) = limpiar("captura.png", &png);
        assert!(dice);
        let largo = ejemplos::exif().len();
        let suma = u32::from_be_bytes(limpio[16 + largo..20 + largo].try_into().unwrap());
        assert_eq!(suma, crc32fast::hash(&limpio[12..16 + largo]));
        assert!(!limpiar("captura.png", &limpio).0);
    }

    #[test]
    fn un_video_tampoco_lo_dice() {
        let lugar = b"+43.3859-008.4065+012.345/";
        let mut video = b"\0\0\0\x10ftypqt  \0\0\0\0\0\0\0\x0cmdat+1.2".to_vec();
        video.extend(((8 + lugar.len()) as u32).to_be_bytes());
        video.extend(b"moov");
        video.extend(lugar);
        let (dice, limpio) = limpiar("IMG_1.MOV", &video);
        assert!(dice);
        assert!(limpio.ends_with(b"+00.0000-000.0000+000.000/"));
        assert!(!limpiar("IMG_1.MOV", &limpio).0);
    }

    #[test]
    fn lo_roto_ni_falla_ni_cuelga() {
        let mut roto = ejemplos::jpeg();
        for i in 0..roto.len() {
            let antes = roto[i];
            for v in [0, 0xff, antes ^ 0x80] {
                roto[i] = v;
                let mut limpio = roto.clone();
                aplicar(&de_foto(&roto, Clase::Foto, Que::Todo), 0, &mut limpio);
                de_png(&roto, Que::Todo);
                coordenadas(&roto);
            }
            roto[i] = antes;
            de_foto(&roto[..i], Clase::Foto, Que::Todo);
        }
        assert!(!limpiar("texto.txt", b"+43.3859-008.4065/").0);
        assert!(!limpiar("vacia.jpg", b"").0);
        assert!(!limpiar("vacio.mov", b"").0);
    }
}
