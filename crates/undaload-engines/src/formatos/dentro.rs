//! Qué es algo por lo que lleva dentro, cuando el nombre no lo dice o dice otra cosa.

use std::io::Read as _;
use std::os::unix::fs::FileExt as _;
use std::path::Path;

use super::Familia;

/// Lo que se lee del principio.
const PRINCIPIO: usize = 4096;
/// Dónde dice su nombre el sistema de archivos de un CD.
const MARCA_DE_CD: u64 = 32_769;
/// Lo que ocupa la ficha con la que acaba una imagen de disco de macOS.
const COLA_DE_DMG: u64 = 512;

/// ¿Es un ZIP al que le falta el final? Un EPUB, un CBZ, un DOCX o un 3MF también lo son. La lista de lo que llevan va
/// detrás de todo, así que uno cortado no la tiene.
#[must_use]
pub fn zip_sin_final(archivo: &Path) -> bool {
    /// La lista acaba a menos de 64 KB del final; hay quien le pega algo detrás.
    const COLA: u64 = 1 << 20;
    const FIN: &[u8] = b"PK\x05\x06";
    let mirar = || -> crate::Result<bool> {
        let abierto = crate::dentro::abrir_suelto(archivo)?;
        let datos = abierto.metadata()?;
        let mut empieza = [0; 4];
        if !datos.is_file() || abierto.read_exact_at(&mut empieza, 0).is_err() {
            return Ok(false);
        }
        if &empieza != b"PK\x03\x04" {
            return Ok(false);
        }
        let desde = datos.len().saturating_sub(COLA);
        let mut cola = vec![0; usize::try_from(datos.len() - desde)?];
        abierto.read_exact_at(&mut cola, desde)?;
        Ok(!cola.windows(FIN.len()).any(|v| v == FIN))
    };
    mirar().unwrap_or(false)
}

/// La extensión que le toca a un archivo por su contenido. Nada si no se reconoce o si la que lleva ya vale: un
/// `.docx` es un ZIP por dentro y no miente.
///
/// # Errors
/// Si no se puede leer.
pub fn por_dentro(archivo: &Path) -> crate::Result<Option<&'static str>> {
    let mut abierto = crate::dentro::abrir_suelto(archivo)?;
    if !abierto.metadata()?.is_file() {
        return Ok(None);
    }
    let mut c = Vec::with_capacity(PRINCIPIO);
    (&mut abierto).take(PRINCIPIO as u64).read_to_end(&mut c)?;
    let mut cd = [0; 5];
    if abierto.read_exact_at(&mut cd, MARCA_DE_CD).is_ok() && &cd == b"CD001" {
        return Ok(distinta(archivo, "iso"));
    }
    // Una imagen de macOS dice que lo es al final. Empieza por lo que lleve, y casi siempre va comprimido: por
    // el principio parecería un BZIP2.
    let largo = abierto.metadata()?.len();
    let mut cola = [0; 4];
    if largo >= COLA_DE_DMG
        && abierto
            .read_exact_at(&mut cola, largo - COLA_DE_DMG)
            .is_ok()
        && &cola == b"koly"
    {
        return Ok(distinta(archivo, "dmg"));
    }
    if crate::politica::archivo_es_ejecutable(archivo)? && !c.starts_with(b"#!") {
        let suya = if c.starts_with(b"MZ") {
            "exe"
        } else if c.starts_with(b"\x7fELF") {
            "run"
        } else {
            "app"
        };
        return Ok(distinta(archivo, suya));
    }
    Ok(de_principio(&c).and_then(|suya| distinta(archivo, suya)))
}

/// `suya`, si no es ya la que lleva ni otra que por dentro sea igual.
fn distinta(archivo: &Path, suya: &'static str) -> Option<&'static str> {
    let lleva = archivo
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    // Un dibujo comprimido es un GZIP por fuera, los de Krita son un ZIP y las escenas de Blender van en Zstandard: no
    // hay nada que descomprimir.
    let de_siempre = matches!(
        (lleva.as_str(), suya),
        ("svgz", "gz") | ("kra" | "ora", "zip") | ("blend" | "blend1", "zst")
    );
    if lleva == suya || de_siempre {
        return None;
    }
    let (Some(una), Some(otra)) = (super::de_extension(&lleva), super::de_extension(suya)) else {
        return Some(suya);
    };
    // Un MP4 llamado .avi se ve igual, y muchos formatos son un ZIP, un XML o un documento de Office de antes
    // con otro nombre: lo que dice la extensión es más.
    let suelta = matches!(
        una.familia,
        Familia::Imagen | Familia::Video | Familia::Musica
    );
    let por_fuera = !suelta
        && matches!(
            suya,
            "zip" | "xml" | "doc" | "txt" | "gz" | "tar" | "json" | "exe" | "deb"
        );
    let misma = una.familia == otra.familia && una.familia != Familia::Otro;
    let paquete = por_fuera && suya != "exe" || suya == "exe" && una.sistema == otra.sistema;
    (!misma && !paquete).then_some(suya)
}

fn de_principio(c: &[u8]) -> Option<&'static str> {
    const MARCAS: [(&[u8], &str); 58] = [
        (b"%PDF-", "pdf"),
        (b"\xff\xd8\xff", "jpg"),
        (b"\x89PNG\r\n\x1a\n", "png"),
        (b"GIF8", "gif"),
        (b"II*\0", "tif"),
        (b"MM\0*", "tif"),
        (b"8BPS", "psd"),
        (b"\xff\x0a", "jxl"),
        (b"\0\0\0\x0cJXL ", "jxl"),
        (b"\0\0\0\x0cjP  ", "jp2"),
        (b"icns", "icns"),
        (b"DDS ", "dds"),
        (b"\x76\x2f\x31\x01", "exr"),
        (b"gimp xcf", "xcf"),
        (b"%!PS", "ps"),
        (b"\x1aE\xdf\xa3", "mkv"),
        (b"FLV\x01", "flv"),
        (b".RMF", "rm"),
        (b"\x30\x26\xb2\x75", "wmv"),
        (b"\0\0\x01\xba", "mpg"),
        (b"FWS", "swf"),
        (b"CWS", "swf"),
        (b"ID3", "mp3"),
        (b"fLaC", "flac"),
        (b"OggS", "ogg"),
        (b"MAC ", "ape"),
        (b"wvpk", "wv"),
        (b"DSD ", "dsf"),
        (b"#!AMR", "amr"),
        (b"MThd", "mid"),
        (b"PK\x03\x04", "zip"),
        (b"Rar!\x1a\x07", "rar"),
        (b"7z\xbc\xaf\x27\x1c", "7z"),
        (b"\x1f\x8b", "gz"),
        (b"BZh", "bz2"),
        (b"\xfd7zXZ\0", "xz"),
        (b"\x28\xb5\x2f\xfd", "zst"),
        (b"\x04\x22\x4d\x18", "lz4"),
        (b"MSCF\0\0\0\0", "cab"),
        (b"xar!", "xar"),
        (b"MSWIM\0\0\0", "wim"),
        (b"!<arch>\ndebian", "deb"),
        (b"\xed\xab\xee\xdb", "rpm"),
        (b"SQLite format 3\0", "sqlite"),
        (b"\xd0\xcf\x11\xe0\xa1\xb1\x1a\xe1", "doc"),
        (b"{\\rtf", "rtf"),
        (b"ITSF", "chm"),
        (b"ZIM\x04", "zim"),
        (b"AT&TFORM", "djvu"),
        (b"GGUF", "gguf"),
        (b"wOFF", "woff"),
        (b"wOF2", "woff2"),
        (b"OTTO", "otf"),
        (b"\0\x01\0\0\0", "ttf"),
        (b"BLENDER", "blend"),
        (b"glTF", "glb"),
        (b"d8:announce", "torrent"),
        (b"PAR2\0PKT", "par2"),
    ];
    let en = |donde: usize, que: &[u8]| c.get(donde..).is_some_and(|r| r.starts_with(que));
    if en(0, b"PK\x03\x04") {
        return Some(de_zip(c));
    }
    // Detrás va lo que mide su cabecera: así no lo es un texto que hable de BMW.
    if en(0, b"BM") && matches!(c.get(14..18), Some([12..=124, 0, 0, 0])) {
        return Some("bmp");
    }
    if en(4, b"ftyp") {
        return Some(match c.get(8..12) {
            Some(b"avif" | b"avis") => "avif",
            Some(b"heic" | b"heix" | b"mif1" | b"hevc") => "heic",
            Some(b"M4A " | b"M4B ") => "m4a",
            Some(b"qt  ") => "mov",
            Some(b"crx ") => "cr3",
            _ => "mp4",
        });
    }
    if en(0, b"RIFF") {
        return match c.get(8..12) {
            Some(b"WAVE") => Some("wav"),
            Some(b"AVI ") => Some("avi"),
            Some(b"WEBP") => Some("webp"),
            _ => None,
        };
    }
    if en(0, b"FORM") && (en(8, b"AIFF") || en(8, b"AIFC")) {
        return Some("aiff");
    }
    if en(257, b"ustar") {
        return Some("tar");
    }
    if en(60, b"BOOKMOBI") {
        return Some("mobi");
    }
    if let Some((_, suya)) = MARCAS.iter().find(|(marca, _)| c.starts_with(marca)) {
        return Some(suya);
    }
    de_texto(c)
}

/// Lo que es un ZIP por lo primero que lleva: libros y documentos lo dicen ahí.
fn de_zip(c: &[u8]) -> &'static str {
    let hay = |que: &[u8]| c.windows(que.len()).any(|v| v == que);
    if hay(b"application/epub+zip") {
        "epub"
    } else if hay(b"application/vnd.oasis.opendocument.text") {
        "odt"
    } else if hay(b"application/vnd.oasis.opendocument.spreadsheet") {
        "ods"
    } else if hay(b"application/vnd.oasis.opendocument.presentation") {
        "odp"
    } else if hay(b"AndroidManifest.xml") {
        "apk"
    } else if hay(b"word/") {
        "docx"
    } else if hay(b"xl/") {
        "xlsx"
    } else if hay(b"ppt/") {
        "pptx"
    } else {
        "zip"
    }
}

fn de_texto(c: &[u8]) -> Option<&'static str> {
    // Cortado a la mitad de una letra sigue siendo texto.
    let texto = match std::str::from_utf8(c) {
        Ok(t) => t,
        Err(e) if e.error_len().is_none() => std::str::from_utf8(&c[..e.valid_up_to()]).ok()?,
        Err(_) => return None,
    };
    if texto.is_empty() || texto.chars().any(|l| l.is_control() && !l.is_whitespace()) {
        return None;
    }
    let bajo = texto
        .trim_start_matches('\u{feff}')
        .trim_start()
        .to_lowercase();
    Some(
        if bajo.starts_with("<!doctype html") || bajo.starts_with("<html") {
            "html"
        } else if bajo.contains("<svg") && bajo.starts_with('<') {
            "svg"
        } else if bajo.contains("<fictionbook") {
            "fb2"
        } else if bajo.starts_with("<?xml") {
            "xml"
        } else if bajo.starts_with("webvtt") {
            "vtt"
        } else if bajo.contains(" --> ") {
            "srt"
        } else if bajo.starts_with("#!") {
            "sh"
        } else {
            "txt"
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Lo que hace un ZIP es su lista del final: sin ella está cortado, se llame como se llame.
    #[test]
    fn a_un_zip_cortado_le_falta_el_final() {
        let b = std::env::temp_dir().join(format!("undaload-cortado-{}", std::process::id()));
        std::fs::create_dir_all(&b).expect("carpeta");
        let mut entero = b"PK\x03\x04".to_vec();
        entero.resize(5_000, 7);
        let cortado = entero.clone();
        entero.extend(b"PK\x05\x06");
        entero.resize(entero.len() + 18, 0);
        // Con un comentario, o con algo pegado detrás, sigue entero.
        let mut con_cola = entero.clone();
        con_cola.resize(con_cola.len() + 200_000, 1);
        for (nombre, bytes, falta) in [
            ("a.epub", &cortado[..], true),
            ("b.cbz", &cortado[..40], true),
            ("c.docx", &entero[..], false),
            ("d.3mf", &con_cola[..], false),
            ("e.epub", &b"PK"[..], false),
            ("f.pdf", &b"%PDF-1.4"[..], false),
            ("g.odt", &b""[..], false),
        ] {
            let ruta = b.join(nombre);
            std::fs::write(&ruta, bytes).expect("escribir");
            assert_eq!(zip_sin_final(&ruta), falta, "{nombre}");
        }
        assert!(!zip_sin_final(&b.join("no está.epub")));
        let _ = std::fs::remove_dir_all(&b);
    }

    #[test]
    fn manda_lo_que_hay_dentro_si_el_nombre_calla_o_miente() {
        let b = std::env::temp_dir().join(format!("undaload-formatos-{}", std::process::id()));
        std::fs::create_dir_all(&b).expect("carpeta");
        // Una imagen de disco empieza por lo que lleve comprimido, y lo que es lo dice al final.
        let mut dmg = b"BZh91AY".to_vec();
        dmg.resize(700, 0);
        dmg.extend(b"koly");
        dmg.resize(700 + 512, 0);
        let mut pe = vec![0_u8; 0x100];
        pe[..2].copy_from_slice(b"MZ");
        pe[0x3C] = 0x80;
        pe[0x80..0x84].copy_from_slice(b"PE\0\0");
        for (nombre, datos, sale) in [
            ("sin nada", &b"%PDF-1.7\n"[..], Some("pdf")),
            ("foto.txt", b"\xff\xd8\xff\xe0", Some("jpg")),
            (
                "libro",
                b"PK\x03\x04....mimetypeapplication/epub+zip",
                Some("epub"),
            ),
            ("bien.pdf", b"%PDF-1.7\n", None),
            // Por dentro es un ZIP, y su nombre dice más.
            ("hoja.xlsx", b"PK\x03\x04[Content_Types].xml", None),
            ("comic.cbz", b"PK\x03\x04", None),
            ("dibujo.svgz", b"\x1f\x8b\x08", None),
            ("dibujo.kra", b"PK\x03\x04", None),
            ("escena.blend", b"\x28\xb5\x2f\xfd", None),
            ("coches.txt", b"BMW to Make Hybrid Sports Cars", None),
            ("foto.jpg", b"PK\x03\x04", Some("zip")),
            ("foto2.jpg", b"Rar!\x1a\x07\x01\0", Some("rar")),
            ("peli.avi", b"\0\0\0\x18ftypisom", None),
            ("documento.pdf", &pe, Some("exe")),
            ("pieza.dll", &pe, None),
            ("nota", "¿Qué tal?\n".as_bytes(), Some("txt")),
            ("openttd.dmg", &dmg, None),
            ("openttd", &dmg, Some("dmg")),
            ("datos.txt", b"BZh91AY", Some("bz2")),
            ("raro", &[0, 1, 2, 3, 250], None),
            ("vacío", b"", None),
        ] {
            let ruta = b.join(nombre);
            std::fs::write(&ruta, datos).expect("escribir");
            assert_eq!(por_dentro(&ruta).expect("leer"), sale, "{nombre}");
        }
        std::fs::remove_dir_all(b).expect("quitar");
    }

    #[test]
    fn todo_lo_que_se_reconoce_esta_en_la_tabla() {
        for marca in [
            "pdf", "exe", "run", "app", "iso", "dmg", "mkv", "m4a", "sqlite", "glb", "par2", "cr3",
        ] {
            assert!(super::super::de_extension(marca).is_some(), "{marca}");
        }
    }
}
