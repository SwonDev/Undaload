//! Lo que un libro, un cómic o una canción dicen de sí mismos: título, autor, serie, número. Solo se lee el
//! texto; imágenes y páginas, nunca. Un archivo que mienta o esté roto no dice nada, y ya está.

use std::io::{Read as _, Seek as _, SeekFrom};
use std::path::Path;

use crate::contenido;
use crate::escaneo_local::{CarpetaTemporal, TEMPORAL_MIEMBROS};

/// Más texto que esto no es un nombre.
const MAX_TEXTO: usize = 400;
/// La cabecera de un ID3 puede llevar la carátula: por encima no se lee.
const MAX_CABECERA: usize = 16 << 20;
const MAX_CAPITULOS_DE_INDICE: u64 = 4 << 20;

/// Los datos que se han podido leer.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Datos {
    pub titulo: Option<String>,
    /// Quien lo escribe o lo canta.
    pub autor: Option<String>,
    /// La serie de un cómic o un libro, o el disco de una canción.
    pub serie: Option<String>,
    pub numero: Option<u32>,
    /// El disco, si son varios.
    pub disco: Option<u32>,
    pub año: Option<u16>,
}

/// Lee los de un archivo. Nada si no es de los que los llevan o no se entienden.
#[must_use]
pub fn leer(ruta: &Path) -> Option<Datos> {
    let extension = ruta.extension()?.to_str()?.to_ascii_lowercase();
    let datos = match extension.as_str() {
        "epub" => de_epub(ruta),
        "cbz" | "cbr" | "cb7" | "cbt" => de_comic(ruta),
        "mp3" => de_id3(ruta),
        "flac" => de_flac(ruta),
        _ => None,
    }?;
    (datos != Datos::default()).then_some(datos)
}

fn de_epub(ruta: &Path) -> Option<Datos> {
    let opf = texto_de(ruta, |n| n.to_ascii_lowercase().ends_with(".opf"))?;
    let meta = |nombre: &str| {
        let marca = format!("name=\"{nombre}\"");
        let donde = opf.find(&marca)?;
        let desde = opf.get(..donde)?.rfind('<')?;
        let etiqueta = opf.get(desde..)?.split('>').next()?;
        let valor = etiqueta.split("content=\"").nth(1)?.split('"').next()?;
        limpio(valor)
    };
    Some(Datos {
        titulo: etiqueta(&opf, "dc:title"),
        autor: etiqueta(&opf, "dc:creator"),
        serie: meta("calibre:series"),
        numero: meta("calibre:series_index").and_then(|n| entero(&n)),
        disco: None,
        año: etiqueta(&opf, "dc:date").and_then(|f| año(&f)),
    })
}

fn de_comic(ruta: &Path) -> Option<Datos> {
    let ficha = texto_de(ruta, |n| {
        n.rsplit('/')
            .next()
            .is_some_and(|n| n.eq_ignore_ascii_case("ComicInfo.xml"))
    })?;
    Some(Datos {
        titulo: etiqueta(&ficha, "Title"),
        autor: etiqueta(&ficha, "Writer"),
        serie: etiqueta(&ficha, "Series"),
        numero: etiqueta(&ficha, "Number").and_then(|n| entero(&n)),
        disco: None,
        año: etiqueta(&ficha, "Year").and_then(|f| año(&f)),
    })
}

/// El texto de un archivo de dentro de un comprimido.
fn texto_de(ruta: &Path, es: impl Fn(&str) -> bool) -> Option<String> {
    let dentro = contenido::mirar(ruta).ok()?;
    let suyo = dentro
        .into_iter()
        .find(|e| !e.carpeta && e.tamano <= MAX_CAPITULOS_DE_INDICE && es(&e.nombre))?;
    let trabajo = CarpetaTemporal::crear(TEMPORAL_MIEMBROS).ok()?;
    let sacado = contenido::sacar(ruta, &suyo.nombre, trabajo.ruta()).ok()?;
    let leido = std::fs::read(sacado).ok()?;
    Some(String::from_utf8_lossy(&leido).into_owned())
}

/// Lo que va entre `<nombre …>` y `</nombre>`, sin nada más dentro.
fn etiqueta(xml: &str, nombre: &str) -> Option<String> {
    let abre = format!("<{nombre}");
    let mut resto = xml;
    loop {
        let donde = resto.find(&abre)?;
        resto = resto.get(donde + abre.len()..)?;
        // «Title» no es «TitleSort».
        if resto.starts_with(['>', ' ', '\n', '\r', '\t']) {
            break;
        }
    }
    let valor = resto.get(resto.find('>')? + 1..)?;
    limpio(valor.get(..valor.find("</")?)?)
}

fn limpio(texto: &str) -> Option<String> {
    let mut claro = texto.to_owned();
    for (de, a) in [
        ("&lt;", "<"),
        ("&gt;", ">"),
        ("&quot;", "\""),
        ("&#39;", "'"),
        ("&apos;", "'"),
        ("&amp;", "&"),
    ] {
        claro = claro.replace(de, a);
    }
    let claro: String = claro
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .take(MAX_TEXTO)
        .collect();
    let claro = claro.split_whitespace().collect::<Vec<_>>().join(" ");
    (!claro.is_empty()).then_some(claro)
}

/// «7», «07/12» o «7.0».
fn entero(texto: &str) -> Option<u32> {
    let cifras: String = texto
        .trim()
        .chars()
        .take_while(char::is_ascii_digit)
        .collect();
    cifras.parse().ok().filter(|n| *n < 100_000)
}

fn año(texto: &str) -> Option<u16> {
    let cifras: String = texto.trim().chars().take(4).collect();
    cifras.parse().ok().filter(|a| (1400..=2200).contains(a))
}

/// Las etiquetas del principio de un MP3 (ID3v2.3 y v2.4).
fn de_id3(ruta: &Path) -> Option<Datos> {
    let mut archivo = std::fs::File::open(ruta).ok()?;
    let mut inicio = [0_u8; 10];
    archivo.read_exact(&mut inicio).ok()?;
    let version = inicio[3];
    if !inicio.starts_with(b"ID3") || !(3..=4).contains(&version) {
        return None;
    }
    let siete = |b: &[u8]| {
        b.iter()
            .fold(0_usize, |n, x| (n << 7) | usize::from(x & 0x7f))
    };
    let mide = siete(&inicio[6..10]).min(MAX_CABECERA);
    let mut bytes = vec![0; mide];
    archivo.read_exact(&mut bytes).ok()?;
    let mut datos = Datos::default();
    let mut resto = &bytes[..];
    while let Some((cabeza, cuerpo)) = resto.split_at_checked(10) {
        if cabeza[0] == 0 {
            break;
        }
        let mide = if version == 4 {
            siete(&cabeza[4..8])
        } else {
            u32::from_be_bytes([cabeza[4], cabeza[5], cabeza[6], cabeza[7]]) as usize
        };
        let Some((valor, siguiente)) = cuerpo.split_at_checked(mide) else {
            break;
        };
        resto = siguiente;
        let Some(valor) = texto_id3(valor) else {
            continue;
        };
        match &cabeza[..4] {
            b"TIT2" => datos.titulo = Some(valor),
            // El del disco manda sobre el de la canción: un recopilatorio es un solo disco.
            b"TPE2" => datos.autor = Some(valor),
            b"TPE1" => datos.autor = datos.autor.or(Some(valor)),
            b"TALB" => datos.serie = Some(valor),
            b"TRCK" => datos.numero = entero(&valor),
            b"TPOS" => datos.disco = entero(&valor),
            b"TYER" | b"TDRC" => datos.año = año(&valor),
            _ => {}
        }
    }
    Some(datos)
}

fn texto_id3(valor: &[u8]) -> Option<String> {
    let (codigo, texto) = valor.split_first()?;
    let texto = &texto[..texto.len().min(MAX_TEXTO * 4)];
    let de_16 = |bytes: &[u8], grande: bool| {
        let unidades: Vec<u16> = bytes
            .as_chunks::<2>()
            .0
            .iter()
            .map(|p| {
                if grande {
                    u16::from_be_bytes([p[0], p[1]])
                } else {
                    u16::from_le_bytes([p[0], p[1]])
                }
            })
            .collect();
        String::from_utf16_lossy(&unidades)
    };
    let leido = match codigo {
        0 => texto.iter().map(|b| char::from(*b)).collect(),
        1 if texto.starts_with(&[0xfe, 0xff]) => de_16(&texto[2..], true),
        1 => de_16(texto.strip_prefix(&[0xff, 0xfe]).unwrap_or(texto), false),
        2 => de_16(texto, true),
        3 => String::from_utf8_lossy(texto).into_owned(),
        _ => return None,
    };
    limpio(leido.split('\0').next()?)
}

/// Los comentarios de un FLAC.
fn de_flac(ruta: &Path) -> Option<Datos> {
    let mut archivo = std::fs::File::open(ruta).ok()?;
    let mut marca = [0_u8; 4];
    archivo.read_exact(&mut marca).ok()?;
    if marca != *b"fLaC" {
        return None;
    }
    // Un FLAC lleva unos pocos bloques; sin tope, uno hostil daría vueltas para siempre.
    for _ in 0..128 {
        let mut cabeza = [0_u8; 4];
        archivo.read_exact(&mut cabeza).ok()?;
        let mide = u32::from_be_bytes([0, cabeza[1], cabeza[2], cabeza[3]]);
        if cabeza[0] & 0x7f == 4 {
            let mut bytes = vec![0; (mide as usize).min(MAX_CABECERA)];
            archivo.read_exact(&mut bytes).ok()?;
            return Some(de_comentarios(&bytes));
        }
        if cabeza[0] & 0x80 != 0 {
            return None;
        }
        archivo.seek(SeekFrom::Current(i64::from(mide))).ok()?;
    }
    None
}

fn de_comentarios(bytes: &[u8]) -> Datos {
    fn trozo<'a>(resto: &mut &'a [u8]) -> Option<&'a [u8]> {
        let (mide, detras) = resto.split_first_chunk::<4>()?;
        let (suyo, siguiente) = detras.split_at_checked(u32::from_le_bytes(*mide) as usize)?;
        *resto = siguiente;
        Some(suyo)
    }
    let mut datos = Datos::default();
    let mut resto = bytes;
    if trozo(&mut resto).is_none() || resto.len() < 4 {
        return datos;
    }
    resto = &resto[4..];
    let mut del_disco = None;
    while let Some(linea) = trozo(&mut resto) {
        let linea = String::from_utf8_lossy(&linea[..linea.len().min(MAX_TEXTO * 2)]).into_owned();
        let Some((clave, valor)) = linea.split_once('=') else {
            continue;
        };
        let Some(valor) = limpio(valor) else { continue };
        match clave.to_ascii_uppercase().as_str() {
            "TITLE" => datos.titulo = Some(valor),
            "ARTIST" => datos.autor = datos.autor.or(Some(valor)),
            "ALBUMARTIST" => del_disco = Some(valor),
            "ALBUM" => datos.serie = Some(valor),
            "TRACKNUMBER" => datos.numero = entero(&valor),
            "DISCNUMBER" => datos.disco = entero(&valor),
            "DATE" | "YEAR" => datos.año = año(&valor),
            _ => {}
        }
    }
    datos.autor = del_disco.or(datos.autor);
    datos
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cuadro(id: &[u8; 4], texto: &[u8]) -> Vec<u8> {
        let mut c = id.to_vec();
        c.extend(u32::try_from(texto.len()).unwrap().to_be_bytes());
        c.extend([0, 0]);
        c.extend(texto);
        c
    }

    #[test]
    fn se_lee_lo_que_dice_cada_uno_y_lo_roto_no_dice_nada() {
        let b = std::env::temp_dir().join(format!("undaload-datos-prueba-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&b);
        std::fs::create_dir_all(b.join("OEBPS")).unwrap();
        let mut cuerpo = cuadro(b"TPE1", b"\x03Nina Simone");
        let mut titulo = vec![1, 0xff, 0xfe];
        titulo.extend("Sueño".encode_utf16().flat_map(u16::to_le_bytes));
        cuerpo.extend(cuadro(b"TIT2", &titulo));
        cuerpo.extend(cuadro(b"TALB", b"\x00Montreux"));
        cuerpo.extend(cuadro(b"TRCK", b"\x0003/12"));
        cuerpo.extend(cuadro(b"TYER", b"\x001976"));
        let mut mp3 = b"ID3\x03\x00\x00\x00\x00".to_vec();
        mp3.extend([(cuerpo.len() >> 7) as u8, (cuerpo.len() & 0x7f) as u8]);
        mp3.extend(&cuerpo);
        std::fs::write(b.join("a.mp3"), &mp3).unwrap();
        let d = leer(&b.join("a.mp3")).unwrap();
        assert_eq!(d.autor.as_deref(), Some("Nina Simone"));
        assert_eq!(d.titulo.as_deref(), Some("Sueño"));
        assert_eq!(
            (d.serie.as_deref(), d.numero, d.año),
            (Some("Montreux"), Some(3), Some(1976))
        );
        // Cortado por cualquier sitio, ni falla ni se inventa nada.
        for hasta in 0..mp3.len() {
            std::fs::write(b.join("roto.mp3"), &mp3[..hasta]).unwrap();
            assert_eq!(leer(&b.join("roto.mp3")), None);
        }

        let mut comentarios = 0_u32.to_le_bytes().to_vec();
        comentarios.extend(3_u32.to_le_bytes());
        for c in ["ARTIST=Otra", "ALBUMARTIST=Varios", "tracknumber=7"] {
            comentarios.extend(u32::try_from(c.len()).unwrap().to_le_bytes());
            comentarios.extend(c.as_bytes());
        }
        let mut flac = b"fLaC\x00\x00\x00\x02xx\x84".to_vec();
        flac.extend(&u32::try_from(comentarios.len()).unwrap().to_be_bytes()[1..]);
        flac.extend(&comentarios);
        std::fs::write(b.join("a.flac"), flac).unwrap();
        let d = leer(&b.join("a.flac")).unwrap();
        assert_eq!((d.autor.as_deref(), d.numero), (Some("Varios"), Some(7)));

        std::fs::write(
            b.join("OEBPS/libro.opf"),
            "<package><metadata><dc:title id=\"t\">Don Quijote &amp; Sancho</dc:title>\n<dc:creator>Miguel de Cervantes</dc:creator>\
             <meta name=\"calibre:series\" content=\"Clásicos\"/><dc:date>1605-01-01</dc:date></metadata></package>",
        )
        .unwrap();
        std::fs::write(
            b.join("ComicInfo.xml"),
            "<ComicInfo><TitleSort>no</TitleSort><Series>Pepper&amp;Carrot</Series><Number>38</Number></ComicInfo>",
        )
        .unwrap();
        for (nombre, que) in [("libro.zip", "OEBPS"), ("comic.zip", "ComicInfo.xml")] {
            let fin = std::process::Command::new("tar")
                .args(["-a", "-c", "-f", nombre, que])
                .current_dir(&b)
                .status()
                .unwrap();
            assert!(fin.success());
        }
        std::fs::rename(b.join("libro.zip"), b.join("libro.epub")).unwrap();
        std::fs::rename(b.join("comic.zip"), b.join("comic.cbz")).unwrap();
        let d = leer(&b.join("libro.epub")).unwrap();
        assert_eq!(d.titulo.as_deref(), Some("Don Quijote & Sancho"));
        assert_eq!(
            (d.autor.as_deref(), d.año),
            (Some("Miguel de Cervantes"), Some(1605))
        );
        assert_eq!(d.serie.as_deref(), Some("Clásicos"));
        let d = leer(&b.join("comic.cbz")).unwrap();
        assert_eq!(
            (d.serie.as_deref(), d.numero),
            (Some("Pepper&Carrot"), Some(38))
        );
        assert_eq!(d.titulo, None);
        std::fs::remove_dir_all(&b).unwrap();
    }
}
