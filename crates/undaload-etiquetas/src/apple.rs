//! La biblioteca que la app Música de Apple exporta en un archivo: sus canciones y sus listas. La de iTunes era igual.
//!
//! Es una lista de propiedades en XML, y con miles de canciones pasa de cien megas: se lee de seguido, sin tenerla
//! entera en memoria. Puede ser de cualquiera, así que todo tiene tope y lo que no se entiende se salta.

use std::io::BufRead;
use std::path::PathBuf;

use quick_xml::Reader;
use quick_xml::escape::resolve_predefined_entity;
use quick_xml::events::Event;

use crate::limpio;
use crate::lista::de_este_mac;

/// Bytes que se leen como mucho: las de doscientas mil canciones no llegan.
const MAX_BYTES: u64 = 512 << 20;
const MAX_CANCIONES: usize = 300_000;
const MAX_LISTAS: usize = 5_000;
/// Canciones de todas las listas juntas.
const MAX_EN_LISTAS: usize = 2_000_000;
/// Lo que se guarda de un texto. Una dirección larga con todo cifrado cabe.
const MAX_TEXTO: usize = 16 * 1024;
/// Cajas dentro de cajas.
const HONDO: usize = 32;

/// Una canción de Apple Music.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DeApple {
    /// Con qué la nombran sus listas.
    id: u64,
    pub titulo: String,
    pub artista: String,
    /// Milisegundos.
    pub dura: u64,
    /// Dónde dice que está. Nada si solo está en Internet o si lleva protección: fuera de su app no suena.
    pub ruta: Option<PathBuf>,
    pub veces: u32,
    /// Cuándo sonó por última vez, como lo escribe: «2025-11-03T10:22:33Z».
    pub ultima: String,
    /// De una a cinco, si las puso la persona.
    pub estrellas: Option<u8>,
    pub favorita: bool,
}

/// Una lista suya.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ListaDeApple {
    pub nombre: String,
    /// Por su puesto en [`Exportada::canciones`], en su orden.
    pub canciones: Vec<usize>,
}

/// Todo lo que trae.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Exportada {
    pub canciones: Vec<DeApple>,
    /// Las que hizo la persona. Las que se hacían solas, con lo que llevaban al exportarla.
    pub listas: Vec<ListaDeApple>,
    /// Dónde guarda la app su música.
    pub carpeta: Option<PathBuf>,
}

/// ¿Empieza como una lista de propiedades?
#[must_use]
pub fn es_de_apple(principio: &[u8]) -> bool {
    let texto = String::from_utf8_lossy(&principio[..principio.len().min(1024)]);
    texto.contains("<plist") || texto.contains("//DTD PLIST")
}

/// La lee. Nada si no es una biblioteca de música o si está rota: a medias, unas listas quedarían cojas sin saberlo.
pub fn leer_de_apple(de: impl BufRead) -> Option<Exportada> {
    let mut hojas = Hojas {
        lector: Reader::from_reader(de.take(MAX_BYTES)),
        sitio: Vec::new(),
    };
    let mut hay = Exportada::default();
    let mut es_suya = false;
    let mut suyas: Vec<(String, Vec<u64>)> = Vec::new();
    if hojas.siguiente()? != Hoja::Abre {
        return None;
    }
    loop {
        match hojas.siguiente()? {
            Hoja::Clave(clave) => match clave.as_str() {
                "Music Folder" => {
                    let dicha = hojas.valor()?;
                    hay.carpeta = dicha.and_then(|d| de_este_mac(&d));
                }
                "Tracks" => {
                    es_suya = true;
                    hay.canciones = las_canciones(&mut hojas)?;
                }
                "Playlists" => suyas = las_listas(&mut hojas)?,
                _ => {
                    hojas.valor()?;
                }
            },
            Hoja::Cierra => break,
            // Un valor sin su clave.
            Hoja::Abre => hojas.saltar()?,
            Hoja::Dicho(_) => {}
        }
    }
    if !es_suya {
        return None;
    }
    let puestos: std::collections::HashMap<u64, usize> = hay
        .canciones
        .iter()
        .enumerate()
        .map(|(i, c)| (c.id, i))
        .collect();
    hay.listas = suyas
        .into_iter()
        .map(|(nombre, ids)| ListaDeApple {
            nombre,
            canciones: ids
                .iter()
                .filter_map(|id| puestos.get(id).copied())
                .collect(),
        })
        .filter(|l| !l.canciones.is_empty())
        .collect();
    Some(hay)
}

/// «Tracks»: una caja con el número de cada una y, detrás, la suya.
fn las_canciones<R: BufRead>(hojas: &mut Hojas<R>) -> Option<Vec<DeApple>> {
    let mut hay = Vec::new();
    if hojas.siguiente()? != Hoja::Abre {
        return Some(hay);
    }
    loop {
        match hojas.siguiente()? {
            Hoja::Cierra => return Some(hay),
            Hoja::Abre => {
                let suya = una_cancion(hojas)?;
                if hay.len() < MAX_CANCIONES {
                    hay.extend(suya);
                }
            }
            Hoja::Clave(_) | Hoja::Dicho(_) => {}
        }
    }
}

/// Una canción, ya dentro de su caja. `Some(None)` si no es música.
fn una_cancion<R: BufRead>(hojas: &mut Hojas<R>) -> Option<Option<DeApple>> {
    let mut c = DeApple::default();
    let (mut es_musica, mut protegida, mut nota, mut calculada) = (true, false, 0, false);
    loop {
        let clave = match hojas.siguiente()? {
            Hoja::Clave(clave) => clave,
            Hoja::Cierra => break,
            Hoja::Abre => {
                hojas.saltar()?;
                continue;
            }
            Hoja::Dicho(_) => continue,
        };
        let Some(dice) = hojas.valor()? else { continue };
        let si = dice == "true";
        match clave.as_str() {
            "Track ID" => c.id = dice.parse().unwrap_or_default(),
            "Name" => c.titulo = limpio(&dice, 300).unwrap_or_default(),
            "Artist" => c.artista = limpio(&dice, 300).unwrap_or_default(),
            "Total Time" => c.dura = dice.parse().unwrap_or_default(),
            "Location" => c.ruta = de_este_mac(&dice),
            "Play Count" => c.veces = dice.parse().unwrap_or_default(),
            "Play Date UTC" => c.ultima = dice,
            "Rating" => nota = dice.parse::<u8>().unwrap_or_default(),
            // La que saca ella de las demás del disco.
            "Rating Computed" => calculada = si,
            "Loved" | "Favorited" => c.favorita |= si,
            "Protected" => protegida = si,
            // En las de iTunes iba todo junto.
            "Movie" | "TV Show" | "Podcast" | "Has Video" if si => es_musica = false,
            _ => {}
        }
    }
    if protegida {
        c.ruta = None;
    }
    // Va de veinte en veinte, y las medias estrellas se quedan en la de debajo.
    c.estrellas = Some(nota / 20).filter(|n| !calculada && (1..=5).contains(n));
    Some((es_musica && c.id > 0).then_some(c))
}

/// «Playlists»: una caja detrás de otra. De cada una, su nombre y los números de sus canciones.
fn las_listas<R: BufRead>(hojas: &mut Hojas<R>) -> Option<Vec<(String, Vec<u64>)>> {
    let mut hay = Vec::new();
    let mut caben = MAX_EN_LISTAS;
    if hojas.siguiente()? != Hoja::Abre {
        return Some(hay);
    }
    loop {
        match hojas.siguiente()? {
            Hoja::Cierra => return Some(hay),
            Hoja::Abre => {
                let suya = una_lista(hojas, &mut caben)?;
                if hay.len() < MAX_LISTAS {
                    hay.extend(suya);
                }
            }
            Hoja::Clave(_) | Hoja::Dicho(_) => {}
        }
    }
}

/// `Some(None)` si no la hizo la persona: la que lo lleva todo, las de la propia app y las carpetas de listas.
fn una_lista<R: BufRead>(
    hojas: &mut Hojas<R>,
    caben: &mut usize,
) -> Option<Option<(String, Vec<u64>)>> {
    let (mut nombre, mut ids, mut suya) = (String::new(), Vec::new(), true);
    loop {
        match hojas.siguiente()? {
            Hoja::Clave(clave) if clave == "Playlist Items" => {
                if hojas.siguiente()? == Hoja::Abre {
                    las_de_la_lista(hojas, &mut ids, caben)?;
                }
            }
            Hoja::Clave(clave) => {
                let Some(dice) = hojas.valor()? else { continue };
                match clave.as_str() {
                    "Name" => nombre = limpio(&dice, 300).unwrap_or_default(),
                    "Distinguished Kind" => suya = false,
                    "Master" | "Folder" if dice == "true" => suya = false,
                    "Visible" if dice == "false" => suya = false,
                    _ => {}
                }
            }
            Hoja::Cierra => break,
            Hoja::Abre => hojas.saltar()?,
            Hoja::Dicho(_) => {}
        }
    }
    Some((suya && !nombre.is_empty()).then_some((nombre, ids)))
}

fn las_de_la_lista<R: BufRead>(
    hojas: &mut Hojas<R>,
    ids: &mut Vec<u64>,
    caben: &mut usize,
) -> Option<()> {
    let mut hondo = 1_usize;
    let mut es_id = false;
    while hondo > 0 {
        match hojas.siguiente()? {
            Hoja::Abre => hondo += 1,
            Hoja::Cierra => hondo -= 1,
            Hoja::Clave(clave) => es_id = clave == "Track ID",
            Hoja::Dicho(dice) => {
                if let Some(id) = dice.parse().ok().filter(|_| es_id && *caben > 0) {
                    ids.push(id);
                    *caben -= 1;
                }
            }
        }
    }
    Some(())
}

/// Lo que se va encontrando.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Hoja {
    /// Empieza una caja, con claves o sin ellas.
    Abre,
    Cierra,
    Clave(String),
    /// Un texto, un número, una fecha, «true» o «false».
    Dicho(String),
}

struct Hojas<R> {
    lector: Reader<R>,
    sitio: Vec<u8>,
}

impl<R: BufRead> Hojas<R> {
    /// La siguiente. Nada si se acaba o está rota.
    fn siguiente(&mut self) -> Option<Hoja> {
        loop {
            self.sitio.clear();
            let que = match self.lector.read_event_into(&mut self.sitio).ok()? {
                Event::Start(e) => match e.local_name().as_ref() {
                    "dict" | "array" => return Some(Hoja::Abre),
                    "key" => true,
                    "plist" => continue,
                    _ => false,
                },
                Event::Empty(e) => return Some(Hoja::Dicho(e.local_name().as_ref().to_owned())),
                Event::End(e) if matches!(e.local_name().as_ref(), "dict" | "array") => {
                    return Some(Hoja::Cierra);
                }
                Event::Eof => return None,
                _ => continue,
            };
            let dice = self.texto()?;
            return Some(if que {
                Hoja::Clave(dice)
            } else {
                Hoja::Dicho(dice)
            });
        }
    }

    /// Lo escrito hasta que se cierra. Los valores no llevan otros dentro.
    fn texto(&mut self) -> Option<String> {
        let mut dicho = String::new();
        loop {
            self.sitio.clear();
            let cabe = dicho.len() < MAX_TEXTO;
            match self.lector.read_event_into(&mut self.sitio).ok()? {
                // Lo desmesurado, como una carátula, se pasa sin copiarlo.
                Event::Text(t) if cabe && t.len() <= MAX_TEXTO => {
                    dicho.push_str(&t.xml10_content());
                }
                Event::CData(t) if cabe && t.len() <= MAX_TEXTO => dicho.push_str(&t),
                Event::GeneralRef(r) if cabe => match r.resolve_char_ref() {
                    Ok(Some(c)) => dicho.push(c),
                    _ => dicho.push_str(resolve_predefined_entity(&r).unwrap_or_default()),
                },
                Event::End(_) => return Some(dicho),
                Event::Start(_) | Event::Eof => return None,
                _ => {}
            }
        }
    }

    /// El valor que va detrás de una clave. `Some(None)` si es una caja, que se salta entera.
    fn valor(&mut self) -> Option<Option<String>> {
        match self.siguiente()? {
            Hoja::Dicho(dice) => Some(Some(dice)),
            Hoja::Abre => {
                self.saltar()?;
                Some(None)
            }
            Hoja::Clave(_) | Hoja::Cierra => None,
        }
    }

    /// Lo que queda de una caja ya abierta.
    fn saltar(&mut self) -> Option<()> {
        let mut hondo = 1_usize;
        while hondo > 0 {
            match self.siguiente()? {
                Hoja::Abre => hondo += 1,
                Hoja::Cierra => hondo -= 1,
                Hoja::Clave(_) | Hoja::Dicho(_) => {}
            }
            if hondo > HONDO {
                return None;
            }
        }
        Some(())
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;

    const PRINCIPIO: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict><key>Major Version</key><integer>1</integer>
<key>Music Folder</key><string>file:///Users/a/Music/Music/Media.localized/</string>
<key>Tracks</key><dict>"#;

    fn cancion(id: u32, dentro: &str) -> String {
        format!("<key>{id}</key><dict><key>Track ID</key><integer>{id}</integer>{dentro}</dict>\n")
    }

    fn leer(dentro: &str) -> Option<Exportada> {
        leer_de_apple(format!("{PRINCIPIO}{dentro}</dict></plist>").as_bytes())
    }

    #[test]
    fn salen_las_canciones_con_lo_que_se_les_puso_y_las_listas_de_la_persona() {
        let canciones = [
            cancion(
                101,
                "<key>Name</key><string>Uno &amp; medio &#38; m&#225;s</string><key>Artist</key><string>Ana</string>\
                 <key>Total Time</key><integer>184320</integer><key>Play Count</key><integer>12</integer>\
                 <key>Play Date</key><integer>3845000000</integer><key>Play Date UTC</key><date>2025-11-03T10:22:33Z</date>\
                 <key>Rating</key><integer>80</integer><key>Loved</key><true/>\
                 <key>Location</key><string>file:///Users/a/Music/Uno%20%C3%B1.mp3</string>",
            ),
            // Una nota que no puso ella, y una de su tienda que solo suena en su app.
            cancion(
                102,
                "<key>Name</key><string>Dos</string><key>Rating</key><integer>60</integer>\
                 <key>Rating Computed</key><true/><key>Protected</key><true/>\
                 <key>Location</key><string>file:///Users/a/Music/Dos.m4p</string>",
            ),
            cancion(103, "<key>Name</key><string>Peli</string><key>Movie</key><true/>"),
        ]
        .concat();
        let lista = |nombre: &str, mas: &str, ids: &[u32]| {
            let suyas: String = ids
                .iter()
                .map(|i| format!("<dict><key>Track ID</key><integer>{i}</integer></dict>"))
                .collect();
            format!(
                "<dict><key>Name</key><string>{nombre}</string>{mas}<key>Playlist ID</key><integer>101</integer>\
                 <key>Playlist Items</key><array>{suyas}</array></dict>"
            )
        };
        let listas = [
            lista(
                "Biblioteca",
                "<key>Master</key><true/><key>Visible</key><false/>",
                &[101, 102],
            ),
            lista(
                "Descargado",
                "<key>Distinguished Kind</key><integer>65</integer>",
                &[101],
            ),
            lista("Mis carpetas", "<key>Folder</key><true/>", &[101]),
            lista("Verano", "", &[102, 101, 101, 999]),
            lista(
                "Las más oídas",
                "<key>Smart Info</key><data>\nAQEAAw==\n</data>",
                &[101],
            ),
            lista("Vacía", "", &[103]),
        ]
        .concat();
        let hay = leer(&format!(
            "{canciones}</dict><key>Playlists</key><array>{listas}</array>"
        ))
        .expect("se lee");
        assert_eq!(
            hay.carpeta.as_deref(),
            Some(Path::new("/Users/a/Music/Music/Media.localized"))
        );
        let [uno, dos] = &hay.canciones[..] else {
            panic!("la película no: {:?}", hay.canciones)
        };
        assert_eq!(
            *uno,
            DeApple {
                id: 101,
                titulo: "Uno & medio & más".into(),
                artista: "Ana".into(),
                dura: 184_320,
                ruta: Some("/Users/a/Music/Uno ñ.mp3".into()),
                veces: 12,
                ultima: "2025-11-03T10:22:33Z".into(),
                estrellas: Some(4),
                favorita: true,
            }
        );
        assert_eq!((&dos.ruta, dos.estrellas), (&None, None));
        let listas: Vec<_> = hay
            .listas
            .iter()
            .map(|l| (l.nombre.as_str(), l.canciones.as_slice()))
            .collect();
        assert_eq!(
            listas,
            [("Verano", &[1, 0, 0][..]), ("Las más oídas", &[0][..])]
        );
    }

    #[test]
    fn otra_lista_de_propiedades_o_una_cortada_no_valen() {
        assert!(es_de_apple(PRINCIPIO.as_bytes()));
        assert!(!es_de_apple(b"<opml version=\"1.0\">"));
        assert_eq!(leer_de_apple(PRINCIPIO.as_bytes()), None, "a medias");
        let otra = "<plist><dict><key>CFBundleName</key><string>x</string></dict></plist>";
        assert_eq!(leer_de_apple(otra.as_bytes()), None);
        assert_eq!(leer_de_apple(&b"nada"[..]), None);
        // Lo que da otro nombre a las cosas del documento no se sigue.
        let con_trampa = "<!DOCTYPE plist [<!ENTITY a \"b\">]><plist><dict><key>Tracks</key><dict><key>1</key>\
             <dict><key>Track ID</key><integer>1</integer><key>Name</key><string>x&a;y</string></dict></dict></dict></plist>";
        let hay = leer_de_apple(con_trampa.as_bytes()).expect("se lee");
        assert_eq!(hay.canciones[0].titulo, "xy");
        let honda = format!("<plist><dict><key>x</key>{}", "<array>".repeat(500));
        assert_eq!(leer_de_apple(honda.as_bytes()), None);
    }

    #[test]
    fn una_biblioteca_sin_canciones_no_es_un_fallo() {
        assert_eq!(leer("</dict>").map(|h| h.canciones.len()), Some(0));
        let vacia = "<plist><dict><key>Tracks</key><dict/></dict></plist>";
        assert_eq!(
            leer_de_apple(vacia.as_bytes()).map(|h| h.canciones.len()),
            Some(0)
        );
    }
}
