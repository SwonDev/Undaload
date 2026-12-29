//! Listas de canciones: M3U, PLS y XSPF. Dan rutas de este Mac y, aparte, lo que tienen en Internet, que aquí no se
//! pide nunca.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::os::unix::ffi::{OsStrExt as _, OsStringExt as _};
use std::path::{Component, Path, PathBuf};

use quick_xml::Reader;
use quick_xml::escape::resolve_predefined_entity;
use quick_xml::events::Event;

use crate::limpio;

/// Lo más larga que puede ser una lista, en bytes y en canciones.
const MAX_BYTES: usize = 16 << 20;
const MAX_ENTRADAS: usize = 50_000;

/// Una canción de una lista.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entrada {
    /// Dónde está, entera.
    pub ruta: PathBuf,
    /// Cómo se llama, según la lista.
    pub titulo: Option<String>,
}

/// Algo que una lista tiene en Internet: casi siempre, una emisora.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeFuera {
    pub url: String,
    pub titulo: Option<String>,
}

/// Lo que trae una lista.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Leida {
    /// Cómo se llama, si lo dice ella.
    pub nombre: Option<String>,
    pub entradas: Vec<Entrada>,
    /// Lo que está en Internet. Aquí no se pide nada: quien la lee decide.
    pub de_fuera: Vec<DeFuera>,
    /// Lo que no está en este Mac, contando lo de Internet.
    pub ajenas: usize,
}

impl Leida {
    /// Apunta una entrada. Dice si caben más.
    fn apuntar(
        &mut self,
        donde: &str,
        titulo: Option<String>,
        carpeta: &Path,
        cifrada: bool,
    ) -> bool {
        if self.entradas.len() + self.ajenas >= MAX_ENTRADAS {
            return false;
        }
        if let Some(ruta) = ruta_de(donde, carpeta, cifrada) {
            self.entradas.push(Entrada { ruta, titulo });
            return true;
        }
        self.ajenas += 1;
        let de_web = ["http://", "https://"]
            .iter()
            .any(|e| quitar_sin_mirar(donde, e).is_some());
        if de_web && self.de_fuera.len() < MAX_DE_FUERA {
            self.de_fuera.push(DeFuera {
                url: donde.to_owned(),
                titulo,
            });
        }
        true
    }
}

/// Lee una lista que está en `carpeta`: M3U, PLS o XSPF, por lo que lleva dentro y no por cómo se llama.
#[must_use]
pub fn leer_lista(bytes: &[u8], carpeta: &Path) -> Leida {
    let bytes = &bytes[..bytes.len().min(MAX_BYTES)];
    // Una antigua puede venir en Latin-1.
    let utf8 = std::str::from_utf8(bytes).is_ok();
    let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
    let empieza = bytes.trim_ascii_start();
    if empieza.starts_with(b"<") {
        return leer_xspf(&escrito(bytes, utf8), carpeta);
    }
    if empieza
        .get(..PLS.len())
        .is_some_and(|e| e.eq_ignore_ascii_case(PLS))
    {
        return leer_pls(&escrito(bytes, utf8), carpeta);
    }
    leer_m3u(bytes, carpeta, utf8)
}

/// Con lo que empieza una PLS.
const PLS: &[u8] = b"[playlist]";
/// Direcciones de Internet que se guardan de una lista.
const MAX_DE_FUERA: usize = 200;

fn leer_m3u(bytes: &[u8], carpeta: &Path, utf8: bool) -> Leida {
    let mut hay = Leida::default();
    let mut titulo = None;
    for linea in bytes.split(|b| matches!(b, b'\n' | b'\r')) {
        let linea = linea.trim_ascii();
        if linea.is_empty() || linea.contains(&0) {
            continue;
        }
        if linea.starts_with(b"#") {
            let datos = |marca: &[u8]| linea.strip_prefix(marca).map(|d| escrito(d, utf8));
            if let Some(datos) = datos(b"#EXTINF:") {
                titulo = datos.split_once(',').and_then(|(_, t)| limpio(t, 300));
            } else if let Some(suyo) = datos(b"#PLAYLIST:") {
                hay.nombre = limpio(&suyo, 300);
            }
            continue;
        }
        if !hay.apuntar(&escrito(linea, utf8), titulo.take(), carpeta, false) {
            break;
        }
    }
    hay
}

/// `File1=…` y `Title1=…`, en el orden de sus números, que pueden venir revueltos.
fn leer_pls(texto: &str, carpeta: &Path) -> Leida {
    let mut suyas: BTreeMap<u32, (Option<&str>, Option<String>)> = BTreeMap::new();
    for linea in texto.lines().take(MAX_ENTRADAS * 3) {
        let Some((clave, valor)) = linea.split_once('=') else {
            continue;
        };
        let (clave, valor) = (clave.trim().to_ascii_lowercase(), valor.trim());
        let numero = |antes: &str| clave.strip_prefix(antes)?.parse::<u32>().ok();
        if let Some(n) = numero("file").filter(|_| !valor.is_empty()) {
            suyas.entry(n).or_default().0 = Some(valor);
        } else if let Some(n) = numero("title") {
            suyas.entry(n).or_default().1 = limpio(valor, 300);
        }
    }
    let mut hay = Leida::default();
    for (donde, titulo) in suyas.into_values() {
        if let Some(donde) = donde
            && !hay.apuntar(donde, titulo, carpeta, false)
        {
            break;
        }
    }
    hay
}

/// XSPF: cada `track` con su `location`, su `title` y su `creator`.
fn leer_xspf(texto: &str, carpeta: &Path) -> Leida {
    /// Lo que se guarda del texto de un elemento.
    const MAX_TEXTO: usize = 8 * 1024;
    let mut hay = Leida::default();
    let mut lector = Reader::from_str(texto);
    let (mut dentro, mut dicho) = (Vec::<String>::new(), String::new());
    let (mut donde, mut titulo, mut autor) = (None, None, None);
    while let Ok(suceso) = lector.read_event() {
        match suceso {
            Event::Start(e) => {
                if dentro.len() >= 32 {
                    break;
                }
                let suyo = e.local_name();
                dentro.push(suyo.as_ref().to_ascii_lowercase());
                dicho.clear();
            }
            Event::Text(t) if dicho.len() < MAX_TEXTO => dicho.push_str(&t.xml10_content()),
            Event::CData(t) if dicho.len() < MAX_TEXTO => dicho.push_str(&t),
            Event::GeneralRef(r) if dicho.len() < MAX_TEXTO => {
                let nombre: &str = &r;
                match r.resolve_char_ref() {
                    Ok(Some(c)) => dicho.push(c),
                    _ => dicho.push_str(resolve_predefined_entity(nombre).unwrap_or_default()),
                }
            }
            Event::End(_) => {
                let cual = dentro.pop().unwrap_or_default();
                let suyo = std::mem::take(&mut dicho);
                let en_una = dentro.last().is_some_and(|d| d == "track");
                match cual.as_str() {
                    // Puede traer varias copias: vale la primera.
                    "location" if en_una => {
                        donde.get_or_insert_with(|| suyo.trim().to_owned());
                    }
                    "title" if en_una => titulo = limpio(&suyo, 300),
                    "creator" if en_una => autor = limpio(&suyo, 300),
                    "title" if dentro.len() == 1 => hay.nombre = limpio(&suyo, 300),
                    "track" => {
                        let titulo = match (autor.take(), titulo.take()) {
                            (Some(autor), Some(titulo)) => Some(format!("{autor} - {titulo}")),
                            (autor, titulo) => titulo.or(autor),
                        };
                        let donde = donde.take().filter(|d: &String| !d.is_empty());
                        // Son direcciones: los espacios van como «%20» también en las de aquí.
                        if let Some(donde) = donde
                            && !hay.apuntar(&donde, titulo, carpeta, true)
                        {
                            break;
                        }
                    }
                    _ => {}
                }
            }
            Event::Eof => break,
            _ => {}
        }
    }
    hay
}

fn escrito(bytes: &[u8], utf8: bool) -> String {
    if utf8 {
        String::from_utf8_lossy(bytes).into_owned()
    } else {
        bytes.iter().map(|b| char::from(*b)).collect()
    }
}

/// La ruta de una entrada de este Mac. `cifrada`: es una dirección, con sus `%20`.
fn ruta_de(texto: &str, carpeta: &Path, cifrada: bool) -> Option<PathBuf> {
    let ruta = if let Some(resto) = quitar_sin_mirar(texto, "file://") {
        let resto = quitar_sin_mirar(resto, "localhost").unwrap_or(resto);
        resto.starts_with('/').then(|| descifrar(resto))?
    } else if con_esquema(texto) || texto.contains('\0') {
        return None;
    } else if cifrada {
        descifrar(texto)
    } else if texto.contains('\\') && !texto.contains('/') {
        // Escrita en Windows. Una con letra de disco no está aquí.
        PathBuf::from(texto.replace('\\', "/"))
    } else {
        PathBuf::from(texto)
    };
    let entera = if ruta.is_absolute() {
        ruta
    } else {
        carpeta.join(ruta)
    };
    Some(sin_vueltas(&entera))
}

/// Dónde está lo que dice una dirección «file://». Nada si no es de este Mac.
pub(crate) fn de_este_mac(url: &str) -> Option<PathBuf> {
    let url = url.trim();
    quitar_sin_mirar(url, "file://")?;
    ruta_de(url, Path::new("/"), true)
}

fn quitar_sin_mirar<'a>(texto: &'a str, principio: &str) -> Option<&'a str> {
    let suyo = texto.get(..principio.len())?;
    suyo.eq_ignore_ascii_case(principio)
        .then(|| &texto[principio.len()..])
}

/// «http:», «smb:», «C:».
fn con_esquema(texto: &str) -> bool {
    texto.split_once(':').is_some_and(|(antes, detras)| {
        let letras = antes.starts_with(|c: char| c.is_ascii_alphabetic())
            && antes
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c));
        letras && (detras.starts_with("//") || antes.len() == 1 && detras.starts_with(['\\', '/']))
    })
}

/// Lo que va con `%20` en una dirección.
fn descifrar(texto: &str) -> PathBuf {
    let bytes = texto.as_bytes();
    let mut claro = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let par = bytes.get(i + 1..i + 3).filter(|_| bytes[i] == b'%');
        let valor = par
            .and_then(|p| std::str::from_utf8(p).ok())
            .and_then(|p| u8::from_str_radix(p, 16).ok())
            .filter(|b| *b != 0);
        claro.push(valor.unwrap_or(bytes[i]));
        i += if valor.is_some() { 3 } else { 1 };
    }
    PathBuf::from(OsString::from_vec(claro))
}

/// Quita los «.» y los «..» sin mirar el disco.
fn sin_vueltas(ruta: &Path) -> PathBuf {
    let mut limpia = PathBuf::new();
    for parte in ruta.components() {
        match parte {
            Component::ParentDir => {
                limpia.pop();
            }
            Component::CurDir => {}
            otra => limpia.push(otra),
        }
    }
    limpia
}

/// Escribe una lista que va a estar en `carpeta`: lo que cuelga de ella va sin su ruta, para que se pueda
/// llevar con sus canciones. Cada una, con lo que dura y su título.
#[must_use]
pub fn escribir_m3u<'a>(
    canciones: impl IntoIterator<Item = (&'a Path, f64, String)>,
    carpeta: &Path,
) -> Vec<u8> {
    let mut salida = b"#EXTM3U\n".to_vec();
    for (ruta, dura, titulo) in canciones {
        let suya = ruta.strip_prefix(carpeta).unwrap_or(ruta);
        let bytes = suya.as_os_str().as_bytes();
        // Un salto de línea en el nombre haría de una canción dos.
        if bytes.contains(&b'\n') || bytes.contains(&b'\r') {
            continue;
        }
        let titulo = limpio(&titulo, 300).unwrap_or_default();
        salida.extend(format!("#EXTINF:{},{titulo}\n", dura.max(0.0).round()).bytes());
        // Un nombre que empieza por almohadilla se leería como un comentario.
        if bytes.starts_with(b"#") {
            salida.extend(b"./");
        }
        salida.extend(bytes);
        salida.push(b'\n');
    }
    salida
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn se_leen_las_de_este_mac_y_las_de_fuera_se_cuentan() {
        let texto = "\u{feff}#EXTM3U\r\n#EXTINF:123,Autora - Canción\r\nDisco/01.flac\r\n\r\n#PLAYLIST:x\n/Volumes/M/../M/dos.mp3\nfile:///Users/a/tres%20y%20cuatro.mp3\nhttp://example.com/a.mp3\nsmb://casa/b.mp3\nC:\\Musica\\c.mp3\nCarpeta\\d.mp3\n";
        let leida = leer_lista(texto.as_bytes(), Path::new("/listas"));
        assert_eq!(leida.nombre.as_deref(), Some("x"));
        assert_eq!(leida.de_fuera.len(), 1, "solo lo de la web");
        let (hay, ajenas) = (leida.entradas, leida.ajenas);
        let rutas: Vec<_> = hay
            .iter()
            .map(|e| e.ruta.to_str().expect("texto"))
            .collect();
        assert_eq!(
            rutas,
            [
                "/listas/Disco/01.flac",
                "/Volumes/M/dos.mp3",
                "/Users/a/tres y cuatro.mp3",
                "/listas/Carpeta/d.mp3"
            ]
        );
        assert_eq!(hay[0].titulo.as_deref(), Some("Autora - Canción"));
        assert_eq!((hay[1].titulo.as_deref(), ajenas), (None, 3));
        let latina = b"Canci\xf3n.mp3";
        let hay = leer_lista(latina, Path::new("/l")).entradas;
        assert_eq!(hay[0].ruta, Path::new("/l/Canción.mp3"));
    }

    #[test]
    fn una_pls_va_por_sus_numeros_y_da_sus_emisoras() {
        let texto = "[Playlist]\r\nNumberOfEntries=3\r\nFile2=Disco/dos.mp3\r\nTitle1=Radio Clásica\r\n\
                     File1=http://radio.example:8000/clasica\r\nLength1=-1\r\nTitle2=Dos\r\nFile3=\r\nVersion=2\r\n";
        let hay = leer_lista(texto.as_bytes(), Path::new("/m"));
        assert_eq!(hay.entradas.len(), 1);
        assert_eq!(hay.entradas[0].ruta, Path::new("/m/Disco/dos.mp3"));
        assert_eq!(hay.entradas[0].titulo.as_deref(), Some("Dos"));
        assert_eq!((hay.de_fuera.len(), hay.ajenas), (1, 1));
        assert_eq!(hay.de_fuera[0].url, "http://radio.example:8000/clasica");
        assert_eq!(hay.de_fuera[0].titulo.as_deref(), Some("Radio Clásica"));
    }

    #[test]
    fn una_xspf_da_sus_canciones_con_su_autor() {
        let texto = r#"<?xml version="1.0" encoding="UTF-8"?>
<playlist version="1" xmlns="http://xspf.org/ns/0/"><title>Para el coche</title><trackList>
<track><location>file:///m/Uno%20y%20medio.flac</location><location>http://otra.example/uno.flac</location>
<creator>Ana &amp; Eva</creator><title><![CDATA[Uno]]></title><album><title>No es este</title></album></track>
<track><location>Disco/dos%C3%B1.mp3</location></track>
<track><location>https://radio.example/directo</location><title>Radio</title></track>
<track><title>Sin sitio</title></track></trackList></playlist>"#;
        let hay = leer_lista(texto.as_bytes(), Path::new("/m"));
        assert_eq!(hay.nombre.as_deref(), Some("Para el coche"));
        let rutas: Vec<_> = hay.entradas.iter().map(|e| e.ruta.as_path()).collect();
        assert_eq!(
            rutas,
            [
                Path::new("/m/Uno y medio.flac"),
                Path::new("/m/Disco/dosñ.mp3")
            ]
        );
        assert_eq!(hay.entradas[0].titulo.as_deref(), Some("Ana & Eva - Uno"));
        assert_eq!(hay.de_fuera.len(), 1);
        // A medias o rota, lo que se haya entendido.
        let rota = &texto.as_bytes()[..texto.find("https://radio").expect("está")];
        assert_eq!(leer_lista(rota, Path::new("/m")).entradas.len(), 2);
    }

    #[test]
    fn lo_que_se_escribe_se_vuelve_a_leer() {
        let rutas = [
            "/m/Disco/1 ñ.flac",
            "/otra/2.mp3",
            "/m/#3.mp3",
            "/m/a\nb.mp3",
        ];
        let canciones = rutas.map(|r| (Path::new(r), 61.4, "Título\ncon salto".to_owned()));
        let bytes = escribir_m3u(canciones, Path::new("/m"));
        assert!(
            String::from_utf8_lossy(&bytes).contains("#EXTINF:61,Título con salto\nDisco/1 ñ.flac")
        );
        let Leida {
            entradas: hay,
            ajenas,
            ..
        } = leer_lista(&bytes, Path::new("/m"));
        let hay: Vec<_> = hay
            .iter()
            .map(|e| e.ruta.to_str().expect("texto"))
            .collect();
        assert_eq!((hay.as_slice(), ajenas), (&rutas[..3], 0));
    }
}
