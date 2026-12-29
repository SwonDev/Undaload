//! De qué obra es un archivo que ya se tiene, leído de su nombre y de las carpetas en las que está.
//!
//! En casa los nombres son peores que en una publicación: «Season 2/03 - Solo.mkv», «Los Serrano/1x02.avi». Lo que
//! falta lo dice la carpeta. Unir mal es peor que dejar suelto: lo que no se sabe, no se dice.

use std::path::{Component, Path};

use crate::category::Category;
use crate::numerada;
use crate::obra;
use crate::publicacion::{self, Numero, nombre_llano};

/// Carpetas que no son el nombre de nada: dicen de qué clase es lo que llevan, o ni eso.
const DE_CLASE: [&str; 38] = [
    "series",
    "serie",
    "tv",
    "tv shows",
    "tv series",
    "shows",
    "television",
    "anime",
    "animes",
    "dibujos",
    "documentales",
    "peliculas",
    "pelis",
    "peliculas y series",
    "cine",
    "movies",
    "films",
    "videos",
    "video",
    "descargas",
    "downloads",
    "undaload",
    "ed2k",
    "incoming",
    "torrents",
    "completed",
    "completas",
    "otros",
    "media",
    "multimedia",
    "vistas",
    "pendientes",
    "extras",
    "castellano",
    "vose",
    "hd",
    "4k",
    "varios",
];
/// Las que dicen que lo de dentro es una obra publicada, y no algo de la persona.
const DE_OBRAS: [&str; 21] = [
    "series",
    "serie",
    "tv",
    "tv shows",
    "tv series",
    "shows",
    "anime",
    "animes",
    "documentales",
    "peliculas",
    "pelis",
    "peliculas y series",
    "cine",
    "movies",
    "films",
    "dibujos",
    "ed2k",
    "torrents",
    "television",
    "completed",
    "incoming",
];
const DE_SERIES: [&str; 10] = [
    "series",
    "serie",
    "tv",
    "tv shows",
    "tv series",
    "shows",
    "anime",
    "animes",
    "dibujos",
    "documentales",
];
const DE_DIBUJOS: [&str; 3] = ["anime", "animes", "dibujos"];
/// Un número mayor no es el año de nada que ya exista.
const ULTIMO: u16 = 2035;
const DE_TEMPORADA: [&str; 8] = [
    "temporada",
    "season",
    "saison",
    "staffel",
    "temp",
    "stagione",
    "series",
    "t",
];
const DE_EPISODIO: [&str; 9] = [
    "capitulo", "cap", "episodio", "episode", "ep", "e", "folge", "parte", "chapter",
];

/// De qué obra es un archivo y qué parte de ella.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeObra {
    /// Su nombre en palabras: «el laberinto del fauno».
    pub llano: String,
    /// Para enseñarlo: «El laberinto del fauno».
    pub titulo: String,
    /// De qué año es, si lo dice.
    pub año: Option<u16>,
    /// Es de una serie, y qué parte.
    pub parte: Option<Numero>,
    /// Su nombre o su sitio dicen que es algo publicado. Sin eso puede ser un vídeo de la persona, y su título no
    /// se le pregunta a nadie.
    pub publica: bool,
}

/// Qué más había con un archivo en lo que llegó con él.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Compania {
    /// Es la única obra: lo demás son muestras, capturas y textos.
    Sola,
    /// Hay otras, o no se sabe.
    Otras,
}

/// Lee un archivo sabiendo cómo se llamaba lo que llegó con él: una descarga o su carpeta. Quien publica pone ahí el
/// título bueno, y al archivo le pone delante su nombre: «classicalhd-sintel.2010.1080p.mkv».
#[must_use]
pub fn leer_con(ruta: &Path, vino: &str, compania: Compania) -> Option<DeObra> {
    let suya = leer(ruta);
    let Some(junta) = de_publicacion(vino) else {
        return suya;
    };
    let sola = compania == Compania::Sola;
    let Some(suya) = suya else {
        // «abc123.mkv», solo en «Dune.2021.1080p…»: es ella. De un paquete entero no se sabe qué episodio es.
        let entera = matches!(junta.parte, Some(Numero::Temporadas { .. }));
        // «Sintel (2010)/sintel.mkv» se llama como su carpeta, que ya dice cuál es.
        let tallo = nombre_llano(ruta.file_stem()?.to_str()?).join(" ");
        let se_llama_igual = junta.publica && tallo == junta.llano;
        return ((sola || se_llama_igual) && !entera).then_some(junta);
    };
    let acaba_igual = suya.llano == junta.llano
        || suya
            .llano
            .strip_suffix(&junta.llano)
            .is_some_and(|delante| delante.ends_with(' '));
    match (&suya.parte, &junta.parte) {
        // La serie, de fuera; qué episodio es, lo dice el archivo.
        (Some(_), Some(_)) if acaba_igual => Some(DeObra {
            parte: suya.parte,
            año: junta.año.or(suya.año),
            ..junta
        }),
        (None, None) if junta.año.is_some() => {
            let mismo_año = suya.año.is_none() || suya.año == junta.año;
            Some(if mismo_año && (acaba_igual || sola) {
                junta
            } else {
                suya
            })
        }
        _ => Some(suya),
    }
}

/// Lee cómo se llama una descarga o su carpeta: un vídeo, o las temporadas enteras de una serie.
#[must_use]
pub fn de_publicacion(vino: &str) -> Option<DeObra> {
    const DE_VIDEO: [&str; 7] = ["mkv", "mp4", "avi", "m4v", "mov", "ts", "webm"];
    // Primero las temporadas: «Serie.2012.S01» no es una película de 2012.
    let leida = publicacion::leer(vino, false);
    if let Some(entera @ Numero::Temporadas { .. }) = leida.numero {
        let serie = de_serie(vino, &leida.serie, entera, None, true)?;
        return Some(DeObra {
            año: serie.año.or(leida.año),
            ..serie
        });
    }
    // Lo demás, como si fuera un vídeo suelto con ese nombre. Una barra lo partiría en carpetas.
    let nombre = vino.replace('/', " ");
    let extension = nombre.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase());
    let de_video = extension.is_some_and(|e| DE_VIDEO.contains(&e.as_str()));
    let nombre = if de_video {
        nombre
    } else {
        format!("{nombre}.mkv")
    };
    leer(Path::new(&nombre))
}

/// Carpetas que hay dentro de una publicación: su nombre no dice qué es.
const DE_DENTRO: [&str; 49] = [
    "sample",
    "samples",
    "muestra",
    "muestras",
    "screens",
    "screen",
    "screenshots",
    "screenshot",
    "screencaps",
    "capturas",
    "caps",
    "subs",
    "sub",
    "subtitles",
    "subtitulos",
    "proof",
    "covers",
    "cover",
    "caratulas",
    "caratula",
    "scans",
    "artwork",
    "art",
    "extras",
    "extra",
    "featurettes",
    "featurette",
    "bonus",
    "bonus features",
    "special features",
    "deleted",
    "deleted scenes",
    "escenas",
    "escenas eliminadas",
    "behind the scenes",
    "detras de camaras",
    "making of",
    "interviews",
    "entrevistas",
    "short",
    "shorts",
    "corto",
    "cortos",
    "info",
    "nfo",
    "images",
    "imagenes",
    "trailer",
    "trailers",
];

/// ¿Es una de las que van dentro de una publicación, como «Sample» o «Screens»?
#[must_use]
pub fn es_de_dentro(carpeta: &str) -> bool {
    DE_DENTRO.contains(&junto(carpeta).as_str())
}

/// La carpeta en la que llegó un archivo, con el nombre que le puso quien lo publicó. Nada si está en una de las que
/// solo dicen de qué clase es lo que llevan.
#[must_use]
pub fn carpeta_de_llegada(ruta: &Path) -> Option<&Path> {
    let suya = ruta.ancestors().skip(1).take(4).find(|c| {
        let nombre = c.file_name().and_then(|n| n.to_str()).unwrap_or_default();
        let palabras = nombre_llano(nombre);
        let solo_temporada = de_temporada(&palabras).is_some_and(|(_, delante)| delante == 0);
        let de_disco = matches!(palabras.as_slice(), [d, n] if ["cd", "disc", "disco", "disk"].contains(&d.as_str()) && n.len() <= 2)
            || matches!(palabras.as_slice(), [d] if d.strip_prefix("cd").is_some_and(|n| n.len() <= 2 && n.parse::<u8>().is_ok()));
        !es_de_dentro(nombre) && !solo_temporada && !de_disco
    })?;
    let nombre = suya.file_name()?.to_str()?;
    (!DE_CLASE.contains(&junto(nombre).as_str())).then_some(suya)
}

/// Lee un archivo. Nada si no parece de ninguna obra.
#[must_use]
pub fn leer(ruta: &Path) -> Option<DeObra> {
    let nombre = numerada::sin_ella(ruta.file_name()?.to_str()?);
    let tallo = numerada::sin_ella(ruta.file_stem()?.to_str()?);
    let tallo = publicacion::sin_idioma_delante(tallo);
    let carpetas: Vec<&str> = ruta
        .parent()?
        .components()
        .rev()
        .filter_map(|c| match c {
            Component::Normal(n) => n.to_str(),
            _ => None,
        })
        .take(4)
        .collect();
    let de_obras = carpetas
        .iter()
        .any(|c| DE_OBRAS.contains(&junto(c).as_str()));
    // En su carpeta, «One Piece 1071» es un episodio; fuera, puede ser cualquier cosa.
    let anime = carpetas
        .iter()
        .any(|c| DE_DIBUJOS.contains(&junto(c).as_str()));
    let leida = publicacion::leer(nombre, anime);
    let (temporada, serie) = de_las_carpetas(&carpetas);
    let en_serie = carpetas
        .iter()
        .any(|c| DE_SERIES.contains(&junto(c).as_str()));
    let parte = parte_de(tallo, leida.numero, temporada).or_else(|| {
        let suya = serie.as_ref().filter(|_| en_serie)?;
        en_su_carpeta(&nombre_llano(tallo), suya, temporada)
    });
    let video = obra::leer(publicacion::sin_idioma_delante(nombre), Category::Movies);
    let con_etiquetas = video.calidad.is_some()
        || con_grupo(tallo)
        || leida.codec.is_some()
        || leida.origen.is_some()
        || leida.lineas.is_some()
        || leida.hdr.is_some()
        || !leida.ediciones.is_empty();
    if let Some(parte) = parte {
        return de_serie(tallo, &leida.serie, parte, serie, de_obras || con_etiquetas);
    }
    de_cine(tallo, &video, serie, de_obras, con_etiquetas)
}

fn de_serie(
    tallo: &str,
    leido: &str,
    parte: Numero,
    carpeta: Option<Nombre>,
    publica: bool,
) -> Option<DeObra> {
    let suyo = Some(leido)
        .filter(|n| n.chars().any(char::is_alphanumeric))
        .filter(|n| !DE_TEMPORADA.contains(n) && !DE_EPISODIO.contains(n));
    let del_archivo = suyo.map(|n| Nombre::de(&al_derecho(tallo, n)));
    let nombre = match (del_archivo, carpeta) {
        // «Dragon Ball 001 - El secreto…» en su carpeta: si uno empieza por el otro, manda la carpeta.
        (Some(a), Some(c)) if a.llano == c.llano || en_su_nombre(&a, &c, parte) => Nombre {
            año: a.año.or(c.año),
            ..c
        },
        (Some(a), _) => a,
        (None, c) => c?,
    };
    // Con temporada y episodio no hay duda. Un número suelto lo lleva también un vídeo de la persona.
    let numerada = matches!(parte, Numero::Episodios { .. } | Numero::Temporadas { .. });
    let publica = publica || numerada;
    publica.then_some(DeObra {
        llano: nombre.llano,
        titulo: nombre.titulo,
        año: nombre.año,
        parte: Some(parte),
        publica,
    })
}

/// ¿Es el nombre de la carpeta seguido del número? «dragon ball 001 el secreto…».
fn en_su_nombre(a: &Nombre, carpeta: &Nombre, parte: Numero) -> bool {
    let (Numero::Absoluto { desde, .. } | Numero::Episodios { desde, .. }) = parte else {
        return false;
    };
    a.llano
        .strip_prefix(&carpeta.llano)
        .and_then(|resto| resto.trim_start().split(' ').next())
        .is_some_and(|p| p.parse() == Ok(desde))
}

fn de_cine(
    tallo: &str,
    leida: &obra::Ficha,
    carpeta: Option<Nombre>,
    de_obras: bool,
    con_etiquetas: bool,
) -> Option<DeObra> {
    let dicho = leida
        .año
        .and_then(|a| u16::try_from(a).ok())
        // «IMG_2041» no es de 2041.
        .filter(|a| *a <= ULTIMO);
    let escrito = if leida.titulo.chars().any(char::is_alphanumeric) {
        leida.titulo.as_str()
    } else {
        // «[REC] (2007)»: su nombre va donde otros ponen las etiquetas.
        tallo.strip_prefix('[')?.split(']').next()?
    };
    let mut suyo = Nombre::con_año(escrito, dicho);
    if suyo.llano.is_empty() {
        return None;
    }
    // Se llama así, con sus corchetes: en Descargas ya se lee entero.
    let en_corchetes = tallo
        .strip_prefix('[')
        .and_then(|t| t.split(']').next())
        .is_some_and(|t| t == suyo.titulo);
    if en_corchetes {
        suyo.titulo = format!("[{}]", suyo.titulo);
    }
    let año = dicho
        .or(suyo.año)
        // «[REC] (2007) [DVDRip]»: con tantos corchetes, lo de detrás no se ha leído.
        .or_else(|| {
            let detras = tallo.split_once('(').filter(|_| en_corchetes)?.1;
            un_año(detras.split(')').next()?)
        })
        // «Metrópolis (1927)/Metrópolis.mkv».
        .or_else(|| carpeta.filter(|c| c.llano == suyo.llano)?.año);
    // «Ikiru (1952)»: así no se escribe el año de una boda.
    let entre_parentesis = año.is_some_and(|a| {
        [format!("({a})"), format!("[{a}]")]
            .iter()
            .any(|x| tallo.contains(x.as_str()))
    });
    let publica = de_obras || con_etiquetas && año.is_some() || entre_parentesis;
    // «Metropolis.1927» está escrito como una publicación, pero así también puede llamarse un vídeo de casa: se
    // junta con lo suyo, y no se pregunta por él.
    let con_puntos = año.is_some() && !tallo.contains(' ') && tallo.contains('.');
    (publica || con_puntos).then_some(DeObra {
        llano: suyo.llano,
        titulo: suyo.titulo,
        año,
        parte: None,
        publica,
    })
}

/// Un nombre de obra, sin el año que lleve detrás.
#[derive(Clone, Debug)]
struct Nombre {
    llano: String,
    titulo: String,
    año: Option<u16>,
}

impl Nombre {
    fn de(escrito: &str) -> Self {
        Self::con_año(escrito, None)
    }

    /// `dicho` es el año, si ya se sabe: «Blade Runner 2049» de 2017 se llama así.
    fn con_año(escrito: &str, dicho: Option<u16>) -> Self {
        let mut palabras = nombre_llano(escrito);
        let mut año = None;
        // «Silo (2023)». Con una sola palabra, «1899» es su nombre.
        if palabras.len() > 1
            && let Some(a) = palabras.last().and_then(|p| un_año(p))
            && dicho.is_none_or(|d| d == a)
        {
            palabras.pop();
            año = Some(a);
        }
        let mut titulo = escrito.trim().to_owned();
        if let Some(a) = año {
            for x in [format!("({a})"), format!("[{a}]"), a.to_string()] {
                if let Some(sin) = titulo.strip_suffix(x.as_str()) {
                    titulo = sin.trim_end_matches([' ', '.', '-', '_']).to_owned();
                    break;
                }
            }
        }
        Self {
            llano: palabras.join(" "),
            titulo: legible(&titulo),
            año,
        }
    }
}

fn un_año(palabra: &str) -> Option<u16> {
    let a: u16 = (palabra.len() == 4).then(|| palabra.parse().ok())??;
    (1890..=ULTIMO).contains(&a).then_some(a)
}

/// «El.Ministerio.del.Tiempo» se lee «El Ministerio del Tiempo».
fn legible(escrito: &str) -> String {
    let con_espacios = escrito.contains(' ');
    let claro: String = escrito
        .chars()
        .map(|c| match c {
            '_' => ' ',
            '.' if !con_espacios => ' ',
            c => c,
        })
        .collect();
    let claro = claro.split_whitespace().collect::<Vec<_>>().join(" ");
    let claro = obra::con_sus_siglas(claro, escrito);
    let claro = claro.trim_matches([' ', '-', '–', ',']);
    let mut letras = claro.chars();
    // Todo en minúsculas es dejadez, no un estilo.
    match letras.next() {
        Some(c) if !claro.chars().any(char::is_uppercase) => {
            c.to_uppercase().chain(letras).collect()
        }
        _ => claro.to_owned(),
    }
}

/// El nombre como está escrito en el archivo, que `leido` da plegado y sin tildes. «Expanse, The» se endereza.
fn al_derecho(tallo: &str, leido: &str) -> String {
    let buscadas: Vec<&str> = leido.split(' ').collect();
    let trozos: Vec<(usize, usize)> = palabras_en(tallo);
    let escrito = (0..trozos.len()).find_map(|i| {
        let mut j = i;
        let mut van = 0;
        while van < buscadas.len() && j < trozos.len() {
            let suyas = nombre_llano(&tallo[trozos[j].0..trozos[j].1]);
            if suyas.is_empty() {
                j += 1;
                continue;
            }
            if !suyas.iter().all(|p| {
                let igual = buscadas.get(van) == Some(&p.as_str());
                van += usize::from(igual);
                igual
            }) {
                return None;
            }
            j += 1;
        }
        (van == buscadas.len() && j > i).then(|| tallo[trozos[i].0..trozos[j - 1].1].to_owned())
    });
    let escrito = escrito.unwrap_or_else(|| leido.to_owned());
    match escrito.rsplit_once(", ") {
        Some((resto, articulo))
            if ["the", "el", "la", "los", "las", "a"]
                .contains(&articulo.to_lowercase().as_str()) =>
        {
            format!("{articulo} {resto}")
        }
        _ => escrito,
    }
}

/// Dónde empieza y acaba cada palabra.
fn palabras_en(texto: &str) -> Vec<(usize, usize)> {
    let mut hay = Vec::new();
    let mut desde = None;
    for (i, c) in texto.char_indices() {
        let separa = c.is_whitespace() || matches!(c, '.' | '_' | '-' | '[' | ']' | '(' | ')');
        match (separa, desde) {
            (false, None) => desde = Some(i),
            (true, Some(d)) => {
                hay.push((d, i));
                desde = None;
            }
            _ => {}
        }
    }
    hay.extend(desde.map(|d| (d, texto.len())));
    hay
}

/// La temporada y la serie que dicen las carpetas, de la de dentro hacia fuera.
fn de_las_carpetas(carpetas: &[&str]) -> (Option<u32>, Option<Nombre>) {
    let mut temporada = None;
    for (i, c) in carpetas.iter().enumerate() {
        let llano = nombre_llano(c);
        if llano.is_empty()
            || DE_CLASE.contains(&llano.join(" ").as_str()) && de_temporada(&llano).is_none()
        {
            // Dentro de «Extras» puede haber algo; de «Series» para fuera, ya no.
            if temporada.is_none() && i == 0 && llano.join(" ") == "extras" {
                continue;
            }
            return (temporada, None);
        }
        if let Some((n, resto)) = de_temporada(&llano) {
            temporada = temporada.or(Some(n));
            if resto == 0 {
                continue;
            }
            // «Breaking Bad Season 1 Complete 720p»: la serie va delante.
            let suyo = llano[..resto].join(" ");
            return (temporada, Some(Nombre::de(&al_derecho(c, &suyo))));
        }
        // «Black Mirror/2/02 White Bear»: un número suelto, si fuera hay un nombre.
        if let [solo] = llano.as_slice()
            && solo.len() <= 2
            && let Ok(n) = solo.parse()
            && carpetas
                .get(i + 1)
                .is_some_and(|f| !DE_CLASE.contains(&junto(f).as_str()))
        {
            temporada = temporada.or(Some(n));
            continue;
        }
        return (temporada, Some(Nombre::de(c)));
    }
    (temporada, None)
}

fn junto(carpeta: &str) -> String {
    nombre_llano(carpeta).join(" ")
}

/// «temporada 2», «s03», «t4»: qué temporada, y cuántas palabras lleva delante.
fn de_temporada(palabras: &[String]) -> Option<(u32, usize)> {
    palabras.iter().enumerate().find_map(|(i, p)| {
        if DE_TEMPORADA.contains(&p.as_str()) {
            let n = palabras.get(i + 1)?;
            return (n.len() <= 2).then(|| Some((n.parse().ok()?, i)))?;
        }
        let cifras = p.strip_prefix(['s', 't'])?;
        ((1..=2).contains(&cifras.len())).then(|| Some((cifras.parse().ok()?, i)))?
    })
}

/// Qué parte es, juntando lo que dice el archivo con la temporada de su carpeta.
fn parte_de(tallo: &str, leido: Option<Numero>, temporada: Option<u32>) -> Option<Numero> {
    let en = |temporada: u32, n: u32| Numero::Episodios {
        temporada,
        desde: n,
        hasta: n,
    };
    let llano = nombre_llano(tallo);
    // «Cap.210» es el 10 de la segunda.
    let de_tres = |n: u32| {
        (100..=9_999)
            .contains(&n)
            .then_some((n / 100, n % 100))
            .filter(|(_, e)| *e > 0)
    };
    match leido {
        Some(n @ (Numero::Episodios { .. } | Numero::Fecha { .. })) => return Some(n),
        Some(Numero::Absoluto { desde, hasta }) if desde == hasta => {
            let pegado = de_tres(desde);
            if let Some(t) = temporada {
                return Some(match pegado {
                    Some((de, e)) if de == t => en(t, e),
                    _ => en(t, desde),
                });
            }
            let con_cap = llano
                .windows(2)
                .any(|w| w[0] == "cap" && w[1] == desde.to_string());
            if let (true, Some((t, e))) = (con_cap, pegado) {
                return Some(en(t, e));
            }
            return leido;
        }
        Some(Numero::Absoluto { .. }) => return leido,
        Some(Numero::Temporadas { .. }) | None => {}
    }
    if let Some(i) = llano.iter().position(|p| p == "cap")
        && let Some((t, e)) = llano.get(i + 1).and_then(|n| de_tres(n.parse().ok()?))
    {
        return Some(en(t, e));
    }
    let t = temporada?;
    let cifra = |p: &String| -> Option<u32> {
        let c = p.trim_start_matches(['e', 'c']);
        (c.len() <= 3).then(|| c.parse().ok())?
    };
    // Dentro de una temporada basta con que empiece por el número, o que lo diga detrás de «capítulo».
    let primero = llano.first()?;
    if let Some(n) = cifra(primero) {
        return Some(en(t, n));
    }
    if let Some(i) = llano.iter().position(|p| DE_EPISODIO.contains(&p.as_str()))
        && let Some(n) = llano.get(i + 1).and_then(cifra)
    {
        return Some(en(t, n));
    }
    // «Breaking Bad 516 Felina» en «Season 5».
    llano.iter().skip(1).find_map(|p| {
        let (de, e) = de_tres(p.parse().ok()?)?;
        (de == t).then(|| en(t, e))
    })
}

/// En la carpeta de una serie, dentro de «Series»: «Dragon Ball 001 - …», «[5x02] El cabo del miedo», «Isabel.T1.C05».
fn en_su_carpeta(llano: &[String], serie: &Nombre, temporada: Option<u32>) -> Option<Numero> {
    let cifra = |p: &str| (1..=4).contains(&p.len()).then(|| p.parse::<u32>().ok())?;
    let uno = |n: u32| match temporada {
        Some(t) => Numero::Episodios {
            temporada: t,
            desde: n,
            hasta: n,
        },
        None => Numero::Absoluto { desde: n, hasta: n },
    };
    for (i, p) in llano.iter().enumerate() {
        if let Some((t, e)) = p.split_once('x')
            && let (Some(t), Some(e)) = (cifra(t), cifra(e))
            && t < 60
        {
            return Some(Numero::Episodios {
                temporada: t,
                desde: e,
                hasta: e,
            });
        }
        let Some(n) = p.strip_prefix(['e', 'c']).and_then(cifra) else {
            continue;
        };
        let t = i
            .checked_sub(1)
            .and_then(|a| llano[a].strip_prefix(['t', 's']))
            .and_then(cifra);
        return Some(match t {
            Some(temporada) => Numero::Episodios {
                temporada,
                desde: n,
                hasta: n,
            },
            None => uno(n),
        });
    }
    // Detrás del nombre de su carpeta, y que no sea un año.
    let suyas = serie.llano.split(' ').count();
    let detras = llano
        .join(" ")
        .starts_with(&serie.llano)
        .then(|| llano.get(suyas))??;
    cifra(detras).filter(|_| un_año(detras).is_none()).map(uno)
}

/// «[Grupo] Frieren - 12»: lo encabeza quien lo publica.
fn con_grupo(tallo: &str) -> bool {
    tallo.starts_with('[') && tallo.contains(']') || {
        // «…H.264-NTb»: el grupo va detrás de un guion, sin espacios en todo el nombre.
        !tallo.contains(' ') && tallo.matches('.').count() >= 3 && tallo.contains('-')
    }
}

#[cfg(test)]
mod pruebas;
