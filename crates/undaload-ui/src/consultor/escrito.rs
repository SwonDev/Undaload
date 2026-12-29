//! Las condiciones que se escriben en el propio buscador, detrás de lo que se busca: «dune .epub», «ubuntu
//! más de 50 personas», «concierto menos de 10 minutos de este mes». Lo demás es lo que se busca. Quien viene de un
//! catálogo escribe también «title:Frankenstein author:Shelley» o «Prej*»: se busca lo que dicen. Y quien escribe
//! «The Time Machine audiolibro» busca «The Time Machine», y quiere que se lo lean.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use super::Filtros;
use crate::formato::llano;

/// Hasta cuántos bytes, cuánta gente, cuántos segundos: una cifra y lo que mide.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Medida {
    Bytes(u64),
    Gente(u64),
    Segundos(u64),
}

/// De qué clase se quiere, dicho con una palabra.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Escrita {
    Audiolibro,
    Partitura,
    /// Las notas para que las toque el ordenador.
    Midi,
    Libro,
    Disco,
}

impl Escrita {
    fn de(palabra: &str) -> Option<Self> {
        Some(match palabra {
            "audiolibro" | "audiolibros" | "audiobook" | "audiobooks" => Self::Audiolibro,
            "partitura" | "partituras" | "score" => Self::Partitura,
            "midi" => Self::Midi,
            "libro" | "libros" | "ebook" | "novela" | "novel" => Self::Libro,
            "disco" | "discos" | "grabacion" | "recording" => Self::Disco,
            _ => return None,
        })
    }
}

/// Quita la palabra que dice la clase, si va al final o es un «audiolibro de…», y dice cuál es. «Libro de buen amor»
/// también dice que es un libro, pero se llama así.
fn clase_escrita(palabras: &mut Vec<&str>) -> Option<Escrita> {
    const SE_HACE: [&str; 20] = [
        "clonar",
        "recuperar",
        "formatear",
        "leer",
        "escanear",
        "escribir",
        "editar",
        "hacer",
        "crear",
        "aprender",
        "imprimir",
        "comprobar",
        "grabar",
        "limpiar",
        "maquetar",
        "convertir",
        "quemar",
        "analizar",
        "particionar",
        "reparar",
    ];
    /// Detrás de una de estas es parte del nombre: «El último libro», «Panic! at the Disco», «música disco».
    const DE_UN_NOMBRE: [&str; 48] = [
        "el", "la", "los", "las", "un", "una", "mi", "mis", "tu", "tus", "su", "sus", "este",
        "ese", "otro", "cada", "primer", "ultimo", "gran", "nuevo", "buen", "de", "del", "al", "y",
        "a", "o", "sin", "con", "por", "the", "of", "and", "musica", "italo", "nu", "euro",
        "space", "film", "visual", "graphic", "light", "voice", "field", "sound", "call", "high",
        "credit",
    ];
    /// En chino va pegado al nombre: «唐诗三百首有声书».
    const DE_AUDIO_EN_CHINO: [&str; 4] = ["有声书", "有聲書", "有声读物", "有聲讀物"];
    if let Some(ultima) = palabras.last_mut()
        && let Some(nombre) = DE_AUDIO_EN_CHINO
            .iter()
            .find_map(|c| ultima.strip_suffix(c))
            .map(|n| n.trim_end_matches('的'))
            .filter(|n| !n.is_empty())
    {
        *ultima = nombre;
        return Some(Escrita::Audiolibro);
    }
    juntar_las_de_dos(palabras);
    let llanas: Vec<String> = palabras.iter().map(|p| llano(p)).collect();
    if let [primera, segunda, _, ..] = llanas.as_slice()
        && matches!(segunda.as_str(), "de" | "del")
        && let Some(clase) = Escrita::de(primera)
    {
        if matches!(clase, Escrita::Audiolibro | Escrita::Partitura) {
            palabras.drain(..2);
        }
        return Some(clase);
    }
    // «Nutcracker full score op 71»: de una obra que se conoce, esa palabra no es parte del nombre vaya donde vaya.
    let en_medio = llanas.iter().skip(1).position(|p| {
        Escrita::de(p) == Some(Escrita::Partitura) || p == "recording" || p == "grabacion"
    });
    if let Some(i) = en_medio
        && undaload_sources::clasica::leer(&llanas.join(" ")).is_some()
    {
        let clase = Escrita::de(&llanas[i + 1]);
        palabras.remove(i + 1);
        quitar_enteras(palabras);
        return clase;
    }
    let (ultima, resto) = llanas.split_last()?;
    let clase = Escrita::de(ultima)?;
    // «The Time Machine en audiolibro», «The Jungle Book on audiobook».
    let resto = match resto {
        [antes @ .., en] if matches!(en.as_str(), "en" | "on") => antes,
        _ => resto,
    };
    let anterior = resto.last()?;
    // «Clonar disco», «leer partituras»: es algo que se quiere hacer.
    let se_hace = |p: &String| SE_HACE.contains(&p.as_str());
    if DE_UN_NOMBRE.contains(&anterior.as_str())
        || de_una_decada(anterior)
        || resto.len() == 1 && anterior.chars().all(|c| c.is_ascii_digit()) && anterior.len() < 4
        || resto.first().is_some_and(se_hace)
    {
        return None;
    }
    // Quien pone nombre a un MIDI lo dice en él: sin esa palabra las fuentes no lo encontrarían.
    if clase == Escrita::Midi {
        return Some(clase);
    }
    palabras.truncate(resto.len());
    quitar_enteras(palabras);
    Some(clase)
}

/// «Complete recording», «full score»: sin lo demás no dicen nada.
fn quitar_enteras(palabras: &mut Vec<&str>) {
    const ENTERA: [&str; 5] = ["full", "complete", "completa", "completo", "pdf"];
    let mut primera = true;
    palabras.retain(|p| std::mem::take(&mut primera) || !ENTERA.contains(&llano(p).as_str()));
}

/// «Sheet music», «partitura pdf» y «midi file» dicen lo mismo que una sola palabra.
fn juntar_las_de_dos(palabras: &mut Vec<&str>) {
    let [antes @ .., una, otra] = palabras.as_slice() else {
        return;
    };
    let junta = match (llano(una).as_str(), llano(otra).as_str()) {
        ("sheet", "music") => "partitura",
        ("partitura" | "partituras" | "score", "pdf") => "partitura",
        ("midi", "file") => "midi",
        _ => return,
    };
    let quedan = antes.len();
    palabras.truncate(quedan);
    palabras.push(junta);
}

/// «80s disco».
fn de_una_decada(palabra: &str) -> bool {
    palabra
        .strip_suffix('s')
        .is_some_and(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()))
}

/// De qué lado se queda.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Lado {
    ComoMucho,
    ComoPoco,
}

/// Lo que se busca, y las condiciones que se han escrito con ello. Si quitándolas no queda nada que buscar,
/// eran el título: se busca tal cual.
pub fn separar(texto: &str, ahora: SystemTime) -> (String, Filtros) {
    let (texto, mut filtros) = sin_campos(texto);
    let palabras: Vec<&str> = texto.split_whitespace().collect();
    let llanas: Vec<String> = palabras.iter().map(|p| llano(p)).collect();
    let mut quedan = Vec::new();
    let mut i = 0;
    while i < palabras.len() {
        // Van detrás: lo primero que se escribe es lo que se busca.
        let usadas = if quedan.is_empty() {
            0
        } else {
            condicion(&llanas[i..], ahora, &mut filtros)
        };
        if usadas == 0 {
            quedan.push(palabras[i]);
        }
        i += usadas.max(1);
    }
    filtros.clase = clase_escrita(&mut quedan);
    (quedan.join(" "), filtros)
}

/// Lo que dice el campo de un catálogo.
#[derive(Clone, Copy)]
enum Campo {
    /// Cómo se llama, quién lo firma o de cuándo es: se busca con lo demás.
    Palabras,
    Idioma,
    /// De qué trata: ninguna fuente contesta a eso, y como palabra estorba.
    Tema,
}

/// «author:Shelley»: qué campo es y lo que dice. Va pegado a los dos puntos: «Film: a history» es un título.
fn campo(palabra: &str) -> Option<(Campo, &str)> {
    let (nombre, valor) = palabra.split_once(':')?;
    let campo = match llano(nombre).as_str() {
        "title" | "titulo" | "film" | "movie" | "pelicula" | "book" | "libro" | "author"
        | "autor" | "autora" | "creator" | "artist" | "artista" | "actor" | "actriz" | "cast"
        | "director" | "directora" | "year" | "año" | "ano" | "first_publish_year" => {
            Campo::Palabras
        }
        "language" | "lang" | "idioma" => Campo::Idioma,
        "subject" | "genre" | "genero" | "tema" => Campo::Tema,
        _ => return None,
    };
    let dice = valor.trim_start_matches('"');
    dice.starts_with(char::is_alphanumeric)
        .then_some((campo, valor))
}

/// Lo escrito sin los campos ni los comodines de los catálogos, y el idioma que se pida con ellos.
fn sin_campos(texto: &str) -> (String, Filtros) {
    let mut filtros = Filtros::default();
    let con_campos = texto.split_whitespace().any(|p| campo(p).is_some());
    let mut quedan: Vec<String> = Vec::new();
    // Lo que sigue a un tema es suyo hasta el campo siguiente: «subject:Science fiction».
    let mut en_el_tema = false;
    for palabra in texto.split_whitespace() {
        let dicho = campo(palabra);
        if dicho.is_none() && (en_el_tema || con_campos && palabra == "AND") {
            continue;
        }
        en_el_tema = matches!(dicho, Some((Campo::Tema, _)));
        let suya = match dicho {
            None => palabra.to_owned(),
            Some((Campo::Tema, _)) => continue,
            Some((Campo::Idioma, codigo)) => {
                filtros.idioma = match codigo.to_lowercase().as_str() {
                    "es" | "spa" => Some("es".to_owned()),
                    "en" | "eng" => Some("en".to_owned()),
                    _ => None,
                };
                continue;
            }
            // «the-great-train-robbery»: así van en las direcciones.
            Some((Campo::Palabras, valor)) => valor.replace('-', " "),
        };
        let suya = if con_campos {
            suya.replace('"', "")
        } else {
            suya
        };
        // «Prej*» y «symfoni~».
        let entera = suya.trim_end_matches(['*', '~']);
        let comodin = entera.chars().count() > 2 && entera.chars().all(char::is_alphanumeric);
        quedan.push(if comodin { entera.to_owned() } else { suya });
    }
    if quedan.is_empty() {
        return (texto.to_owned(), Filtros::default());
    }
    (quedan.join(" "), filtros)
}

/// Apunta la condición con la que empieza `resto` y dice cuántas palabras ocupa, o cero si no lo es.
fn condicion(resto: &[String], ahora: SystemTime, filtros: &mut Filtros) -> usize {
    if let Some(ext) = extension(&resto[0]) {
        filtros.extension = Some(ext.to_owned());
        return 1;
    }
    if let Some((dias, usadas)) = hace_poco(resto) {
        filtros.desde = (ahora - Duration::from_secs(dias * 24 * 60 * 60))
            .duration_since(UNIX_EPOCH)
            .ok()
            .and_then(|d| i64::try_from(d.as_secs()).ok());
        return usadas;
    }
    let Some((lado, previas)) = lado(resto) else {
        return 0;
    };
    let Some((medida, suyas)) = medida(&resto[previas..]) else {
        return 0;
    };
    match (medida, lado) {
        (Medida::Bytes(n), Lado::ComoMucho) => filtros.max_bytes = Some(n),
        (Medida::Gente(n), Lado::ComoPoco) => filtros.min_gente = Some(n),
        (Medida::Segundos(n), Lado::ComoMucho) => filtros.max_segundos = Some(n),
        (Medida::Segundos(n), Lado::ComoPoco) => filtros.min_segundos = Some(n),
        // Nadie busca algo que comparta poca gente, ni que ocupe más.
        (Medida::Bytes(_), Lado::ComoPoco) | (Medida::Gente(_), Lado::ComoMucho) => return 0,
    }
    previas + suyas
}

/// En lo que puede acabar un archivo de los que se buscan.
const CONOCIDAS: &[&str] = &[
    "epub",
    "pdf",
    "mobi",
    "azw3",
    "cbz",
    "cbr",
    "djvu",
    "zim",
    "mkv",
    "mp4",
    "avi",
    "webm",
    "mp3",
    "flac",
    "m4a",
    "ogg",
    "opus",
    "wav",
    "m4b",
    "srt",
    "zip",
    "rar",
    "7z",
    "iso",
    "dmg",
    "pkg",
    "exe",
    "msi",
    "apk",
    "gguf",
    "safetensors",
    "stl",
    "psd",
    "ttf",
    "otf",
];

pub(super) fn es_extension(e: &str) -> bool {
    CONOCIDAS.contains(&e)
}

/// «.epub»: un punto y lo que lleva al final un archivo. «.hack» o «.com» son títulos.
fn extension(palabra: &str) -> Option<&str> {
    palabra.strip_prefix('.').filter(|e| es_extension(e))
}

fn hace_poco(resto: &[String]) -> Option<(u64, usize)> {
    let salta = usize::from(resto[0] == "de");
    match resto.get(salta..salta + 2)? {
        [a, b] if a == "esta" && b == "semana" => Some((7, salta + 2)),
        [a, b] if a == "este" && b == "mes" => Some((31, salta + 2)),
        [a, b] if a == "este" && b == "ano" => Some((366, salta + 2)),
        _ => None,
    }
}

fn lado(resto: &[String]) -> Option<(Lado, usize)> {
    let dos = |a: &str, b: &str| resto[0] == a && resto.get(1).is_some_and(|s| s == b);
    if dos("menos", "de") {
        return Some((Lado::ComoMucho, 2));
    }
    if dos("mas", "de") {
        return Some((Lado::ComoPoco, 2));
    }
    if dos("minimo", "de") {
        return Some((Lado::ComoPoco, 2));
    }
    match resto[0].as_str() {
        "hasta" | "maximo" => Some((Lado::ComoMucho, 1)),
        "minimo" => Some((Lado::ComoPoco, 1)),
        _ => None,
    }
}

/// «5 gb», «700mb», «50 personas», «10 minutos», «1,5 h».
fn medida(resto: &[String]) -> Option<(Medida, usize)> {
    let primera = resto.first()?.replace(',', ".");
    let corte = primera
        .find(|c: char| !c.is_ascii_digit() && c != '.')
        .unwrap_or(primera.len());
    let (cifra, pegada) = primera.split_at(corte);
    let cifra: f64 = cifra.parse().ok()?;
    let (unidad, usadas) = if pegada.is_empty() {
        (resto.get(1)?.as_str(), 2)
    } else {
        (pegada, 1)
    };
    let por = |cuanto: f64| (cifra * cuanto) as u64;
    let medida = match unidad {
        "gb" | "gib" => Medida::Bytes(por(1e9)),
        "mb" | "mib" | "megas" => Medida::Bytes(por(1e6)),
        "personas" | "semillas" | "fuentes" | "seeds" => Medida::Gente(por(1.0)),
        "s" | "segundos" => Medida::Segundos(por(1.0)),
        "min" | "minuto" | "minutos" => Medida::Segundos(por(60.0)),
        "h" | "hora" | "horas" => Medida::Segundos(por(3600.0)),
        _ => return None,
    };
    Some((medida, usadas))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn de(texto: &str) -> (String, Filtros) {
        separar(texto, UNIX_EPOCH + Duration::from_secs(100 * 24 * 60 * 60))
    }

    #[test]
    fn se_separa_lo_que_se_busca_de_sus_condiciones() {
        let (busca, f) = de("Ubuntu más de 50 personas hasta 5 GB .iso");
        assert_eq!(busca, "Ubuntu");
        assert_eq!(
            (f.min_gente, f.max_bytes, f.extension.as_deref()),
            (Some(50), Some(5_000_000_000), Some("iso"))
        );
        let (busca, f) = de("concierto de jazz menos de 10 minutos de este mes");
        assert_eq!(busca, "concierto de jazz");
        assert_eq!((f.max_segundos, f.desde), (Some(600), Some(69 * 86_400)));
        let (_, f) = de("documental mínimo 1,5h menos de 700mb");
        assert_eq!(
            (f.min_segundos, f.max_bytes),
            (Some(5400), Some(700_000_000))
        );
    }

    #[test]
    fn se_entienden_los_campos_y_los_comodines_de_los_catalogos() {
        for (escrito, busca) in [
            ("title:Les Miserables author:Hugo", "Les Miserables Hugo"),
            (
                "title:Frankenstein AND creator:Shelley",
                "Frankenstein Shelley",
            ),
            (
                "title:\"The War of the Worlds\" creator:Wells",
                "The War of the Worlds Wells",
            ),
            (
                "film:the-great-train-robbery year:1903",
                "the great train robbery 1903",
            ),
            ("actor:georges-melies", "georges melies"),
            (
                "The Wonderful Wizard of Oz subject:Fantasy fiction",
                "The Wonderful Wizard of Oz",
            ),
            ("Pride and Prej*", "Pride and Prej"),
        ] {
            assert_eq!(de(escrito), (busca.to_owned(), Filtros::default()));
        }
        let (busca, f) = de("language:spa title:Don Quijote .epub");
        assert_eq!(busca, "Don Quijote");
        assert_eq!(
            (f.idioma.as_deref(), f.extension.as_deref()),
            (Some("es"), Some("epub"))
        );
    }

    #[test]
    fn la_clase_escrita_se_entiende_y_no_se_busca() {
        for (escrito, busca, clase) in [
            (
                "The Time Machine audiolibro",
                "The Time Machine",
                Escrita::Audiolibro,
            ),
            (
                "The Jungle Book on audiobook",
                "The Jungle Book",
                Escrita::Audiolibro,
            ),
            ("唐诗三百首有声书", "唐诗三百首", Escrita::Audiolibro),
            ("红楼梦的有聲書", "红楼梦", Escrita::Audiolibro),
            (
                "The Time Machine en audiolibro",
                "The Time Machine",
                Escrita::Audiolibro,
            ),
            ("audiolibro de Drácula", "Drácula", Escrita::Audiolibro),
            (
                "Symphony No. 5 Beethoven partitura",
                "Symphony No. 5 Beethoven",
                Escrita::Partitura,
            ),
            ("Frankenstein libro", "Frankenstein", Escrita::Libro),
            ("Goyescas disco", "Goyescas", Escrita::Disco),
            ("für elise sheet music", "für elise", Escrita::Partitura),
            (
                "mozart requiem score pdf",
                "mozart requiem",
                Escrita::Partitura,
            ),
            ("nutcracker full score", "nutcracker", Escrita::Partitura),
            (
                "beethoven symphony 5 partitura pdf",
                "beethoven symphony 5",
                Escrita::Partitura,
            ),
            (
                "mozart requiem complete recording",
                "mozart requiem",
                Escrita::Disco,
            ),
            ("Bolero Ravel midi", "Bolero Ravel midi", Escrita::Midi),
            (
                "Dracula Bram Stoker novel",
                "Dracula Bram Stoker",
                Escrita::Libro,
            ),
            ("Libro de buen amor", "Libro de buen amor", Escrita::Libro),
        ] {
            let (que, filtros) = de(escrito);
            assert_eq!(
                (que.as_str(), filtros.clase),
                (busca, Some(clase)),
                "{escrito}"
            );
        }
        for (escrito, busca) in [
            ("nutcracker full score op 71", "nutcracker op 71"),
            ("k 525 score strings pdf", "k 525 strings"),
        ] {
            let (que, filtros) = de(escrito);
            assert_eq!(
                (que.as_str(), filtros.clase),
                (busca, Some(Escrita::Partitura))
            );
        }
        let (busca, f) = de("Drácula audiolibro .m4b");
        assert_eq!(
            (busca.as_str(), f.clase),
            ("Drácula", Some(Escrita::Audiolibro))
        );
        assert_eq!(f.extension.as_deref(), Some("m4b"));
    }

    #[test]
    fn un_titulo_no_pierde_palabras() {
        for titulo in [
            "El último libro",
            "El libro de la selva",
            "Panic! at the Disco",
            "música disco",
            "80s disco",
            "100 libros",
            "The Last Days of Disco",
            "clonar disco",
            "The Score",
            "visual novel",
            "The Complete Beatles Recording Sessions",
            "film score",
            "aprender a leer partituras",
            "Audiolibro",
            "disco duro",
            "Film: a history",
            "Batman: Year One",
            "Movie:",
            "Romeo AND Juliet",
            "M*A*S*H",
            "Re:Zero",
            "C*",
            "Más de 50 personas",
            ".hack sign",
            "Dune parte dos",
            "menos de cero",
            "No menos de 21",
            "Este mes",
            "El gran año",
            "Hasta que la muerte nos separe",
            "2 horas en Roma",
            "Más de mil cámaras velan por tu seguridad",
            "node.js en acción",
        ] {
            assert_eq!(de(titulo), (titulo.to_owned(), Filtros::default()));
        }
    }
}
