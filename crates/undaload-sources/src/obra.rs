//! Qué obra es un resultado y en qué calidad, leído de su título. Lo que no se sabe no se dice, y lo
//! que no se puede saber seguro no se junta: cada resultado se lee por separado, así que lo que llega
//! tarde no parte ni une lo que ya se ve.

use std::sync::Arc;

use parse_torrent_title::ParsedTitle;

use crate::category::Category;
use crate::numerada;
use crate::piezas;
use crate::programa::{self, Programa, Sistema};

/// Lo que se puede prometer de una copia.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Calidad {
    /// Grabada en una sala de cine.
    Cine,
    /// De DVD o 480 líneas.
    Dvd,
    /// 720 líneas.
    Hd,
    /// 1080 líneas.
    FullHd,
    /// 4K.
    Uhd,
    /// Audio sin pérdidas.
    SinPerdidas,
    /// MP3 a 320 kbit/s.
    Mp3Alta,
    /// MP3.
    Mp3,
    /// Libro EPUB.
    Epub,
    /// Libro o documento PDF.
    Pdf,
}

impl Calidad {
    /// Cómo se dice.
    #[must_use]
    pub fn palabras(self) -> &'static str {
        match self {
            Self::Cine => t!("Mala: grabada en el cine"),
            Self::Dvd => t!("Normal · DVD"),
            Self::Hd => t!("Buena · 720p"),
            Self::FullHd => t!("Muy buena · 1080p"),
            Self::Uhd => t!("Excelente · 4K"),
            Self::SinPerdidas => t!("Sin pérdidas · FLAC"),
            Self::Mp3Alta => t!("Buena · MP3 320"),
            Self::Mp3 => "MP3",
            Self::Epub => "EPUB",
            Self::Pdf => "PDF",
        }
    }

    /// Para comparar dos copias de la misma obra: más es mejor.
    #[must_use]
    pub fn rango(self) -> u8 {
        match self {
            Self::Cine => 0,
            Self::Dvd | Self::Mp3 | Self::Pdf => 1,
            Self::Hd | Self::Mp3Alta | Self::Epub => 2,
            Self::FullHd | Self::SinPerdidas => 3,
            Self::Uhd => 4,
        }
    }
}

/// Lo que dice el título de un resultado.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Ficha {
    /// El nombre de la obra, sin etiquetas.
    pub titulo: String,
    /// De un juego o de un modelo, el nombre con lo que además lleva: qué versión es, qué trae, quién lo ha hecho, a
    /// cuánto está comprimido. Es el que se enseña; nada si no dice más que `titulo`.
    pub entero: Option<String>,
    /// Año de estreno.
    pub año: Option<i64>,
    /// «T1 · E5», «T2», «E12»: de qué parte de una serie es.
    pub capitulo: Option<String>,
    /// La calidad, si la dice.
    pub calidad: Option<Calidad>,
    /// Lleva más de un idioma.
    pub varios_idiomas: bool,
    /// Con qué se junta con sus otras copias; nada si no se sabe seguro.
    pub obra: Option<String>,
    /// Si puede ser un programa o un juego, cuál es, qué versión y para qué ordenador.
    pub programa: Option<Arc<Programa>>,
}

/// Palabras que dicen el formato o quién lo empaquetó, no el nombre.
const ETIQUETAS: [&str; 16] = [
    "epub",
    "pdf",
    "mobi",
    "azw3",
    "cbr",
    "cbz",
    "flac",
    "mp3",
    "m4a",
    "ogg",
    "320kbps",
    "kbps",
    "repack",
    "gguf",
    "safetensors",
    "torrent",
];

/// Extensiones que se quitan del final.
const EXTENSIONES: [&str; 19] = [
    "mkv",
    "mp4",
    "avi",
    "webm",
    "ogv",
    "mov",
    "epub",
    "pdf",
    "mobi",
    "azw3",
    "mp3",
    "flac",
    "iso",
    "dmg",
    "zip",
    "rar",
    "7z",
    "gguf",
    "safetensors",
];

/// Lee el título de un resultado de esa categoría.
#[must_use]
pub fn leer(original: &str, categoria: Category) -> Ficha {
    // «Canción» con la tilde aparte de su letra es la misma obra, y se agrupaba como otra.
    let junto: String = unicode_normalization::UnicodeNormalization::nfc(original).collect();
    let original = junto.as_str();
    let original = numerada::sin_ella(original);
    if let Some(de) = de_un_torrent(original) {
        // Es el enlace y no la obra: ni tiene su calidad ni es una copia más.
        let es_video = parse_torrent_title::parse(de).resolution().is_some();
        let lo_que_trae = if es_video {
            Category::Movies
        } else {
            categoria
        };
        return Ficha {
            titulo: format!("{} (.torrent)", leer(de, lo_que_trae).titulo),
            ..Ficha::default()
        };
    }
    if let Some(serie) = serie_de_fotos(original) {
        // El nombre de una foto suelta es el suyo; el de todas, el de la serie.
        return Ficha {
            obra: Some(format!("{DE_FOTOS}{}", serie.to_lowercase())),
            ..Ficha::default()
        };
    }
    if let Some(trozo) = piezas::trozo(original) {
        // Un trozo no es una copia más: se juntan por el archivo del que salen.
        return Ficha {
            titulo: legible(&trozo.nombre),
            obra: Some(format!("{DE_TROZOS}{}", trozo.de)),
            ..Ficha::default()
        };
    }
    let original = piezas::sin_sitio(original);
    let leido = parse_torrent_title::parse(original);
    // «1920» suelto suele ser el ancho de la imagen: solo es el año si va entre paréntesis. «2048» lo es siempre.
    let año = leido
        .year()
        .and_then(|v| v.as_int())
        .filter(|&a| a != 2048 && !(a == 2020 && original.to_lowercase().contains("bt.2020")))
        .filter(|&a| a != 1920 || original.contains("(1920)") || original.contains("[1920]"))
        .map(|a| año_de_estreno(original, a));
    let palabras = llanas(original);
    let calidad = calidad_de(&leido, &palabras, categoria);
    let varios_idiomas = leido.languages().is_some_and(|l| l.len() > 1)
        || palabras.iter().any(|p| p == "multi" || p == "dual");
    let temporadas = leido.seasons().unwrap_or_default();
    let episodios = episodios(&leido, original, categoria);
    let de_serie = !temporadas.is_empty() || !episodios.is_empty();
    // Lo que su fuente no clasifica cuenta como vídeo solo si su título lo dice a las claras.
    let video = matches!(categoria, Category::Movies | Category::Tv | Category::Anime)
        || categoria == Category::Otros
            && (año.is_some() || de_serie)
            && (leido.resolution().is_some() || leido.source().is_some());
    if video {
        let mut titulo = con_sus_siglas(despegado(&legible(leido.title())), original);
        // «[4k, 60fps] (1922) Nombre»: si lo leído como nombre son las etiquetas del principio, no
        // se sabe cuál es.
        // Tampoco si es lo técnico, «Hi444PP», ni el primero de una lista: «sitio / 1907 / Nombre».
        let no_es_nombre = son_las_etiquetas(original, &titulo)
            || solo_tecnico(&titulo)
            || original.split(" / ").count() > 2;
        if no_es_nombre {
            titulo.clear();
        }
        let año = año.filter(|_| !no_es_nombre);
        let capitulo = de_serie.then(|| capitulo(temporadas, &episodios));
        let obra = llave(&titulo).and_then(|t| {
            if de_serie {
                Some(format!("s|{t}|{año:?}|{temporadas:?}|{episodios:?}"))
            } else if categoria == Category::Tv {
                None
            } else {
                año.map(|a| format!("v|{t}|{a}"))
            }
        });
        return Ficha {
            titulo,
            entero: None,
            año,
            capitulo,
            calidad,
            varios_idiomas,
            obra,
            programa: None,
        };
    }
    let programa = matches!(
        categoria,
        Category::Programas | Category::Games | Category::Android | Category::Otros
    )
    .then(|| programa::leer(original, categoria));
    // Un cómic o un libro dicen entre corchetes quién los publica y quién los digitalizó.
    let titulo = matches!(categoria, Category::Libros | Category::Otros)
        .then(|| crate::rotulo::leer(original))
        .flatten()
        .map_or_else(|| sin_etiquetas(original, categoria), |r| r.titulo);
    // «Lector 0.9 — Abre CBZ y CBR»: lo de detrás de la raya cuenta qué hace la aplicación, no cómo es la copia.
    let titulo = match original.split_once(" — ") {
        Some((nombre, que_hace)) if categoria == Category::Android => {
            format!("{} — {}", sin_etiquetas(nombre, categoria), que_hace.trim())
        }
        _ => titulo,
    };
    // «openttd-15.3-windows-win64.exe» es «openttd 15.3»: para qué es se dice aparte. Un juego que no dice para qué
    // ordenador es se queda como está, que su versión la pone quien lo empaqueta.
    let suyo = programa.as_ref().filter(|p| {
        let de_ordenador = p.sistemas.iter().any(|s| !matches!(s, Sistema::Maquina(_)))
            || categoria == Category::Games && p.sistemas.is_empty() && p.chip.is_some()
            || p.sistema_entero;
        categoria == Category::Programas
            || de_ordenador && categoria != Category::Android && p.version.is_some()
    });
    let titulo = suyo.and_then(|p| p.llamado(&p.nombre)).unwrap_or(titulo);
    let titulo = if matches!(categoria, Category::Music | Category::Libros) {
        despegado(&titulo)
    } else {
        titulo
    };
    // De un programa ya se dicen aparte la versión y el sistema.
    let entero = (matches!(categoria, Category::Games | Category::Modelos)
        && !suyo.is_some_and(|p| p.se_llama_asi(&titulo)))
    .then(|| con_todo_lo_suyo(original, categoria))
    .filter(|e| !e.is_empty() && *e != titulo);
    // Un parche o una ampliación se llaman como el juego y no lo son.
    let añadido = categoria == Category::Games
        && palabras.iter().any(|p| {
            matches!(
                p.as_str(),
                "patch" | "update" | "hotfix" | "dlc" | "crack" | "trainer" | "mod" | "fix"
            )
        });
    let obra = llave(&titulo).filter(|_| !añadido).and_then(|t| {
        let varias = t.split(' ').count() > 1;
        match categoria {
            // «Artista - Álbum»: sin la raya no se sabe qué es cada cosa.
            Category::Music => titulo.contains(" - ").then(|| format!("m|{t}")),
            // Una sola palabra puede ser el título de dos libros distintos.
            Category::Libros => varias.then(|| {
                // «Título by Autor» y «Título - Autor» son lo mismo.
                let sin_de: Vec<&str> = t.split(' ').filter(|p| *p != "by").collect();
                format!("l|{}", sin_de.join(" "))
            }),
            _ if let Some(llave) = suyo.and_then(Programa::llave) => Some(de_programa(&llave)),
            Category::Games => Some(format!("j|{t}")),
            // Un nombre a secas puede ser de cualquier sistema: hace falta versión o plataforma.
            Category::Programas => dice_cual(&t).then(|| format!("p|{t}")),
            Category::Modelos => Some(format!("mo|{t}")),
            // Dos texturas o dos aplicaciones que se llaman igual no son la misma obra.
            Category::Movies
            | Category::Tv
            | Category::Anime
            | Category::Adult
            | Category::Recursos
            | Category::Android
            | Category::Otros => None,
        }
    });
    Ficha {
        titulo,
        entero,
        año: None,
        capitulo: None,
        calidad,
        varios_idiomas,
        obra,
        programa: programa.map(Arc::new),
    }
}

/// Con qué se junta un programa con sus otras copias, a partir de su llave.
#[must_use]
pub fn de_programa(llave: &str) -> String {
    format!("p|{llave}")
}

/// La ficha con el nombre de lo que se busca, si lo leído como nombre es otra parte del título: «sitio / 1907 / Obra»,
/// «Estudio - Obra». `buscado` son sus palabras, plegadas.
#[must_use]
pub fn con_su_nombre(
    ficha: Ficha,
    original: &str,
    categoria: Category,
    buscado: &[String],
) -> Ficha {
    let lleva = |t: &str| {
        let llano = crate::publicacion::nombre_llano(t);
        !buscado.is_empty() && buscado.iter().all(|p| llano.contains(p))
    };
    // «cBig Buck Bunny»: una letra que se coló delante de lo que se busca. «iPhone» no se toca: es lo buscado entero.
    let mut letras = original.chars();
    let colada = letras.next().is_some_and(char::is_lowercase)
        && letras.next().is_some_and(char::is_uppercase);
    if colada && !lleva(&ficha.titulo) {
        let sin_ella = original.trim_start_matches(char::is_lowercase);
        let suya = leer(sin_ella, categoria);
        if lleva(&suya.titulo) {
            return suya;
        }
    }
    if lleva(&ficha.titulo) || !lleva(original) || piezas::trozo(original).is_some() {
        return ficha;
    }
    let suyo = piezas::sin_sitio(original)
        .split(" / ")
        .flat_map(|t| t.split(" | "))
        .flat_map(|t| t.split(" - "))
        .find(|t| lleva(t))
        .map(|t| leer(t.trim(), categoria))
        .filter(|f| lleva(&f.titulo));
    match suyo {
        Some(suyo) => Ficha {
            calidad: ficha.calidad.or(suyo.calidad),
            varios_idiomas: ficha.varios_idiomas || suyo.varios_idiomas,
            capitulo: ficha.capitulo.or(suyo.capitulo),
            programa: ficha.programa.or(suyo.programa),
            entero: ficha.entero.or(suyo.entero),
            ..suyo
        },
        None => ficha,
    }
}

/// ¿No dice más que cómo es la copia?
fn solo_tecnico(titulo: &str) -> bool {
    let palabras = crate::publicacion::nombre_llano(titulo);
    // «Mono» o «Web» también son títulos: una palabra corriente sola no basta.
    palabras.iter().all(|p| piezas::es_tecnica(p))
        && palabras
            .iter()
            .any(|p| p.bytes().any(|b| b.is_ascii_digit()))
}

/// Con lo que empieza la llave de los trozos de un archivo partido.
pub const DE_TROZOS: &str = "trozos|";

/// Con lo que empieza la llave de un `.torrent` suelto del que no ha venido el torrent.
pub const DE_TORRENT: &str = "torrent|";

/// Con lo que empieza la llave de una serie de fotos.
pub const DE_FOTOS: &str = "img|";

/// El nombre de la serie numerada de la que es una imagen: «Playa», de «Playa-09.jpg». Las que van sueltas
/// o solo se llaman por un número no son de ninguna.
#[must_use]
pub fn serie_de_fotos(titulo: &str) -> Option<String> {
    let (nombre, extension) = titulo.trim().rsplit_once('.')?;
    let extension = extension.to_ascii_lowercase();
    if !["jpg", "jpeg", "png", "gif", "webp", "bmp"].contains(&extension.as_str()) {
        return None;
    }
    // El último número es el que cuenta; lo que vaya antes y después es de todas.
    let fin = nombre.rfind(|c: char| c.is_ascii_digit())? + 1;
    let inicio = nombre[..fin]
        .rfind(|c: char| !c.is_ascii_digit())
        .map_or(0, |i| {
            i + nombre[i..].chars().next().map_or(1, char::len_utf8)
        });
    let es_hueco = |c: char| c.is_whitespace() || "-_.()[]#".contains(c);
    let trozos: Vec<&str> = [&nombre[..inicio], &nombre[fin..]]
        .into_iter()
        .map(|t| t.trim_matches(es_hueco))
        .filter(|t| !t.is_empty())
        .collect();
    let serie = trozos.join(" ").replace('_', " ");
    (fin - inicio < 6 && serie.chars().any(char::is_alphabetic)).then_some(serie)
}

fn son_las_etiquetas(original: &str, titulo: &str) -> bool {
    let original = original.trim_start();
    let Some(dentro) = original
        .strip_prefix('[')
        .and_then(|resto| resto.split_once(']'))
        .map(|(dentro, _)| dentro)
    else {
        return false;
    };
    llave(titulo).is_some_and(|t| llave(dentro).is_some_and(|d| d.contains(&t)))
}

/// ¿Dice un programa de qué versión o para qué sistema es?
fn dice_cual(llave: &str) -> bool {
    llave.chars().any(|c| c.is_ascii_digit())
        || llave.split(' ').any(|p| {
            matches!(
                p,
                "windows"
                    | "win"
                    | "mac"
                    | "macos"
                    | "osx"
                    | "linux"
                    | "android"
                    | "ios"
                    | "portable"
            )
        })
}

/// Lo que se escribe pegado al año de una reedición: ese no es el de la obra.
const DE_REEDICION: [&str; 9] = [
    "edition",
    "reedition",
    "restored",
    "restoration",
    "restaurada",
    "remastered",
    "remasterizada",
    "reedicion",
    "reestreno",
];

/// De «Metropolis (1927) [2001 Restored Version]», 1927: el otro es el de la copia.
fn año_de_estreno(original: &str, leido: i64) -> i64 {
    let palabras = llanas(original);
    let año = |p: &String| {
        p.parse::<i64>()
            .ok()
            .filter(|a| p.len() == 4 && (1888..=2100).contains(a))
    };
    let de_la_copia = palabras.iter().enumerate().any(|(i, p)| {
        let al_lado = [i.checked_sub(1), Some(i + 1)];
        año(p) == Some(leido)
            && al_lado
                .into_iter()
                .flatten()
                .filter_map(|i| palabras.get(i))
                .any(|p| DE_REEDICION.contains(&p.as_str()))
    });
    if !de_la_copia {
        return leido;
    }
    // El primero puede ser el título: «1917».
    let anterior = palabras.iter().skip(1).filter_map(año).min();
    anterior.filter(|a| *a < leido).unwrap_or(leido)
}

/// ¿Dice el título que ese número es un episodio? «E142», «Cap. 142», «#142», «1x142».
fn dicho_como_episodio(original: &str, episodio: i64) -> bool {
    let llano = original.to_lowercase();
    let numero = episodio.to_string();
    llano.match_indices(&numero).any(|(i, _)| {
        let antes = llano[..i].trim_end_matches(['0', ' ', '.', '-', '_', ':']);
        let palabra = antes
            .rsplit(|c: char| !c.is_alphabetic() && c != '#')
            .next()
            .unwrap_or_default();
        matches!(
            palabra,
            "e" | "ep"
                | "eps"
                | "episode"
                | "episodio"
                | "cap"
                | "capitulo"
                | "capítulo"
                | "x"
                | "#"
        )
    })
}

/// Los episodios, con la numeración española «Cap.304» (temporada 3, episodio 4) deshecha. Sin temporada, un número
/// grande suelto es un año o el de una colección, no un episodio, salvo que lo diga o sea anime, que numera seguido.
fn episodios(leido: &ParsedTitle, original: &str, categoria: Category) -> Vec<i64> {
    let temporada = leido.season();
    let lista: Vec<i64> = leido
        .episodes()
        .unwrap_or_default()
        .iter()
        .copied()
        .filter(|&e| {
            let suelto = temporada.is_none()
                && (e >= 100 && categoria != Category::Anime || (1888..=2100).contains(&e));
            !suelto || dicho_como_episodio(original, e)
        })
        .collect();
    let junta = lista
        .first()
        .zip(temporada)
        .is_some_and(|(&e, t)| lleva_la_temporada(original, t, e));
    let suelto = |e: i64| match temporada {
        Some(t) if junta && e / 100 == t => e % 100,
        _ => e,
    };
    lista.into_iter().map(suelto).collect()
}

/// ¿Lleva ese número la temporada delante? «Cap.304» es el 4 de la tercera; «S01E151» y «1x151» son el 151.
pub fn lleva_la_temporada(original: &str, temporada: i64, episodio: i64) -> bool {
    if episodio < 100 || episodio / 100 != temporada {
        return false;
    }
    let llano = original.to_lowercase();
    let como_episodio = llano.match_indices(&episodio.to_string()).any(|(i, _)| {
        let antes = llano[..i].trim_end_matches(['0', ' ', '.', '-', '_', ':']);
        // «x264» no es el episodio 264: el de «2x264» lleva su temporada delante.
        if let Some(sin_equis) = antes.strip_suffix('x') {
            return sin_equis.ends_with(|c: char| c.is_ascii_digit());
        }
        let palabra = antes.rsplit(|c: char| !c.is_alphabetic()).next();
        matches!(
            palabra,
            Some("e" | "ep" | "eps" | "episode" | "episodes" | "episodio" | "episodios")
        )
    });
    !como_episodio
}

fn capitulo(temporadas: &[i64], episodios: &[i64]) -> String {
    let tramo = |letra: &str, n: &[i64]| match n {
        [] => None,
        [uno] => Some(format!("{letra}{uno}")),
        [primero, .., ultimo] => Some(format!("{letra}{primero}–{ultimo}")),
    };
    [tramo("T", temporadas), tramo("E", episodios)]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" · ")
}

fn calidad_de(leido: &ParsedTitle, palabras: &[String], categoria: Category) -> Option<Calidad> {
    let dice = |p: &str| palabras.iter().any(|x| x == p);
    match categoria {
        Category::Music => {
            if dice("flac") {
                Some(Calidad::SinPerdidas)
            } else if dice("mp3") || dice("320kbps") {
                Some(if dice("320") || dice("320kbps") {
                    Calidad::Mp3Alta
                } else {
                    Calidad::Mp3
                })
            } else {
                None
            }
        }
        Category::Libros => {
            if dice("epub") {
                Some(Calidad::Epub)
            } else if dice("pdf") {
                Some(Calidad::Pdf)
            } else {
                None
            }
        }
        Category::Movies | Category::Tv | Category::Anime | Category::Otros => {
            let origen = leido.source().unwrap_or_default().to_ascii_lowercase();
            // Grabada en sala es mala por mucha resolución que diga.
            if origen.contains("cam") || origen.contains("telesync") || dice("hdts") {
                return Some(Calidad::Cine);
            }
            match leido.resolution() {
                Some("4k" | "2160p") => Some(Calidad::Uhd),
                Some("1080p" | "1080i") => Some(Calidad::FullHd),
                Some("720p") => Some(Calidad::Hd),
                Some("480p" | "576p") => Some(Calidad::Dvd),
                _ => origen.contains("dvd").then_some(Calidad::Dvd),
            }
        }
        Category::Games
        | Category::Programas
        | Category::Modelos
        | Category::Recursos
        | Category::Android
        | Category::Adult => None,
    }
}

/// De qué es un archivo `.torrent`: en eD2k circulan sueltos, con el nombre de lo que traen.
#[must_use]
pub fn de_un_torrent(nombre: &str) -> Option<&str> {
    let (de, extension) = nombre.trim().rsplit_once('.')?;
    (extension.eq_ignore_ascii_case("torrent") && !de.trim().is_empty()).then_some(de)
}

/// Palabras en minúsculas, sin puntuación.
fn llanas(texto: &str) -> Vec<String> {
    texto
        .to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|p| !p.is_empty())
        .map(str::to_owned)
        .collect()
}

/// Los nombres de archivo que usan `_` o `.` en vez de espacios los recuperan.
pub(crate) fn legible(nombre: &str) -> String {
    let nombre = nombre.trim();
    if nombre.contains(' ') {
        return nombre.to_owned();
    }
    let sin_bajas = nombre.replace('_', " ");
    // Con puntos solo si hay varios: «v1.5» o «nota.txt» se quedan como están.
    if sin_bajas.contains(' ') || sin_bajas.matches('.').count() < 2 {
        return sin_bajas;
    }
    // Los de una versión son suyos: «Obra.v1.1.334» es «Obra v1.1.334».
    let mut salida = String::with_capacity(sin_bajas.len());
    let mut en_version = false;
    let trozos: Vec<&str> = sin_bajas.split('.').collect();
    let siglas = de_siglas(&trozos);
    for (i, trozo) in trozos.iter().enumerate() {
        let sigue = en_version && !trozo.is_empty() && trozo.bytes().all(|b| b.is_ascii_digit());
        // Los de unas siglas, también: «M.A.S.H.1970» es «M.A.S.H 1970».
        let en_siglas = i > 0 && siglas[i - 1] && (siglas[i] || trozo.is_empty());
        if i > 0 {
            salida.push(if sigue || en_siglas { '.' } else { ' ' });
        }
        salida.push_str(trozo);
        en_version = sigue || es_version(&trozo.to_ascii_lowercase());
    }
    salida
}

/// Cuáles son letras sueltas de unas siglas: tres seguidas o más.
fn de_siglas(trozos: &[&str]) -> Vec<bool> {
    let suelta = |t: &&str| t.chars().count() == 1 && t.chars().all(char::is_alphabetic);
    let mut salen = Vec::with_capacity(trozos.len());
    for tramo in trozos.chunk_by(|a, b| suelta(a) == suelta(b)) {
        let son = tramo.len() >= 3 && suelta(&tramo[0]);
        salen.extend(tramo.iter().map(|_| son));
    }
    salen
}

/// Quien separa el título de las etiquetas cambia los puntos por espacios: «M A S H» vuelve a ser «M.A.S.H».
pub(crate) fn con_sus_siglas(titulo: String, original: &str) -> String {
    original
        .split(|c: char| c.is_whitespace() || matches!(c, '(' | ')' | '[' | ']' | '_'))
        .fold(titulo, |titulo, palabra| {
            let trozos: Vec<&str> = palabra.split('.').collect();
            let siglas = de_siglas(&trozos);
            let letras: Vec<&str> = trozos
                .iter()
                .zip(siglas)
                .filter_map(|(t, son)| son.then_some(*t))
                .collect();
            if letras.is_empty() {
                return titulo;
            }
            titulo.replace(&letras.join(" "), &letras.join("."))
        })
}

/// «QuintaSinfoniaBeethoven» es «Quinta Sinfonia Beethoven». Con dos palabras pegadas puede ser un nombre, «LibreOffice»;
/// de un programa o de un juego no se pregunta, que los hay de tres: «SuperTuxKart».
#[must_use]
pub fn despegado(nombre: &str) -> String {
    if nombre.contains(|c: char| !c.is_alphabetic()) || !nombre.starts_with(char::is_uppercase) {
        return nombre.to_owned();
    }
    let mut palabras: Vec<String> = Vec::new();
    for c in nombre.chars() {
        match palabras.last_mut() {
            Some(ultima) if !c.is_uppercase() => ultima.push(c),
            _ => palabras.push(c.to_string()),
        }
    }
    // Una mayúscula suelta es de unas siglas o de una firma.
    if palabras.len() < 3 || palabras.iter().any(|p| p.chars().count() < 2) {
        return nombre.to_owned();
    }
    palabras.join(" ")
}

/// El nombre de una copia con todo lo que dice: solo pierde el sitio del que salió, la extensión y el número que le
/// pone en su lista quien la publica.
fn con_todo_lo_suyo(original: &str, categoria: Category) -> String {
    if categoria == Category::Modelos {
        let nombre = original.trim();
        let fin = [".gguf", ".safetensors"];
        return fin
            .iter()
            .find_map(|e| nombre.strip_suffix(e))
            .unwrap_or(nombre)
            .to_owned();
    }
    legible(piezas::sin_extension(sin_numero_de_lista(original)))
}

/// «1884- Mar abierto»: el número es de la lista de quien lo publica.
pub(crate) fn sin_numero_de_lista(titulo: &str) -> &str {
    match titulo.split_once("- ") {
        Some((n, nombre))
            if (2..=5).contains(&n.len()) && n.bytes().all(|b| b.is_ascii_digit()) =>
        {
            nombre
        }
        _ => titulo,
    }
}

/// El nombre sin la extensión, las etiquetas de formato ni, según qué sea, la versión de un juego o la
/// compresión de un modelo. Lo demás se conserva: el tomo, la fecha de un concierto, la edición.
fn sin_etiquetas(original: &str, categoria: Category) -> String {
    let mut nombre = original.trim();
    if categoria == Category::Games {
        nombre = sin_numero_de_lista(nombre);
    }
    if let Some((antes, extension)) = nombre.rsplit_once('.')
        && EXTENSIONES.contains(&extension.to_ascii_lowercase().as_str())
    {
        nombre = antes;
    }
    let sobra = |p: &str| {
        let p = p.to_ascii_lowercase();
        ETIQUETAS.contains(&p.as_str()) || categoria == Category::Games && es_version(&p)
    };
    // En un modelo, desde donde dice su compresión ya no dice qué modelo es.
    if categoria == Category::Modelos {
        nombre = hasta_la_compresion(nombre);
    }
    // Un paréntesis que solo dice formatos o quién lo empaquetó se va entero.
    let mut limpio = String::new();
    let mut resto = nombre;
    while let Some(i) = resto.find(['[', '(']) {
        let cierre = if resto[i..].starts_with('[') {
            ']'
        } else {
            ')'
        };
        let Some(largo) = resto[i..].find(cierre) else {
            break;
        };
        let dentro = llanas(&resto[i + 1..i + largo]);
        limpio.push_str(&resto[..i]);
        if !dentro.iter().any(|p| sobra(p)) && !dentro.is_empty() {
            limpio.push_str(&resto[i..=i + largo]);
        }
        resto = &resto[i + largo + 1..];
    }
    limpio.push_str(resto);
    let limpio = legible(&limpio);
    let palabras: Vec<&str> = limpio
        .split_whitespace()
        .filter(|p| !sobra(p.trim_matches(|c: char| !c.is_alphanumeric())))
        .collect();
    let limpio = palabras.join(" ");
    let limpio = limpio.trim_matches(|c: char| matches!(c, ' ' | '-' | '_' | '·' | ',' | ':'));
    if limpio.is_empty() {
        original.trim().to_owned()
    } else {
        limpio.to_owned()
    }
}

/// «v1.0.2.1».
fn es_version(p: &str) -> bool {
    p.strip_prefix('v').is_some_and(|n| {
        n.starts_with(|c: char| c.is_ascii_digit()) && !n.contains(char::is_alphabetic)
    })
}

fn hasta_la_compresion(nombre: &str) -> &str {
    let mut largo = 0;
    for trozo in nombre.split_inclusive(['-', '_', ' ']) {
        if es_compresion(&trozo.trim_end_matches(['-', '_', ' ']).to_ascii_lowercase()) {
            break;
        }
        largo += trozo.len();
    }
    &nombre[..largo]
}

/// «Q4», «IQ3», «fp16»: la misma red guardada con más o menos precisión.
fn es_compresion(p: &str) -> bool {
    let cuantizada = |resto: &str| resto.starts_with(|c: char| c.is_ascii_digit());
    p.strip_prefix("iq").is_some_and(cuantizada)
        || p.strip_prefix('q').is_some_and(cuantizada)
        || matches!(p, "f16" | "f32" | "fp16" | "bf16" | "int8")
}

/// El nombre reducido a lo que lo distingue: sin mayúsculas, tildes ni puntuación. Vale para cualquier
/// escritura; vacío no identifica nada.
fn llave(titulo: &str) -> Option<String> {
    let llano: String = titulo
        .to_lowercase()
        .chars()
        // «Pan's» y «Pans» son la misma palabra.
        .filter(|c| !matches!(c, '\'' | '’' | '`' | '\\'))
        .map(|c| match c {
            'á' | 'à' | 'ä' | 'â' => 'a',
            'é' | 'è' | 'ë' | 'ê' => 'e',
            'í' | 'ì' | 'ï' | 'î' => 'i',
            'ó' | 'ò' | 'ö' | 'ô' => 'o',
            'ú' | 'ù' | 'ü' | 'û' => 'u',
            // Muchos nombres de archivo escriben «anos» por «años».
            'ñ' => 'n',
            c if c.is_alphanumeric() => c,
            _ => ' ',
        })
        .collect();
    let junto = llano.split_whitespace().collect::<Vec<_>>().join(" ");
    (!junto.is_empty()).then_some(junto)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unas_siglas_conservan_sus_puntos() {
        let titulo = |t: &str| leer(t, Category::Movies).titulo;
        assert_eq!(titulo("F.A.R.O. (1970) 1080p"), "F.A.R.O");
        assert_eq!(
            titulo("Los.hombres.de.F.A.R.O.1970.1080p.BluRay.mkv"),
            "Los hombres de F.A.R.O"
        );
        assert_eq!(legible("F.A.R.O.Norte"), "F.A.R.O Norte");
        assert_eq!(legible("A.B.Faro"), "A B Faro");
    }

    /// ¿Se juntan dos títulos de esa categoría?
    fn juntos(categoria: Category, a: &str, b: &str) -> bool {
        let (a, b) = (leer(a, categoria).obra, leer(b, categoria).obra);
        a.is_some() && a == b
    }

    /// Salía «Lector de cómics 0.9.1 — Abre y».
    #[test]
    fn una_obra_es_la_misma_con_la_tilde_aparte_de_su_letra() {
        let leida = |n: &str| leer(n, Category::Tv);
        let (junta, aparte) = (
            leida("La Canción 1x02.mkv"),
            leida("La Cancio\u{301}n 1x02.mkv"),
        );
        assert_eq!(junta.titulo, aparte.titulo);
        assert_eq!(
            crate::rank::plegar("nin\u{303}o"),
            crate::rank::plegar("niño")
        );
    }

    #[test]
    fn lo_que_hace_una_aplicacion_se_lee_entero() {
        for titulo in [
            "Lector de cómics 0.9.1 — Abre CBZ y CBR",
            "Grabadora 2.0 — Graba la pantalla en 1080p MP4",
            "Lector 2.0 — Lee libros sin conexión",
        ] {
            assert_eq!(leer(titulo, Category::Android).titulo, titulo);
        }
    }

    /// Uno de 99 KB salía como «Excelente · 4K».
    #[test]
    fn un_torrent_suelto_no_tiene_la_calidad_de_lo_que_trae() {
        let nombre = "Big.Buck.Bunny.4K.UHD.2160p.X264.mkv.torrent";
        for categoria in [Category::Otros, Category::Movies] {
            let f = leer(nombre, categoria);
            assert_eq!(f.titulo, "Big Buck Bunny (.torrent)");
            assert!(f.calidad.is_none() && f.obra.is_none());
        }
        assert!(
            leer("Big.Buck.Bunny.2160p.mkv", Category::Movies)
                .calidad
                .is_some()
        );
    }

    #[test]
    fn las_copias_de_una_pelicula_se_juntan_por_titulo_y_ano() {
        let c = Category::Movies;
        for (a, b) in [
            (
                "Metropolis (1927) Restored 1080p BluRay x265",
                "Metropolis.1927.2160p.UHD.BluRay.HDR.x265-GRP",
            ),
            ("Sintel.2010.HDRip.XviD.AC3-ViSiON", "Sintel (2010) 720p"),
            (
                "千と千尋の神隠し (2001) 1080p",
                "千と千尋の神隠し 2001 720p",
            ),
        ] {
            assert!(juntos(c, a, b), "{a} / {b}");
        }
        for (a, b) in [
            ("Nosferatu (1922) 1080p", "Nosferatu (2024) 1080p"),
            // Sin año no se sabe cuál es.
            ("Nosferatu 1080p", "Nosferatu 720p"),
            ("Toy Story (1995)", "Toy Story 2 (1999)"),
            ("千と千尋の神隠し (2001)", "もののけ姫 (2001)"),
        ] {
            assert!(!juntos(c, a, b), "{a} / {b}");
        }
        assert_eq!(leer("1917 (2019) 720p", c).titulo, "1917");
        assert_eq!(leer("2012.2009.1080p.BluRay", c).año, Some(2009));
        assert_eq!(
            leer("Blade Runner 2049 (2017) 2160p", c).titulo,
            "Blade Runner 2049"
        );
    }

    #[test]
    fn la_calidad_se_dice_solo_si_se_sabe_y_la_de_sala_es_mala() {
        let c = Category::Movies;
        assert_eq!(
            leer("Nosferatu (2024) 1080p HDCAM", c).calidad,
            Some(Calidad::Cine)
        );
        assert_eq!(
            leer("Sintel (2010) 1080p", c).calidad,
            Some(Calidad::FullHd)
        );
        assert_eq!(leer("Sintel", c).calidad, None);
        assert_eq!(
            leer("Kevin MacLeod - Royalty Free [MP3 320]", Category::Music).calidad,
            Some(Calidad::Mp3Alta)
        );
    }

    #[test]
    fn lo_que_no_se_sabe_seguro_no_se_lee_ni_se_junta() {
        let c = Category::Movies;
        assert_eq!(leer("1920.sintel.x264.AAC", c).año, None);
        assert_eq!(leer("Caligari (1920) 4K", c).año, Some(1920));
        let escena = leer("[4k, 60fps, colorized] (1927) Metropolis, Dance scene.", c);
        assert_eq!((escena.titulo.as_str(), escena.obra), ("", None));
        for (categoria, a, b) in [
            (
                Category::Games,
                "The Witcher 3: Wild Hunt Patch v1.07 (GOG)",
                "The Witcher 3: Wild Hunt Patch v1.08 (GOG)",
            ),
            (Category::Programas, "Blender", "blender"),
        ] {
            assert!(!juntos(categoria, a, b), "{a} / {b}");
        }
        for (categoria, a, b) in [
            (
                c,
                "Pan's Labyrinth (2006) 1080p",
                "Pans Labyrinth 2006 720p",
            ),
            (
                Category::Libros,
                "Pride and Prejudice by Jane Austen.epub",
                "Pride and Prejudice - Jane Austen",
            ),
            (
                Category::Libros,
                "Cien años de soledad",
                "CIEN ANOS DE SOLEDAD",
            ),
        ] {
            assert!(juntos(categoria, a, b), "{a} / {b}");
        }
    }

    #[test]
    fn las_palabras_pegadas_se_separan_y_los_nombres_no() {
        for (junto, separado) in [
            ("QuintaSinfoniaBeethoven", "Quinta Sinfonia Beethoven"),
            ("BigBuckBunny", "Big Buck Bunny"),
            ("LibreOffice", "LibreOffice"),
            ("MacLeod", "MacLeod"),
            ("CanonInDMajor", "CanonInDMajor"),
            ("Big Buck Bunny", "Big Buck Bunny"),
        ] {
            assert_eq!(despegado(junto), separado);
        }
        let titulo = |t, c| leer(t, c).titulo;
        assert_eq!(
            titulo("BigBuckBunny.mp4", Category::Movies),
            "Big Buck Bunny"
        );
        assert_eq!(titulo("SuperTuxKart", Category::Games), "SuperTuxKart");
    }

    #[test]
    fn una_letra_colada_delante_de_lo_buscado_no_es_del_nombre() {
        let buscado = ["big", "buck", "bunny"].map(str::to_owned);
        let leida = |t: &str| {
            let c = Category::Movies;
            con_su_nombre(leer(t, c), t, c, &buscado)
        };
        assert_eq!(leida("cBig Buck Bunny 2008.mp4").titulo, "Big Buck Bunny");
        assert_eq!(
            leida("cBig Buck Bunny 2008.mp4").obra,
            leida("Big Buck Bunny (2008)").obra
        );
        // Sin ser lo que se busca no se toca.
        assert_eq!(leida("iRobot 2004.mp4").titulo, "iRobot");
    }

    /// «No recortar lo que lleva de verdad»: el paréntesis dice qué trae, y el corchete, quién la ha hecho.
    #[test]
    fn de_un_juego_y_de_un_modelo_se_ensena_todo_lo_que_dicen() {
        for (categoria, original, titulo, entero) in [
            (
                Category::Games,
                "1884- Mar abierto: Edición completa (v5.02 + 3 DLC + MULTi18) [Grupo Repack].zip",
                "Mar abierto: Edición completa",
                Some("Mar abierto: Edición completa (v5.02 + 3 DLC + MULTi18) [Grupo Repack]"),
            ),
            (
                Category::Games,
                "Mar.Abierto.v1.1.33404.rar",
                "Mar Abierto",
                Some("Mar Abierto v1.1.33404"),
            ),
            (Category::Games, "Mar abierto", "Mar abierto", None),
            (
                Category::Modelos,
                "Qwen3.8-27B-Instruct-Q4_K_M.gguf",
                "Qwen3.8-27B-Instruct",
                Some("Qwen3.8-27B-Instruct-Q4_K_M"),
            ),
        ] {
            let f = leer(original, categoria);
            assert_eq!(f.titulo, titulo, "{original}");
            assert_eq!(f.entero.as_deref(), entero, "{original}");
        }
    }

    /// Un juego libre está de juego en una fuente y de programa en otra.
    #[test]
    fn un_juego_y_su_ejecutable_son_el_mismo() {
        let juego = leer("OpenTTD 16.0 - Installer (arm64)", Category::Games);
        let programa = leer("openttd-16.0-macos-universal.dmg", Category::Programas);
        assert!(juego.obra.is_some() && juego.obra == programa.obra);
    }

    /// Vistos buscando «Metropolis 1927» en eD2k.
    #[test]
    fn un_año_no_es_un_episodio_ni_el_de_la_reedicion_el_de_la_obra() {
        for (titulo, año) in [
            (
                "Metropolis (1927) [2001 Restored Version] Fritz Lang [XviD-ITA].avi",
                1927,
            ),
            (
                "Metropolis (Remastered 2008) (1927 Fritz Lang VOSE) (2h29m).mkv",
                1927,
            ),
            (
                "Metrópolis - (142) - Significado oculto de Metropolis - (1927)-.mkv",
                1927,
            ),
            (
                "Metropolis [complete 2010 reedition] (Fritz Lang, 1927) 720p silent.wmv",
                1927,
            ),
            ("1917 (2019) Remastered 1080p", 2019),
            ("Blade Runner 2049 (2017) 1080p", 2017),
        ] {
            let f = leer(titulo, Category::Movies);
            assert_eq!((f.capitulo, f.año), (None, Some(año)), "{titulo}");
        }
        let capitulo = |t: &str, c| leer(t, c).capitulo;
        assert_eq!(
            capitulo("[Grupo] One Piece - 1042 [1080p].mkv", Category::Anime).as_deref(),
            Some("E1042")
        );
        assert!(dicho_como_episodio(
            "Amar es para siempre - Capítulo 1927",
            1927
        ));
        assert!(!dicho_como_episodio("Metropolis (1927)", 1927));
        assert_eq!(
            capitulo("Silo - Temporada 3 [HDTV 720p][Cap.304]", Category::Tv).as_deref(),
            Some("T3 · E4")
        );
        // Dicho como episodio, es el que dice: el 151 no es otra copia del 51.
        assert_eq!(
            capitulo(
                "La isla del faro S01E151 1080p Castellano.mkv",
                Category::Tv
            )
            .as_deref(),
            Some("T1 · E151")
        );
        for (titulo, categoria, suyo) in [
            ("Silo S01E100-E101 1080p.mkv", Category::Tv, "T1 · E100–101"),
            ("Silo 2x01-02 1080p.mkv", Category::Tv, "T2 · E1–2"),
            (
                "Silo - Temporada 3 [HDTV][Cap.309-312]",
                Category::Tv,
                "T3 · E9–12",
            ),
            ("Nombre - 151 1080p.mkv", Category::Anime, "E151"),
        ] {
            assert_eq!(
                capitulo(titulo, categoria).as_deref(),
                Some(suyo),
                "{titulo}"
            );
        }
        assert_eq!(capitulo("Nombre 1071 1080p.mkv", Category::Anime), None);
        for (titulo, temporada, episodio, junta) in [
            ("La isla del faro 1x151 1080p x265.mkv", 1, 151, false),
            ("Silo - Temporada 1 Episodio 151", 1, 151, false),
            ("Silo - Temporada 2 [HDTV x264][Cap.264]", 2, 264, true),
        ] {
            assert_eq!(
                lleva_la_temporada(titulo, temporada, episodio),
                junta,
                "{titulo}"
            );
        }
    }

    #[test]
    fn las_fotos_numeradas_son_una_serie() {
        let obra = |t: &str| leer(t, Category::Otros).obra;
        assert_eq!(obra("Playa-09.jpg"), obra("playa-10.JPG"));
        assert_eq!(
            serie_de_fotos("Fiesta_del_mar_012.png").as_deref(),
            Some("Fiesta del mar")
        );
        assert_eq!(
            serie_de_fotos("sitio.example - Playa (3).jpg").as_deref(),
            Some("sitio.example - Playa")
        );
        assert_ne!(obra("Playa-09.jpg"), obra("Monte-09.jpg"));
        for suelta in [
            "portada.jpg",
            "0012.jpg",
            "Playa 09.mkv",
            "Playa-20261222101112.jpg",
            "09",
        ] {
            assert_eq!(serie_de_fotos(suelta), None, "{suelta}");
        }
    }
}
