//! Lo que lleva un nombre de archivo además del nombre de la obra: el sitio del que salió, la carpeta en la que
//! venía, qué trozo es de un comprimido partido y qué pista de un disco.
//!
//! Un trozo suelto no sirve para nada y una pista no es el disco: sin saberlo, cada uno parece una obra entera.

use crate::publicacion::nombre_llano;

/// Un trozo de un archivo partido.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Trozo {
    /// El nombre que comparten todos, plegado.
    pub de: String,
    /// Ese nombre, como se escribe.
    pub nombre: String,
    /// Cuál es, desde 1.
    pub numero: u32,
    /// Los une su instalador y no quien los descomprime: sin él no sirven, aunque estén todos.
    pub con_instalador: bool,
}

/// Qué trozo es: «Obra.part2.rar», «Obra.7z.003», «Obra.r07», «Obra.z01», «setup_obra_1.0-2.bin».
#[must_use]
pub fn trozo(titulo: &str) -> Option<Trozo> {
    let nombre = sin_sitio(titulo);
    let (antes, fin) = nombre.rsplit_once('.')?;
    let fin = fin.to_ascii_lowercase();
    let cifras = |t: &str| {
        (!t.is_empty() && t.len() <= 4 && t.bytes().all(|b| b.is_ascii_digit()))
            .then(|| t.parse::<u32>().ok())
            .flatten()
    };
    let hecho = |de: &str, numero: u32| {
        let llano = nombre_llano(de).join(" ");
        (!llano.is_empty()).then(|| Trozo {
            de: llano,
            nombre: de.to_owned(),
            numero,
            con_instalador: false,
        })
    };
    // Los instaladores de Windows que no caben en uno: el programa y, al lado, sus datos numerados.
    if fin == "bin" {
        let (base, n) = antes.rsplit_once('-')?;
        return hecho(base, cifras(n)?)
            .filter(|_| es_de_instalador(base))
            .map(|t| Trozo {
                con_instalador: true,
                ..t
            });
    }
    if fin == "rar" {
        let (base, parte) = antes.rsplit_once('.')?;
        let parte = parte.to_ascii_lowercase();
        return hecho(base, cifras(parte.strip_prefix("part")?)?);
    }
    // «Obra.7z.003». Un «.2010» detrás de un punto es un año.
    if fin.len() == 3
        && let Some(n) = cifras(&fin)
    {
        return hecho(antes, n);
    }
    // «Obra.rar» es el primero y «Obra.r00» el segundo; en «.z01», el último es el «.zip».
    let viejo = fin.len() == 3 && fin.starts_with(['r', 'z']);
    let n = viejo.then(|| cifras(&fin[1..])).flatten()?;
    hecho(antes, n + 2)
}

fn es_de_instalador(nombre: &str) -> bool {
    nombre
        .get(..6)
        .is_some_and(|p| p.eq_ignore_ascii_case("setup_"))
}

/// De un instalador, el nombre que comparte con sus trozos: el [`Trozo::de`] de todos ellos.
#[must_use]
pub fn instalador(titulo: &str) -> Option<String> {
    let (nombre, fin) = sin_sitio(titulo).rsplit_once('.')?;
    (fin.eq_ignore_ascii_case("exe") && es_de_instalador(nombre))
        .then(|| nombre_llano(nombre).join(" "))
}

/// ¿Es un archivo de las tripas de un programa, que solo no se abre? «libxess.dll», «Paquete - bin/x64/SDL2.dll».
/// También lo que se publica con la carpeta en la que iba dentro de su paquete, si no es algo que se vea, se oiga o se
/// lea.
#[must_use]
pub fn es_de_dentro(titulo: &str) -> bool {
    const TRIPAS: &[&str] = &[
        "dll", "so", "dylib", "ocx", "sys", "pdb", "pak", "ini", "cfg", "manifest", "sig", "lib",
        "ress", "assets",
    ];
    const DE_PROGRAMA: &[&str] = &[
        "exe", "msi", "bin", "dat", "zip", "rar", "7z", "cab", "bat", "reg",
    ];
    let limpio = sin_sitio(titulo);
    let Some((nombre, fin)) = limpio.rsplit_once('.') else {
        return false;
    };
    let fin = fin.trim_end().to_ascii_lowercase();
    if nombre.is_empty() {
        return false;
    }
    let anunciado = limpio.len() < titulo.trim().len();
    // «Juego / Game.zip» son dos nombres, no una carpeta.
    let en_carpeta = nombre
        .rsplit_once('/')
        .is_some_and(|(carpeta, _)| !carpeta.ends_with(' '));
    TRIPAS.contains(&fin.as_str()) || anunciado && en_carpeta && DE_PROGRAMA.contains(&fin.as_str())
}

/// ¿Están todos? `trozos` son su número y lo que ocupan. Ninguno dice cuántos son, pero al partir un archivo salen
/// todos iguales menos el último, que es más pequeño: si el último que hay mide lo mismo, falta alguno.
#[must_use]
pub fn estan_todos(trozos: &[(u32, Option<u64>)]) -> bool {
    let mut suyos: Vec<(u32, u64)> = Vec::new();
    for (n, bytes) in trozos {
        let Some(bytes) = bytes else { return false };
        if !suyos.iter().any(|(m, _)| m == n) {
            suyos.push((*n, *bytes));
        }
    }
    suyos.sort_unstable();
    let [(primero, entero), .., (_, ultimo)] = suyos[..] else {
        return false;
    };
    let seguidos = suyos.windows(2).all(|w| w[0].0 + 1 == w[1].0);
    let iguales = suyos[..suyos.len() - 1].iter().all(|(_, b)| *b == entero);
    primero == 1 && seguidos && iguales && ultimo < entero
}

/// ¿Es la dirección de un sitio? «emule-qt.org», «www.sitio.com».
fn es_sitio(palabra: &str) -> bool {
    const DOMINIOS: &[&str] = &[
        "com", "org", "net", "info", "biz", "tv", "cc", "me", "to", "io", "es", "eu", "co", "ru",
        "se", "nl", "it", "fr", "de", "pl", "nu", "xyz", "site", "link", "club", "ws",
    ];
    let palabra = palabra.to_lowercase();
    palabra.rsplit_once('.').is_some_and(|(nombre, fin)| {
        DOMINIOS.contains(&fin)
            && nombre.chars().filter(|c| c.is_alphabetic()).count() > 2
            && nombre
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '.'))
    })
}

/// El título sin el sitio que lo encabeza: «[usenet emule-qt.org] Obra», «www.sitio.com - Obra».
#[must_use]
pub fn sin_sitio(titulo: &str) -> &str {
    let mut queda = titulo.trim();
    loop {
        let entre = |a: char, b: char| {
            let (dentro, resto) = queda.strip_prefix(a)?.split_once(b)?;
            dentro.split_whitespace().any(es_sitio).then_some(resto)
        };
        let suelto = || {
            let (primera, resto) = queda.split_once(char::is_whitespace)?;
            let llana = primera.to_lowercase();
            // «Amor.es» puede ser un nombre: sin «www» hacen falta un dominio claro y una raya detrás.
            let claro = [".com", ".org", ".net"].iter().any(|d| llana.ends_with(d));
            let anuncia = llana.starts_with("www.")
                || claro && resto.trim_start().starts_with(['-', '|', ':']);
            (es_sitio(primera) && anuncia).then_some(resto)
        };
        let Some(resto) = entre('[', ']').or_else(|| entre('(', ')')).or_else(suelto) else {
            return queda;
        };
        let resto =
            resto.trim_start_matches(|c: char| c.is_whitespace() || matches!(c, '-' | '|' | ':'));
        if resto.is_empty() {
            return queda;
        }
        queda = resto;
    }
}

/// Un archivo que se publica con el nombre del paquete en el que venía.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DePaquete<'a> {
    /// Lo que encabeza a todos los suyos.
    pub paquete: &'a str,
    /// La carpeta de dentro, si la hay.
    pub carpeta: Option<&'a str>,
    /// El archivo.
    pub archivo: &'a str,
}

/// Separa «Paquete - Carpeta/01 - Pista.mp3». Los que lo publican así ponen delante de dónde lo han sacado; sin
/// esa señal ni una barra, una raya separa cualquier cosa.
#[must_use]
pub fn de_paquete(titulo: &str) -> Option<DePaquete<'_>> {
    let limpio = sin_sitio(titulo);
    let anunciado = limpio.len() < titulo.trim().len();
    let archivo_de = |t: &str| extension(t).is_some();
    if let Some((antes, archivo)) = limpio.rsplit_once('/')
        && archivo_de(archivo)
        // «葬送のフリーレン / Sousou no Frieren.mkv» son dos nombres, no una carpeta.
        && !antes.ends_with(' ')
    {
        // «Paquete - Disco/pista»: la carpeta es lo último de lo de delante.
        let (paquete, carpeta) = match antes.rsplit_once('/') {
            Some((p, c)) => (p, c),
            None if anunciado => antes.split_once(" - ").unwrap_or((antes, antes)),
            None => (antes, antes),
        };
        return Some(DePaquete {
            paquete: paquete.trim(),
            carpeta: Some(carpeta.trim()),
            archivo: archivo.trim(),
        });
    }
    let (paquete, archivo) = limpio.split_once(" - ").filter(|_| anunciado)?;
    archivo_de(archivo).then_some(DePaquete {
        paquete: paquete.trim(),
        carpeta: None,
        archivo: archivo.trim(),
    })
}

/// La extensión de un archivo, si es una conocida: el «No» de «Dr.No» no lo es.
#[must_use]
pub fn extension(titulo: &str) -> Option<String> {
    const CONOCIDAS: &[&str] = &[
        "mkv", "mp4", "avi", "webm", "m4v", "wmv", "mov", "ogv", "mpg", "mpeg", "ts", "vob", "flv",
        "3gp", "y4m", "divx", "mp3", "flac", "m4a", "m4b", "ogg", "opus", "wav", "aac", "alac",
        "wma", "ape", "mid", "epub", "mobi", "azw3", "azw", "fb2", "djvu", "zim", "pdf", "cbr",
        "cbz", "doc", "docx", "odt", "rtf", "txt", "nfo", "srt", "sub", "ass", "vtt", "jpg",
        "jpeg", "png", "gif", "webp", "bmp", "url", "htm", "html", "zip", "rar", "7z", "tar", "gz",
        "iso", "dmg", "exe", "pkg", "apk", "torrent",
    ];
    let (nombre, fin) = titulo.trim().rsplit_once('.')?;
    let fin = fin.to_ascii_lowercase();
    (!nombre.is_empty() && CONOCIDAS.contains(&fin.as_str())).then_some(fin)
}

/// Un nombre de archivo sin su extensión.
#[must_use]
pub fn sin_extension(archivo: &str) -> &str {
    match extension(archivo) {
        Some(e) => archivo.trim()[..archivo.trim().len() - e.len() - 1].trim_end(),
        None => archivo.trim(),
    }
}

/// El número de una pista y su nombre: 7 y «I Move On» en «07 - I Move On.mp3».
#[must_use]
pub fn pista(archivo: &str) -> (Option<u32>, String) {
    let nombre = sin_extension(archivo).replace('_', " ");
    let nombre = nombre.trim();
    let cifras = nombre.bytes().take_while(u8::is_ascii_digit).count();
    let resto = nombre[cifras..]
        .trim_start_matches(|c: char| c.is_whitespace() || matches!(c, '-' | '.' | ')' | '_'));
    // «99 Luftballons» no es la pista 99: tras el número va una raya, un punto o un cero delante.
    let numera = (1..=3).contains(&cifras)
        && !resto.is_empty()
        && (nombre.starts_with('0') || nombre[cifras..].trim_start().starts_with(['-', '.', ')']));
    if numera {
        (nombre[..cifras].parse().ok(), resto.to_owned())
    } else {
        (None, nombre.to_owned())
    }
}

/// Lo que dice cómo es una copia y no cómo se llama la obra: el códec, las líneas, el sonido, el formato.
#[must_use]
pub fn es_tecnica(palabra: &str) -> bool {
    const TECNICAS: &[&str] = &[
        "x264",
        "x265",
        "h264",
        "h265",
        "hevc",
        "avc",
        "av1",
        "vp8",
        "vp9",
        "xvid",
        "divx",
        "divxplus",
        "divxplushd",
        "hi10p",
        "hi422p",
        "hi444pp",
        "hi444",
        "aac",
        "ac3",
        "eac3",
        "dts",
        "dtsma",
        "dtshd",
        "truehd",
        "atmos",
        "flac",
        "alac",
        "mp3",
        "opus",
        "vorbis",
        "stereo",
        "surround",
        "estereo",
        "web",
        "webrip",
        "webdl",
        "bluray",
        "blu",
        "ray",
        "brrip",
        "bdrip",
        "bdremux",
        "bdmv",
        "remux",
        "dvd",
        "dvd5",
        "dvd9",
        "dvdrip",
        "hdrip",
        "dmrip",
        "hdtv",
        "hdlight",
        "microhd",
        "fhd",
        "fullhd",
        "uhd",
        "hdr",
        "hdr10",
        "sdr",
        "webm",
        "mkv",
        "mp4",
        "m4v",
        "avi",
        "ogv",
        "mov",
        "wmv",
        "mpg",
        "mpeg",
        "3gp",
        "y4m",
        "y4m",
        "dcp",
        "codec",
        "multisub",
        "multisubs",
    ];
    /// Lo que miden las imágenes de vídeo, a lo ancho y a lo alto. Ninguna es el nombre de nada.
    const MEDIDAS: &[&str] = &[
        "240", "320", "360", "480", "540", "576", "640", "720", "854", "1024", "1080", "1280",
        "1440", "2048", "2160", "2560", "3840", "4096",
    ];
    const UNIDADES: &[&str] = &[
        "p", "i", "k", "kb", "kbit", "kbits", "kbps", "mbps", "bit", "bits", "fps", "hz", "khz",
        "ch",
    ];
    let cifras = palabra.bytes().take_while(u8::is_ascii_digit).count();
    let con_unidad = cifras > 0 && UNIDADES.contains(&&palabra[cifras..]);
    let por = palabra.split_once('x').is_some_and(|(a, b)| {
        [a, b]
            .iter()
            .all(|n| (3..=4).contains(&n.len()) && n.bytes().all(|b| b.is_ascii_digit()))
    });
    // «1080p24», «720p60».
    let con_cuadros = palabra.split_once('p').is_some_and(|(a, b)| {
        MEDIDAS.contains(&a) && (2..=3).contains(&b.len()) && b.bytes().all(|b| b.is_ascii_digit())
    });
    con_cuadros || TECNICAS.contains(&palabra) || MEDIDAS.contains(&palabra) || con_unidad || por
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn un_trozo_se_reconoce_y_un_año_no_lo_es() {
        let de = |t: &str| trozo(t).map(|t| (t.de, t.numero));
        assert_eq!(
            de("[usenet emule-qt.org] La obra.2010.part2.rar"),
            Some(("la obra 2010".to_owned(), 2))
        );
        assert_eq!(de("La obra.7z.003"), Some(("la obra 7z".to_owned(), 3)));
        assert_eq!(de("La obra.r00"), Some(("la obra".to_owned(), 2)));
        for entero in [
            "La obra.rar",
            "La.obra.2010",
            "La obra part 2",
            "La obra.mkv",
        ] {
            assert_eq!(de(entero), None, "{entero}");
        }
    }

    #[test]
    fn los_datos_de_un_instalador_son_trozos_suyos() {
        let t = trozo("setup_mar_abierto_2.3_(64bit)_(83622)-15.bin").expect("es un trozo");
        assert_eq!((t.numero, t.con_instalador), (15, true));
        assert_eq!(
            instalador("setup_mar_abierto_2.3_(64bit)_(83622).exe"),
            Some(t.de)
        );
        for no in [
            "mar_abierto-2.bin",
            "setup_mar.bin",
            "Mar abierto (Track 1).bin",
        ] {
            assert_eq!(trozo(no), None, "{no}");
        }
        assert_eq!(instalador("mar_abierto.exe"), None);
    }

    #[test]
    fn las_tripas_de_un_programa_no_son_el_programa() {
        for si in [
            "libxess.dll",
            "[torrent sitio.org] Mar abierto (2023) - Mar abierto/bin/x64/SDL2.dll",
            "[torrent sitio.org] Mar abierto (2023) - Mar abierto/lanzador-5.5.0.msi",
            "[torrent sitio.org] Mar abierto (2023) - Extras/Musica/banda_sonora.zip",
        ] {
            assert!(es_de_dentro(si), "{si}");
        }
        for no in [
            "[torrent sitio.org] Mar abierto (2023)",
            "[torrent sitio.org] Mar abierto.zip",
            "Mar abierto 1.2.exe",
            "Mar abierto / Open Sea.zip",
            "[kad sitio.org] Corto (2010) - La música/07 - Me voy.mp3",
            "Mar abierto",
        ] {
            assert!(!es_de_dentro(no), "{no}");
        }
    }

    #[test]
    fn un_juego_esta_completo_si_el_ultimo_es_mas_pequeño() {
        let g = |n, b| (n, Some(b));
        assert!(estan_todos(&[g(2, 100), g(1, 100), g(3, 40)]));
        // El mismo trozo de dos sitios cuenta una vez.
        assert!(estan_todos(&[g(1, 100), g(1, 100), g(2, 9)]));
        for (faltan, por_que) in [
            (vec![g(2, 2)], "uno solo"),
            (vec![g(1, 100), g(2, 100)], "el último mide como los demás"),
            (vec![g(1, 100), g(3, 40)], "falta el segundo"),
            (vec![g(2, 100), g(3, 40)], "falta el primero"),
            (vec![(1, None), g(2, 40)], "no se sabe lo que ocupa"),
        ] {
            assert!(!estan_todos(&faltan), "{por_que}");
        }
    }

    #[test]
    fn el_sitio_no_es_parte_del_nombre() {
        for (con, sin) in [
            ("[usenet emule-qt.org] La obra", "La obra"),
            ("www.sitio.com - La obra", "La obra"),
            ("[ OtroSitio.com ] La obra", "La obra"),
            ("[Grupo] La obra", "[Grupo] La obra"),
            ("La.obra.de.todos 1080p", "La.obra.de.todos 1080p"),
            ("[sitio.org]", "[sitio.org]"),
        ] {
            assert_eq!(sin_sitio(con), sin, "{con}");
        }
    }

    #[test]
    fn de_un_paquete_se_separan_el_disco_y_la_pista() {
        let p =
            de_paquete("[kad sitio.org] Corto (2010) 1080p - Corto - La música/07 - Me voy.mp3")
                .expect("viene en un paquete");
        assert_eq!(p.paquete, "Corto (2010) 1080p");
        assert_eq!(p.carpeta, Some("Corto - La música"));
        assert_eq!(pista(p.archivo), (Some(7), "Me voy".to_owned()));
        let p = de_paquete("[torrent sitio.org] muestrario - Una_Persona_-_Canon.mp3")
            .expect("viene en un paquete");
        assert_eq!((p.paquete, p.carpeta), ("muestrario", None));
        // Una raya a secas separa a quien lo firma.
        assert_eq!(de_paquete("Una Persona - Canon.mp3"), None);
        assert_eq!(pista("99 globos.mp3"), (None, "99 globos".to_owned()));
        assert_eq!(pista("01 Obertura.flac"), (Some(1), "Obertura".to_owned()));
    }

    #[test]
    fn lo_tecnico_no_es_un_nombre() {
        for si in [
            "hi444pp", "1080p", "2048", "512kb", "60fps", "1920x816", "surround",
        ] {
            assert!(es_tecnica(si), "{si}");
        }
        for no in ["1984", "2049", "sintel", "300", "k", "x"] {
            assert!(!es_tecnica(no), "{no}");
        }
    }
}
