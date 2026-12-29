//! Cómo se llama una obra en la pantalla. Es el único sitio que lo decide: el mismo nombre en los
//! resultados, en Descargas, en el lateral, en el reproductor y en los avisos. Solo es para leer: los
//! archivos del disco y lo que se les pide a los motores conservan el suyo.

use std::borrow::Cow;
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Component, Path};
use std::rc::Rc;
use undaload_sources::archivo::{self, Compania, DeObra};
use undaload_sources::category::Recurso;
use undaload_sources::publicacion::{Audio, Hdr};

use undaload_engines::control::TipoContenido;
use undaload_engines::formatos::{self, Familia};
use undaload_sources::hit::parse_quality;
use undaload_sources::idioma::{self, Idioma};
use undaload_sources::obra::{self, Ficha};
use undaload_sources::programa::Sistema;
use undaload_sources::{Category, SourceKind, rotulo};

use crate::aqui;
use crate::formato;
use crate::state::{Resultado, State};

/// Lo que se lee de un nombre.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Leida {
    /// Nombre para enseñar: «Metropolis (1927)», «Silo · T3 · E4».
    pub titulo: String,
    /// Calidad e idioma, con palabras.
    pub como_viene: Vec<String>,
    /// Qué clase de cosa es, para su icono.
    pub clase: Category,
}

/// Lo que acompaña a un vídeo y se llama igual que él.
pub const NO_SON_VIDEO: [&str; 22] = [
    "srt", "sub", "ass", "vtt", "nfo", "txt", "zip", "rar", "7z", "iso", "dmg", "pkg", "exe",
    "jpg", "png", "pdf", "epub", "mobi", "mp3", "flac", "m4a", "torrent",
];

/// El de una descarga. La carpeta en la que se guarda dice qué es cuando su nombre no lo aclara.
pub fn leer(nombre: &str, ruta: Option<&str>) -> Rc<Leida> {
    /// Leer un nombre cuesta, y se pide en cada fotograma.
    const GUARDADAS: usize = 4_000;
    type Clave = (String, Option<Category>);
    thread_local! {
        static LEIDAS: RefCell<HashMap<Clave, Rc<Leida>>> = RefCell::new(HashMap::new());
    }
    let clave = (nombre.to_owned(), ruta.and_then(de_su_carpeta));
    LEIDAS.with_borrow_mut(|leidas| {
        if let Some(leida) = leidas.get(&clave) {
            return Rc::clone(leida);
        }
        if leidas.len() >= GUARDADAS {
            leidas.clear();
        }
        let leida = Rc::new(de_nombre(nombre, clave.1));
        leidas.insert(clave, Rc::clone(&leida));
        leida
    })
}

/// Prepara en otro hilo las reglas con las que se leen los nombres. Se preparan una vez por arranque y cuestan mucho más que
/// leer: si no, las espera la ventana en la primera lista que se pinta. Con la prisa de siempre y no con menos: si la ventana las
/// necesita antes de que acaben, tiene que esperar a ese hilo.
pub(crate) fn preparar_reglas(s: &crate::state::State) {
    s.entorno.runtime.spawn_blocking(|| {
        for nombre in DE_CADA_CLASE {
            de_nombre(nombre, None);
        }
    });
}

/// Uno de cada, que cada clase tiene las suyas.
const DE_CADA_CLASE: [&str; 5] = [
    "Obra.2020.1080p.BluRay.x264.Castellano.mkv",
    "Obra.S01E02.720p.WEB-DL.mkv",
    "Autor - Obra (2020) [FLAC]",
    "Autor - Obra [ES] [EPUB].epub",
    "obra-1.2.3-arm64.dmg",
];

/// Lo mismo cuando solo se tiene el nombre.
pub fn titulo(nombre: &str) -> String {
    leer(nombre, None).titulo.clone()
}

/// El de un resultado. El de un proyecto y el de la imagen de una distribución son suyos y no se
/// tocan, que sus puntos son el número de versión.
pub fn de_resultado(r: &Resultado) -> String {
    match &r.proyecto {
        // De un juego rehecho importa el juego; quién lo ha rehecho va debajo.
        Some(_) if r.es_rehecho() => r.hit.title.clone(),
        Some(p) => p.nombre.clone(),
        None if r.hit.source == SourceKind::Sistemas => r.hit.title.clone(),
        // El que tendrá su archivo.
        None if r.hit.video.is_some() => de_video(&r.hit.title),
        // El mismo que tendrá en la Biblioteca.
        None if r.hit.category == Category::Music => {
            if let Some(disco) = undaload_sources::entera::nombre_de_disco(&r.hit.title) {
                return con_año(disco, crate::entera::leido(r).lectura.año.map(i64::from));
            }
            let suyo = de_ficha(&r.ficha).unwrap_or_else(|| r.hit.title.clone());
            sin_guiones(&limpio(&suyo))
        }
        None => {
            let entero = r.ficha.entero.clone();
            let suyo = entero
                .or_else(|| de_ficha(&r.ficha))
                .unwrap_or_else(|| limpio(&r.hit.title));
            match para_que(r) {
                Some(sistema) => format!("{suyo} · {}", sistema.nombre()),
                None => suyo,
            }
        }
    }
}

/// El nombre con el que se está enseñando un resultado, y el que tendrá en Descargas y en la Biblioteca. Dentro de una obra
/// ordenada, el de su fila; en lo demás, el suyo.
pub fn de_tarjeta(s: &State, r: &Resultado) -> String {
    // Con una elegida se ve ella, y no la fila de la que viene.
    let en_la_charla = s.mensajes.iter().rev().filter(|m| m.veredicto.is_none());
    let en_buscar = s.entera.as_ref().filter(|_| s.preferencias.por_obra);
    en_la_charla
        .filter_map(|m| m.entera.as_ref())
        .chain(en_buscar)
        .find_map(|o| o.nombre_de_su_fila(r))
        .or_else(|| crate::directo::como_se_llama(s, r))
        .or_else(|| de_una_lista(s, r))
        .unwrap_or_else(|| de_resultado(r))
}

/// Como se llama en la lista de lo que se ha propuesto hablando: ahí ya se sabe qué obra es.
fn de_una_lista(s: &State, r: &Resultado) -> Option<String> {
    let listas = s.mensajes.iter().rev().filter_map(|m| m.consejo.as_ref());
    listas
        .flat_map(|c| &c.halladas)
        .find(|h| h.resultado.clave() == r.clave())
        .map(|h| h.nombre().to_owned())
}

fn con_año(nombre: String, año: Option<i64>) -> String {
    match año {
        Some(a) if !nombre.contains(&a.to_string()) => format!("{nombre} ({a})"),
        _ => nombre,
    }
}

/// Para qué ordenador es un programa, si su nombre se ha podido leer y lo dice: entonces se pone detrás. Los que no se
/// leen enteros se enseñan como vienen, y ya lo llevan.
fn para_que(r: &Resultado) -> Option<Sistema> {
    // Con el nombre entero ya se lee.
    let p =
        aqui::programa(r).filter(|p| r.ficha.entero.is_none() && p.llamado(&p.nombre).is_some())?;
    // Un juego que no lo dice conserva el nombre de siempre.
    p.version.as_ref()?;
    [Sistema::Mac]
        .into_iter()
        .find(|s| p.es_para(*s))
        .or_else(|| p.sistemas.first().copied())
        .filter(|s| !matches!(s, Sistema::Maquina(_)))
}

/// El de una de las copias de una obra: de un programa, con lo que la distingue de las demás, que es para qué
/// procesador es. De lo demás, su nombre de origen.
pub fn de_copia(r: &Resultado) -> String {
    let Some(sistema) = para_que(r) else {
        return formato::titulo(&r.hit.title);
    };
    match aqui::chip(r) {
        Some(chip) => format!("{} · {}", de_resultado(r), chip.nombre(Some(sistema))),
        None => de_resultado(r),
    }
}

/// Un nombre del que no se saca ninguna obra, para leerlo: sin el sitio que lo encabeza, sin extensión y con espacios.
pub fn limpio(titulo: &str) -> String {
    use undaload_sources::piezas;
    if let Some(t) = piezas::trozo(titulo) {
        return formato::titulo(&t.nombre);
    }
    let nombre = piezas::sin_extension(piezas::sin_sitio(titulo));
    // «muestrario - Ana_Rios_-_Marea_alta»: lo que va delante lleva espacios y lo suyo no.
    if nombre.contains("_-_") {
        return formato::titulo(&nombre.replace('_', " "));
    }
    formato::titulo(nombre)
}

/// El de un vídeo publicado: se titula como quiere quien lo sube y así se guarda, sin nada que adivinar.
pub fn de_video(titulo: &str) -> String {
    undaload_engines::video::nombre_anunciado(titulo)
}

/// El de una descarga que se guardó con ese nombre.
pub fn de_descarga(id: &str, nombre: &str, ruta: Option<&str>) -> String {
    if id.starts_with("video:") {
        return undaload_sources::texto::al_derecho(nombre);
    }
    leer(nombre, ruta).titulo.clone()
}

/// ¿Comparten alguna palabra que diga algo? «pg2000-images-3.epub» no dice nada de «Don Quijote».
pub(crate) fn se_parecen(archivo: &str, titulo: &str) -> bool {
    let palabras = |t: &str| -> Vec<String> {
        formato::llano(t)
            .split(|c: char| !c.is_alphanumeric())
            .filter(|p| !p.is_empty())
            .map(str::to_owned)
            .collect()
    };
    let (suyas, del_titulo) = (palabras(archivo), palabras(titulo));
    // De un título de palabras cortas («It») valen todas.
    let larga = |p: &&String| p.chars().count() > 3;
    let hay_largas = del_titulo.iter().any(|p| larga(&p));
    // Uno sin ninguna letra no dice más que el archivo.
    if del_titulo.is_empty() {
        return true;
    }
    del_titulo
        .iter()
        .filter(|p| !hay_largas || larga(p))
        .any(|p| suyas.contains(p))
}

/// El de un archivo partido: «La obra · en 4 trozos».
pub fn de_trozos(uno: &Resultado, cuantos: usize) -> String {
    let nombre = limpio(&uno.hit.title);
    tf!("{nombre} · en {} trozos", formato::cantidad(cuantos as u64))
}

/// Con qué llegó un archivo: el nombre de su descarga o, si ya no está en la lista, el de la carpeta en la que llegó.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Vino<'a> {
    NoSeSabe,
    /// No había más obra que esa: lo demás son muestras, capturas y textos.
    Solo(&'a str),
    /// Un paquete con varias, o no se sabe si las hay.
    ConOtras(&'a str),
}

/// Lo que se sabe de la obra de un archivo, con lo que diga lo que llegó con él.
pub(crate) fn leer_archivo(ruta: &Path, vino: Vino<'_>) -> Option<DeObra> {
    match vino {
        Vino::NoSeSabe => archivo::leer(ruta),
        Vino::Solo(nombre) => archivo::leer_con(ruta, nombre, Compania::Sola),
        Vino::ConOtras(nombre) => archivo::leer_con(ruta, nombre, Compania::Otras),
    }
}

/// El de un archivo, el mismo en la Biblioteca, en Descargas y en el reproductor. El título bueno lo suele llevar lo que
/// llegó con él, y no el archivo: «classicalhd-sintel.2010.mkv» es «Sintel (2010)».
///
/// `dice` es el título que lleva escrito dentro una canción o un libro, con lo que haya corregido la persona: manda
/// sobre todo lo demás. El de un vídeo no se pasa, que suele ser publicidad de quien lo publica.
pub fn de_archivo(ruta: &Path, vino: Vino<'_>, dice: Option<&str>) -> String {
    if let Some(dentro) = dice.map(str::trim).filter(|t| !t.is_empty()) {
        return dentro.to_owned();
    }
    if formatos::de(ruta).is_some_and(|f| f.familia == Familia::Musica) {
        return de_cancion(ruta);
    }
    let rotulado = ruta
        .file_name()
        .and_then(|n| rotulo::leer(&n.to_string_lossy()));
    let suyo = rotulado.map_or_else(|| titulo(&sin_extension(ruta)), |r| r.titulo);
    if vino == Vino::NoSeSabe {
        return suyo;
    }
    let con = leer_archivo(ruta, vino);
    let mejor = con.filter(|o| {
        archivo::leer(ruta).is_none_or(|solo| (&solo.llano, solo.año) != (&o.llano, o.año))
    });
    match mejor {
        None => suyo,
        Some(o) => match o.parte {
            // El episodio, como ya se escribe.
            Some(_) => match suyo.split_once(" · ") {
                Some((_, episodio)) => format!("{} · {episodio}", o.titulo),
                None => suyo,
            },
            None => match o.año {
                Some(a) => format!("{} ({a})", o.titulo),
                None => o.titulo,
            },
        },
    }
}

/// El nombre de un archivo sin su extensión. En «Obra (26.07.2018)» lo que va tras el último punto no lo es.
fn sin_extension(ruta: &Path) -> Cow<'_, str> {
    let es_extension = |e: &str| e.len() <= 8 && e.chars().all(|c| c.is_ascii_alphanumeric());
    let extension = ruta.extension().and_then(|e| e.to_str());
    let nombre = if extension.is_some_and(es_extension) {
        ruta.file_stem()
    } else {
        ruta.file_name()
    };
    nombre.unwrap_or_default().to_string_lossy()
}

/// El de una canción que no dice cómo se llama: «01 - Título.flac» es «Título».
pub fn de_cancion(ruta: &Path) -> String {
    let tallo = ruta.file_stem().unwrap_or_default().to_string_lossy();
    let nombre = tallo.replace('_', " ");
    let sin_numero = nombre.trim_start_matches(|c: char| c.is_ascii_digit());
    let quitadas = nombre.len() - sin_numero.len();
    let limpio = sin_numero.trim_start_matches([' ', '-', '.', '–']);
    // «1999» o «7 anillos» no llevan delante el número de la pista.
    let con_separador = sin_numero.len() - limpio.len() > 1 || sin_numero.starts_with(['.', '-']);
    let es_numero = (1..=3).contains(&quitadas) && !limpio.is_empty();
    let nulo = nombre.starts_with('0');
    let suyo = if es_numero && (con_separador || nulo) {
        limpio
    } else {
        &nombre
    };
    obra::despegado(&sin_guiones(suyo.trim()))
}

/// «musica-Kevin-MacLeod-Canon-in-D-Major» es «Kevin MacLeod Canon in D Major». Con espacios, o con un solo guion, los
/// guiones son suyos: «Jay-Z».
fn sin_guiones(nombre: &str) -> String {
    /// Lo que pone delante quien lo comparte. En mayúsculas ya puede ser del título: «Music-Sounds-Better».
    const DELANTE: [&str; 5] = ["musica", "música", "music", "audio", "mp3"];
    if nombre.contains([' ', '_']) || nombre.matches('-').count() < 2 {
        return nombre.to_owned();
    }
    let suyo = nombre
        .split_once('-')
        .filter(|(antes, resto)| {
            DELANTE.contains(antes)
                && resto.starts_with(|c: char| c.is_uppercase() || c.is_ascii_digit())
        })
        .map_or(nombre, |(_, resto)| resto);
    suyo.replace('-', " ")
}

/// «Autora - Obra (26.07.2018) rq.mp4» es «Autora - Obra (26.07.2018)»: ni la extensión de un vídeo o de una canción ni la
/// marca de calidad que le pone quien lo publica son del título.
fn sin_cola(nombre: &str) -> &str {
    const MARCAS: [&str; 11] = [
        "rq", "hq", "lq", "sd", "hd", "fhd", "uhd", "480p", "720p", "1080p", "2160p",
    ];
    let familia = formatos::de(Path::new(nombre)).map(|f| f.familia);
    if matches!(familia, None | Some(Familia::Video))
        && let Some(suyo) = rotulo::sin_la_copia(nombre)
    {
        return suyo;
    }
    let mut suyo = match nombre.rsplit_once('.') {
        Some((antes, _)) if matches!(familia, Some(Familia::Video | Familia::Musica)) => antes,
        _ => nombre,
    };
    while let Some((antes, ultima)) = suyo.trim_end().rsplit_once(' ')
        && MARCAS.contains(&ultima.to_ascii_lowercase().as_str())
    {
        suyo = antes;
    }
    let suyo = suyo.trim_end();
    // «720p.mkv» no dice nada más: se queda como está.
    if suyo.is_empty() || MARCAS.contains(&suyo.to_ascii_lowercase().as_str()) {
        nombre
    } else {
        suyo
    }
}

/// El de una serie de fotos: «Fotos Playa · 40 imágenes».
pub fn de_fotos(una: &Resultado, cuantas: usize) -> String {
    let serie = obra::serie_de_fotos(&una.hit.title).unwrap_or_default();
    tf!(
        "Fotos {serie} · {} imágenes",
        formato::cantidad(cuantas as u64)
    )
}

/// Qué clase de cosa es un resultado, de una en una. Lo que la fuente no clasifica, y todo lo de eD2k, que
/// nunca lo dice, se llama por lo que es su archivo.
pub fn clase(r: &Resultado) -> &'static str {
    let de_su_archivo = || clase_de_archivo(&r.hit.title);
    match r.hit.category {
        Category::Movies if r.hit.source == SourceKind::Ed2k => {
            de_su_archivo().unwrap_or(t!("Vídeo"))
        }
        Category::Movies => t!("Película"),
        Category::Tv => t!("Serie"),
        Category::Games => t!("Juego"),
        Category::Libros if r.hit.source == SourceKind::Ed2k => {
            de_su_archivo().unwrap_or(t!("Documento"))
        }
        Category::Libros => t!("Libro"),
        Category::Programas => t!("Programa"),
        Category::Modelos => t!("Modelo de IA"),
        Category::Android => t!("App de Android"),
        Category::Recursos => {
            Recurso::de(r.hit.category_code.as_deref()).map_or(t!("Recurso"), |x| match x {
                Recurso::Textura => t!("Textura"),
                Recurso::Hdri => "HDRI",
                Recurso::Modelo3d => t!("Modelo 3D"),
                Recurso::Partitura => t!("Partitura"),
                Recurso::Mod => t!("Mod"),
                Recurso::Tipografia => t!("Tipografía"),
                Recurso::Ilustracion => t!("Ilustración"),
                Recurso::Mapa => t!("Mapa"),
            })
        }
        Category::Otros => de_su_archivo().unwrap_or(t!("Otros")),
        Category::Music | Category::Anime | Category::Adult => r.hit.category.label(),
    }
}

/// Qué es un archivo, por su extensión.
pub(crate) fn clase_de_archivo(nombre: &str) -> Option<&'static str> {
    let extension = nombre.trim().rsplit_once('.')?.1.to_ascii_lowercase();
    Some(match extension.as_str() {
        e if formatos::es(e, &[Familia::Video]) => t!("Vídeo"),
        e if formatos::es(e, &[Familia::Imagen]) => t!("Imagen"),
        "zip" | "rar" | "7z" | "tar" | "gz" | "tgz" | "bz2" | "xz" | "ace" | "cab" | "r00"
        | "001" => t!("Comprimido"),
        "pdf" | "epub" | "mobi" | "azw" | "azw3" | "fb2" | "djvu" | "zim" | "lit" | "doc"
        | "docx" | "odt" | "rtf" | "txt" | "chm" | "ppt" | "pptx" | "xls" | "xlsx" | "htm"
        | "html" => t!("Documento"),
        "cbr" | "cbz" => t!("Cómic"),
        e if formatos::es(e, &[Familia::Musica]) => t!("Audio"),
        "iso" | "img" | "nrg" | "bin" | "mdf" | "ccd" | "cue" => t!("Imagen de disco"),
        "exe" | "msi" | "dmg" | "pkg" | "deb" | "rpm" | "apk" | "appimage" => t!("Programa"),
        "srt" | "sub" | "ass" | "vtt" | "idx" => t!("Subtítulos"),
        _ => return None,
    })
}

/// La calidad, para ordenar: más es mejor, y nada si no consta.
pub(crate) fn rango_de_calidad(r: &Resultado) -> Option<u8> {
    // De un vídeo publicado la dice su página, en líneas.
    let lineas = r
        .hit
        .video
        .as_ref()
        .and(r.hit.quality.as_ref())
        .and_then(|q| q.resolution.as_deref())
        .and_then(|l| {
            l.trim_end_matches(|c: char| !c.is_ascii_digit())
                .parse::<u32>()
                .ok()
        })
        .map(|lineas| match lineas {
            2160.. => 4,
            1080.. => 3,
            720.. => 2,
            _ => 1,
        });
    lineas.or_else(|| r.ficha.calidad.map(undaload_sources::obra::Calidad::rango))
}

/// La calidad y el idioma de un resultado, cada uno por su lado, para su columna.
pub(crate) fn calidad_e_idioma(r: &Resultado) -> (Option<String>, Option<&'static str>) {
    let calidad = r
        .hit
        .video
        .as_ref()
        .and(r.hit.quality.as_ref())
        .and_then(|q| q.resolution.clone())
        .or_else(|| r.ficha.calidad.map(|c| c.palabras().to_owned()));
    let idioma = match r.hit.idioma {
        _ if r.ficha.varios_idiomas => Some(t!("Varios idiomas")),
        Idioma::NoDice => None,
        Idioma::Otro => Some(cual_declara(r).unwrap_or(t!("Otro idioma"))),
        idioma => Some(idioma.label()),
    };
    (calidad, idioma)
}

/// El idioma que declara la fuente, si no es español ni inglés.
fn cual_declara(r: &Resultado) -> Option<&'static str> {
    Some(match r.hit.procedencia.lengua? {
        "zh" => t!("Chino"),
        "fr" => t!("Francés"),
        "it" => t!("Italiano"),
        "de" => t!("Alemán"),
        "pt" => t!("Portugués"),
        "ja" => t!("Japonés"),
        "ru" => t!("Ruso"),
        "ar" => t!("Árabe"),
        _ => return None,
    })
}

/// La calidad y el idioma de un resultado, con palabras.
pub fn como_viene(r: &Resultado) -> Vec<String> {
    let mut como = palabras(&r.ficha, r.hit.idioma);
    como.extend(cual_declara(r).map(str::to_owned));
    // De un vídeo publicado no se saca ficha: su calidad es la que anuncia la plataforma.
    if r.hit.video.is_some() {
        let lineas = r.hit.quality.as_ref().and_then(|q| q.resolution.clone());
        como.splice(0..0, lineas);
    }
    como
}

/// El idioma lo dice el catálogo de su fuente, y no su título.
pub(crate) fn lo_dice_su_catalogo(r: &Resultado) -> bool {
    r.ficha.calidad.is_none()
        && matches!(
            r.hit.source,
            SourceKind::Gutenberg
                | SourceKind::LibriVox
                | SourceKind::OpenLibrary
                | SourceKind::Wikisource
                | SourceKind::PepperCarrot
        )
}

/// De dónde sale la calidad y el idioma que se enseñan de estos resultados, dicho una vez para todos: nadie los
/// ha abierto. Nada si ninguno los enseña.
pub fn segun_quien<'a>(lista: impl Iterator<Item = &'a Resultado>) -> Option<&'static str> {
    let (mut del_titulo, mut de_la_pagina) = (false, false);
    for r in lista {
        if r.hit.video.is_some() {
            de_la_pagina |= r.hit.quality.is_some();
        } else {
            // Lo mismo que mira `palabras`, sin componerlas: se pregunta de miles en cada fotograma.
            del_titulo |= r.ficha.calidad.is_some()
                || r.ficha.varios_idiomas
                || !matches!(r.hit.idioma, Idioma::NoDice | Idioma::Otro);
        }
        if del_titulo && de_la_pagina {
            break;
        }
    }
    match (del_titulo, de_la_pagina) {
        (true, true) => Some(t!("Calidad e idioma, según el título o la página")),
        (true, false) => Some(t!("Calidad e idioma, según el título")),
        (false, true) => Some(t!("Calidad, según la página")),
        (false, false) => None,
    }
}

/// Lo que distingue a una copia además de la calidad: el montaje, el color y el sonido.
pub fn extras(r: &Resultado) -> Vec<String> {
    if !matches!(
        r.hit.category,
        Category::Movies | Category::Tv | Category::Anime
    ) {
        return Vec::new();
    }
    let p = crate::eleccion::leida(r);
    let color = p.hdr.map(|h| match h {
        Hdr::Hdr => "HDR",
        Hdr::DolbyVisionConHdr | Hdr::DolbyVision => t!("Dolby Vision"),
    });
    let sonido = match p.audio {
        Some(Audio::Atmos) => Some(t!("Atmos")),
        Some(Audio::SinPerdidas) => Some(t!("Sonido sin pérdidas")),
        _ => None,
    };
    p.ediciones
        .iter()
        .map(|e| e.palabras())
        .chain(color)
        .chain(sonido)
        .map(str::to_owned)
        .collect()
}

/// Qué escribir en el buscador para encontrar otra copia de una descarga; nada si su nombre no dice
/// qué obra es.
pub fn consulta(nombre: &str, ruta: Option<&str>) -> Option<String> {
    ficha_de(nombre, ruta.and_then(de_su_carpeta)).and_then(|f| en_palabras(&f, nombre))
}

/// Lo mismo para un resultado.
pub fn consulta_de(r: &Resultado) -> Option<String> {
    if r.proyecto.is_some() || r.hit.source == SourceKind::Sistemas {
        return None;
    }
    en_palabras(&r.ficha, &r.hit.title)
}

/// Título, año y episodio como los escriben las fuentes: «Silo S03E04».
fn en_palabras(ficha: &Ficha, nombre: &str) -> Option<String> {
    if ficha.titulo.is_empty() {
        return None;
    }
    let mut partes = vec![ficha.titulo.clone()];
    partes.extend(ficha.año.map(|a| a.to_string()));
    if ficha.capitulo.is_some() {
        let leido = parse_quality(nombre);
        match (leido.season, leido.episode) {
            (Some(t), Some(e)) => partes.push(format!("S{t:02}E{e:02}")),
            (Some(t), None) => partes.push(format!("S{t:02}")),
            _ => {}
        }
    }
    Some(partes.join(" "))
}

/// Qué obra es una descarga, para saber si ya se tiene lo que se le pide al asistente.
pub fn para_comparar(
    nombre: &str,
    ruta: Option<&str>,
    clase: &str,
) -> Option<undaload_brain::lista::Obra> {
    use undaload_brain::lista::Obra;
    /// Acompañan a una obra y no lo son.
    const SUELTOS: [&str; 7] = ["srt", "sub", "ass", "vtt", "nfo", "txt", "torrent"];
    let extension = nombre.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase());
    if extension.is_some_and(|e| SUELTOS.contains(&e.as_str())) {
        return None;
    }
    let carpeta = ruta.and_then(de_su_carpeta);
    let de_programa = matches!(
        clase,
        "programa para Mac" | "imagen de disco" | "programa de otro sistema"
    );
    if de_programa || carpeta == Some(Category::Programas) {
        return Some(Obra {
            titulo: nombre.to_owned(),
            programa: true,
            ..Obra::default()
        });
    }
    let leido = parse_quality(nombre);
    let ficha = ficha_de(nombre, carpeta).filter(|f| !f.titulo.is_empty());
    let idioma = idioma::detectar(nombre);
    Some(Obra {
        año: ficha.as_ref().and_then(|f| f.año).or(leido.year),
        titulo: ficha.map_or(leido.title, |f| f.titulo),
        temporada: leido.season,
        // «Cap.304» es el 4 de la tercera.
        episodio: leido.episode.map(|e| match leido.season {
            Some(t) if obra::lleva_la_temporada(nombre, t, e) => e % 100,
            _ => e,
        }),
        lineas: leido.resolution.and_then(|r| match r.as_str() {
            "4k" => Some(2160),
            otra => otra.trim_end_matches(['p', 'i']).parse().ok(),
        }),
        idioma: if idioma == Idioma::Multi {
            None
        } else if idioma.incluye_espanol() {
            Some("es".to_owned())
        } else {
            (idioma == Idioma::Ingles).then(|| "en".to_owned())
        },
        programa: false,
    })
}

fn de_nombre(nombre: &str, carpeta: Option<Category>) -> Leida {
    let clase = clase_de(nombre, carpeta);
    if let Some(r) = rotulo::leer(nombre) {
        let mut como_viene = r.editoriales;
        como_viene.extend(dicho(idioma::detectar(nombre)));
        return Leida {
            titulo: r.titulo,
            como_viene,
            clase: Category::Libros,
        };
    }
    let limpio = (clase == Category::Music).then(|| sin_guiones(nombre));
    let nombre = limpio.as_deref().unwrap_or(nombre);
    let leida = ficha_de(nombre, carpeta).and_then(|ficha| {
        Some(Leida {
            titulo: de_ficha(&ficha)?,
            como_viene: palabras(&ficha, idioma::detectar(nombre)),
            clase,
        })
    });
    leida.unwrap_or_else(|| Leida {
        titulo: formato::titulo(match clase {
            // La versión y la compresión son parte de cómo se llaman.
            Category::Programas | Category::Modelos | Category::Games | Category::Android => nombre,
            _ => sin_cola(nombre),
        }),
        // «Latino» en el nombre de un disco es su estilo.
        como_viene: (clase != Category::Music)
            .then(|| idioma::detectar(nombre))
            .and_then(dicho)
            .into_iter()
            .collect(),
        clase,
    })
}

/// Qué clase de cosa es. Una extensión que no engaña manda, que un programa puede ir a la carpeta de
/// películas; después, su carpeta, y si no la dice, lo que su nombre deja claro.
fn clase_de(nombre: &str, carpeta: Option<Category>) -> Category {
    let por_extension = crate::consultor::categoria_por_extension(nombre);
    if !matches!(por_extension, Category::Movies | Category::Otros) {
        return por_extension;
    }
    if let Some(carpeta) = carpeta.filter(|c| *c != Category::Otros) {
        return carpeta;
    }
    if por_extension != Category::Otros {
        return por_extension;
    }
    let llano = nombre.to_lowercase();
    if ["flac", "mp3", "320 kbps"]
        .iter()
        .any(|p| llano.contains(p))
    {
        return Category::Music;
    }
    let leido = parse_quality(nombre);
    let con_fecha = leido
        .year
        .is_some_and(|a| nombre.contains(&format!("({a})")));
    match (leido.season, leido.resolution.is_some() || con_fecha) {
        (Some(_), _) => Category::Tv,
        (None, true) => Category::Movies,
        (None, false) => Category::Otros,
    }
}

/// Lo que se sabe de la obra; nada si no está claro qué es nombre y qué es etiqueta.
fn ficha_de(nombre: &str, carpeta: Option<Category>) -> Option<Ficha> {
    match carpeta {
        // La versión y la compresión son parte de cómo se llaman.
        Some(Category::Programas | Category::Modelos | Category::Adult) => return None,
        Some(categoria) if categoria != Category::Otros => {
            return Some(obra::leer(nombre, categoria));
        }
        _ => {}
    }
    let extension = nombre.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase());
    if extension.is_some_and(|e| NO_SON_VIDEO.contains(&e.as_str())) {
        return None;
    }
    let leido = parse_quality(nombre);
    let ficha = if leido.season.is_some() && leido.episode.is_some() {
        obra::leer(nombre, Category::Tv)
    } else {
        obra::leer(nombre, Category::Otros)
    };
    if ficha.año.is_some() || ficha.capitulo.is_some() {
        return Some(ficha);
    }
    // Sin año ni capítulo no se sabe qué sobra, salvo que se escriba sin espacios y diga sus líneas:
    // de ahí en adelante son etiquetas.
    Some(Ficha {
        titulo: hasta_las_lineas(nombre)?,
        ..ficha
    })
}

/// «Sintel Trailer», de «Sintel_Trailer.720p.DivX_Plus_HD».
fn hasta_las_lineas(nombre: &str) -> Option<String> {
    const LINEAS: [&str; 6] = ["480p", "576p", "720p", "1080p", "1080i", "2160p"];
    if nombre.contains(' ') {
        return None;
    }
    let trozos: Vec<&str> = nombre.split(['.', '_']).filter(|t| !t.is_empty()).collect();
    let corte = trozos
        .iter()
        .position(|t| LINEAS.contains(&t.to_ascii_lowercase().as_str()))?;
    (corte > 0).then(|| trozos[..corte].join(" "))
}

fn de_ficha(ficha: &Ficha) -> Option<String> {
    if ficha.titulo.is_empty() {
        return None;
    }
    let nombre = con_año(ficha.titulo.clone(), ficha.año);
    Some(match &ficha.capitulo {
        Some(capitulo) => format!("{nombre} · {capitulo}"),
        None => nombre,
    })
}

fn palabras(ficha: &Ficha, idioma: Idioma) -> Vec<String> {
    let calidad = ficha.calidad.map(|c| c.palabras().to_owned());
    let mut datos: Vec<String> = calidad.into_iter().collect();
    if ficha.varios_idiomas {
        datos.push(t!("Varios idiomas").to_owned());
    } else {
        datos.extend(dicho(idioma));
    }
    datos
}

/// El idioma, si consta cuál. «Otro» no ayuda a decidir.
fn dicho(idioma: Idioma) -> Option<String> {
    let consta = !matches!(idioma, Idioma::NoDice | Idioma::Otro);
    consta.then(|| idioma.label().to_owned())
}

/// Qué es lo que se guarda en una de las carpetas de la app.
fn de_su_carpeta(ruta: &str) -> Option<Category> {
    let tipo = Path::new(ruta).components().rev().find_map(|c| match c {
        Component::Normal(c) => TipoContenido::TODOS
            .into_iter()
            .find(|t| c.to_str() == Some(t.nombre_carpeta())),
        _ => None,
    })?;
    Some(match tipo {
        TipoContenido::Peliculas => Category::Movies,
        TipoContenido::Series => Category::Tv,
        TipoContenido::Musica => Category::Music,
        TipoContenido::Juegos => Category::Games,
        TipoContenido::Libros => Category::Libros,
        TipoContenido::Programas => Category::Programas,
        TipoContenido::Modelos => Category::Modelos,
        TipoContenido::Otros => Category::Otros,
    })
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use crate::escenas::resultado;

    #[test]
    fn un_archivo_dice_o_no_de_que_obra_es() {
        for (archivo, titulo, si) in [
            ("pg2000-images-3.epub", "Don Quijote", false),
            ("1513.epub.noimages", "Romeo and Juliet", false),
            ("don_quijote_vol1.epub", "Don Quijote", true),
            ("La-Regenta.epub", "La regenta", true),
            ("It.epub", "It", true),
            ("pg1984.epub", "1984", false),
            ("pg2000.epub", "", true),
            ("pg2000.epub", " «…» ", true),
        ] {
            assert_eq!(se_parecen(archivo, titulo), si, "{archivo} · {titulo}");
        }
    }

    #[test]
    fn un_archivo_se_llama_como_lo_que_llego_con_el() {
        let de = |ruta: &str, vino| de_archivo(Path::new(ruta), vino, None);
        let uindex = "www.UIndex.org    -    Sintel.2010.1080p.WEB.H264-CLASSiCALHD";
        let feo = "/d/x/classicalhd-sintel.2010.1080p.web.h264.mkv";
        assert_eq!(de(feo, Vino::Solo(uindex)), "Sintel (2010)");
        assert_eq!(de(feo, Vino::ConOtras(uindex)), "Sintel (2010)");
        assert_eq!(titulo(uindex), "Sintel (2010)", "lo mismo que en Descargas");
        assert_eq!(
            de(
                "/d/s/grupo-pioneer.one.s01e03.720p.mkv",
                Vino::ConOtras("Pioneer.One.S01.720p.WEB")
            ),
            "Pioneer One · T1 · E3"
        );
        // Sin nada que lo mejore, su nombre.
        let suyo = "/yo/Vídeos/Paseo en barca.mp4";
        assert_eq!(de(suyo, Vino::NoSeSabe), "Paseo en barca");
        assert_eq!(de(suyo, Vino::ConOtras("Vacaciones")), "Paseo en barca");
    }

    #[test]
    fn un_programa_se_llama_por_su_nombre_y_no_por_el_de_su_archivo() {
        for (nombre, clase, titulo, copia) in [
            (
                "openttd-15.3-windows-win64.exe",
                Category::Programas,
                "openttd 15.3 · Windows",
                "openttd 15.3 · Windows · 64 bits",
            ),
            (
                "OpenTTD 16.0 - macOS (amd64)",
                Category::Games,
                "OpenTTD 16.0 · macOS",
                "OpenTTD 16.0 · macOS · Intel",
            ),
            (
                "openttd-16.0-beta2-macos-universal.dmg",
                Category::Programas,
                "openttd 16.0 beta 2 · macOS",
                "openttd 16.0 beta 2 · macOS · universal",
            ),
            // De un sistema entero no se dice para qué es: es él.
            (
                "ubuntu-26.10-desktop-amd64.iso",
                Category::Programas,
                "ubuntu 26.10",
                "ubuntu-26.10-desktop-amd64.iso",
            ),
            // Un juego de consola conserva su nombre, con la versión que dice: es la copia que baja el botón.
            (
                "Faro del Norte [Switch] v1.2",
                Category::Games,
                "Faro del Norte [Switch] v1.2",
                "Faro del Norte [Switch] v1.2",
            ),
        ] {
            let r = resultado(nombre, SourceKind::Ed2k, clase, 1, 4);
            assert_eq!(de_resultado(&r), titulo);
            assert_eq!(de_copia(&r), copia);
        }
    }

    #[test]
    fn el_titulo_no_lleva_la_cola_del_archivo() {
        let limpio = "Autora - Obra (26.07.2018)";
        for nombre in [
            "Autora - Obra (26.07.2018) rq.mp4",
            "Autora - Obra (26.07.2018) 720p HQ",
        ] {
            assert_eq!(de_descarga("x", nombre, None), limpio);
            let ruta = format!("/d/{nombre}");
            assert_eq!(de_archivo(Path::new(&ruta), Vino::NoSeSabe, None), limpio);
        }
        // Lo que no es de un vídeo ni de una canción dice qué es.
        assert_eq!(titulo("Blender 5.2.dmg"), "Blender 5.2.dmg");
        assert_eq!(titulo("HD"), "HD");
    }

    #[test]
    fn una_cancion_encontrada_se_llama_como_se_llamara_al_bajarla() {
        for (nombre, titulo) in [
            ("musica-Ana-Rios-Marea-Alta.mp3", "Ana Rios Marea Alta"),
            (
                "muestrario - Ana_Rios_-_Marea_Alta.mp3",
                "muestrario - Ana Rios - Marea Alta",
            ),
            ("Jay-Z.mp3", "Jay-Z"),
        ] {
            let r = resultado(nombre, SourceKind::Ed2k, Category::Music, 1, 4);
            assert_eq!(de_resultado(&r), titulo);
        }
    }

    #[test]
    fn una_cancion_se_llama_como_dice_y_si_no_con_su_nombre_limpio() {
        let ruta = Path::new("/m/musica-Kevin-MacLeod-Canon-in-D-Major.mp3");
        let dice = |t| de_archivo(ruta, Vino::NoSeSabe, t);
        assert_eq!(dice(Some("Canon in D Major")), "Canon in D Major");
        let limpio = "Kevin MacLeod Canon in D Major";
        assert_eq!(dice(None), limpio);
        assert_eq!(dice(Some("  ")), limpio);
        let en_descargas = "/d/Música/musica-Kevin-MacLeod-Canon-in-D-Major";
        let nombre = "musica-Kevin-MacLeod-Canon-in-D-Major";
        assert_eq!(de_descarga("x", nombre, Some(en_descargas)), limpio);
        for (nombre, titulo) in [
            ("01 - Sueño.flac", "Sueño"),
            ("03.Dos_palabras.mp3", "Dos palabras"),
            ("12-Kevin-MacLeod-Canon.mp3", "Kevin MacLeod Canon"),
            ("1999.mp3", "1999"),
            ("7 anillos.mp3", "7 anillos"),
            ("02 Aria.flac", "Aria"),
            ("12.mp3", "12"),
            ("Jay-Z.mp3", "Jay-Z"),
            (
                "Music-Sounds-Better-With-You.mp3",
                "Music Sounds Better With You",
            ),
        ] {
            assert_eq!(de_cancion(Path::new(nombre)), titulo);
        }
    }

    #[test]
    fn se_sabe_que_clase_de_cosa_es() {
        for (nombre, ruta, clase) in [
            ("Metropolis (1927).mkv", None, Category::Movies),
            ("Sherlock Jr (1924)", None, Category::Movies),
            ("Silo.S03E04.1080p.WEB.h264", None, Category::Tv),
            ("Silo 4.mkv", Some("/b/Series/Silo 4.mkv"), Category::Tv),
            (
                "Nina Simone - Pastel Blues (1965) [FLAC]",
                None,
                Category::Music,
            ),
            (
                "Reproductor gratis.exe",
                Some("/b/Películas/x"),
                Category::Programas,
            ),
            ("Ubuntu 26.04 Desktop (arm64).iso", None, Category::Otros),
            (
                "Monkey Island",
                Some("/b/Juegos/Monkey Island"),
                Category::Games,
            ),
        ] {
            assert_eq!(leer(nombre, ruta).clase, clase, "{nombre}");
        }
    }

    #[test]
    fn de_una_descarga_se_sabe_que_obra_es() {
        let de = |n: &str, clase: &str| para_comparar(n, None, clase).expect("se sabe");
        let o = de("Metropolis (1927) Restored 1080p BluRay x265", "vídeo");
        assert_eq!(
            (o.titulo.as_str(), o.año, o.lineas),
            ("Metropolis", Some(1927), Some(1080))
        );
        let o = de("Silo.S03E04.1080p.WEB.h264", "vídeo");
        assert_eq!(
            (o.titulo.as_str(), o.temporada, o.episodio),
            ("Silo", Some(3), Some(4))
        );
        let o = de("Silo.S01E151.1080p.WEB.h264", "vídeo");
        assert_eq!((o.temporada, o.episodio), (Some(1), Some(151)));
        let o = de("Sintel.2010.2160p.Castellano.mkv", "vídeo");
        assert_eq!((o.lineas, o.idioma.as_deref()), (Some(2160), Some("es")));
        assert_eq!(
            de("Big Buck Bunny 1080p.mp4", "vídeo").titulo,
            "Big Buck Bunny"
        );
        assert!(de("OBS-Studio-33.0.3.dmg", "programa para Mac").programa);
        assert_eq!(
            para_comparar("Metropolis (1927) 1080p.srt", None, "otra cosa"),
            None
        );
    }

    #[test]
    fn el_nombre_se_limpia_y_la_calidad_se_dice_aparte() {
        let leida = leer("Metropolis.1927.Castellano.1080p.BluRay.x265-GRP", None);
        assert_eq!(leida.titulo, "Metropolis (1927)");
        assert_eq!(leida.como_viene, ["Muy buena · 1080p", "Castellano"]);
        for suelto in [
            "Sintel_Trailer.720p.DivX_Plus_HD.mkv",
            "Sintel_Trailer.720p.DivX_Plus_HD",
            "Sintel.Trailer.720p.mp4",
        ] {
            let leida = leer(suelto, None);
            assert_eq!(leida.titulo, "Sintel Trailer", "{suelto}");
            assert_eq!(leida.como_viene, ["Buena · 720p"], "{suelto}");
        }
        assert_eq!(
            titulo("Pioneros del cine S01E04 1080p WEB x265"),
            "Pioneros del cine · T1 · E4"
        );
    }

    /// Nombres como los que se comparten en eD2k: se lee la obra con su número, y lo demás va aparte.
    #[test]
    fn de_ed2k_se_lee_la_obra_y_no_los_corchetes() {
        let spiderman = "[Marvel] Ultimate Spiderman 01 - Duende 1 y 2 [v2][Abr.2006][72.73.USA][Panini][Comic][Spanish-Español][CRG].cbz";
        let leida = leer(spiderman, None);
        assert_eq!(leida.titulo, "Ultimate Spiderman 01 - Duende 1 y 2");
        assert_eq!(leida.como_viene, ["Marvel", "Panini", "Castellano"]);
        assert_eq!(leida.clase, Category::Libros);
        // Bajando, terminado y en la Biblioteca se llama igual.
        assert_eq!(leer(spiderman, Some("/yo/Libros")).titulo, leida.titulo);
        let ruta = Path::new("/yo/Libros").join(spiderman);
        assert_eq!(de_archivo(&ruta, Vino::NoSeSabe, None), leida.titulo);
        assert_eq!(de_archivo(&ruta, Vino::Solo(spiderman), None), leida.titulo);
        for (nombre, esperado) in [
            (
                "Los Simpson 12x03 [DVDRip][Spanish][www.ejemplo.com].avi",
                "Los Simpson · T12 · E3",
            ),
            (
                "[DVDRip.Spanish] Perdidos 1x05 - Conejo blanco.avi",
                "Perdidos · T1 · E5",
            ),
            (
                "Cuentame.como.paso.3x04.[HDTV.XviD].[www.ejemplo.com].avi",
                "Cuentame como paso · T3 · E4",
            ),
            (
                "El Laberinto Del Fauno [DVDRip][Spanish].avi",
                "El Laberinto Del Fauno",
            ),
            (
                "El dia de la bestia (1995) [DVDRip] [Spanish] [Grupo].avi",
                "El dia de la bestia (1995)",
            ),
            ("[REC] (2007) [DVDRip][Spanish].avi", "[REC] (2007)"),
            ("[REC] (2007).mkv", "[REC] (2007)"),
        ] {
            assert_eq!(leer(nombre, None).titulo, esperado, "{nombre}");
            // En la Biblioteca se lee sin su extensión.
            let ruta = Path::new("/yo/Cine").join(nombre);
            let suyo = de_archivo(&ruta, Vino::NoSeSabe, None);
            assert_eq!(suyo, esperado, "{nombre}, en la Biblioteca");
            let lectura = crate::biblioteca::Lectura::de(&ruta, false, &[]);
            assert_eq!(lectura.titulo, esperado, "{nombre}, en su lista");
        }
    }

    #[test]
    fn lo_que_no_se_reconoce_se_queda_como_esta() {
        for igual in [
            "ubuntu-26.04-desktop-arm64.iso",
            "Fotos (2019) Roma",
            "Informe (2023) final.pdf",
            "OBS 30.2.1",
            "720p.mkv",
            "Sintel.720p.srt",
        ] {
            assert_eq!(titulo(igual), igual);
        }
        assert_eq!(titulo("Big Buck Bunny 1080p.mp4"), "Big Buck Bunny");
        let programa = "Blender 4.2 (2024) 1080p";
        assert_eq!(leer(programa, Some("/b/Programas")).titulo, programa);
        // Los subtítulos no son la película.
        let suyos = "Metropolis (1927) 1080p.srt";
        assert_eq!(titulo(suyos), suyos);
    }

    #[test]
    fn el_idioma_se_dice_aunque_no_se_sepa_que_obra_es() {
        let como = |nombre| leer(nombre, None).como_viene.clone();
        assert_eq!(como("vacaciones_en_roma_Castellano.zip"), ["Castellano"]);
        assert!(como("vacaciones_en_roma.zip").is_empty());
        assert!(como("vacaciones.FRENCH.zip").is_empty(), "no se sabe cuál");
        assert!(como("Exitos_Latino_2020.mp3").is_empty(), "es su estilo");
    }
}
