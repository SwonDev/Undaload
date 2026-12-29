//! Las señas de lo que se pide: cómo se llama, de quién es, de qué año, qué versión, para qué ordenador… dichas de
//! cualquier manera, en español, inglés o chino. Con esto se decide si lo que llega es lo que se pedía.
//!
//! El nombre de lo que se busca no se adivina aquí: en «me llamo Julia y quiero leer La isla del tesoro» lo separa el
//! modelo, y a la red no sale la frase. Solo se da por nombre lo que va entre comillas.

use crate::category::Category;
use crate::errata::distancia;
use crate::programa::Sistema;
use crate::rank::{self, plegar};

/// Qué tiene que ver lo que se pide con lo que se nombra.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Relacion {
    /// Es eso.
    #[default]
    Eso,
    /// La obra de la que sale: «el libro en que se basa…».
    EnQueSeBasa,
    /// Lo más reciente de alguien, o su última versión.
    LoUltimo,
    /// Algo que se le parezca.
    Parecido,
    /// Algo que sirva para eso.
    QueSirvaPara,
}

/// Lo que se ha dicho de lo que se quiere.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Senas {
    /// Lo que se nombra, si va entre comillas.
    pub citado: Option<String>,
    /// A quién se cita detrás: «…, de Clarín», «by Edgar Allan Poe». Puede ser quien sale en ella.
    pub autor: Option<String>,
    /// Lo que sigue al último «de», por si es quien la hizo: «el maquinista de la general de buster keaton». Puede ser
    /// parte del nombre: solo sirve para cotejarlo con lo que conste.
    pub quiza_de: Option<String>,
    /// La obra de la que se parte, si se pide aquella en la que se basa.
    pub parte_de: Option<String>,
    /// De qué año. Son dos si se dice «la del 22».
    pub años: Vec<u16>,
    /// De qué clase.
    pub clase: Option<Category>,
    /// Temporada.
    pub temporada: Option<u32>,
    /// Capítulo.
    pub capitulo: Option<u32>,
    /// Versión, tal como se dice: «26.04».
    pub version: Option<String>,
    /// Idioma, por su código.
    pub idioma: Option<&'static str>,
    /// Líneas de la imagen.
    pub lineas: Option<u32>,
    /// Lo más que puede ocupar.
    pub max_bytes: Option<u64>,
    /// En qué acaba el archivo.
    pub extension: Option<&'static str>,
    /// Con permiso de su autor: software libre.
    pub libre: bool,
    /// Para qué ordenador.
    pub sistema: Option<Sistema>,
    /// Qué tiene que ver con lo que se nombra.
    pub relacion: Relacion,
    /// Pide que se mire más.
    pub a_fondo: bool,
}

/// Una palabra: como se escribió, llana, y si detrás lleva una coma o un punto.
struct Palabra<'a> {
    escrita: &'a str,
    llana: String,
    corta: bool,
    usada: bool,
}

const DE_EXTENSION: [(&str, Category); 13] = [
    ("epub", Category::Libros),
    ("pdf", Category::Libros),
    ("mobi", Category::Libros),
    ("azw3", Category::Libros),
    ("cbz", Category::Libros),
    ("mp3", Category::Music),
    ("flac", Category::Music),
    ("ogg", Category::Music),
    ("gguf", Category::Modelos),
    ("safetensors", Category::Modelos),
    ("dmg", Category::Programas),
    ("iso", Category::Programas),
    ("apk", Category::Android),
];

/// Cómo se nombra cada clase, en singular y en plural.
const DE_CLASE: [(&str, Category); 50] = [
    ("pelicula", Category::Movies),
    ("peliculas", Category::Movies),
    ("peli", Category::Movies),
    ("pelis", Category::Movies),
    ("corto", Category::Movies),
    ("cortometraje", Category::Movies),
    ("largometraje", Category::Movies),
    ("documental", Category::Movies),
    ("movie", Category::Movies),
    ("film", Category::Movies),
    ("short", Category::Movies),
    ("serie", Category::Tv),
    ("series", Category::Tv),
    ("temporada", Category::Tv),
    ("season", Category::Tv),
    ("capitulo", Category::Tv),
    ("episodio", Category::Tv),
    ("episode", Category::Tv),
    ("anime", Category::Anime),
    ("libro", Category::Libros),
    ("libros", Category::Libros),
    ("novela", Category::Libros),
    ("novelas", Category::Libros),
    ("cuento", Category::Libros),
    ("ebook", Category::Libros),
    ("book", Category::Libros),
    ("books", Category::Libros),
    ("novel", Category::Libros),
    ("comic", Category::Libros),
    ("audiolibro", Category::Libros),
    ("audiobook", Category::Libros),
    ("juego", Category::Games),
    ("juegos", Category::Games),
    ("videojuego", Category::Games),
    ("game", Category::Games),
    ("programa", Category::Programas),
    ("programas", Category::Programas),
    ("aplicacion", Category::Programas),
    ("app", Category::Programas),
    ("software", Category::Programas),
    ("program", Category::Programas),
    ("cancion", Category::Music),
    ("canciones", Category::Music),
    ("musica", Category::Music),
    ("disco", Category::Music),
    ("album", Category::Music),
    ("song", Category::Music),
    ("music", Category::Music),
    ("modelo", Category::Modelos),
    ("model", Category::Modelos),
];

const IDIOMAS: [(&str, &str); 38] = [
    ("espanol", "es"),
    ("castellano", "es"),
    ("latino", "es"),
    ("spanish", "es"),
    ("ingles", "en"),
    ("english", "en"),
    ("frances", "fr"),
    ("french", "fr"),
    ("aleman", "de"),
    ("german", "de"),
    ("italiano", "it"),
    ("italian", "it"),
    ("portugues", "pt"),
    ("portuguese", "pt"),
    ("japones", "ja"),
    ("japanese", "ja"),
    ("chino", "zh"),
    ("chinese", "zh"),
    ("ruso", "ru"),
    ("russian", "ru"),
    ("arabe", "ar"),
    ("arabic", "ar"),
    ("catalan", "ca"),
    ("gallego", "gl"),
    ("galician", "gl"),
    ("euskera", "eu"),
    ("vasco", "eu"),
    ("basque", "eu"),
    ("latin", "la"),
    ("esperanto", "eo"),
    ("coreano", "ko"),
    ("korean", "ko"),
    ("holandes", "nl"),
    ("dutch", "nl"),
    ("polaco", "pl"),
    ("polish", "pl"),
    ("sueco", "sv"),
    ("swedish", "sv"),
];

/// Con lo que se habla a quien busca. Solo sobran al principio: «Quiero ser» es un título.
const DE_PEDIR: [&str; 77] = [
    "oye",
    "hola",
    "porfa",
    "por",
    "favor",
    "a",
    "ver",
    "si",
    "me",
    "puedes",
    "podrias",
    "busca",
    "buscame",
    "buscar",
    "busco",
    "encuentra",
    "encuentrame",
    "baja",
    "bajame",
    "bajar",
    "descarga",
    "descargame",
    "descargar",
    "consigue",
    "consigueme",
    "ponme",
    "pon",
    "poner",
    "quiero",
    "querria",
    "quisiera",
    "necesito",
    "jugar",
    "al",
    "leer",
    "escuchar",
    "oir",
    "probar",
    "instala",
    "instalame",
    "instalar",
    "trae",
    "traeme",
    "dame",
    "hay",
    "algun",
    "tienes",
    "please",
    "hey",
    "hi",
    "can",
    "could",
    "you",
    "get",
    "find",
    "i",
    "want",
    "wanna",
    "would",
    "like",
    "need",
    "watch",
    "read",
    "play",
    "listen",
    "to",
    "download",
    "give",
    "looking",
    "for",
    "im",
    "do",
    "have",
    "is",
    "there",
    "some",
    "any",
];

const ARTICULOS: [&str; 14] = [
    "el", "la", "los", "las", "un", "una", "unos", "unas", "the", "a", "an", "lo", "ese", "esa",
];

const ORDINALES: [(&str, u32); 22] = [
    ("primera", 1),
    ("primer", 1),
    ("primero", 1),
    ("first", 1),
    ("segunda", 2),
    ("segundo", 2),
    ("second", 2),
    ("tercera", 3),
    ("tercer", 3),
    ("tercero", 3),
    ("third", 3),
    ("cuarta", 4),
    ("cuarto", 4),
    ("fourth", 4),
    ("quinta", 5),
    ("quinto", 5),
    ("fifth", 5),
    ("sexta", 6),
    ("sexto", 6),
    ("sixth", 6),
    ("septima", 7),
    ("octava", 8),
];

/// Lee una petición.
#[must_use]
pub fn leer(dicho: &str) -> Senas {
    if es_chino(dicho) {
        return en_chino(dicho);
    }
    let mut p: Vec<Palabra<'_>> = dicho
        .split_whitespace()
        .filter_map(|escrita| {
            let limpia =
                escrita.trim_matches(|c: char| !c.is_alphanumeric() && c != '+' && c != '#');
            (!limpia.is_empty()).then(|| Palabra {
                escrita: limpia,
                llana: plegar(limpia).to_lowercase(),
                corta: escrita.ends_with([',', ';', ':'])
                    || escrita.ends_with('.') && limpia.len() > 3,
                usada: false,
            })
        })
        .collect();
    let mut s = Senas {
        // Lo que va entre comillas es el nombre, diga lo que diga.
        citado: entre_comillas(dicho),
        ..Senas::default()
    };
    a_fondo(&mut p, &mut s);
    relacion(&mut p, &mut s);
    tamano(&mut p, &mut s);
    imagen(&mut p, &mut s);
    numeracion(&mut p, &mut s);
    ano(&mut p, &mut s);
    version(&mut p, &mut s);
    idioma(&mut p, &mut s);
    sistema(&mut p, &mut s);
    clase(&mut p, &mut s);
    s.autor = autor(&p);
    s.quiza_de = quiza_de(&p);
    if s.relacion == Relacion::EnQueSeBasa {
        s.parte_de = parte_de(&p);
    }
    // «Para leer», «quiero jugar a…»: el verbo también lo dice.
    let verbo = |x: &Palabra<'_>| match x.llana.as_str() {
        "leer" | "read" => Some(Category::Libros),
        "escuchar" | "oir" | "listen" => Some(Category::Music),
        "jugar" => Some(Category::Games),
        _ => None,
    };
    s.clase = s
        .clase
        .or_else(|| p.iter().filter(|x| !x.usada).find_map(verbo))
        .or_else(|| dice_que_es_cine(&p).then_some(Category::Movies));
    s
}

impl Senas {
    /// Las mismas sin lo que en realidad era parte del nombre: el 2049 de «Blade Runner 2049» no es de cuándo es.
    #[must_use]
    pub fn sin_lo_del_nombre(mut self, nombre: &str) -> Self {
        let palabras = rank::tokens(nombre);
        let sola = palabras.len() == 1;
        // «Nosferatu 1922» sí es un nombre y su año, si lo da quien separa el nombre de lo demás.
        self.años
            .retain(|a| !(sola && palabras[0] == a.to_string()));
        if self.version.as_deref().is_some_and(|v| nombre == v) {
            self.version = None;
        }
        self
    }
}

fn entre_comillas(texto: &str) -> Option<String> {
    for (abre, cierra) in [
        ('«', '»'),
        ('“', '”'),
        ('"', '"'),
        ('《', '》'),
        ('「', '」'),
    ] {
        let Some((_, resto)) = texto.split_once(abre) else {
            continue;
        };
        if let Some((dentro, _)) = resto.split_once(cierra)
            && !dentro.trim().is_empty()
        {
            return Some(dentro.trim().to_owned());
        }
    }
    None
}

/// Marca como usadas las que casan con el patrón a partir de `i`. Una palabra larga admite una letra cambiada.
fn casa(p: &[Palabra<'_>], i: usize, patron: &[&str]) -> bool {
    p.len() >= i + patron.len()
        && patron.iter().zip(&p[i..]).all(|(a, b)| {
            !b.usada
                && (*a == b.llana
                    || a.len() > 5 && b.llana.len() > 4 && distancia(a, &b.llana) == 1)
        })
}

fn usar(p: &mut [Palabra<'_>], desde: usize, cuantas: usize) {
    for x in p.iter_mut().skip(desde).take(cuantas) {
        x.usada = true;
    }
}

/// Busca un patrón en cualquier sitio, lo gasta y dice dónde estaba.
fn gastar(p: &mut [Palabra<'_>], patron: &[&str]) -> Option<usize> {
    let i = (0..p.len()).find(|&i| casa(p, i, patron))?;
    usar(p, i, patron.len());
    Some(i)
}

fn a_fondo(p: &mut [Palabra<'_>], s: &mut Senas) {
    const COMO: [&[&str]; 8] = [
        &["busca", "mas", "a", "fondo"],
        &["buscar", "mas", "a", "fondo"],
        &["mas", "a", "fondo"],
        &["a", "fondo"],
        &["en", "profundidad"],
        &["search", "deeper"],
        &["dig", "deeper"],
        &["look", "harder"],
    ];
    s.a_fondo = COMO.iter().any(|c| gastar(p, c).is_some());
}

fn relacion(p: &mut [Palabra<'_>], s: &mut Senas) {
    // «El libro en el que se basa X», «the novel X is based on».
    const BASE: [&[&str]; 15] = [
        &["en", "el", "que", "se", "basa"],
        &["en", "la", "que", "se", "basa"],
        &["en", "que", "se", "basa"],
        &["en", "el", "que", "esta", "basada"],
        &["en", "la", "que", "esta", "basada"],
        &["en", "el", "que", "esta", "basado"],
        &["en", "que", "esta", "basada"],
        &["en", "el", "que", "se", "inspira"],
        &["en", "la", "que", "se", "inspira"],
        &["en", "que", "se", "inspira"],
        &["del", "que", "sale"],
        &["is", "based", "on"],
        &["was", "based", "on"],
        &["is", "based", "off"],
        &["that", "inspired"],
    ];
    if BASE.iter().any(|b| gastar(p, b).is_some()) {
        s.relacion = Relacion::EnQueSeBasa;
        return;
    }
    const PARECIDO: [&[&str]; 13] = [
        &["algo", "como"],
        &["algo", "parecido", "a"],
        &["algo", "parecido", "al"],
        &["algo", "del", "estilo", "de"],
        &["juego", "como"],
        &["libro", "como"],
        &["pelicula", "como"],
        &["parecido", "a"],
        &["parecida", "a"],
        &["something", "like"],
        &["game", "like"],
        &["similar", "to"],
        &["alternativa", "a"],
    ];
    if PARECIDO.iter().any(|b| {
        let hay = (0..p.len()).find(|&i| casa(p, i, b));
        // La clase que haya dentro se lee después.
        hay.inspect(|&i| usar(p, i + 1, b.len() - 1)).is_some()
    }) {
        s.relacion = Relacion::Parecido;
        return;
    }
    const ULTIMO: [&[&str]; 14] = [
        &["la", "ultima", "version", "de"],
        &["ultima", "version", "de"],
        &["ultima", "version", "del"],
        &["latest", "version", "of"],
        &["newest", "version", "of"],
        &["lo", "ultimo", "de"],
        &["lo", "mas", "nuevo", "de"],
        &["lo", "nuevo", "de"],
        &["lo", "mas", "reciente", "de"],
        &["the", "latest", "from"],
        &["the", "latest", "by"],
        &["the", "newest", "from"],
        &["latest", "from"],
        &["latest", "by"],
    ];
    if ULTIMO.iter().any(|b| gastar(p, b).is_some()) {
        s.relacion = Relacion::LoUltimo;
        return;
    }
    // «Un programa para editar fotos», «an app to record my screen»: una clase, un nexo y un verbo.
    let nexo = (0..p.len()).find(|&i| {
        let verbo = p.get(i + 1).is_some_and(|v| {
            let v = v.llana.as_str();
            v.len() > 3 && ["ar", "er", "ir"].iter().any(|f| v.ends_with(f)) || p[i].llana == "to"
        });
        let de_antes = p[..i].iter().rev().take(4).any(|x| {
            matches!(
                clase_de(&x.llana),
                Some(Category::Programas | Category::Games | Category::Modelos)
            ) || x.llana == "algo"
                || x.llana == "something"
        });
        verbo && de_antes && matches!(p[i].llana.as_str(), "para" | "to" | "que")
    });
    if nexo.is_some() {
        s.relacion = Relacion::QueSirvaPara;
    }
}

fn unidad(palabra: &str) -> Option<u64> {
    Some(match palabra {
        "gb" | "gib" | "giga" | "gigas" | "gigabytes" => 1_000_000_000,
        "mb" | "mib" | "mega" | "megas" | "megabytes" => 1_000_000,
        _ => return None,
    })
}

fn tamano(p: &mut [Palabra<'_>], s: &mut Senas) {
    const TOPE: [&str; 14] = [
        "menos", "pase", "pasen", "hasta", "maximo", "max", "tope", "under", "below", "less",
        "most", "exceda", "supere", "than",
    ];
    for i in 0..p.len() {
        let llana = p[i].llana.replace(',', ".");
        let corte = llana
            .find(|c: char| !c.is_ascii_digit() && c != '.')
            .unwrap_or(llana.len());
        let Ok(cifra) = llana[..corte].parse::<f64>() else {
            continue;
        };
        let (por, usadas) = if let Some(u) = unidad(&llana[corte..]) {
            (u, 1)
        } else if let Some(u) = p
            .get(i + 1)
            .filter(|_| corte == llana.len())
            .and_then(|x| unidad(&x.llana))
        {
            (u, 2)
        } else {
            continue;
        };
        let antes = i.saturating_sub(4);
        let detras = p
            .iter()
            .skip(i + usadas)
            .take(2)
            .any(|x| x.llana == "menos" || x.llana == "less");
        let Some(desde) = (antes..i).find(|&j| TOPE.contains(&p[j].llana.as_str())) else {
            if detras {
                s.max_bytes = Some((cifra * por as f64) as u64);
                usar(p, i, usadas + 2);
            }
            continue;
        };
        s.max_bytes = Some((cifra * por as f64) as u64);
        // «Que no pase de», «que ocupe menos de», «de menos de».
        let mut desde = desde;
        while desde > 0
            && matches!(
                p[desde - 1].llana.as_str(),
                "que" | "no" | "ocupe" | "pese" | "de" | "at" | "con" | "como"
            )
        {
            desde -= 1;
        }
        usar(p, desde, i + usadas - desde);
        return;
    }
}

fn imagen(p: &mut [Palabra<'_>], s: &mut Senas) {
    for i in 1..p.len() {
        let lineas = match p[i].llana.as_str() {
            "4k" | "2160p" | "uhd" => 2160,
            "1080p" | "1080" | "fullhd" => 1080,
            "720p" => 720,
            "hd" if p[i - 1].llana == "full" => 1080,
            _ => continue,
        };
        s.lineas = Some(lineas);
        let nexo = matches!(p[i - 1].llana.as_str(), "en" | "in" | "a" | "full");
        let desde = if nexo { i - 1 } else { i };
        usar(p, desde, i + 1 - desde);
        return;
    }
}

/// «s01e02», «1x02», «temporada 3», «el primer capítulo».
fn numeracion(p: &mut [Palabra<'_>], s: &mut Senas) {
    let cifra = |t: &str| (t.len() <= 3).then(|| t.parse::<u32>().ok()).flatten();
    for i in 0..p.len() {
        let llana = p[i].llana.clone();
        let junto = llana
            .strip_prefix('s')
            .and_then(|r| r.split_once('e'))
            .or_else(|| llana.split_once('x'))
            .and_then(|(t, e)| Some((cifra(t)?, cifra(e)?)));
        if let Some((t, e)) = junto {
            (s.temporada, s.capitulo) = (Some(t), Some(e));
            usar(p, i, 1);
            continue;
        }
        let de_temporada = matches!(llana.as_str(), "temporada" | "season");
        if !de_temporada && !matches!(llana.as_str(), "capitulo" | "cap" | "episodio" | "episode") {
            continue;
        }
        let detras = p.get(i + 1).and_then(|x| cifra(&x.llana));
        let delante = i.checked_sub(1).and_then(|j| {
            let suya = ORDINALES.iter().find(|(o, _)| *o == p[j].llana);
            suya.map(|(_, n)| *n)
        });
        let Some(n) = detras.or(delante) else {
            continue;
        };
        if de_temporada {
            s.temporada = Some(n);
        } else {
            s.capitulo = Some(n);
        }
        s.clase.get_or_insert(Category::Tv);
        if detras.is_some() {
            usar(p, i, 2);
        } else {
            usar(p, i - 1, 2);
        }
    }
}

/// «La de los sesenta», «from the 60s», «los años 20»: cualquiera de esos diez años.
fn decada(llana: &str) -> Option<u16> {
    const DICHAS: [(&str, &str, u16); 8] = [
        ("veinte", "twenties", 20),
        ("treinta", "thirties", 30),
        ("cuarenta", "forties", 40),
        ("cincuenta", "fifties", 50),
        ("sesenta", "sixties", 60),
        ("setenta", "seventies", 70),
        ("ochenta", "eighties", 80),
        ("noventa", "nineties", 90),
    ];
    if let Some((_, _, n)) = DICHAS.iter().find(|(a, b, _)| [*a, *b].contains(&llana)) {
        return Some(1900 + n);
    }
    let cifras = llana.strip_suffix('s').unwrap_or(llana);
    let n = cifras.parse::<u16>().ok().filter(|n| n % 10 == 0)?;
    match cifras.len() {
        2 if n >= 20 => Some(1900 + n),
        4 if (1900..2030).contains(&n) && cifras.len() < llana.len() => Some(n),
        _ => None,
    }
}

fn ano(p: &mut [Palabra<'_>], s: &mut Senas) {
    // Hace falta decirlo entero, «de los sesenta»: suelto puede ser parte del nombre.
    let de_diez = (2..p.len()).find_map(|i| {
        let nexo = matches!(p[i - 1].llana.as_str(), "los" | "the" | "anos");
        let antes = matches!(p[i - 2].llana.as_str(), "de" | "from" | "los");
        let suya = decada(&p[i].llana).filter(|_| nexo && antes && !p[i].usada)?;
        let sigue = i > 2 && p[i - 2].llana == "los" && p[i - 3].llana == "de";
        Some((if sigue { i - 3 } else { i - 2 }, i, suya))
    });
    if let Some((desde, i, primero)) = de_diez {
        s.años = (primero..primero + 10).collect();
        usar(p, desde, i + 1 - desde);
        return;
    }
    let nexo = |t: &str| matches!(t, "de" | "del" | "from" | "in" | "version" | "ano" | "year");
    for i in 1..p.len() {
        let llana = p[i].llana.as_str();
        if p[i].usada || !llana.bytes().all(|b| b.is_ascii_digit()) {
            continue;
        }
        let Ok(n) = llana.parse::<u16>() else {
            continue;
        };
        let con_nexo = nexo(&p[i - 1].llana);
        let suyos = match llana.len() {
            4 if (1880..=2039).contains(&n) => vec![n],
            // «La del 22».
            2 if p[i - 1].llana == "del" => vec![1900 + n, 2000 + n],
            _ => continue,
        };
        s.años = suyos;
        let mut desde = if con_nexo { i - 1 } else { i };
        // «La versión de 1931», «la del 22»: lo de delante tampoco es título.
        while desde > 0
            && con_nexo
            && (nexo(&p[desde - 1].llana)
                || desde > 1
                    && p[desde - 2].corta
                    && ARTICULOS.contains(&p[desde - 1].llana.as_str()))
        {
            desde -= 1;
        }
        usar(p, desde, i + 1 - desde);
        return;
    }
}

/// «26.04», «v4.2», «versión 14».
fn version(p: &mut [Palabra<'_>], s: &mut Senas) {
    for i in 1..p.len() {
        if p[i].usada {
            continue;
        }
        let llana = p[i].llana.trim_start_matches('v');
        let cifras = !llana.is_empty() && llana.bytes().all(|b| b.is_ascii_digit() || b == b'.');
        let con_uve = llana.len() < p[i].llana.len();
        let dicha = p[i - 1].llana == "version";
        if cifras && (llana.contains('.') || con_uve || dicha) {
            s.version = Some(llana.to_owned());
            let desde = if dicha { i - 1 } else { i };
            usar(p, desde, i + 1 - desde);
            return;
        }
    }
}

fn idioma(p: &mut [Palabra<'_>], s: &mut Senas) {
    for i in 1..p.len() {
        let Some((_, codigo)) = IDIOMAS.iter().find(|(n, _)| *n == p[i].llana) else {
            continue;
        };
        let antes = p[i - 1].llana.as_str();
        // «Curso de español» habla del idioma; «en latín» o «al castellano» dicen en cuál se quiere.
        let ultima = i + 1 == p.len() && !matches!(antes, "de" | "el" | "of" | "the");
        let dicho = matches!(antes, "en" | "al" | "in" | "into");
        let version = p
            .get(i + 1)
            .is_some_and(|x| matches!(x.llana.as_str(), "version" | "dub" | "edition"));
        if p[i].usada || !(dicho || ultima || version) {
            continue;
        }
        s.idioma = Some(codigo);
        let mut desde = if dicho { i - 1 } else { i };
        while desde > 0
            && matches!(
                p[desde - 1].llana.as_str(),
                "doblada" | "doblado" | "traducida" | "traducido" | "dubbed" | "version"
            )
        {
            desde -= 1;
        }
        usar(p, desde, i + 1 - desde + usize::from(version));
        return;
    }
}

/// Una consola y cuántas palabras lleva su nombre: «play 5», «ps5», «game boy».
fn consola(llana: &str, sigue: Option<&str>) -> Option<(&'static str, usize)> {
    let play = |n: &str| {
        Some(match n {
            "1" => "PlayStation",
            "2" => "PS2",
            "3" => "PS3",
            "4" => "PS4",
            "5" => "PS5",
            _ => return None,
        })
    };
    if matches!(llana, "play" | "playstation") {
        let con_numero = sigue.and_then(play).map(|c| (c, 2));
        return con_numero.or(Some(("PlayStation", 1)));
    }
    if let Some(cual) = llana.strip_prefix("ps").and_then(play) {
        return Some((cual, 1));
    }
    Some(match (llana, sigue) {
        ("psp", _) => ("PSP", 1),
        ("xbox", Some("360" | "one" | "series")) => ("Xbox", 2),
        ("xbox", _) => ("Xbox", 1),
        ("switch", _) => ("Switch", 1),
        ("nintendo", Some("switch")) => ("Switch", 2),
        ("nintendo", Some("64")) => ("Nintendo 64", 2),
        ("nintendo", Some("ds")) => ("DS", 2),
        ("wii", _) => ("Wii", 1),
        ("gameboy", _) => ("Game Boy", 1),
        ("game", Some("boy")) => ("Game Boy", 2),
        _ => return None,
    })
}

fn sistema(p: &mut [Palabra<'_>], s: &mut Senas) {
    for i in 1..p.len() {
        let sigue = p.get(i + 1).map(|x| x.llana.as_str());
        let (cual, largo) = match p[i].llana.as_str() {
            "mac" | "macos" | "macbook" | "osx" => (Sistema::Mac, 1),
            "windows" => (Sistema::Windows, 1),
            "linux" => (Sistema::Linux, 1),
            "android" => (Sistema::Android, 1),
            "iphone" | "ipad" | "ios" => (Sistema::Ios, 1),
            otra => match consola(otra, sigue) {
                Some((c, largo)) => (Sistema::Maquina(c), largo),
                None => continue,
            },
        };
        let de_consola = matches!(cual, Sistema::Maquina(_));
        // Hay que decir que es para él: «Linux Mint» y «Android Studio» son nombres.
        let nexo = (i.saturating_sub(4)..i)
            .rev()
            .find(|&j| matches!(p[j].llana.as_str(), "para" | "for" | "on" | "en"));
        let solo_relleno = nexo.is_some_and(|j| {
            p[j + 1..i].iter().all(|x| {
                ARTICULOS.contains(&x.llana.as_str())
                    || matches!(
                        x.llana.as_str(),
                        "mi" | "my"
                            | "este"
                            | "this"
                            | "movil"
                            | "telefono"
                            | "ordenador"
                            | "phone"
                    )
            })
        });
        // «Pulsa play» no es para ninguna consola: de esas hay que decir que es para ella.
        let ultima = i + 1 == p.len() && cual != Sistema::Linux && !de_consola;
        let Some(desde) = nexo.filter(|_| solo_relleno).or(ultima.then_some(i)) else {
            continue;
        };
        s.sistema = Some(cual);
        usar(p, desde, i + largo - desde);
        return;
    }
}

fn clase_de(llana: &str) -> Option<Category> {
    let tal_cual = DE_CLASE.iter().find(|(n, _)| *n == llana);
    let casi = || {
        DE_CLASE
            .iter()
            .find(|(n, _)| n.len() > 5 && llana.len() > 5 && distancia(n, llana) == 1)
    };
    tal_cual.or_else(casi).map(|(_, c)| *c)
}

fn clase(p: &mut [Palabra<'_>], s: &mut Senas) {
    for i in 0..p.len() {
        if let Some((ext, c)) = DE_EXTENSION.iter().find(|(e, _)| *e == p[i].llana)
            && !p[i].usada
            && (i > 0 || p.len() > 1)
        {
            s.extension = Some(ext);
            s.clase.get_or_insert(*c);
            let nexo = i > 0
                && matches!(
                    p[i - 1].llana.as_str(),
                    "en" | "in" | "as" | "an" | "un" | "formato"
                );
            let desde = if nexo { i - 1 } else { i };
            usar(p, desde, i + 1 - desde);
        }
        let dice_libre = match p[i].llana.as_str() {
            "libre" | "libres" | "opensource" => 1,
            "open" if p.get(i + 1).is_some_and(|x| x.llana == "source") => 2,
            "codigo" if p.get(i + 1).is_some_and(|x| x.llana == "abierto") => 2,
            "gratis" | "gratuito" | "gratuita" => {
                usar(p, i, 1);
                continue;
            }
            _ => continue,
        };
        s.libre = true;
        usar(p, i, dice_libre);
    }
    // La clase va delante de lo que se nombra: «la peli esa de…». «El libro de la selva» es un título entero.
    let primera = p.iter().position(|x| {
        !x.usada && !DE_PEDIR.contains(&x.llana.as_str()) && !ARTICULOS.contains(&x.llana.as_str())
    });
    let Some(i) = primera else { return };
    let Some(suya) = clase_de(&p[i].llana) else {
        // «… , el libro de Wells», «… , the blender short».
        let detras = (1..p.len()).find(|&j| {
            (p[j - 1].corta || j > 1 && p[j - 2].corta || j + 1 == p.len())
                && !p[j].usada
                && clase_de(&p[j].llana).is_some()
        });
        if let Some(j) = detras {
            s.clase = s.clase.or(clase_de(&p[j].llana));
            usar(p, j, 1);
        }
        return;
    };
    let sigue = p.get(i + 1).map(|x| x.llana.clone());
    let sigue = sigue.as_deref();
    let cualquiera = i > 0
        && matches!(
            p[i - 1].llana.as_str(),
            "un" | "una" | "algun" | "alguna" | "otro" | "otra"
        );
    if s.relacion == Relacion::Eso
        && matches!(sigue, Some("de" | "del"))
        && !cualquiera
        && !p.iter().any(|x| x.corta)
    {
        // Puede ser parte del nombre: se apunta la clase y se deja donde está.
        if matches!(suya, Category::Libros | Category::Games) {
            return;
        }
    }
    s.clase = Some(match s.clase {
        // Lo que dice el formato manda: «un modelo en gguf».
        Some(c) if s.extension.is_some() => c,
        _ => suya,
    });
    usar(p, i, 1);
    if matches!(
        sigue,
        Some("esa" | "ese" | "muda" | "llamada" | "llamado" | "called" | "que")
    ) {
        usar(p, i + 1, 1);
    }
}

/// A quién se cita: «, de Clarín», «, la de Cary Grant», «, el libro de Wells», «by Edgar Allan Poe».
fn autor(p: &[Palabra<'_>]) -> Option<String> {
    const CABEN: usize = 3;
    let nombre = |desde: usize| {
        let mut suyas = Vec::new();
        for x in p.iter().skip(desde).take(CABEN) {
            if x.usada
                || matches!(
                    x.llana.as_str(),
                    "y" | "and" | "de" | "en" | "in" | "for" | "to" | "para"
                )
            {
                break;
            }
            suyas.push(x);
            if x.corta {
                break;
            }
        }
        // «El de los trenes» no es de nadie: un nombre va con mayúscula o es una sola palabra.
        let propio = suyas.first().is_some_and(|x| {
            !ARTICULOS.contains(&x.llana.as_str())
                && (x.escrita.starts_with(char::is_uppercase) || suyas.len() == 1)
        });
        propio.then(|| {
            suyas
                .iter()
                .map(|x| x.escrita)
                .collect::<Vec<_>>()
                .join(" ")
        })
    };
    let by = p.iter().position(|x| x.llana == "by" && !x.usada);
    if let Some(quien) = by.and_then(|i| nombre(i + 1)) {
        return Some(quien);
    }
    let coma = p.iter().position(|x| x.corta)?;
    // Entre la coma y el «de» caben un artículo y una palabra: «la antigua de Fritz Lang».
    let nexo = (coma + 1..p.len()).take(3).find(|&i| p[i].llana == "de")?;
    let entre = &p[coma + 1..nexo];
    let vale = entre.len() < 2 || ARTICULOS.contains(&entre[0].llana.as_str());
    nombre(nexo + 1).filter(|_| vale)
}

fn quiza_de(p: &[Palabra<'_>]) -> Option<String> {
    let une = |x: &Palabra<'_>| matches!(x.llana.as_str(), "de" | "by") && !x.usada;
    let i = p.iter().rposition(une)?;
    let detras: Vec<&str> = p[i + 1..]
        .iter()
        .take_while(|x| !x.usada)
        .map(|x| x.escrita)
        .collect();
    let de_titulo = p
        .get(i + 1)
        .is_none_or(|x| ARTICULOS.contains(&x.llana.as_str()));
    (!de_titulo && (1..=3).contains(&detras.len())).then(|| detras.join(" "))
}

/// «…, la original en blanco y negro», «…, la muda»: dicho detrás de una coma, solo puede ser de una película.
fn dice_que_es_cine(p: &[Palabra<'_>]) -> bool {
    const COMO: [&[&str]; 9] = [
        &["blanco", "y", "negro"],
        &["black", "and", "white"],
        &["muda"],
        &["silent"],
        &["doblada"],
        &["dubbed"],
        &["subtitulada"],
        &["subtitled"],
        &["protagonizada"],
    ];
    let Some(coma) = p.iter().position(|x| x.corta) else {
        return false;
    };
    (coma + 1..p.len()).any(|i| COMO.iter().any(|c| casa(p, i, c)))
}

/// «The novel apocalypse now is based on»: quitado todo lo demás, queda la obra. Con más de unas pocas palabras no se sabe.
fn parte_de(p: &[Palabra<'_>]) -> Option<String> {
    const CABEN: usize = 6;
    let sobra = |x: &Palabra<'_>| {
        x.usada || DE_PEDIR.contains(&x.llana.as_str()) || clase_de(&x.llana).is_some()
    };
    let mut quedan: Vec<&Palabra<'_>> = p.iter().filter(|x| !sobra(x)).collect();
    while quedan
        .first()
        .is_some_and(|x| ARTICULOS.contains(&x.llana.as_str()))
    {
        quedan.remove(0);
    }
    (1..=CABEN).contains(&quedan.len()).then(|| {
        quedan
            .iter()
            .map(|x| x.escrita)
            .collect::<Vec<_>>()
            .join(" ")
    })
}

/// «Frankenstein de Mary Shelley»: lo de antes del último «de» y lo de después, por si es de alguien.
#[must_use]
pub fn de_alguien(titulo: &str) -> Option<(String, String)> {
    let palabras: Vec<&str> = titulo.split_whitespace().collect();
    let i = palabras
        .iter()
        .rposition(|p| matches!(plegar(p).to_lowercase().as_str(), "de" | "by"))?;
    let (antes, detras) = (&palabras[..i], &palabras[i + 1..]);
    let articulo = |p: &&str| ARTICULOS.contains(&plegar(p).to_lowercase().as_str());
    let de_titulo = detras.first().is_none_or(articulo) || detras.len() > 3;
    (!de_titulo && antes.iter().any(|p| !articulo(p))).then(|| (antes.join(" "), detras.join(" ")))
}

/// Un ideograma basta: nadie mezcla uno en una frase en español.
fn es_chino(texto: &str) -> bool {
    texto
        .chars()
        .any(|c| ('\u{4e00}'..='\u{9fff}').contains(&c))
}

/// El número con el que acaba, escrito: «第三», «第十二», «二十».
fn en_letras_chinas(antes: &str) -> Option<u32> {
    let cifra = |c: char| {
        let n = "一二三四五六七八九".chars().position(|x| x == c)?;
        u32::try_from(n + 1).ok()
    };
    let suyo: Vec<char> = antes
        .chars()
        .rev()
        .take_while(|c| *c == '十' || cifra(*c).is_some())
        .collect();
    let suyo: Vec<char> = suyo.into_iter().rev().collect();
    match suyo[..] {
        [c] if c != '十' => cifra(c),
        ['十'] => Some(10),
        ['十', c] => Some(10 + cifra(c)?),
        [d, '十'] => Some(10 * cifra(d)?),
        [d, '十', c] => Some(10 * cifra(d)? + cifra(c)?),
        _ => None,
    }
}

/// En chino no hay espacios entre palabras: se busca cada marca dentro de la frase.
fn en_chino(dicho: &str) -> Senas {
    const CLASES: [(&str, Category); 24] = [
        ("电影", Category::Movies),
        ("影片", Category::Movies),
        ("短片", Category::Movies),
        ("纪录片", Category::Movies),
        ("电视剧", Category::Tv),
        ("动漫", Category::Anime),
        ("动画", Category::Anime),
        ("电子书", Category::Libros),
        ("小说", Category::Libros),
        ("有声书", Category::Libros),
        ("漫画", Category::Libros),
        ("书", Category::Libros),
        ("我想读", Category::Libros),
        ("我想听", Category::Music),
        ("我想玩", Category::Games),
        ("软件", Category::Programas),
        ("程序", Category::Programas),
        ("应用", Category::Programas),
        ("游戏", Category::Games),
        ("音乐", Category::Music),
        ("歌曲", Category::Music),
        ("专辑", Category::Music),
        ("模型", Category::Modelos),
        ("镜像", Category::Programas),
    ];
    const LENGUAS: [(&str, &str); 11] = [
        ("中文", "zh"),
        ("英文", "en"),
        ("英语", "en"),
        ("西班牙语", "es"),
        ("日语", "ja"),
        ("日文", "ja"),
        ("法语", "fr"),
        ("德语", "de"),
        ("意大利语", "it"),
        ("葡萄牙语", "pt"),
        ("韩语", "ko"),
    ];
    const SISTEMAS: [(&str, Sistema); 13] = [
        ("PS5", Sistema::Maquina("PS5")),
        ("PS4", Sistema::Maquina("PS4")),
        ("Switch", Sistema::Maquina("Switch")),
        ("苹果电脑", Sistema::Mac),
        ("苹果版", Sistema::Mac),
        ("Mac", Sistema::Mac),
        ("mac", Sistema::Mac),
        ("Windows", Sistema::Windows),
        ("windows", Sistema::Windows),
        ("安卓", Sistema::Android),
        ("Android", Sistema::Android),
        ("Linux", Sistema::Linux),
        ("苹果手机", Sistema::Ios),
    ];
    /// Lo que se dice delante de quien lo escribe.
    const DELANTE: [&str; 16] = [
        "请",
        "帮我",
        "帮忙",
        "给我",
        "我想要",
        "我想看",
        "我想读",
        "我想听",
        "我要",
        "我想",
        "找一下",
        "找",
        "下载",
        "一下",
        "一本",
        "一部",
    ];
    let mut s = Senas {
        relacion: Relacion::Eso,
        a_fondo: dicho.contains("深入") || dicho.contains("仔细找"),
        libre: dicho.contains("开源") || dicho.contains("自由软件"),
        citado: entre_comillas(dicho),
        ..Senas::default()
    };
    // Dentro de los corchetes del título no se lee nada.
    let fuera = match &s.citado {
        Some(t) => dicho.replacen(t.as_str(), "", 1),
        None => dicho.to_owned(),
    };
    let antes_de = |marca: &str| -> Option<u32> {
        let (antes, _) = fuera.split_once(marca)?;
        let cifras: String = antes
            .chars()
            .rev()
            .take_while(char::is_ascii_digit)
            .collect();
        let cifras: String = cifras.chars().rev().collect();
        cifras.parse().ok().or_else(|| en_letras_chinas(antes))
    };
    s.años = antes_de("年")
        .and_then(|a| u16::try_from(a).ok())
        .filter(|a| (1880..=2039).contains(a))
        .into_iter()
        .collect();
    (s.temporada, s.capitulo) = (antes_de("季"), antes_de("集"));
    // «权力的游戏第3季» lleva «juego» en el nombre, pero lo que tiene temporadas es una serie.
    let de_serie = s.temporada.is_some() || s.capitulo.is_some();
    s.clase = if de_serie {
        Some(Category::Tv)
    } else {
        CLASES
            .iter()
            .find(|(m, _)| fuera.contains(m))
            .map(|(_, c)| *c)
    };
    s.idioma = LENGUAS
        .iter()
        .find(|(m, _)| {
            fuera.contains(&format!("{m}版"))
                || fuera.contains(&format!("{m}字幕"))
                || fuera.contains(&format!("{m}配音"))
        })
        .map(|(_, c)| *c);
    s.sistema = SISTEMAS
        .iter()
        .find(|(m, _)| fuera.contains(m))
        .map(|(_, x)| *x);
    s.lineas = if fuera.contains("1080") {
        Some(1080)
    } else if fuera.contains("4K") || fuera.contains("4k") {
        Some(2160)
    } else {
        None
    };
    s.relacion = if fuera.contains("原著") || fuera.contains("改编自") {
        Relacion::EnQueSeBasa
    } else if fuera.contains("类似") || fuera.contains("像") && fuera.contains("一样") {
        Relacion::Parecido
    } else if fuera.contains("最新") {
        Relacion::LoUltimo
    } else {
        Relacion::Eso
    };
    // «鲁迅的《呐喊》»: quien va pegado al título es quien lo escribe.
    if let Some((mut quien, _)) = dicho.split_once("的《") {
        while let Some(resto) = DELANTE.iter().find_map(|m| quien.strip_prefix(m)) {
            quien = resto;
        }
        let de_alguien = (2..=8).contains(&quien.chars().count())
            && !quien.chars().any(|c| c.is_ascii_digit() || c == '年')
            && !CLASES.iter().any(|(m, _)| quien.contains(m));
        s.autor = de_alguien.then(|| quien.to_owned());
    }
    s
}

#[cfg(test)]
mod pruebas;
