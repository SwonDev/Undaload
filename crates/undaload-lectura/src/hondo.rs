//! La red de abajo: de lo que nadie sabe leer, lo que se puede saber sin ejecutarlo. Siempre sale algo.

use std::io::{Read as _, SeekFrom};

use crate::fichas::{Dato, Ficha, miles, peso, recortado};
use crate::{Fuente, ole};

const PRINCIPIO: u64 = 4 << 20;
const FINAL: u64 = 1 << 20;
const MAX_TROZOS: usize = 400;
/// Letras seguidas que ya no son casualidad.
const MIN_SEGUIDAS: usize = 6;

fn u16_de(b: &[u8], i: usize) -> Option<u16> {
    Some(u16::from_le_bytes(
        b.get(i..i.checked_add(2)?)?.try_into().ok()?,
    ))
}

fn u32_de(b: &[u8], i: usize) -> Option<u32> {
    Some(u32::from_le_bytes(
        b.get(i..i.checked_add(4)?)?.try_into().ok()?,
    ))
}

/// Lo que se sabe de un archivo por lo que lleva dentro.
#[must_use]
pub fn mirar(fuente: &mut dyn Fuente) -> Ficha {
    let mut b = Vec::new();
    let tamano = fuente.seek(SeekFrom::End(0)).unwrap_or(0);
    let _ = fuente.rewind();
    let _ = (&mut *fuente).take(PRINCIPIO).read_to_end(&mut b);
    if tamano == 0 || b.is_empty() {
        let mut f = Ficha::nueva(t!("Archivo vacío"));
        f.dato(t!("Contenido"), t!("Nada: ocupa cero bytes"));
        return f;
    }
    if b.starts_with(ole::MARCA)
        && let Ok(mut partes) = ole::abrir(fuente)
    {
        return ole::ficha(&mut partes);
    }
    if b.starts_with(b"PK\x03\x04")
        && let Some(f) = de_zip(fuente)
    {
        return f;
    }
    let mut f = Ficha::nueva(t!("Archivo"));
    let propia = programa(&b, &mut f) || conocido(&b, &mut f) || de_disco(fuente, &mut f);
    if !propia && b.iter().all(|c| *c == 0) {
        f.dato(
            t!("Contenido"),
            t!("Solo ceros: puede que no acabara de descargarse"),
        );
        return f;
    }
    // Lo que se lee al final de algunos dice más: el índice de un Parquet, la firma de un programa.
    if tamano > PRINCIPIO {
        let _ = fuente.seek(SeekFrom::Start(tamano.saturating_sub(FINAL).max(PRINCIPIO)));
        let _ = fuente.take(FINAL).read_to_end(&mut b);
    }
    f.de_la_lista = t!("Texto que lleva dentro").to_owned();
    f.lista = trozos(&b)
        .into_iter()
        .map(|nombre| Dato {
            nombre,
            valor: String::new(),
        })
        .collect();
    f
}

fn de_zip(fuente: &mut dyn Fuente) -> Option<Ficha> {
    fuente.rewind().ok()?;
    let zip = zip::ZipArchive::new(fuente).ok()?;
    let mut f = Ficha::nueva(t!("Paquete"));
    f.dato(t!("Archivos"), miles(zip.len() as u64));
    f.de_la_lista = t!("Lo que lleva dentro").to_owned();
    for nombre in zip.file_names().take(20_000).flatten() {
        if !nombre.ends_with('/') {
            f.en_lista(recortado(&nombre), String::new());
        }
    }
    Some(f)
}

/// De un programa, para qué ordenador es. No se ejecuta.
fn programa(b: &[u8], f: &mut Ficha) -> bool {
    let (tipo, para) = if b.starts_with(b"MZ") {
        let pe = u32_de(b, 0x3C).unwrap_or(0) as usize;
        if b.get(pe..pe.saturating_add(4)) != Some(b"PE\0\0") {
            (t!("Programa de MS-DOS"), None)
        } else {
            let biblioteca = u16_de(b, pe + 22).unwrap_or(0) & 0x2000 != 0;
            let para = match u16_de(b, pe + 4) {
                Some(0x014C) => Some(t!("Windows de 32 bits")),
                Some(0x8664) => Some(t!("Windows de 64 bits")),
                Some(0xAA64) => Some(t!("Windows en ARM")),
                _ => Some(t!("Windows")),
            };
            let tipo = if biblioteca {
                t!("Biblioteca de Windows")
            } else {
                t!("Programa de Windows")
            };
            (tipo, para)
        }
    } else if b.starts_with(b"\x7fELF") {
        let para = match u16_de(b, 18) {
            Some(0x3E) => t!("Linux de 64 bits"),
            Some(0xB7) => t!("Linux en ARM de 64 bits"),
            Some(0x03) => t!("Linux de 32 bits"),
            Some(0x28) => t!("Linux en ARM"),
            _ => t!("Linux"),
        };
        (t!("Programa de Linux"), Some(para))
    } else if b.starts_with(b"\xcf\xfa\xed\xfe") {
        let para = match u32_de(b, 4) {
            Some(0x0100_000C) => t!("Mac con Apple Silicon"),
            Some(0x0100_0007) => t!("Mac con Intel"),
            _ => t!("Mac"),
        };
        (t!("Programa de Mac"), Some(para))
    } else if b.starts_with(b"\xca\xfe\xba\xbe") {
        // Java y los programas de Mac para dos procesadores empiezan igual.
        match b.get(4..8) {
            Some([0, 0, 0, n]) if *n < 20 => (
                t!("Programa de Mac"),
                Some(t!("Mac, con varios procesadores")),
            ),
            _ => (t!("Clase de Java"), None),
        }
    } else if b.starts_with(b"\0asm") {
        (t!("Programa WebAssembly"), None)
    } else {
        return false;
    };
    f.tipo = tipo.to_owned();
    if let Some(para) = para {
        f.dato(t!("Hecho para"), para);
    }
    f.dato(
        t!("Al abrirlo"),
        t!("Ejecuta código. Aquí solo se mira por fuera"),
    );
    true
}

/// Los que se conocen por cómo empiezan.
fn conocido(b: &[u8], f: &mut Ficha) -> bool {
    textos! { const MARCAS: [(usize, &[u8], &str); 35] = [
        (0, b"\x78\x9f\x3e\x22", t!("Adjuntos de Outlook (winmail.dat)")),
        (0, b"PAR1", t!("Tabla de datos Parquet")),
        (0, b"ARROW1", t!("Tabla de datos Arrow")),
        (0, b"Obj\x01", t!("Tabla de datos Avro")),
        (0, b"ORC", t!("Tabla de datos ORC")),
        (0, b"\x89HDF\r\n\x1a\n", t!("Datos científicos HDF5")),
        (0, b"CDF\x01", t!("Datos científicos NetCDF")),
        (0, b"CDF\x02", t!("Datos científicos NetCDF")),
        (0, b"\x93NUMPY", t!("Matriz de NumPy")),
        (0, b"SIMPLE  =", t!("Imagen astronómica FITS")),
        (4, b"Standard Jet DB", t!("Base de datos de Access")),
        (4, b"Standard ACE DB", t!("Base de datos de Access")),
        (0, b"!BDN", t!("Buzón de Outlook")),
        (0, b"AC10", t!("Plano de AutoCAD")),
        (0, b"\x03\xd9\xa2\x9a", t!("Contraseñas de KeePass")),
        (0, b"Salted__", t!("Archivo cifrado con contraseña")),
        (0, b"-----BEGIN PGP", t!("Mensaje o clave PGP")),
        (0, b"%!PS", t!("Dibujo o documento PostScript")),
        (0, b"\xc5\xd0\xd3\xc6", t!("Dibujo EPS con vista previa")),
        (0, b"\xd7\xcd\xc6\x9a", t!("Dibujo de Windows (WMF)")),
        (40, b" EMF", t!("Dibujo de Windows (EMF)")),
        (0, b"Kaydara FBX Binary", t!("Escena FBX")),
        (0, b"BLENDER", t!("Escena de Blender")),
        (0, b"PXR-USDC", t!("Escena USD")),
        (0, b"Ogawa", t!("Escena Alembic")),
        (0, b"\xffWPC", t!("Documento de WordPerfect")),
        (0, b"\x31\xbe\0\0", t!("Documento de Write")),
        (0, b"HWP Document File", t!("Documento de Hangul")),
        (
            0,
            b"\xe4\x52\x5c\x7b\x8c\xd8\xa7\x4d",
            t!("Cuaderno de OneNote"),
        ),
        (0, b"ITOLITLS", t!("Libro de Microsoft Reader")),
        (0, b"L\0R\0F\0\0\0", t!("Libro de Sony")),
        (0, b"CONT\x02\0", t!("Libro KFX de Kindle")),
        (0, b"NES\x1a", t!("Juego de NES")),
        (0, b"\0\0\0\x01Bud1", t!("Ajustes de una carpeta del Finder")),
        (0, b"bplist00", t!("Datos de una app de Apple")),
    ]; }
    let en = |i: usize, que: &[u8]| b.get(i..).is_some_and(|r| r.starts_with(que));
    let Some((_, _, tipo)) = MARCAS.iter().find(|(i, que, _)| en(*i, que)) else {
        return false;
    };
    f.tipo = (*tipo).to_owned();
    if en(0, b"AC10") {
        let version = match &b[..6.min(b.len())] {
            b"AC1015" => "2000",
            b"AC1018" => "2004",
            b"AC1021" => "2007",
            b"AC1024" => "2010",
            b"AC1027" => "2013",
            b"AC1032" => t!("2018 o posterior"),
            _ => t!("anterior a 2000"),
        };
        f.dato(t!("Versión"), format!("AutoCAD {version}"));
    } else if en(0, b"SIMPLE  =") {
        // Fichas de 80 letras: «NAXIS1  =   1024 / ancho».
        for c in b.as_chunks::<80>().0.iter().take(400) {
            let l = String::from_utf8_lossy(c);
            if l.starts_with("END ") {
                break;
            }
            if let Some((nombre, resto)) = l.split_once('=') {
                let valor = resto.split('/').next().unwrap_or_default();
                f.dato(nombre.trim(), valor.trim().trim_matches(['\'', ' ']));
            }
        }
    } else if en(0, b"\x93NUMPY") {
        let mide = usize::from(u16_de(b, 8).unwrap_or(0));
        let dicho = String::from_utf8_lossy(b.get(10..10 + mide).unwrap_or_default()).into_owned();
        let tras = |clave: &str| {
            Some(
                dicho
                    .split_once(clave)?
                    .1
                    .trim_start_matches([':', ' '])
                    .to_owned(),
            )
        };
        if let Some(forma) = tras("'shape'") {
            f.dato(
                t!("Forma"),
                forma
                    .split(')')
                    .next()
                    .unwrap_or_default()
                    .trim_start_matches('('),
            );
        }
        if let Some(tipo) = tras("'descr'") {
            f.dato(
                t!("Números"),
                tipo.split(',')
                    .next()
                    .unwrap_or_default()
                    .trim_matches('\''),
            );
        }
    }
    true
}

/// El nombre de un disco va en un sitio fijo.
fn de_disco(fuente: &mut dyn Fuente, f: &mut Ficha) -> bool {
    let mut b = [0; 128];
    let leido = fuente
        .seek(SeekFrom::Start(32_768))
        .and_then(|_| fuente.read_exact(&mut b));
    if leido.is_err() || &b[1..6] != b"CD001" {
        return false;
    }
    f.tipo = t!("Imagen de un disco").to_owned();
    let nombre = recortado(&String::from_utf8_lossy(&b[40..72]));
    if !nombre.is_empty() {
        f.titulo = Some(nombre);
    }
    if let Some(bloques) = u32_de(&b, 80) {
        f.dato(t!("Contenido"), peso(u64::from(bloques) * 2048));
    }
    true
}

/// ¿Lo ha escrito alguien, o son bytes que por casualidad parecen letras? Las palabras llevan vocales y no saltan de
/// mayúsculas a minúsculas a cada letra.
fn parece_dicho(texto: &str) -> bool {
    let (mut letras, mut vocales, mut saltos, mut todas) = (0, 0, 0, 0);
    let mut antes: Option<char> = None;
    for c in texto.chars() {
        todas += 1;
        if c.is_alphabetic() {
            letras += 1;
            vocales += usize::from("aeiouáéíóúüyAEIOUÁÉÍÓÚÜY".contains(c) || !c.is_ascii());
            saltos += usize::from(antes.is_some_and(|a| a.is_lowercase() && c.is_uppercase()));
        }
        antes = Some(c);
    }
    letras >= MIN_SEGUIDAS
        && letras * 3 >= todas * 2
        && vocales * 6 >= letras
        && saltos * 6 <= letras
}

/// Los trozos de texto que hay entre los bytes, sin repetir.
fn trozos(b: &[u8]) -> Vec<String> {
    let mut hay: Vec<String> = Vec::new();
    let mut vistos = std::collections::HashSet::new();
    let mut poner = |suyo: &str| {
        let limpio = recortado(suyo);
        if parece_dicho(&limpio) && vistos.insert(limpio.clone()) {
            hay.push(limpio);
        }
        hay.len() < MAX_TROZOS
    };
    let imprime = |c: u8| (0x20..0x7F).contains(&c) || c >= 0xC3;
    for suyo in b.split(|c| !imprime(*c) && !(0x80..0xC0).contains(c)) {
        for t in suyo.utf8_chunks().map(|t| t.valid()) {
            if t.len() >= MIN_SEGUIDAS && !poner(t) {
                return hay;
            }
        }
    }
    // Y lo que esté en UTF-16, que es como escribe Windows.
    let mut seguidas = String::new();
    for par in b.as_chunks::<2>().0 {
        if par[1] == 0 && (0x20..0x7F).contains(&par[0]) {
            seguidas.push(char::from(par[0]));
        } else if !seguidas.is_empty() {
            if seguidas.len() >= MIN_SEGUIDAS && !poner(&seguidas) {
                break;
            }
            seguidas.clear();
        }
    }
    hay
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use std::io::Cursor;

    fn de(b: &[u8]) -> Ficha {
        mirar(&mut Cursor::new(b.to_vec()))
    }

    #[test]
    fn de_cualquier_cosa_se_dice_algo() {
        assert_eq!(de(b"").tipo, "Archivo vacío");
        assert_eq!(de(&[0; 5000]).datos[0].nombre, "Contenido");
        let f = de(b"\x01\x02\xffNombre del farero\0\0V\0i\0l\0\xe1\0n\0 \x01H\0o\0l\0a\0 \0m\0a\0r\0\x01\x02");
        let dichos: Vec<_> = f.lista.iter().map(|d| d.nombre.as_str()).collect();
        assert!(dichos.contains(&"Nombre del farero"), "{dichos:?}");
        let mut pe = vec![0; 0x100];
        pe[..2].copy_from_slice(b"MZ");
        pe[0x3C] = 0x80;
        pe[0x80..0x86].copy_from_slice(b"PE\0\0\x64\x86");
        let f = de(&pe);
        assert_eq!(
            (f.tipo.as_str(), f.datos[0].valor.as_str()),
            ("Programa de Windows", "Windows de 64 bits")
        );
    }
}
