//! Si lo que se pide ver, escuchar, abrir o instalar ya está en la lista de descargas.
//!
//! Lo decide la app y no el modelo, que no ve los nombres: solo sabe con qué palabras casan. Se compara
//! la obra entera (título, año, temporada y episodio), así que «Matrix» no es «Matrix Reloaded» ni el
//! capítulo 4 es el 5.

use crate::acciones::{Accion, EnDescarga, Faena, Peticion, Situacion};
use crate::assistant::{Category, Decision, Quality, SearchPlan, plan, strip_accents};

/// Qué obra es una descarga, leída de su nombre por la app. Nunca viaja al modelo.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Obra {
    /// Título, sin etiquetas.
    pub titulo: String,
    /// Año de estreno.
    pub año: Option<i64>,
    /// Temporada.
    pub temporada: Option<i64>,
    /// Episodio; sin él y con temporada, la trae entera.
    pub episodio: Option<i64>,
    /// Líneas de la imagen.
    pub lineas: Option<u32>,
    /// Idioma, por su código.
    pub idioma: Option<String>,
    /// Es un programa: basta con el principio del nombre, que detrás lleva la versión.
    pub programa: bool,
}

/// Lo que se quita de una petición, y de un título para compararlo con ella.
const DE_RELLENO: &[&str] = &[
    // Artículos y enlaces: un título se dice con ellos o sin ellos.
    "el",
    "la",
    "los",
    "las",
    "lo",
    "un",
    "una",
    "de",
    "del",
    "al",
    "a",
    "y",
    "e",
    "en",
    "the",
    "an",
    "of",
    "and", // Verbos con los que se pide.
    "ver",
    "verla",
    "verlo",
    "verlas",
    "verlos",
    "veamos",
    "mirar",
    "pon",
    "ponme",
    "ponla",
    "ponlo",
    "ponmela",
    "ponmelo",
    "ponerme",
    "poner",
    "reproduce",
    "reproducir",
    "escuchar",
    "escucha",
    "oir",
    "abre",
    "abreme",
    "abrir",
    "abrela",
    "abrelo",
    "instala",
    "instalame",
    "instalar",
    "instalalo",
    "instalala",
    "busca",
    "buscame",
    "buscar",
    "baja",
    "bajame",
    "bajar",
    "descarga",
    "descargar",
    "descargame",
    "encuentra",
    "manda",
    "mandame",
    "quiero",
    "querria",
    "quisiera",
    "kiero",
    "puedes",
    "puedo",
    "podemos",
    "vamos",
    "dame",
    "pones",
    "pongas",
    "necesito",
    "queria",
    "gustaria",
    "encantaria",
    "leer",
    "jugar",
    "vaja",
    "vajame",
    "algo",
    "alguna",
    "alguno",
    "cosa",
    "ultimo",
    "ultima", // Cortesía y tiempo.
    "por",
    "favor",
    "porfa",
    "ya",
    "ahora",
    "hoy",
    "esta",
    "noche",
    "me",
    "mi",
    "para",
    "que",
    "con",
    "anda",
    "venga",
    "oye",
    "hola",
    "apetece",
    "tengo",
    "bajado",
    "bajada", // Qué es y dónde se ve.
    "peli",
    "pelicula",
    "serie",
    "disco",
    "album",
    "cancion",
    "programa",
    "app",
    "aplicacion",
    "tele",
    "tv",
    "televisor",
    "television",
    "airplay",
    "apple",
    "mac",
    "ordenador",
    "pantalla",
    // Condiciones, que se comparan aparte.
    "temporada",
    "capitulo",
    "cap",
    "episodio",
    "espanol",
    "castellano",
    "ingles",
    "frances",
    "aleman",
    "italiano",
    "portugues",
    "japones",
    "version",
    "original",
    "calidad",
    "hd",
    "4k",
    "uhd",
];

/// Con estas se pide otra cosa distinta de la que ya se tiene, o una que no se sabe cuál es.
const PIDE_OTRA: &[&str] = &[
    "otra",
    "otro",
    "otras",
    "otros",
    "distinta",
    "distinto",
    "mejor",
    "nueva",
    "nuevo",
    "ultima",
    "ultimo",
    "siguiente",
    "proximo",
    "proxima",
    "actualiza",
    "actualizar",
    "actualizala",
    "actualizalo",
    "reciente",
    "parecida",
    "parecido",
];

const DE_VER: &[&str] = &[
    "ver",
    "verla",
    "verlo",
    "verlas",
    "verlos",
    "mirar",
    "pon",
    "ponme",
    "ponla",
    "ponlo",
    "ponmela",
    "ponmelo",
    "poner",
    "ponerme",
    "reproduce",
    "reproducir",
    "escuchar",
    "escucha",
    "oir",
];
const DE_TELE: &[&str] = &["tele", "tv", "televisor", "television", "airplay"];
const DE_ABRIR: &[&str] = &["abre", "abreme", "abrir", "abrela", "abrelo"];
const DE_INSTALAR: &[&str] = &["instala", "instalame", "instalar", "instalalo", "instalala"];

/// Palabras llanas de un texto, en orden y sin repartir «s03e05» ni «3x05».
fn llanas(texto: &str) -> Vec<String> {
    strip_accents(&texto.to_lowercase())
        .split(|c: char| !c.is_alphanumeric())
        .filter(|p| !p.is_empty())
        .map(str::to_owned)
        .collect()
}

/// El título de lo que se pide y las condiciones que lo acompañan.
#[derive(Debug, Default, PartialEq)]
struct Pedida {
    titulo: Vec<String>,
    año: Option<i64>,
    temporada: Option<i64>,
    episodio: Option<i64>,
    lineas: Option<u32>,
}

/// «s03e05», «3x05», «s03» o «e05».
fn numeracion(palabra: &str) -> Option<(Option<i64>, Option<i64>)> {
    let numero = |t: &str| {
        (!t.is_empty() && t.len() <= 3 && t.bytes().all(|b| b.is_ascii_digit()))
            .then(|| t.parse::<i64>().ok())
            .flatten()
    };
    if let Some((t, e)) = palabra.split_once('x') {
        return Some((Some(numero(t)?), Some(numero(e)?)));
    }
    if let Some(resto) = palabra.strip_prefix(['s', 't']) {
        return match resto.split_once('e') {
            Some((t, e)) => Some((Some(numero(t)?), Some(numero(e)?))),
            None => Some((Some(numero(resto)?), None)),
        };
    }
    Some((None, Some(numero(palabra.strip_prefix('e')?)?)))
}

fn leer(texto: &str) -> Pedida {
    let palabras = llanas(texto);
    let mut pedida = Pedida::default();
    let mut ultima = "";
    for palabra in &palabras {
        let cifra = palabra.parse::<i64>().ok();
        match cifra {
            // «temporada 3», «capítulo 5».
            Some(n) if matches!(ultima, "temporada") => pedida.temporada = Some(n),
            Some(n) if matches!(ultima, "capitulo" | "cap" | "episodio") => {
                pedida.episodio = Some(n);
            }
            // Un título puede ser un año («1917»): el que no sigue a nada es título.
            Some(n) if (1880..=2100).contains(&n) && !pedida.titulo.is_empty() => {
                pedida.año = Some(n);
            }
            // Cómo se dice la calidad sin su «p».
            Some(n @ (720 | 1080 | 2160)) => pedida.lineas = u32::try_from(n).ok(),
            _ => match numeracion(palabra) {
                Some((t, e)) if cifra.is_none() => {
                    pedida.temporada = t.or(pedida.temporada);
                    pedida.episodio = e.or(pedida.episodio);
                }
                _ if DE_RELLENO.contains(&palabra.as_str()) => {}
                _ if palabra
                    .strip_suffix('p')
                    .is_some_and(|n| n.parse::<u32>().is_ok()) => {}
                _ => pedida.titulo.push(palabra.clone()),
            },
        }
        ultima = palabra;
    }
    pedida
}

/// Las palabras que dan nombre a una obra; «Rocky II» y «Rocky 2» son la misma.
fn de_titulo(titulo: &str) -> Vec<String> {
    const ROMANOS: [(&str, &str); 8] = [
        ("ii", "2"),
        ("iii", "3"),
        ("iv", "4"),
        ("vi", "6"),
        ("vii", "7"),
        ("viii", "8"),
        ("ix", "9"),
        ("xi", "11"),
    ];
    llanas(titulo)
        .into_iter()
        .filter(|p| !DE_RELLENO.contains(&p.as_str()))
        .map(|p| match ROMANOS.iter().find(|(romano, _)| *romano == p) {
            Some((_, cifra)) => (*cifra).to_owned(),
            None => p,
        })
        .collect()
}

/// Cómo se parecen lo pedido y una obra.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Parecido {
    /// Es esa.
    Misma,
    /// El mismo título, pero otro año, otro capítulo u otra calidad de los que se piden.
    OtraVersion,
    Nada,
}

fn comparar(pedida: &Pedida, obra: &Obra, lineas: Option<u32>, idioma: Option<&str>) -> Parecido {
    let pide = de_titulo(&pedida.titulo.join(" "));
    let tiene = de_titulo(&obra.titulo);
    if pide.is_empty() || tiene.is_empty() {
        return Parecido::Nada;
    }
    // «Artista - Álbum» se pide también por el álbum.
    let album = obra.titulo.split_once(" - ").map(|(_, a)| de_titulo(a));
    // «Blade Runner 2049»: lo que parece el año es del título.
    let con_año = pedida.año.is_some_and(|a| {
        tiene
            .split_last()
            .is_some_and(|(fin, antes)| *fin == a.to_string() && antes == pide)
    });
    let casa = pide == tiene
        || con_año
        || album.is_some_and(|a| a == pide)
        || obra.programa && tiene.starts_with(&pide);
    if !casa {
        return Parecido::Nada;
    }
    fn choca<T: PartialEq>(pide: Option<T>, tiene: Option<T>) -> bool {
        matches!((pide, tiene), (Some(p), Some(t)) if p != t)
    }
    let otra = !con_año && choca(pedida.año, obra.año)
        || choca(pedida.temporada, obra.temporada)
        || choca(pedida.episodio, obra.episodio)
        // Se pide un capítulo y de esto no se sabe ni la temporada.
        || pedida.episodio.is_some() && obra.episodio.is_none() && obra.temporada.is_none()
        || choca(pedida.lineas.or(lineas), obra.lineas)
        || choca(idioma, obra.idioma.as_deref());
    if otra {
        Parecido::OtraVersion
    } else {
        Parecido::Misma
    }
}

/// Lo que se quiere hacer, dicho con sus palabras.
fn intencion(peticion: &str) -> Option<Faena> {
    let palabras = llanas(peticion);
    let dice = |lista: &[&str]| palabras.iter().any(|p| lista.contains(&p.as_str()));
    if dice(DE_INSTALAR) {
        Some(Faena::Instalar)
    } else if dice(DE_VER) {
        Some(if dice(DE_TELE) {
            Faena::EnviarATele
        } else {
            Faena::Ver
        })
    } else if dice(DE_ABRIR) {
        Some(Faena::Abrir)
    } else {
        None
    }
}

/// ¿Es de lo que se le puede hacer a algo que ya se tiene sin transformarlo?
fn es_usarla(que: &Faena) -> bool {
    matches!(
        que,
        Faena::Ver | Faena::EnviarATele | Faena::Abrir | Faena::Instalar
    )
}

const DE_BUSCAR: &[&str] = &[
    "busca",
    "buscame",
    "buscar",
    "encuentra",
    "encuentrame",
    "baja",
    "bajame",
    "bajar",
    "bajate",
    "vaja",
    "vajame",
    "descarga",
    "descargame",
    "descargar",
    "descargate",
    "consigue",
    "consigueme",
];
/// Lo que se le manda hacer con algo que ya se tiene. Solo cuentan al principio: «para» también es «para mí».
const ORDENES: &[&str] = &[
    "borra",
    "elimina",
    "quita",
    "para",
    "pausa",
    "sigue",
    "continua",
    "reanuda",
    "llama",
    "renombra",
    "ponle",
    "convierte",
    "ordena",
    "mueve",
    "comparte",
    "descomprime",
    "monta",
    "deja",
    "arregla",
    "cambia",
    "apaga",
    "enciende",
];

/// ¿Es una de esas, también con lo suyo pegado? «Páusalo», «quítamela», «borrarlas».
pub(crate) fn es_orden(palabra: &str) -> bool {
    const PEGADO: &[&str] = &[
        "", "r", "lo", "la", "los", "las", "s", "le", "me", "melo", "mela", "rlo", "rla", "rlos",
        "rlas",
    ];
    ORDENES
        .iter()
        .filter_map(|o| palabra.strip_prefix(o))
        .any(|resto| PEGADO.contains(&resto))
}

/// «Para todo» y «sigue con todo» no se dejan al modelo: a la primera contestaba con la segunda.
pub(crate) fn a_todas(peticion: &str, situacion: &Situacion) -> Option<Accion> {
    if situacion.descargas.is_empty() {
        return None;
    }
    let palabras = llanas(peticion);
    let (primera, resto) = palabras.split_first()?;
    const TODAS: &[&str] = &[
        "todo",
        "todas",
        "con",
        "las",
        "descargas",
        "ya",
        "ahora",
        "por",
        "favor",
        "porfa",
    ];
    let dice_todas = resto.iter().any(|p| p == "todo" || p == "todas")
        && resto.iter().all(|p| TODAS.contains(&p.as_str()));
    let es = |cuales: &[&str]| cuales.contains(&primera.as_str());
    if !dice_todas {
        None
    } else if es(&[
        "para", "paralo", "paralas", "pausa", "pausalo", "pausalas", "parar", "pausar",
    ]) {
        Some(Accion::Pausar(None))
    } else if es(&[
        "sigue",
        "continua",
        "reanuda",
        "reanudalo",
        "reanudalas",
        "seguir",
        "continuar",
        "reanudar",
    ]) {
        Some(Accion::Seguir(None))
    } else {
        None
    }
}

/// Con estas se pregunta algo.
const PREGUNTAS: &[&str] = &[
    "cuanto", "cuanta", "cuantos", "cuantas", "donde", "cuando", "porque", "cual", "quien",
];
/// Lo que ya se tiene o lo que se acaba de decir: no es un título que buscar.
const LO_SUYO: &[&str] = &[
    "eso",
    "esa",
    "ese",
    "esas",
    "esos",
    "esto",
    "esta",
    "este",
    "mis",
    "tengo",
    "descargas",
    "biblioteca",
    "papelera",
    "no",
    "si",
    "nada",
    "todo",
    "todas",
    "todos",
    "gracias",
    "vale",
    "ok",
    "ninguna",
    "ninguno",
    "funciona",
    "oye",
    "lento",
];

/// ¿Pide algo que haya que encontrar? «Quiero ver One Punch Man» y «one punch español», también sin «busca». Lo
/// demás, si no se entiende, no se busca: «llámala Sintel» acabaría en una búsqueda de esa frase.
pub(crate) fn pide_contenido(peticion: &str) -> bool {
    let palabras = llanas(peticion);
    if leer(peticion).titulo.is_empty() {
        return false;
    }
    let dice = |lista: &[&str]| palabras.iter().any(|p| lista.contains(&p.as_str()));
    if dice(DE_BUSCAR) {
        return true;
    }
    let empieza = |lista: &[&str]| {
        palabras
            .first()
            .is_some_and(|p| lista.contains(&p.as_str()))
    };
    let pregunta = peticion.contains('?') || empieza(PREGUNTAS);
    let manda = palabras.first().is_some_and(|p| es_orden(p));
    !pregunta && !manda && !dice(LO_SUYO)
}

/// ¿Lo pide con un verbo de ver, escuchar, leer, jugar o bajar y su título? Entonces una respuesta de palabra
/// («no la tienes») no sirve de nada: se busca.
pub(crate) fn quiere_algo(peticion: &str) -> bool {
    const TAMBIEN: &[&str] = &["leer", "jugar"];
    let palabras = llanas(peticion);
    let dice = |lista: &[&str]| palabras.iter().any(|p| lista.contains(&p.as_str()));
    pide_contenido(peticion)
        && (dice(DE_VER) || dice(DE_BUSCAR) || dice(DE_INSTALAR) || dice(TAMBIEN))
}

/// Con qué se elige entre las descargas que se han nombrado.
const ORDINALES: [&str; 3] = ["La primera", "La segunda", "La tercera"];

/// «Quita eso» con varias descargas: el modelo elegía una cualquiera. Se pregunta cuál, con sus nombres.
pub(crate) fn cual_de_ellas(peticion: &str, situacion: &Situacion) -> Option<Decision> {
    const ESO: &[&str] = &[
        "eso", "esto", "esa", "ese", "esta", "este", "la", "lo", "de", "ahi", "ya",
    ];
    let palabras = llanas(peticion);
    let (primera, resto) = palabras.split_first()?;
    let cuantas = situacion.descargas.len();
    let vaga =
        es_orden(primera) && !resto.is_empty() && resto.iter().all(|p| ESO.contains(&p.as_str()));
    if !vaga || !(2..=ORDINALES.len()).contains(&cuantas) {
        return None;
    }
    let texto = match cuantas {
        2 => "¿Cuál? La primera es #1 y la segunda es #2.",
        _ => "¿Cuál? La primera es #1, la segunda es #2 y la tercera es #3.",
    };
    Some(Decision::Pregunta {
        texto: texto.to_owned(),
        opciones: ORDINALES
            .iter()
            .take(cuantas)
            .map(|o| (*o).to_owned())
            .collect(),
    })
}

/// «Descarga» o «bájame lo último de», y nada más: falta decir qué. Con resultados a la vista puede ser uno de ellos.
pub(crate) fn sin_decir_que(peticion: &str, situacion: &Situacion) -> bool {
    let pide = llanas(peticion)
        .iter()
        .any(|p| DE_BUSCAR.contains(&p.as_str()));
    let pedida = leer(peticion);
    let nada = pedida.titulo.is_empty() && pedida.año.is_none() && pedida.temporada.is_none();
    pide && nada && situacion.resultados_a_la_vista == 0 && situacion.descargas.is_empty()
}

/// Detrás de «algo de», una clase de cosa y no un nombre.
const GENEROS: &[&str] = &[
    "miedo",
    "terror",
    "risa",
    "reir",
    "reirme",
    "comedia",
    "humor",
    "accion",
    "amor",
    "guerra",
    "aventuras",
    "aventura",
    "ciencia",
    "ficcion",
    "fantasia",
    "misterio",
    "suspense",
    "dibujos",
    "animacion",
    "ninos",
    "ninas",
    "familia",
    "musica",
    "peliculas",
    "pelis",
    "series",
    "juegos",
    "libros",
    "deporte",
    "deportes",
    "historia",
    "eso",
    "esto",
    "todo",
];

/// Cómo es o para qué.
const DE_COMO: &[&str] = &[
    "antiguo",
    "antigua",
    "antiguos",
    "antiguas",
    "retro",
    "estrategia",
    "rol",
    "plataformas",
    "carreras",
    "coches",
    "puzles",
    "puzzle",
    "puzzles",
    "deportes",
    "disparos",
    "aventura",
    "simulacion",
    "construccion",
    "cartas",
    "mesa",
    "estudiar",
    "trabajar",
    "dormir",
    "relajarse",
    "relajante",
    "correr",
    "entrenar",
    "bailar",
    "fiesta",
    "playa",
    "viaje",
    "leer",
    "historica",
    "historico",
    "historicas",
    "negra",
    "clasica",
    "clasico",
    "clasicos",
    "jazz",
    "rock",
    "electronica",
    "instrumental",
    "romantico",
    "corta",
    "corto",
    "tranquila",
    "tranquilo",
    "tranquilas",
    "familiar",
    "ninos",
    "antiguo",
    "antigua",
    "flamenco",
    "pop",
    "blues",
    "soul",
    "funk",
    "metal",
    "punk",
    "reggae",
    "techno",
    "house",
    "rap",
    "trap",
    "folk",
    "country",
    "salsa",
    "opera",
    "disco",
];

/// «Un juego de estrategia», «música para estudiar»: lo que se buscaría son solo palabras de clase y de tema, que no
/// nombran nada. Una palabra sola («Terror») sí puede ser un título.
pub(crate) fn sin_nombre(busqueda: &SearchPlan, peticion: &str) -> bool {
    /// De qué clase es lo que se pide, y cómo se pide.
    const DE_CLASE: &[&str] = &[
        "juego",
        "juegos",
        "game",
        "peli",
        "pelis",
        "pelicula",
        "peliculas",
        "serie",
        "series",
        "libro",
        "libros",
        "novela",
        "novelas",
        "comic",
        "comics",
        "cuento",
        "cuentos",
        "musica",
        "disco",
        "discos",
        "canciones",
        "programa",
        "programas",
        "app",
        "apps",
        "aplicacion",
        "editor",
        "video",
        "videos",
        "foto",
        "fotos",
        "mac",
        "macos",
        "gratis",
        "gratuito",
        "gratuita",
        "libre",
        "bueno",
        "buena",
        "buenos",
        "buenas",
        "algo",
        "un",
        "una",
        "de",
        "del",
        "la",
        "el",
        "para",
        "con",
        "y",
        "en",
        "mi",
    ];
    let generica = |p: &String| {
        let p = p.as_str();
        [DE_CLASE, DE_COMO, GENEROS, SUBTEMAS]
            .iter()
            .any(|l| l.contains(&p))
            || TEMAS.iter().any(|t| t.palabras.contains(&p))
    };
    let palabras = llanas(peticion);
    let abre = [
        "un",
        "una",
        "unos",
        "unas",
        "algo",
        "alguna",
        "algun",
        "quiero",
        "busco",
        "dame",
        "ponme",
        "musica",
        "juegos",
        "peliculas",
        "pelis",
        "series",
        "libros",
        "programas",
    ];
    let busca = llanas(&busqueda.query);
    // «No sé qué ver esta noche» se ha llegado a buscar como «no sé».
    let duda = palabras.starts_with(&["no", "se", "que"].map(str::to_owned));
    let de_duda = |p: &String| {
        const SUYAS: [&str; 13] = [
            "no", "se", "que", "ver", "leer", "oir", "escuchar", "jugar", "poner", "hoy", "esta",
            "noche", "tarde",
        ];
        duda && SUYAS.contains(&p.as_str())
    };
    palabras.len() > 1
        && (duda || palabras.first().is_some_and(|p| abre.contains(&p.as_str())))
        && !busca.is_empty()
        && busca.iter().all(|p| generica(p) || de_duda(p))
        && !matches!(
            busqueda.category,
            Category::Adult | Category::AiModels | Category::Other
        )
}

/// Lo que el modelo toma por un género y es un nombre: al contarlo en inglés lo deja igual. «Algo de Estopa» sí, y «algo de
/// flamenco» no.
pub(crate) fn es_un_nombre(peticion: &str, en_ingles: &[String]) -> bool {
    let palabras = llanas(peticion);
    crate::tema::es_musica_de_alguien(peticion, en_ingles)
        || de_alguien(peticion)
            && palabras
                .iter()
                .any(|p| en_ingles.contains(p) && !DE_COMO.contains(&p.as_str()))
}

/// «Algo de Estopa», «una de Tarantino», «lo último de Bad Bunny»: nombra a alguien, y eso se busca. «Algo de
/// miedo» no: ahí hay que ofrecer.
pub(crate) fn de_alguien(peticion: &str) -> bool {
    let palabras = llanas(peticion);
    let Some(i) = palabras.iter().position(|p| p == "de") else {
        return false;
    };
    let (antes, despues) = (&palabras[..i], &palabras[i + 1..]);
    antes
        .last()
        .is_some_and(|p| ["algo", "una", "uno", "ultimo", "ultima"].contains(&p.as_str()))
        && (1..=4).contains(&despues.len())
        && !despues.iter().any(|p| GENEROS.contains(&p.as_str()))
        && pide_contenido(peticion)
}

/// A «esa no, la otra» el modelo repite a veces la búsqueda que ya se está viendo. Eso no mueve nada: se pregunta
/// cuál. `antes` es la última búsqueda de la conversación.
pub(crate) fn repite_la_de_antes(
    decision: &Decision,
    peticion: &str,
    antes: Option<&SearchPlan>,
    situacion: &Situacion,
) -> Option<Decision> {
    let (Decision::Search(ahora), Some(antes)) = (decision, antes) else {
        return None;
    };
    // Si vuelve a decir el título, quiere esa búsqueda.
    let dichas = plan(peticion);
    let condiciones = dichas.language.is_some() || dichas.quality.is_some();
    let misma = ahora == antes
        && situacion.resultados_a_la_vista > 1
        && !condiciones
        && !pide_contenido(peticion);
    misma.then(|| que_cual(situacion.resultados_a_la_vista))
}

/// Pregunta cuál de los resultados que se ven.
fn que_cual(hay: usize) -> Decision {
    let otras = ["La segunda", "La tercera"]
        .into_iter()
        .take(hay.saturating_sub(1));
    Decision::Pregunta {
        texto: "¿Cuál quieres? Pulsa una de las de arriba, o dime otro título.".to_owned(),
        opciones: otras
            .chain(["Ninguna me vale"])
            .map(str::to_owned)
            .collect(),
    }
}

/// ¿Rechaza lo que se le ofrece, en inglés o en chino? «不能说的秘密» empieza igual y es una película.
fn rechaza_en_otro(peticion: &str) -> bool {
    let palabras = llanas(peticion);
    let dice = |p: &str| palabras.iter().any(|q| q == p);
    let ingles = ["none", "neither", "nope"].into_iter().any(dice)
        || (dice("not") || dice("isn")) && (dice("that") || dice("this") || dice("it"));
    let chino = ["不是", "不要", "不行", "不对", "都不"];
    ingles || peticion.trim() == "不" || chino.iter().any(|no| peticion.trim().starts_with(no))
}

/// Lo que el modelo entiende al revés: rechazar un resultado no es elegirlo, y quejarse de que algo se ha parado no
/// es pedir que se pare. `antes` es la última búsqueda de la conversación.
pub(crate) fn del_reves(
    decision: &Decision,
    peticion: &str,
    antes: Option<&SearchPlan>,
    situacion: &Situacion,
) -> Option<Decision> {
    let palabras = llanas(peticion);
    let dice = |lista: &[&str]| palabras.iter().any(|p| lista.contains(&p.as_str()));
    match decision {
        Decision::Mac(Peticion::Resultado(..), _)
            if dice(&["no", "ninguna", "ninguno", "tampoco"]) || rechaza_en_otro(peticion) =>
        {
            // Lo que añade solo se sabe separar en español.
            if rechaza_en_otro(peticion) {
                return Some(que_cual(situacion.resultados_a_la_vista));
            }
            // «No, la de Villeneuve»: lo que añade va con lo que se buscaba.
            let añade: Vec<String> = leer(peticion)
                .titulo
                .into_iter()
                .filter(|p| {
                    !LO_SUYO.contains(&p.as_str())
                        && !["es", "era", "otra", "otro"].contains(&p.as_str())
                })
                .collect();
            Some(match antes {
                Some(antes) if !añade.is_empty() => Decision::Search(SearchPlan {
                    query: format!("{} {}", antes.query, añade.join(" ")),
                    ..antes.clone()
                }),
                _ => que_cual(situacion.resultados_a_la_vista),
            })
        }
        Decision::Act(Accion::Pausar(_), _)
            if dice(&[
                "parado", "parada", "paradas", "parados", "pausado", "atascado", "atascada",
            ]) =>
        {
            Some(Decision::Tarea)
        }
        _ => None,
    }
}

/// «Bájalas todas», con resultados a la vista: son varios pasos, y el modelo se liaba al decirlos de golpe.
pub(crate) fn bajar_todas(peticion: &str, situacion: &Situacion) -> bool {
    const BAJA: &[&str] = &[
        "baja",
        "bajalas",
        "bajalos",
        "bajame",
        "bajamelas",
        "descarga",
        "descargalas",
        "descargalos",
    ];
    let palabras = llanas(peticion);
    let todas = |p: &String| ["todo", "todas", "todos"].contains(&p.as_str());
    situacion.resultados_a_la_vista > 1
        && palabras.first().is_some_and(|p| BAJA.contains(&p.as_str()))
        && palabras.iter().any(todas)
        && palabras.len() <= 4
}

/// Lo que se pide por su tema y no por su nombre: con qué palabras, qué se busca y tres maneras de afinarlo.
struct Tema {
    palabras: &'static [&'static str],
    busca: &'static str,
    afinar: [&'static str; 3],
}

const TEMAS: &[Tema] = &[
    Tema {
        palabras: &["miedo", "terror", "susto", "sustos", "horror"],
        busca: "terror",
        afinar: ["Una de vampiros", "Una de zombis", "Una de fantasmas"],
    },
    Tema {
        palabras: &[
            "risa",
            "reir",
            "reirme",
            "reirnos",
            "comedia",
            "humor",
            "divertida",
        ],
        busca: "comedia",
        afinar: [
            "Una comedia romántica",
            "Una comedia española",
            "Una de cine mudo",
        ],
    },
    Tema {
        palabras: &["accion", "tiros"],
        busca: "acción",
        afinar: ["Una de espías", "Una de artes marciales", "Una de atracos"],
    },
    Tema {
        palabras: &["amor", "romantica", "romantico", "romance"],
        busca: "romántica",
        afinar: ["Una comedia romántica", "Una de época", "Una de miedo"],
    },
    Tema {
        palabras: &["ciencia", "ficcion", "scifi", "futurista"],
        busca: "ciencia ficción",
        afinar: ["Una del espacio", "Una de robots", "Una de extraterrestres"],
    },
    Tema {
        palabras: &["guerra", "belica", "belico"],
        busca: "bélica",
        afinar: ["Una de submarinos", "Una de aviones", "Una de espías"],
    },
    Tema {
        palabras: &["aventura", "aventuras"],
        busca: "aventuras",
        afinar: ["Una de piratas", "Una de dragones", "Una del espacio"],
    },
    Tema {
        palabras: &["misterio", "suspense", "intriga", "policiaca"],
        busca: "suspense",
        afinar: ["Una de detectives", "Una de atracos", "Una de espías"],
    },
    Tema {
        palabras: &[
            "dibujos",
            "animacion",
            "ninos",
            "ninas",
            "peques",
            "infantil",
        ],
        busca: "animación",
        afinar: ["Una de dragones", "Una de animales", "Una de princesas"],
    },
    Tema {
        palabras: &["vaqueros", "oeste", "western"],
        busca: "western",
        afinar: ["Una de indios", "Una de atracos", "Una de aventuras"],
    },
];

/// Lo que ya es bastante concreto: se busca con esa palabra.
const SUBTEMAS: &[&str] = &[
    "vampiros",
    "zombis",
    "zombies",
    "fantasmas",
    "espias",
    "atracos",
    "robots",
    "extraterrestres",
    "submarinos",
    "aviones",
    "piratas",
    "dragones",
    "detectives",
    "animales",
    "princesas",
    "indios",
    "espacio",
    "epoca",
];
/// Dos palabras que van juntas.
const PAREJAS: &[[&str; 2]] = &[
    ["comedia", "romantica"],
    ["comedia", "espanola"],
    ["cine", "mudo"],
    ["artes", "marciales"],
];

/// «Algo de miedo», «una de vampiros en español»: nombra un tema y nada más. Se busca ya, sin preguntar antes de qué
/// tipo. Con un título o un nombre de por medio, lo entiende el modelo.
pub(crate) fn de_un_tema(peticion: &str) -> Option<SearchPlan> {
    const DE_MAS: &[&str] = &[
        "peliculas",
        "pelis",
        "buena",
        "bueno",
        "buenas",
        "alguna",
        "algun",
        "recomiendame",
        "recomienda",
        "ponnos",
        "echame",
        "si",
        "cine",
        "mucha",
        "mucho",
        "muy",
        "da",
        "de",
        "sea",
        "uno",
    ];
    let palabras = llanas(peticion);
    // «¿Qué es una comedia?» no la pide, y «quita la de miedo» habla de una suya.
    if palabras
        .first()
        .is_some_and(|p| es_orden(p) || PREGUNTAS.contains(&p.as_str()))
        || palabras.iter().any(|p| p == "es" || p == "tengo")
    {
        return None;
    }
    // «Algo de ciencia ficción para leer» no es una película.
    if palabras.iter().any(|p| {
        [
            "leer", "libro", "novela", "escuchar", "oir", "jugar", "juego", "musica",
        ]
        .contains(&p.as_str())
    }) {
        return None;
    }
    let pedida = leer(peticion);
    if pedida.año.is_some() || pedida.temporada.is_some() || pedida.episodio.is_some() {
        return None;
    }
    let pareja = PAREJAS
        .iter()
        .find(|p| palabras.windows(2).any(|v| v[0] == p[0] && v[1] == p[1]));
    let quedan: Vec<&str> = pedida
        .titulo
        .iter()
        .map(String::as_str)
        .filter(|p| pareja.is_some_and(|x| x.contains(p)) || !DE_MAS.contains(p))
        .collect();
    let primera = *quedan.first()?;
    let busca = if let Some([a, b]) = pareja {
        quedan
            .iter()
            .all(|p| p == a || p == b)
            .then(|| tal_como(peticion, &[*a, *b]))?
    } else if let Some(t) = TEMAS.iter().find(|t| t.palabras.contains(&primera)) {
        quedan
            .iter()
            .all(|p| t.palabras.contains(p))
            .then(|| t.busca.to_owned())?
    } else {
        (quedan.len() == 1 && SUBTEMAS.contains(&primera))
            .then(|| tal_como(peticion, &[primera]))?
    };
    // Una palabra sola también es el título de algo: «Terror», «Piratas».
    if palabras.len() < 2 {
        return None;
    }
    let mut busqueda = plan(peticion);
    let de_series = palabras.iter().any(|p| p == "serie" || p == "series");
    busqueda.query = busca;
    busqueda.category = if de_series {
        Category::Tv
    } else {
        Category::Movies
    };
    busqueda.then = vec![Faena::Ver];
    Some(busqueda)
}

/// Esas palabras como las ha escrito la persona, con sus tildes.
fn tal_como(peticion: &str, cuales: &[&str]) -> String {
    let suyas: Vec<&str> = peticion
        .split(|c: char| !c.is_alphanumeric())
        .filter(|p| llanas(p).iter().any(|x| cuales.contains(&x.as_str())))
        .collect();
    suyas.join(" ").to_lowercase()
}

/// Con qué se puede afinar una búsqueda por su tema. Nada si no lo es.
#[must_use]
pub fn afinar(busqueda: &SearchPlan) -> &'static [&'static str] {
    TEMAS
        .iter()
        .find(|t| t.busca == busqueda.query)
        .map_or(&[], |t| &t.afinar)
}

/// «Cuánto queda» lo sabe la app: el modelo se ponía a pensar en voz alta de qué se le hablaba.
pub(crate) fn cuanto_queda(peticion: &str, situacion: &Situacion) -> Option<Decision> {
    const DEL_DISCO: &[&str] = &["espacio", "disco", "libre", "sitio", "hueco"];
    const DE_MAS: &[&str] = &[
        "en", "el", "de", "para", "que", "acabe", "acaben", "termine", "terminen", "acabar",
        "terminar", "todavia", "aun", "por", "bajar", "mac", "y", "a", "esto", "eso", "tiempo",
    ];
    let mut palabras = llanas(peticion);
    palabras.retain(|p| !["me", "le", "les", "nos"].contains(&p.as_str()));
    let [primera, segunda, resto @ ..] = &palabras[..] else {
        return None;
    };
    let pregunta = primera == "cuanto"
        && (["queda", "falta"].contains(&segunda.as_str())
            || DEL_DISCO.contains(&segunda.as_str())
                && resto.iter().any(|p| p == "queda" || p == "tengo"));
    let conocidas = resto.iter().all(|p| {
        DE_MAS.contains(&p.as_str())
            || DEL_DISCO.contains(&p.as_str())
            || p == "queda"
            || p == "tengo"
    });
    if !pregunta || !conocidas {
        return None;
    }
    let del_disco = palabras.iter().any(|p| DEL_DISCO.contains(&p.as_str()));
    let bajando: Vec<(usize, u8)> = situacion
        .descargas
        .iter()
        .filter(|d| d.estado == "bajando")
        .take(3)
        .map(|d| (d.n, d.porcentaje))
        .collect();
    let libre = situacion
        .disco_libre_gb
        .map(|gb| format!("En el disco quedan {gb} GB libres."));
    let dicho = match (bajando.is_empty(), del_disco) {
        (_, true) => libre?,
        (true, false) => format!(
            "Ahora no se está descargando nada. {}",
            libre.unwrap_or_default()
        ),
        // Enteras: a trozos no se reconocerían al traducirlas.
        (false, false) => match bajando[..] {
            [(a, x), (b, y), (c, z), ..] => {
                format!("#{a} va por el {x} %, #{b} por el {y} % y #{c} por el {z} %.")
            }
            [(a, x), (b, y)] => format!("#{a} va por el {x} % y #{b} por el {y} %."),
            [(a, x)] => format!("#{a} va ya por el {x} %."),
            [] => return None,
        },
    };
    Some(Decision::Reply(dicho.trim().to_owned()))
}

/// Quita de lo que se va a buscar los años, temporadas, calidades e idiomas que nadie ha dicho: «Silo 2023» deja fuera
/// todo lo que no lleve el año. Completar un título sí vale: «one punch» es «One Punch Man». `dicho` es lo que se ha
/// escrito en la conversación y `antes`, lo último que se buscó.
pub(crate) fn quitar_lo_no_dicho(
    busqueda: &mut SearchPlan,
    dicho: &str,
    antes: Option<&SearchPlan>,
) {
    const ORDINALES: [&str; 9] = [
        "primer", "segund", "tercer", "cuart", "quint", "sext", "septim", "octav", "noven",
    ];
    /// Se pide un idioma sin decir cuál, o con otra palabra.
    const DE_IDIOMA: &[&str] = &[
        "idioma",
        "latino",
        "latina",
        "doblada",
        "doblado",
        "vose",
        "vos",
        "vo",
        "original",
        "catalan",
        "valenciano",
        "gallego",
        "euskera",
        "vasco",
    ];
    const DE_CALIDAD: &[&str] = &[
        "calidad",
        "hd",
        "uhd",
        "definicion",
        "resolucion",
        "nitida",
        "bluray",
        "remux",
    ];
    let todo = format!("{dicho} {}", antes.map_or("", |p| p.query.as_str()));
    let dichas = llanas(&todo);
    let dice = |lista: &[&str]| {
        dichas
            .iter()
            .any(|p| lista.contains(&p.as_str()) || p.starts_with("subtitul"))
    };
    let pide = plan(&todo);
    if pide.language.is_none() && antes.is_none_or(|p| p.language.is_none()) && !dice(DE_IDIOMA) {
        busqueda.language = None;
    }
    if pide.quality.is_none() && antes.is_none_or(|p| p.quality.is_none()) && !dice(DE_CALIDAD) {
        busqueda.quality = None;
    }
    let numeros: Vec<i64> = dichas
        .iter()
        .flat_map(|p| {
            let junto = numeracion(p).map(|(t, e)| [t, e]).unwrap_or_default();
            let ordinal = ORDINALES.iter().position(|o| p.starts_with(o));
            let ordinal = ordinal.and_then(|n| i64::try_from(n + 1).ok());
            [p.parse().ok(), junto[0], junto[1], ordinal]
        })
        .flatten()
        .collect();
    let mut quedan: Vec<&str> = Vec::new();
    let mut tras_temporada = false;
    for palabra in busqueda.query.split_whitespace() {
        let llano = llanas(palabra);
        let [una] = &llano[..] else {
            quedan.push(palabra);
            tras_temporada = false;
            continue;
        };
        if dichas.contains(una) {
            quedan.push(palabra);
            tras_temporada = es_temporada(una);
            continue;
        }
        let numero = una.parse::<i64>().ok();
        let nuevo = |n: &i64| !numeros.contains(n);
        // De «la del 79» sale «1979», y está bien.
        let año =
            numero.is_some_and(|n| (1880..=2100).contains(&n) && nuevo(&n) && nuevo(&(n % 100)));
        let tramo = numeracion(una).is_some_and(|(t, e)| [t, e].iter().flatten().any(nuevo));
        // Con cifras: la «Web» de «Charlotte's Web» no es una calidad.
        let calidad = una.contains(|c: char| c.is_ascii_digit()) && plan(una).quality.is_some();
        if tras_temporada && numero.as_ref().is_some_and(nuevo) {
            quedan.pop();
        } else if !año && !tramo && !calidad {
            quedan.push(palabra);
            tras_temporada = es_temporada(una);
            continue;
        }
        tras_temporada = false;
    }
    // Un idioma, solo si va al final: «The Italian Job» se llama así.
    while quedan.len() > 1
        && quedan.last().is_some_and(|p| {
            plan(p).language.is_some() && !llanas(p).iter().all(|x| dichas.contains(x))
        })
    {
        quedan.pop();
    }
    let queda = quedan.join(" ");
    let queda = queda.trim_matches(|c: char| c.is_whitespace() || "-:,(".contains(c));
    // «1917» o «2012», sin nada más, es el título.
    if !llanas(queda).is_empty() {
        busqueda.query = como_se_publica(queda);
    }
}

/// La temporada y el episodio que se han dicho van en la búsqueda, aunque el modelo se los deje.
pub(crate) fn poner_la_temporada(busqueda: &mut SearchPlan, peticion: &str) {
    let ya = |p: &str| numeracion(&llanas(p).concat()).is_some();
    if busqueda.query.split_whitespace().skip(1).any(ya) {
        return;
    }
    let mut pedida = leer(peticion);
    if pedida.temporada.is_none()
        && let Some((n, en_letra)) = temporada_en_letra(peticion)
    {
        pedida.temporada = Some(n);
        // «Silo segunda temporada» también ha podido llegar entero.
        let quedan = busqueda.query.split_whitespace();
        let quedan = quedan.filter(|p| !en_letra.contains(&llanas(p).concat()));
        let queda = quedan.collect::<Vec<_>>().join(" ");
        if !queda.is_empty() {
            busqueda.query = queda;
        }
    }
    // «One Punch Man 2» es como el modelo dice «one punch man, la segunda temporada»: con las dos no se encuentra nada.
    if let Some(t) = pedida.temporada
        && let Some((titulo, ultima)) = busqueda.query.trim().rsplit_once(' ')
        && ultima.parse() == Ok(t)
        && !dice_ese_numero(peticion, t)
    {
        busqueda.query = titulo.trim_end().to_owned();
    }
    let tramo = match (pedida.temporada, pedida.episodio) {
        (Some(t), Some(e)) => format!(" S{t:02}E{e:02}"),
        (Some(t), None) => format!(" S{t:02}"),
        _ => return,
    };
    busqueda.query.push_str(&tramo);
}

/// ¿Está ese número en lo que ha escrito, sin contar el de la temporada? Entonces es del título: «Toy Story 2».
fn dice_ese_numero(peticion: &str, numero: i64) -> bool {
    let palabras = llanas(peticion);
    palabras.iter().enumerate().any(|(i, p)| {
        let de_temporada = i > 0 && es_temporada(&palabras[i - 1]);
        !de_temporada && p.parse() == Ok(numero)
    })
}

/// «Segunda temporada», «second season» y «第二季»: cuál es, y con qué palabras se ha dicho. Con dos distintas no se sabe.
fn temporada_en_letra(peticion: &str) -> Option<(i64, Vec<String>)> {
    const ORDINALES: [[&str; 3]; 10] = [
        ["primera", "first", "一"],
        ["segunda", "second", "二"],
        ["tercera", "third", "三"],
        ["cuarta", "fourth", "四"],
        ["quinta", "fifth", "五"],
        ["sexta", "sixth", "六"],
        ["septima", "seventh", "七"],
        ["octava", "eighth", "八"],
        ["novena", "ninth", "九"],
        ["decima", "tenth", "十"],
    ];
    let cual = |p: &str| ORDINALES.iter().position(|o| o.contains(&p));
    if let Some((_, detras)) = peticion.split_once('第') {
        let numero = detras.split_once('季')?.0.trim();
        let n = numero.parse().ok();
        let n = n.or_else(|| i64::try_from(cual(numero)? + 1).ok())?;
        return Some((n, vec![format!("第{numero}季")]));
    }
    let palabras = llanas(peticion);
    if palabras.iter().filter(|p| cual(p).is_some()).count() != 1 {
        return None;
    }
    palabras.windows(2).find_map(|v| {
        let n = match (es_temporada(&v[0]), es_temporada(&v[1])) {
            (false, true) => cual(&v[0]),
            (true, false) => cual(&v[1]),
            _ => None,
        }?;
        Some((i64::try_from(n + 1).ok()?, v.to_vec()))
    })
}

/// El año que se ha dicho para distinguir una obra: «Nosferatu 1922», «1922年». «Antes de 1990» no es de ninguna.
fn año_dicho(peticion: &str) -> Option<i64> {
    const DE_UN_TRAMO: &[&str] = &[
        "antes",
        "hasta",
        "desde",
        "despues",
        "posterior",
        "posteriores",
        "anterior",
        "anteriores",
        "partir",
        "anos",
        "decada",
        "entre",
        "before",
        "after",
        "since",
        "until",
        "menos",
        "mas",
        "under",
        "over",
    ];
    const DE_OTRA_COSA: &[&str] = &[
        "mb", "gb", "kb", "kbps", "p", "x", "megas", "gigas", "euros", "€", "%",
    ];
    let texto = peticion.to_lowercase();
    let mut dichos = Vec::new();
    let mut i = 0;
    while let Some(desde) = texto[i..].find(|c: char| c.is_ascii_digit()).map(|n| n + i) {
        let largo = texto[desde..]
            .find(|c: char| !c.is_ascii_digit())
            .unwrap_or(texto.len() - desde);
        i = desde + largo;
        let detras = texto[i..].trim_start();
        let pegado =
            texto[..desde].ends_with(|c: char| c.is_ascii_alphabetic() || ".,-".contains(c));
        let otra = DE_OTRA_COSA.iter().any(|p| {
            detras
                .strip_prefix(p)
                .is_some_and(|r| !r.starts_with(char::is_alphanumeric))
        });
        let antes = llanas(&texto[..desde]);
        let tramo = antes
            .iter()
            .rev()
            .take(3)
            .any(|p| DE_UN_TRAMO.contains(&p.as_str()));
        if largo == 4 && !pegado && !otra && !tramo {
            dichos.extend(
                texto[desde..i]
                    .parse::<i64>()
                    .ok()
                    .filter(|n| (1880..=2100).contains(n)),
            );
        }
    }
    let [uno] = dichos[..] else { return None };
    Some(uno)
}

/// Lo que se ha dicho para distinguir lo que se busca y el modelo se ha dejado: el año, la calidad, el idioma, el tamaño y el
/// nombre entero de quien canta. Solo pone lo que falta: lo que el modelo haya entendido no se cambia.
pub(crate) fn reponer_lo_dicho(busqueda: &mut SearchPlan, peticion: &str) {
    if busqueda.category == Category::Music
        && let Some(entero) = nombre_entero(&busqueda.query, peticion)
    {
        busqueda.query = entero;
    }
    let tiene_uno = |t: &str| t.split(|c: char| !c.is_ascii_digit()).any(|n| n.len() == 4);
    if let Some(año) = año_dicho(peticion).filter(|_| !tiene_uno(&busqueda.query)) {
        // La temporada va siempre al final.
        let (titulo, resto) = match busqueda.query.rsplit_once(' ') {
            Some((t, s)) if numeracion(&llanas(s).concat()).is_some() => (t, format!(" {s}")),
            _ => (busqueda.query.as_str(), String::new()),
        };
        busqueda.query = format!("{titulo} {año}{resto}");
    }
    let palabras = llanas(peticion);
    let dice = |lista: &[&str]| palabras.iter().any(|p| lista.contains(&p.as_str()));
    // «Que no sea en 4K»: lo que se nombra es lo que no quiere.
    if dice(&["sin", "salvo", "excepto", "sea", "except", "without", "not"]) {
        return;
    }
    let de_ver = matches!(
        busqueda.category,
        Category::Movies | Category::Tv | Category::Anime | Category::Other
    );
    let pide = plan(peticion);
    if de_ver && busqueda.quality.is_none() {
        let de_lineas = |n| Quality {
            resolution: Some(n),
            source: None,
            codec: None,
        };
        busqueda.quality = pide
            .quality
            .or_else(|| leer(peticion).lineas.map(de_lineas));
    }
    // Con «no» o con dos idiomas no se sabe cuál es: lo decide el modelo.
    let idiomas: Vec<String> = palabras.iter().filter_map(|p| plan(p).language).collect();
    let en_uno = palabras
        .windows(2)
        .any(|v| ["en", "in"].contains(&v[0].as_str()) && plan(&v[1]).language.is_some());
    if de_ver
        && busqueda.language.is_none()
        && en_uno
        && !dice(&["no"])
        && idiomas.windows(2).all(|v| v[0] == v[1])
    {
        busqueda.language = idiomas.into_iter().next();
    }
    if busqueda.max_size_gb.is_none() {
        busqueda.max_size_gb = pide.max_size_gb;
    }
}

/// «Ponme a La Oreja de Van Gogh» no es «Van Gogh»: a quien se escucha se le nombra entero, y va detrás de «a».
fn nombre_entero(busca: &str, peticion: &str) -> Option<String> {
    const DE_OIR: &[&str] = &[
        "pon", "ponme", "ponnos", "poner", "ponerme", "escuchar", "escucha", "oir", "oigamos",
    ];
    const ACABA: &[&str] = &["en", "y", "con", "para", "por", "mientras", "cuando"];
    let palabras: Vec<&str> = peticion.split_whitespace().collect();
    let llana = |p: &str| llanas(p).concat();
    let i = palabras
        .windows(2)
        .position(|v| DE_OIR.contains(&llana(v[0]).as_str()) && llana(v[1]) == "a")?;
    let nombre: Vec<&str> = palabras[i + 2..]
        .iter()
        .take_while(|p| !ACABA.contains(&llana(p).as_str()))
        .map(|p| p.trim_matches(|c: char| !c.is_alphanumeric()))
        .collect();
    let (suyas, iba) = (llanas(&nombre.join(" ")), llanas(busca));
    let delante = suyas.len().checked_sub(iba.len())?;
    let corta = !iba.is_empty()
        && delante >= 2
        && suyas.len() <= 7
        && suyas[delante..] == iba[..]
        && ["de", "del"].contains(&suyas[delante - 1].as_str())
        // «A lo mejor de Queen» no es el nombre de nadie.
        && suyas[0] != "lo";
    corta.then(|| nombre.join(" "))
}

/// «Silo season 2», «Silo Temporada 2» y «Silo T2» se publican como «Silo S02».
fn como_se_publica(titulo: &str) -> String {
    let palabras: Vec<&str> = titulo.split_whitespace().collect();
    let mut quedan: Vec<String> = Vec::new();
    let mut i = 0;
    while let Some(palabra) = palabras.get(i) {
        let llano = llanas(palabra).concat();
        let detras = palabras.get(i + 1).and_then(|n| n.parse::<u8>().ok());
        // La primera palabra es siempre del título: «T2 Trainspotting».
        let tramo = (i > 0).then(|| numeracion(&llano)).flatten();
        match (tramo, detras) {
            (_, Some(n)) if i > 0 && es_temporada(&llano) => {
                quedan.push(format!("S{n:02}"));
                i += 1;
            }
            (Some((Some(t), None)), _) => quedan.push(format!("S{t:02}")),
            _ => quedan.push((*palabra).to_owned()),
        }
        i += 1;
    }
    quedan.join(" ")
}

fn es_temporada(palabra: &str) -> bool {
    ["temporada", "season"].contains(&palabra)
}

/// «Ponme a Camela» no es instalar aMule porque suene parecido: quien quiere oír o ver algo no pide un programa. Se
/// busca lo que ha dicho.
pub(crate) fn no_es_un_programa(decision: &Decision, peticion: &str) -> Option<Decision> {
    const DE_PROGRAMA: &[&str] = &["programa", "app", "aplicacion", "juego", "software"];
    const DE_OIR: &[&str] = &[
        "escuchar",
        "escucha",
        "oir",
        "cancion",
        "canciones",
        "musica",
        "disco",
        "album",
    ];
    let Decision::Search(busqueda) = decision else {
        return None;
    };
    let de_programa =
        busqueda.install || busqueda.open_source || busqueda.category == Category::Software;
    let palabras = llanas(peticion);
    let dice = |lista: &[&str]| palabras.iter().any(|p| lista.contains(&p.as_str()));
    if !de_programa || !dice(DE_VER) || dice(DE_INSTALAR) || dice(DE_PROGRAMA) {
        return None;
    }
    let a_alguien = palabras
        .windows(2)
        .any(|v| v[0].starts_with("pon") && v[1] == "a");
    let de_oir = a_alguien || dice(DE_OIR);
    let encontrado = llanas(&busqueda.query);
    let suyo = leer(peticion).titulo;
    let se_parece = suyo.iter().any(|p| encontrado.contains(p));
    if suyo.is_empty() || se_parece && !de_oir {
        return None;
    }
    let mut suya = busqueda_a_ciegas(peticion);
    suya.install = false;
    if de_oir {
        suya.category = Category::Music;
    }
    if suya.then.is_empty() {
        suya.then.push(Faena::Ver);
    }
    Some(Decision::Search(suya))
}

/// Una palabra que no es una orden ni un saludo: será un nombre, no un encargo de varios pasos.
pub(crate) fn una_palabra_suelta(peticion: &str) -> bool {
    let palabras = llanas(peticion);
    matches!(&palabras[..], [una] if !una.starts_with("ayud"))
        && !crate::tema::es_una_frase_en_chino(peticion)
        && pide_contenido(peticion)
}

/// La búsqueda de lo que se pide cuando el modelo no ha sabido decirla, con lo que se quiera hacer al llegar.
pub(crate) fn busqueda_a_ciegas(peticion: &str) -> SearchPlan {
    let mut busqueda = busqueda_de(peticion);
    match intencion(peticion) {
        Some(Faena::Instalar) => busqueda.install = true,
        Some(Faena::EnviarATele) if busqueda.then.is_empty() => {
            busqueda.then.push(Faena::EnviarATele);
        }
        _ => {}
    }
    busqueda
}

/// Qué se buscaría con lo que ha escrito la persona, sin los verbos ni la cortesía.
pub(crate) fn busqueda_de(peticion: &str) -> SearchPlan {
    let mut busqueda = plan(peticion);
    let pedida = leer(peticion);
    if !pedida.titulo.is_empty() {
        // Tal como lo ha escrito: en «26.04» el punto cuenta.
        let mut partes: Vec<String> = peticion
            .split_whitespace()
            .map(|p| p.trim_matches(|c: char| !c.is_alphanumeric()))
            .filter(|p| llanas(p).iter().any(|x| pedida.titulo.contains(x)))
            .map(str::to_owned)
            .collect();
        partes.extend(pedida.año.map(|a| a.to_string()));
        match (pedida.temporada, pedida.episodio) {
            (Some(t), Some(e)) => partes.push(format!("S{t:02}E{e:02}")),
            (Some(t), None) => partes.push(format!("S{t:02}")),
            _ => {}
        }
        busqueda.query = partes.join(" ");
    }
    if let Some(quien) = crate::tema::musica_de(&busqueda.query, peticion) {
        (busqueda.query, busqueda.category) = (quien, Category::Music);
    }
    busqueda
}

/// Lo que se pide y ya se tiene: `None` si no es para usarlo, si no está o si se pide otro.
///
/// Con `busqueda`, lo que ha entendido el modelo; sin ella, solo lo que dice la persona.
pub(crate) fn ya_esta(
    peticion: &str,
    busqueda: Option<&SearchPlan>,
    situacion: &Situacion,
) -> Option<Decision> {
    if llanas(peticion)
        .iter()
        .any(|p| PIDE_OTRA.contains(&p.as_str()))
    {
        return None;
    }
    let mut que: Vec<Faena> = busqueda.map(|b| b.then.clone()).unwrap_or_default();
    if busqueda.is_some_and(|b| b.install) && !que.contains(&Faena::Instalar) {
        que.insert(0, Faena::Instalar);
    }
    if que.is_empty() {
        que.extend(intencion(peticion));
    }
    if que.is_empty() || !que.iter().all(es_usarla) {
        return None;
    }
    let cuales = cuales(peticion, busqueda, situacion, Parecido::Misma);
    (!cuales.is_empty()).then(|| Decision::YaEsta {
        que,
        cuales,
        busqueda: busqueda.cloned().unwrap_or_else(|| busqueda_de(peticion)),
    })
}

/// Las descargas que se parecen así a lo pedido, según lo que dice la persona o, si no se la entiende,
/// según lo que ha entendido el modelo: «la de antes, la de Lang» solo la entiende él.
fn cuales(
    peticion: &str,
    busqueda: Option<&SearchPlan>,
    situacion: &Situacion,
    buscado: Parecido,
) -> Vec<usize> {
    let dichas = plan(peticion);
    let lineas = dichas
        .quality
        .or_else(|| busqueda.and_then(|b| b.quality.clone()))
        .and_then(|q| q.resolution);
    let idioma = dichas
        .language
        .or_else(|| busqueda.and_then(|b| b.language.clone()));
    let iguales = |texto: &str| -> Vec<usize> {
        let pedida = leer(texto);
        situacion
            .descargas
            .iter()
            .enumerate()
            .filter(|(_, d)| {
                d.obra
                    .as_ref()
                    .is_some_and(|o| comparar(&pedida, o, lineas, idioma.as_deref()) == buscado)
            })
            .map(|(i, _)| i)
            .collect()
    };
    let dicho = iguales(peticion);
    if dicho.is_empty() {
        busqueda.map(|b| iguales(&b.query)).unwrap_or_default()
    } else {
        dicho
    }
}

/// Si se pregunta por los virus de una descarga y el modelo contesta de memoria, lo cuenta la app: él solo ve
/// una palabra del análisis, y con ella puede prometer de más.
fn sobre_su_analisis(peticion: &str, respuesta: &str, situacion: &Situacion) -> Option<Decision> {
    let dichas = llanas(peticion);
    let palabra = |p: &String| {
        ["virus", "antivirus", "malware", "troyano"].contains(&p.as_str())
            || p.starts_with("infectad")
    };
    let seguidas = |a: &str, b: &str| dichas.windows(2).any(|v| v[0] == a && v[1] == b);
    let pregunta = dichas.iter().any(palabra)
        || seguidas("de", "fiar")
        || seguidas("sin", "miedo")
        || seguidas("es", "segura")
        || seguidas("es", "seguro");
    if !pregunta {
        return None;
    }
    // De cuál habla lo dice su respuesta. Si nombra varias, la conversación es de otra cosa.
    let mut nombradas: Vec<usize> = respuesta
        .split('#')
        .skip(1)
        .filter_map(|resto| {
            let numero: String = resto.chars().take_while(char::is_ascii_digit).collect();
            let n = numero.parse::<usize>().ok()?.checked_sub(1)?;
            (n < situacion.descargas.len()).then_some(n)
        })
        .collect();
    nombradas.sort_unstable();
    nombradas.dedup();
    let [n] = nombradas[..] else {
        return None;
    };
    let peticion = Peticion::ExplicarAnalisis(n);
    let frase = peticion.frase();
    Some(Decision::Mac(peticion, frase))
}

/// «¿Tienes la de Coco?», «oye, ¿tenéis el disco de Estopa?»: pregunta si la hay. Devuelve lo que nombra, sin el
/// «tienes». Pide un artículo o una clase de cosa detrás: «¿tienes modo oscuro?» habla de la app.
pub(crate) fn si_la_hay(peticion: &str) -> Option<String> {
    const TIENES: &[&str] = &["tienes", "teneis", "tendras", "tendreis"];
    const ARTICULOS: &[&str] = &[
        "el", "la", "los", "las", "un", "una", "algo", "alguna", "algun",
    ];
    const CLASES: &[&str] = &[
        "de",
        "del",
        "peli",
        "pelis",
        "pelicula",
        "peliculas",
        "serie",
        "series",
        "cancion",
        "canciones",
        "disco",
        "discos",
        "album",
        "juego",
        "juegos",
        "libro",
        "libros",
        "comic",
        "comics",
        "manga",
        "anime",
        "documental",
        "documentales",
    ];
    const VAGAS: &[&str] = &[
        "buena",
        "bueno",
        "buenas",
        "buenos",
        "nueva",
        "nuevo",
        "chula",
        "chulo",
        "divertida",
        "divertido",
        "interesante",
        "entretenida",
        "corta",
        "corto",
        "larga",
        "gratis",
    ];
    let trozos: Vec<&str> = peticion.split_whitespace().collect();
    let dice =
        |t: &str, lista: &[&str]| matches!(&llanas(t)[..], [una] if lista.contains(&una.as_str()));
    let i = trozos.iter().position(|t| dice(t, TIENES))?;
    // Delante, solo cortesía: en «las que tienes» no pregunta.
    let antes = trozos[..i]
        .iter()
        .all(|t| dice(t, &["oye", "hola", "y", "perdona", "buenas"]));
    let (articulo, clase) = (trozos.get(i + 1)?, trozos.get(i + 2)?);
    let resto = trozos[i + 1..].join(" ").replace(['¿', '?'], "");
    let titulo = leer(&resto).titulo;
    // «Una peli buena» o «algo de miedo» no nombran ninguna: lo entiende el modelo.
    let de_ninguna = |p: &String| {
        [LO_SUYO, GENEROS, VAGAS]
            .iter()
            .any(|lista| lista.contains(&p.as_str()))
    };
    let nombra = (1..=4).contains(&titulo.len()) && !titulo.iter().any(de_ninguna);
    (antes && dice(articulo, ARTICULOS) && dice(clase, CLASES) && nombra).then_some(resto)
}

/// Las descargas que son lo que se pregunta si hay: se ofrecen, con buscar otra a mano.
pub(crate) fn la_tiene(nombrada: &str, situacion: &Situacion) -> Option<Decision> {
    let cuales = cuales(nombrada, None, situacion, Parecido::Misma);
    let que = vec![Faena::Ver];
    (!cuales.is_empty()).then(|| Decision::YaEsta {
        cuales,
        busqueda: SearchPlan {
            then: que.clone(),
            ..busqueda_de(nombrada)
        },
        que,
    })
}

/// «Ponla en la tele», sin decir cuál: las que son de ver o de oír, y la app quita las que aún no se puedan. El modelo no ve sus nombres y
/// preguntaba por números. Con resultados delante no: «la» puede ser uno de ellos.
pub(crate) fn a_la_tele(peticion: &str, situacion: &Situacion) -> Option<Decision> {
    let palabras = llanas(peticion);
    let vaga = intencion(peticion) == Some(Faena::EnviarATele)
        && leer(peticion) == Pedida::default()
        // «Ponme la tele» es otra cosa.
        && palabras.iter().any(|p| p == "en")
        && !palabras.iter().any(|p| PIDE_OTRA.contains(&p.as_str()));
    if !vaga || situacion.resultados_a_la_vista > 0 {
        return None;
    }
    let se_ve =
        |clase: Option<&str>| clase.is_none_or(|c| ["vídeo", "audio", "carpeta"].contains(&c));
    let cuales: Vec<usize> = situacion
        .descargas
        .iter()
        .enumerate()
        .filter(|(_, d)| se_ve(d.clase))
        .map(|(i, _)| i)
        .collect();
    (!cuales.is_empty()).then(|| Decision::YaEsta {
        que: vec![Faena::EnviarATele],
        cuales,
        // No ha nombrado nada que buscar.
        busqueda: plan(""),
    })
}

/// Si contesta «¿cuál?» nombrando varias, se contesta pulsando.
fn pregunta_cual(respuesta: &str, situacion: &Situacion) -> Option<Decision> {
    let cuantas = situacion.descargas.len();
    let nombra = |n: &usize| {
        respuesta.match_indices(&format!("#{n}")).any(|(i, dicho)| {
            !respuesta[i + dicho.len()..].starts_with(|c: char| c.is_ascii_digit())
        })
    };
    let todas = (2..=ORDINALES.len()).contains(&cuantas) && (1..=cuantas).all(|n| nombra(&n));
    let pregunta =
        respuesta.trim_end().ends_with('?') && llanas(respuesta).iter().any(|p| p == "cual");
    (todas && pregunta).then(|| Decision::Pregunta {
        texto: respuesta.to_owned(),
        opciones: ORDINALES[..cuantas]
            .iter()
            .map(|o| (*o).to_owned())
            .collect(),
    })
}

/// Repasa lo que ha decidido el modelo con lo que la app sabe de la lista.
pub(crate) fn repasar(decision: Decision, peticion: &str, situacion: &Situacion) -> Decision {
    match &decision {
        Decision::Reply(respuesta) => sobre_su_analisis(peticion, respuesta, situacion)
            .or_else(|| a_la_tele(peticion, situacion))
            .or_else(|| si_la_hay(peticion).map(|n| Decision::Search(busqueda_a_ciegas(&n))))
            .or_else(|| pregunta_cual(respuesta, situacion))
            .or_else(|| {
                quiere_algo(peticion).then(|| {
                    ya_esta(peticion, None, situacion)
                        .unwrap_or_else(|| Decision::Search(busqueda_a_ciegas(peticion)))
                })
            })
            .unwrap_or(decision),
        Decision::Pregunta { .. } if de_alguien(peticion) => {
            Decision::Search(busqueda_a_ciegas(peticion))
        }
        Decision::Pregunta { .. } => a_la_tele(peticion, situacion)
            .or_else(|| si_la_hay(peticion).map(|n| Decision::Search(busqueda_a_ciegas(&n))))
            .unwrap_or(decision),
        // Ni varios pasos ni enseñar toda la Biblioteca: pregunta por una.
        Decision::Tarea | Decision::Mac(Peticion::Biblioteca(_), _) => {
            si_la_hay(peticion).map_or(decision, |n| Decision::Search(busqueda_a_ciegas(&n)))
        }
        Decision::Search(busqueda) => {
            ya_esta(peticion, Some(busqueda), situacion).unwrap_or(decision)
        }
        Decision::Act(
            accion @ (Accion::Limitar { .. } | Accion::Descarga(_, EnDescarga::Limitar { .. })),
            _,
        ) => crate::limites::no_lo_ha_pedido(accion, peticion, situacion).unwrap_or(decision),
        Decision::Act(
            Accion::Descarga(n, que @ (EnDescarga::Ver | EnDescarga::EnviarATele)),
            _,
        ) => {
            let faena = if *que == EnDescarga::Ver {
                Faena::Ver
            } else {
                Faena::EnviarATele
            };
            cotejar(*n, vec![faena], peticion, situacion).unwrap_or(decision)
        }
        Decision::Mac(Peticion::Plan(pasos), _)
            if pasos
                .iter()
                .all(|p| es_usarla(&p.que) && p.descarga == pasos[0].descarga) =>
        {
            let que = pasos.iter().map(|p| p.que.clone()).collect();
            cotejar(pasos[0].descarga, que, peticion, situacion).unwrap_or(decision)
        }
        _ => decision,
    }
}

/// Si un nombre nuevo no lo ha escrito la persona, se le pregunta. El modelo no ve los nombres que hay,
/// así que el que no copia de ella se lo inventa: a «ponle corto de dragones» propuso otro título.
pub(crate) fn nombre_inventado(decision: &Decision, escrito: &str) -> Option<Decision> {
    let Decision::Mac(Peticion::Plan(pasos), _) = decision else {
        return None;
    };
    let escrito = llanas(escrito);
    let paso = pasos.iter().find(|p| {
        matches!(&p.que, Faena::Renombrar(nombre)
            if llanas(nombre).iter().any(|palabra| !escrito.contains(palabra)))
    })?;
    Some(Decision::Reply(format!(
        "¿Qué nombre le pongo a #{}?",
        paso.descarga + 1
    )))
}

/// El modelo ha elegido usar la descarga `n`. Si lo que se pide tiene título, manda lo que la app
/// encuentra con él: así «Buscar otra» está a mano tanto si el modelo acierta como si no. Si de esa obra
/// solo hay otro año u otro capítulo, se busca el que se pide. Sin título («abre la primera») no hay nada
/// que cotejar.
fn cotejar(n: usize, que: Vec<Faena>, peticion: &str, situacion: &Situacion) -> Option<Decision> {
    let mismas = cuales(peticion, None, situacion, Parecido::Misma);
    let de_esta = mismas.first().copied().unwrap_or(n);
    let mut busqueda = busqueda_de(peticion);
    if busqueda.category == Category::Other {
        busqueda.category = match situacion.descargas.get(de_esta)?.obra.as_ref() {
            Some(o) if o.programa => Category::Software,
            Some(o) if o.temporada.is_some() => Category::Tv,
            _ => Category::Other,
        };
    }
    busqueda.install = que.contains(&Faena::Instalar);
    busqueda.then.clone_from(&que);
    busqueda.then.retain(|q| *q != Faena::Instalar);
    if !mismas.is_empty() {
        return Some(Decision::YaEsta {
            que,
            cuales: mismas,
            busqueda,
        });
    }
    cuales(peticion, None, situacion, Parecido::OtraVersion)
        .contains(&n)
        .then_some(Decision::Search(busqueda))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::acciones::Paso;

    fn obra(titulo: &str, año: Option<i64>) -> Obra {
        Obra {
            titulo: titulo.to_owned(),
            año,
            ..Obra::default()
        }
    }

    fn episodio(titulo: &str, temporada: i64, episodio: Option<i64>) -> Obra {
        Obra {
            temporada: Some(temporada),
            episodio,
            ..obra(titulo, None)
        }
    }

    fn con(obras: Vec<Obra>) -> Situacion {
        let mut s = Situacion::default();
        for o in obras {
            s.anotar("nombre", "terminada", 100.0).expect("cabe").obra = Some(o);
        }
        s
    }

    #[test]
    fn un_tema_se_busca_ya_y_se_puede_afinar() {
        for (dice, busca, idioma) in [
            ("algo de miedo", "terror", None),
            ("ponme algo de miedo en español", "terror", Some("es")),
            ("quiero ver una de risa", "comedia", None),
            ("una de ciencia ficción", "ciencia ficción", None),
            ("una peli de acción buena", "acción", None),
            ("algo para reírme", "comedia", None),
        ] {
            let b = de_un_tema(dice).unwrap_or_else(|| panic!("«{dice}» no se busca"));
            assert_eq!(
                (b.query.as_str(), b.language.as_deref()),
                (busca, idioma),
                "{dice}"
            );
            assert_eq!(b.category, Category::Movies, "{dice}");
            assert_eq!(afinar(&b).len(), 3, "{dice}");
        }
        // Lo que se ofrece para afinar también se busca ya.
        for opcion in TEMAS.iter().flat_map(|t| t.afinar) {
            assert!(de_un_tema(opcion).is_some(), "{opcion}");
        }
        for no in [
            "algo de estopa",
            "una de miedo con lon chaney",
            "terror",
            "piratas del caribe",
            "¿qué es una comedia?",
            "quita la de miedo",
            "la guerra de las galaxias",
            "cumbres de época 1920",
            "algo",
        ] {
            assert_eq!(de_un_tema(no), None, "{no}");
        }
    }

    #[test]
    fn ni_anos_ni_temporadas_ni_calidades_ni_idiomas_que_nadie_ha_dicho() {
        let con = |query: &str| SearchPlan {
            query: query.to_owned(),
            ..plan("")
        };
        for (dice, pone, queda) in [
            ("quiero ver silo en español", "Silo 2023", "Silo"),
            ("silo", "Silo (2023)", "Silo"),
            ("silo", "Silo S01", "Silo"),
            ("silo", "Silo Temporada 1", "Silo"),
            ("silo", "Silo Season 2", "Silo"),
            ("silo", "Silo 1080p", "Silo"),
            ("silo", "Silo Español", "Silo"),
            ("silo temporada 2", "Silo 2023 S02", "Silo S02"),
            ("silo temporada 2", "Silo season 2", "Silo S02"),
            ("t2 trainspotting", "T2 Trainspotting", "T2 Trainspotting"),
            ("la segunda temporada de silo", "Silo S02", "Silo S02"),
            (
                "la casa de papel t3",
                "La Casa de Papel T3",
                "La Casa de Papel S03",
            ),
            (
                "la casa de papel t3",
                "La Casa de Papel Temporada 3",
                "La Casa de Papel S03",
            ),
            ("dune 2021", "Dune 2021", "Dune 2021"),
            ("la dune del 84", "Dune 1984", "Dune 1984"),
            ("matrix", "The Matrix 1999", "The Matrix"),
            (
                "blade runner 2049",
                "Blade Runner 2049",
                "Blade Runner 2049",
            ),
            ("1917", "1917", "1917"),
            // Completar o corregir un título es lo que se quiere.
            ("one punch", "One Punch Man", "One Punch Man"),
            ("one punch español", "One Punch Man", "One Punch Man"),
            (
                "señor de los anillos",
                "El Señor de los Anillos",
                "El Señor de los Anillos",
            ),
            ("harry poter", "Harry Potter", "Harry Potter"),
            ("la de los minions", "Despicable Me 2010", "Despicable Me"),
            ("un trabajo en italia", "The Italian Job", "The Italian Job"),
            (
                "la telaraña de carlota",
                "Charlotte's Web",
                "Charlotte's Web",
            ),
        ] {
            let mut b = con(pone);
            quitar_lo_no_dicho(&mut b, dice, None);
            assert_eq!(b.query, queda, "«{dice}», «{pone}»");
        }
        // Las condiciones tampoco, salvo que se digan o vengan de antes.
        let cond = SearchPlan {
            query: "Silo".to_owned(),
            ..plan("en español 1080p")
        };
        let idioma = |dice: &str, antes: Option<&SearchPlan>| {
            let mut b = cond.clone();
            quitar_lo_no_dicho(&mut b, dice, antes);
            (b.language.is_some(), b.quality.is_some())
        };
        assert_eq!(idioma("silo", None), (false, false));
        assert_eq!(idioma("silo en castellano", None), (true, false));
        assert_eq!(idioma("silo en 4k", None), (false, true));
        assert_eq!(idioma("silo en latino", None), (true, false));
        assert_eq!(idioma("la segunda", Some(&cond)), (true, true));
        let mut b = con("Dune 2021");
        quitar_lo_no_dicho(&mut b, "en 4k", Some(&con("Dune 2021")));
        assert_eq!(b.query, "Dune 2021");
    }

    #[test]
    fn la_temporada_que_se_dice_va_en_la_busqueda() {
        for (dice, pone, queda) in [
            (
                "breaking bad temporada 2",
                "Breaking Bad",
                "Breaking Bad S02",
            ),
            ("la casa de papel t3", "Money Heist", "Money Heist S03"),
            ("silo 2x05", "Silo", "Silo S02E05"),
            ("silo s02", "Silo S02", "Silo S02"),
            ("silo temporada 2", "Silo S02E01", "Silo S02E01"),
            ("silo", "Silo", "Silo"),
        ] {
            let mut b = SearchPlan {
                query: pone.to_owned(),
                ..plan("")
            };
            poner_la_temporada(&mut b, dice);
            assert_eq!(b.query, queda, "{dice}");
        }
    }

    #[test]
    fn si_pregunta_cual_se_contesta_pulsando() {
        let mut s = Situacion::default();
        s.anotar("una", "bajando", 40.0);
        s.anotar("otra", "pausada", 10.0);
        let dice =
            "Hay dos: #1 se está descargando y #2 está pausada. ¿Cuál quieres ver en la tele?";
        let Some(Decision::Pregunta { texto, opciones }) = pregunta_cual(dice, &s) else {
            panic!("sin botones");
        };
        assert_eq!((texto.as_str(), opciones.len()), (dice, 2));
        for no in ["#1 y #2 están bien.", "¿Cuál?", "¿Cuál, #1 o #12?"] {
            assert_eq!(pregunta_cual(no, &s), None, "{no}");
        }
    }

    /// La persona preguntó «tienes la de coco?» y la app le devolvió otra pregunta.
    #[test]
    fn preguntar_si_la_hay_la_busca_y_si_ya_se_tiene_se_ofrece() {
        for (dice, busca) in [
            ("tienes la de coco?", "coco"),
            ("¿Tienes la de Coco?", "Coco"),
            ("oye, tenéis la peli Coco", "Coco"),
            ("tienes el disco de Estopa?", "Estopa"),
            ("y tienes la serie Dark en inglés", "Dark"),
        ] {
            let nombrada = si_la_hay(dice).unwrap_or_else(|| panic!("«{dice}» no la nombra"));
            assert_eq!(busqueda_de(&nombrada).query, busca, "{dice}");
            // Dude como dude el modelo, se busca.
            let duda = Decision::Pregunta {
                texto: "¿La de Pixar?".into(),
                opciones: vec!["Sí".into()],
            };
            let habla = Decision::Reply("¿La de Pixar, o a otro?".into());
            for d in [habla, duda, Decision::Tarea] {
                let d = repasar(d, dice, &Situacion::default());
                assert!(
                    matches!(&d, Decision::Search(p) if p.query == busca),
                    "{dice}: {d:?}"
                );
            }
        }
        for no in [
            "tienes virus?",
            "tienes modo oscuro",
            "tienes una peli buena?",
            "tienes algo de miedo",
            "tienes una de esas",
            "las que tienes de coco",
            "tienes la de",
            "tienes",
            "la de coco",
        ] {
            assert_eq!(si_la_hay(no), None, "{no}");
        }
        let s = con(vec![obra("Dune", Some(2021)), obra("Coco", Some(2017))]);
        let nombrada = si_la_hay("tienes la de coco?").expect("la nombra");
        assert!(matches!(
            la_tiene(&nombrada, &s),
            Some(Decision::YaEsta { que, cuales, busqueda })
                if que == [Faena::Ver] && cuales == [1] && busqueda.query == "coco"
        ));
        assert_eq!(la_tiene("la de shrek", &s), None);
    }

    /// «Ponla en la tele» acababa en una pregunta con números. Las ofrece la app, y solo las que se ven ahí.
    #[test]
    fn ponla_en_la_tele_sin_decir_cual_ensena_las_que_se_pueden_ver() {
        let mut s = con(vec![
            obra("Dune", None),
            obra("OBS", None),
            obra("Coco", None),
        ]);
        s.descargas[0].clase = Some("vídeo");
        s.descargas[1].clase = Some("programa para Mac");
        let ofrece = |dice: &str, s: &Situacion| match a_la_tele(dice, s) {
            Some(Decision::YaEsta {
                que,
                cuales,
                busqueda,
            }) => {
                assert_eq!(que, [Faena::EnviarATele]);
                assert_eq!(busqueda.query, "", "no hay nada que buscar");
                Some(cuales)
            }
            None => None,
            otra => panic!("«{dice}»: {otra:?}"),
        };
        for si in [
            "ponla en la tele",
            "Ponmela en la tele, porfa",
            "quiero verla en la tele",
        ] {
            assert_eq!(ofrece(si, &s), Some(vec![0, 2]), "{si}");
        }
        for no in [
            "pon dune en la tele",
            "pon la primera en la tele",
            "ponme otra en la tele",
            "ponme la tele",
            "ponla",
            "borra la de la tele",
        ] {
            assert_eq!(ofrece(no, &s), None, "{no}");
        }
        let duda = Decision::Reply("Hay dos: #1 y #3. ¿Cuál quieres?".into());
        let d = repasar(duda, "ponla en la tele", &s);
        assert!(matches!(d, Decision::YaEsta { .. }), "{d:?}");
        // Puede ser uno de los que se acaban de buscar.
        s.resultados_a_la_vista = 3;
        assert_eq!(ofrece("ponla en la tele", &s), None);
        assert_eq!(ofrece("ponla en la tele", &Situacion::default()), None);
    }

    #[test]
    fn cuanto_queda_lo_dice_la_app() {
        let mut s = Situacion {
            disco_libre_gb: Some(433),
            ..Situacion::default()
        };
        let dice = |que: &str, s: &Situacion| match cuanto_queda(que, s) {
            Some(Decision::Reply(t)) => t,
            otra => panic!("«{que}»: {otra:?}"),
        };
        let libre = "En el disco quedan 433 GB libres.";
        assert_eq!(
            dice("cuánto queda", &s),
            format!("Ahora no se está descargando nada. {libre}")
        );
        s.anotar("una", "terminada", 100.0);
        s.anotar("otra", "bajando", 40.0);
        assert_eq!(dice("¿Cuánto le falta?", &s), "#2 va ya por el 40 %.");
        assert_eq!(
            dice("cuánto me queda para que acabe", &s),
            "#2 va ya por el 40 %."
        );
        for disco in ["cuánto espacio me queda", "cuánto queda en el disco"] {
            assert_eq!(dice(disco, &s), libre, "{disco}");
        }
        for no in ["cuánto queda de la serie silo", "cuánto dura", "cuánto"] {
            assert_eq!(cuanto_queda(no, &s), None, "{no}");
        }
    }

    #[test]
    fn poner_a_alguien_no_instala_un_programa() {
        let programa = |query: &str| {
            Decision::Search(SearchPlan {
                query: query.to_owned(),
                category: Category::Software,
                open_source: true,
                install: true,
                ..plan("")
            })
        };
        let Some(Decision::Search(b)) = no_es_un_programa(&programa("aMule"), "ponme a camela")
        else {
            panic!("sigue instalando");
        };
        assert_eq!((b.query.as_str(), b.category), ("camela", Category::Music));
        assert!(!b.install && !b.open_source && b.then == [Faena::Ver]);
        for (dice, sale) in [
            ("instálame blender", "Blender"),
            ("pon un programa para editar vídeo", "Kdenlive"),
            ("ponme el blender", "Blender"),
            ("necesito el word", "LibreOffice"),
        ] {
            assert_eq!(no_es_un_programa(&programa(sale), dice), None, "{dice}");
        }
        assert!(una_palabra_suelta("asdfgh") && !una_palabra_suelta("ayuda"));
        assert!(!una_palabra_suelta("hola") && !una_palabra_suelta("dos palabras"));
    }

    /// Las que se proponen sin que el modelo haya dicho nada.
    fn encajan(peticion: &str, s: &Situacion) -> Vec<usize> {
        match ya_esta(peticion, None, s) {
            Some(Decision::YaEsta { cuales, .. }) => cuales,
            _ => Vec::new(),
        }
    }

    #[test]
    fn se_encuentra_por_su_titulo_se_pida_como_se_pida() {
        let s = con(vec![
            obra("Metropolis", Some(1927)),
            obra("Un perro andaluz", Some(1929)),
            obra("Nina Simone - Pastel Blues", Some(1965)),
            obra("Rocky II", None),
            obra("Blade Runner 2049", Some(2017)),
            obra("1917", Some(2019)),
            Obra {
                programa: true,
                ..obra("OBS-Studio-33.0.3.dmg", None)
            },
        ]);
        for (peticion, cual) in [
            ("ponme metrópolis, quiero verla", 0),
            ("quiero ver la peli Metropolis de 1927 en la tele", 0),
            ("pon perro andaluz", 1),
            ("quiero escuchar pastel blues", 2),
            ("ponme rocky 2", 3),
            ("ponme blade runner 2049", 4),
            ("quiero ver 1917", 5),
            ("instálame el OBS", 6),
            ("abre obs studio", 6),
        ] {
            assert_eq!(encajan(peticion, &s), [cual], "{peticion}");
        }
    }

    #[test]
    fn un_titulo_parecido_u_otra_version_no_es_lo_que_se_pide() {
        let mut cuatro_k = obra("Sintel", Some(2010));
        cuatro_k.lineas = Some(1080);
        cuatro_k.idioma = Some("en".to_owned());
        let s = con(vec![
            obra("Metropolis", Some(1927)),
            obra("Matrix Reloaded", Some(2003)),
            cuatro_k,
            obra("Blade Runner", Some(1982)),
        ]);
        for peticion in [
            "ponme metropolis la de 2001",
            "ponme matrix",
            "ponme matrix revolutions",
            "quiero ver sintel en 4k",
            "quiero ver sintel en español",
            "ponme blade runner 2049",
            // No es para usarla, o es otra.
            "descarga metropolis",
            "ponme otra de metropolis",
            "borra metropolis",
        ] {
            assert_eq!(encajan(peticion, &s), [0_usize; 0], "{peticion}");
        }
    }

    #[test]
    fn cada_capitulo_es_suyo() {
        let s = con(vec![
            episodio("Silo", 3, Some(4)),
            episodio("Silo", 3, Some(5)),
            episodio("Dark", 1, None),
        ]);
        assert_eq!(encajan("ponme silo", &s), [0, 1], "elige la persona");
        assert_eq!(encajan("ponme el capítulo 5 de silo", &s), [1]);
        assert_eq!(encajan("ponme silo s03e04", &s), [0]);
        assert_eq!(encajan("ponme silo 3x05", &s), [1]);
        assert_eq!(
            encajan("ponme silo temporada 3 episodio 6", &s),
            [0_usize; 0]
        );
        assert_eq!(encajan("ponme el siguiente de silo", &s), [0_usize; 0]);
        // La temporada entera trae el capítulo.
        assert_eq!(encajan("ponme dark temporada 1 capítulo 3", &s), [2]);
        assert_eq!(encajan("ponme dark temporada 2", &s), [0_usize; 0]);
    }

    #[test]
    fn lo_que_entiende_el_modelo_tambien_cuenta() {
        let s = con(vec![obra("The Kingdom", Some(1994))]);
        let mut p = plan("The Kingdom 1994");
        p.then = vec![Faena::Ver];
        let ya = repasar(
            Decision::Search(p.clone()),
            "ponme el reino, la de von Trier",
            &s,
        );
        assert!(matches!(ya, Decision::YaEsta { ref cuales, .. } if *cuales == [0]));
        // «Bájala y conviértela» no es usar la que se tiene.
        p.then = vec![Faena::Convertir(None), Faena::Ver];
        let busca = Decision::Search(p);
        assert_eq!(repasar(busca.clone(), "baja el reino", &s), busca);
    }

    #[test]
    fn si_el_modelo_se_equivoca_de_descarga_se_corrige() {
        let ver = |n| Decision::Act(Accion::Descarga(n, EnDescarga::Ver), String::new());
        let s = con(vec![
            obra("Matrix", Some(1999)),
            obra("Matrix Reloaded", Some(2003)),
            episodio("Silo", 3, Some(4)),
        ]);
        let pide = |d, texto: &str| repasar(d, texto, &s);
        // Acierte o no, se propone la buena y buscar otra sigue a mano.
        for elegida in [0, 1] {
            assert!(matches!(
                pide(ver(elegida), "ponme matrix"),
                Decision::YaEsta { que, cuales, busqueda }
                    if cuales == [0] && que == [Faena::Ver]
                        && busqueda.query == "matrix" && busqueda.then == [Faena::Ver]
            ));
        }
        // Ese capítulo no se tiene: ponerle otro sería peor que buscarlo.
        assert!(matches!(
            pide(ver(2), "ponme silo s03e05"),
            Decision::Search(p) if p.query == "silo S03E05" && p.category == Category::Tv
                && p.then == [Faena::Ver]
        ));
        // Sin título que comparar manda el modelo.
        assert_eq!(pide(ver(1), "ponme la segunda"), ver(1));
        let abre = Decision::Mac(
            Peticion::Plan(vec![Paso {
                descarga: 2,
                que: Faena::Abrir,
            }]),
            String::new(),
        );
        assert_eq!(pide(abre.clone(), "abre la última"), abre);
    }

    #[test]
    fn de_los_virus_de_una_descarga_habla_la_app_y_no_el_modelo() {
        let mut s = Situacion::default();
        for nombre in ["Sintel", "The Kingdom"] {
            s.anotar(nombre, "terminada", 100.0);
        }
        let repasa = |pide: &str, dice: &str| repasar(Decision::Reply(dice.to_owned()), pide, &s);
        for pide in [
            "¿the kingdom tiene virus?",
            "¿es de fiar?",
            "¿puedo abrirla sin miedo?",
            "¿está infectada?",
        ] {
            let d = repasa(
                pide,
                "La #2 está limpia, ábrela tranquilo. La #2 es segura.",
            );
            assert!(
                matches!(d, Decision::Mac(Peticion::ExplicarAnalisis(1), _)),
                "{pide}: {d:?}"
            );
        }
        // De otra cosa, de varias o de una que no existe, vale lo que diga.
        for (pide, dice) in [
            ("¿cómo va?", "La #2 va al 40 %."),
            ("¿estás seguro?", "Sí, la #1 ya ha terminado."),
            ("¿alguna tiene virus?", "La #1 y la #2 están limpias."),
            ("¿tiene virus?", "La #7 está limpia."),
            ("¿qué es un virus?", "Un programa que hace daño."),
        ] {
            assert!(matches!(repasa(pide, dice), Decision::Reply(_)), "{pide}");
        }
    }

    #[test]
    fn instalar_lo_que_ya_se_tiene_tambien_deja_buscar_otro() {
        let s = con(vec![Obra {
            programa: true,
            ..obra("OBS-Studio-33.0.3.dmg", None)
        }]);
        let paso = |que| Paso { descarga: 0, que };
        let plan = |pasos| Decision::Mac(Peticion::Plan(pasos), String::new());
        let pide = |d| repasar(d, "instala el obs y ábrelo", &s);
        let que_se_usa = vec![Faena::Instalar, Faena::Abrir];
        assert!(matches!(
            pide(plan(que_se_usa.iter().cloned().map(paso).collect())),
            Decision::YaEsta { que, busqueda, .. }
                if que == que_se_usa && busqueda.install
                    && busqueda.then == [Faena::Abrir] && busqueda.category == Category::Software
        ));
        // Tirarla o convertirla es cosa de esa, no de otra copia.
        let tira = plan(vec![paso(Faena::Papelera)]);
        assert_eq!(pide(tira.clone()), tira);
    }

    #[test]
    fn un_nombre_que_no_ha_escrito_la_persona_se_pregunta() {
        let renombra = |nombre: &str| {
            let paso = Paso {
                descarga: 2,
                que: Faena::Renombrar(nombre.to_owned()),
            };
            Decision::Mac(Peticion::Plan(vec![paso]), String::new())
        };
        let escrito = "a la de sintel ponle de nombre corto de dragones";
        assert_eq!(
            nombre_inventado(&renombra("Corto de Dragones"), escrito),
            None
        );
        assert_eq!(
            nombre_inventado(&renombra("Dragones de Cristal"), escrito),
            Some(Decision::Reply("¿Qué nombre le pongo a #3?".to_owned()))
        );
        assert_eq!(
            nombre_inventado(&Decision::Reply("Hola".to_owned()), ""),
            None
        );
    }

    #[test]
    fn un_genero_no_es_el_nombre_de_nada() {
        let con = |query: &str, pide| {
            sin_nombre(
                &SearchPlan {
                    query: query.to_owned(),
                    category: Category::Games,
                    ..plan(pide)
                },
                pide,
            )
        };
        assert!(con("juego estrategia", "un juego de estrategia"));
        assert!(con("rol antiguo", "quiero jugar a algo de rol antiguo"));
        assert!(!con("terror", "terror") && !con("estopa", "algo de estopa"));
        for query in ["no sé", "no sé qué ver", "ver esta noche"] {
            assert!(con(query, "no sé qué ver esta noche"), "{query}");
        }
        assert!(
            !con("dune", "no sé qué ver, pon dune") && !con("no sé", "pon no sé de los planetas")
        );
    }

    /// El modelo lo toma por un tema, y buscarlo tal cual era «canciones Triana» en todas partes.
    #[test]
    fn de_las_canciones_de_alguien_se_busca_a_quien_las_canta() {
        for (dice, busca) in [
            ("pon canciones de Triana", "Triana"),
            ("ponme discos de Los Planetas", "Los Planetas"),
        ] {
            let b = busqueda_a_ciegas(dice);
            assert_eq!((b.query.as_str(), b.category), (busca, Category::Music));
        }
    }

    #[test]
    fn sin_modelo_se_busca_el_nombre_y_no_la_frase() {
        assert_eq!(
            busqueda_de("búscame ubuntu 26.04, porfa").query,
            "ubuntu 26.04"
        );
        assert!(pide_contenido("bájame ubuntu"));
        assert!(!pide_contenido("llámala Sintel en 4K, a sintel"));
    }

    /// El modelo puede dejarse lo que distingue lo que se busca. La app lo ha leído, y lo repone.
    #[test]
    fn lo_que_se_deja_el_modelo_se_repone() {
        let queda = |pide: &str, busca: &str, clase: Category| {
            let mut p = SearchPlan {
                query: busca.to_owned(),
                category: clase,
                language: None,
                quality: None,
                max_size_gb: None,
                open_source: false,
                install: false,
                then: Vec::new(),
            };
            poner_la_temporada(&mut p, pide);
            reponer_lo_dicho(&mut p, pide);
            let lineas = p.quality.and_then(|q| q.resolution).unwrap_or(0);
            (p.query, p.language.unwrap_or_default(), lineas)
        };
        use Category::{Movies, Music, Software, Tv};
        for (pide, busca, clase, titulo, idioma, lineas) in [
            ("silo segunda temporada", "Silo", Tv, "Silo S02", "", 0),
            (
                "silo segunda temporada",
                "Silo segunda temporada",
                Tv,
                "Silo S02",
                "",
                0,
            ),
            ("the third season of Dark", "Dark", Tv, "Dark S03", "", 0),
            (
                "quiero ver one punch man, la segunda temporada",
                "One Punch Man 2",
                Tv,
                "One Punch Man S02",
                "",
                0,
            ),
            (
                "la segunda temporada de mob psycho 2",
                "Mob Psycho 2",
                Tv,
                "Mob Psycho 2 S02",
                "",
                0,
            ),
            (
                "人生切割术第二季",
                "人生切割术",
                Tv,
                "人生切割术 S02",
                "",
                0,
            ),
            (
                "la casa de papel temporada 3",
                "La casa de papel S03",
                Tv,
                "La casa de papel S03",
                "",
                0,
            ),
            (
                "busca nosferatu 1922",
                "Nosferatu",
                Movies,
                "Nosferatu 1922",
                "",
                0,
            ),
            (
                "下载1922年的电影诺斯费拉图",
                "Nosferatu",
                Movies,
                "Nosferatu 1922",
                "",
                0,
            ),
            (
                "busca nosferatu 1922",
                "Nosferatu 1922",
                Movies,
                "Nosferatu 1922",
                "",
                0,
            ),
            (
                "el padrino 1080",
                "The Godfather",
                Movies,
                "The Godfather",
                "",
                1080,
            ),
            ("dune en español en 4k", "Dune", Movies, "Dune", "es", 2160),
            (
                "office 2021",
                "Microsoft Office",
                Software,
                "Microsoft Office 2021",
                "",
                0,
            ),
            (
                "ponme a la oreja de van gogh",
                "Van Gogh",
                Music,
                "la oreja de van gogh",
                "",
                0,
            ),
            // Y lo que no falta no se toca.
            (
                "silo primera y segunda temporada",
                "Silo",
                Tv,
                "Silo",
                "",
                0,
            ),
            (
                "películas de miedo de antes de 1990",
                "miedo",
                Movies,
                "miedo",
                "",
                0,
            ),
            ("dune de menos de 2000 MB", "Dune", Movies, "Dune", "", 0),
            ("dune que no sea en 4k", "Dune", Movies, "Dune", "", 0),
            (
                "en latino no, en castellano",
                "One Punch Man",
                Tv,
                "One Punch Man",
                "",
                0,
            ),
            (
                "quiero ver el paciente inglés",
                "El paciente inglés",
                Movies,
                "El paciente inglés",
                "",
                0,
            ),
            ("1917", "1917", Movies, "1917", "", 0),
            (
                "quiero oir a los chunguitos",
                "Los Chunguitos",
                Music,
                "Los Chunguitos",
                "",
                0,
            ),
            (
                "ponme a rosalia en la tele",
                "Rosalía",
                Music,
                "Rosalía",
                "",
                0,
            ),
            ("pon algo de queen", "Queen", Music, "Queen", "", 0),
        ] {
            let sale = queda(pide, busca, clase);
            assert_eq!(
                sale,
                (titulo.to_owned(), idioma.to_owned(), lineas),
                "{pide}"
            );
        }
    }
}
