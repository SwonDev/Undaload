//! De qué habla un título. Manda lo más concreto: una frase hecha antes que una palabra, una palabra antes
//! que el género, y el género antes que la clase. Lo que no se entiende no se inventa.

use std::collections::HashMap;
use std::sync::LazyLock;

use crate::adultos;
use crate::azar::{Azar, semilla};
use crate::escena::{Escena, Gesto, Hora, Lugar, Tiempo, Tinta};
use crate::significado::significados;
use crate::sujetos::{self, Seccion};

/// Qué clase de cosa es.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Clase {
    Pelicula,
    Serie,
    Musica,
    Libro,
    Comic,
    Juego,
    Programa,
    Movil,
    Modelo,
    Recurso,
    Documento,
    Imagen,
    Video,
    Otro,
    /// De esto no se cuenta más que lo que es.
    Adultos,
}

/// Lo que se sabe de una obra.
#[derive(Clone, Copy, Debug)]
pub struct Obra<'a> {
    pub titulo: &'a str,
    pub clase: Clase,
    pub genero: Option<&'a str>,
    /// Quien la firma: un músico, una escritora.
    pub autor: Option<&'a str>,
    /// Cuál de la familia es: la temporada, el disco. Cero, la obra.
    pub variacion: u16,
    /// De lo de adultos, si se puede leer su ambiente. Solo donde ya se enseña su título y con el filtro de
    /// menores pasado; si no, la suya es la misma para todas.
    pub ambiente: bool,
}

/// Hasta dónde se ha entendido.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Certeza {
    /// Solo la clase.
    Clase,
    Genero,
    /// Una palabra que dice poco: «hombre», «día».
    Floja,
    Autor,
    Titulo,
}

/// La escena de una obra y lo que la ha decidido.
#[derive(Clone, Debug)]
pub struct Entendido {
    pub escena: Escena,
    pub certeza: Certeza,
    /// Las palabras que han mandado, como están en el léxico.
    pub por: Vec<&'static str>,
}

/// Lo que aporta una palabra.
#[derive(Clone, Debug, Default)]
pub(crate) struct Aporta {
    floja: bool,
    /// Los que le van; cada obra se queda con uno.
    pub(crate) sujetos: Vec<&'static str>,
    pub(crate) companero: Option<&'static str>,
    cuantos: u8,
    lugar: Option<Lugar>,
    hora: Option<Hora>,
    tiempo: Option<Tiempo>,
    gesto: Option<Gesto>,
    tinta: Option<Tinta>,
}

pub(crate) type Lexico = HashMap<&'static str, Aporta>;

static LEXICO: LazyLock<[Lexico; 2]> = LazyLock::new(|| {
    leer(include_str!("../datos/lexico.txt")).expect("el léxico se comprueba en las pruebas")
});

/// Las obras que se conocen por su título entero.
static OBRAS: LazyLock<HashMap<String, (&'static str, Aporta)>> = LazyLock::new(|| {
    leer_obras(include_str!("../datos/obras.txt")).expect("las obras se comprueban en las pruebas")
});

/// Las palabras de una frase hecha, como mucho.
const FRASE: usize = 7;

pub(crate) fn leer(texto: &'static str) -> Result<[Lexico; 2], String> {
    let mut hay = [Lexico::new(), Lexico::new()];
    let mut parte = 0;
    for linea in texto.lines() {
        match linea {
            "[palabras]" => parte = 0,
            "[generos]" => parte = 1,
            _ if linea.is_empty() || linea.starts_with('#') => {}
            _ => {
                let (palabras, dice) = linea
                    .split_once(" = ")
                    .ok_or_else(|| format!("falta el igual: {linea}"))?;
                let floja = palabras.starts_with('?');
                let aporta = aporta(dice, floja).map_err(|e| format!("{e}: {linea}"))?;
                for p in palabras.trim_start_matches('?').split_whitespace() {
                    if hay[parte].insert(p, aporta.clone()).is_some() {
                        return Err(format!("«{p}» está dos veces"));
                    }
                }
            }
        }
    }
    Ok(hay)
}

fn leer_obras(texto: &'static str) -> Result<HashMap<String, (&'static str, Aporta)>, String> {
    let mut hay = HashMap::new();
    for linea in texto.lines().filter(|l| !l.starts_with('#')) {
        let (titulos, dice) = linea
            .rsplit_once(" = ")
            .ok_or_else(|| format!("falta el igual: {linea}"))?;
        let aporta = aporta(dice, false).map_err(|e| format!("{e}: {linea}"))?;
        for titulo in titulos.split(" / ") {
            if hay
                .insert(entero(titulo), (titulo, aporta.clone()))
                .is_some()
            {
                return Err(format!("«{titulo}» está dos veces"));
            }
        }
    }
    Ok(hay)
}

/// Un título para compararlo entero: sin el año, la temporada ni el artículo de delante.
fn entero(titulo: &str) -> String {
    let mut suyas = palabras(titulo.split(" · ").next().unwrap_or(titulo));
    let es_ano = |p: &String| p.len() == 4 && (p.starts_with("19") || p.starts_with("20"));
    if suyas.len() > 1 && suyas.last().is_some_and(es_ano) {
        suyas.pop();
    }
    if suyas.len() > 1 && ["el", "la", "los", "las", "the"].contains(&suyas[0].as_str()) {
        suyas.remove(0);
    }
    suyas.join(" ")
}

fn aporta(dice: &'static str, floja: bool) -> Result<Aporta, String> {
    let mut a = Aporta {
        floja,
        ..Aporta::default()
    };
    for trozo in dice.split_whitespace() {
        let mal = || format!("no se entiende «{trozo}»");
        let (que, valor) = trozo.split_once(':').ok_or_else(mal)?;
        match que {
            "s" => {
                a.sujetos = valor
                    .split('|')
                    .map(|s| sujetos::conocido(s).ok_or_else(mal))
                    .collect::<Result<_, _>>()?;
            }
            "c" => a.companero = Some(sujetos::conocido(valor).ok_or_else(mal)?),
            "n" => a.cuantos = valor.parse().map_err(|_| mal())?,
            "l" => a.lugar = Some(Lugar::de(valor).ok_or_else(mal)?),
            "h" => a.hora = Some(Hora::de(valor).ok_or_else(mal)?),
            "t" => a.tiempo = Some(Tiempo::de(valor).ok_or_else(mal)?),
            "g" => a.gesto = Some(Gesto::de(valor).ok_or_else(mal)?),
            "i" => a.tinta = Some(Tinta::de(valor).ok_or_else(mal)?),
            _ => return Err(mal()),
        }
    }
    Ok(a)
}

/// En minúsculas y sin tildes, y cada palabra por su lado.
fn palabras(texto: &str) -> Vec<String> {
    let mut hay = vec![String::new()];
    for c in texto.to_lowercase().chars() {
        let c = match c {
            'á' | 'à' | 'â' | 'ä' | 'ã' | 'å' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'í' | 'ì' | 'î' | 'ï' => 'i',
            'ó' | 'ò' | 'ô' | 'ö' | 'õ' | 'ø' => 'o',
            'ú' | 'ù' | 'û' | 'ü' => 'u',
            'ñ' => 'n',
            'ç' => 'c',
            // «Schindler's» es «Schindler»; «Ocean’s», «Ocean».
            '\'' | '’' => '\'',
            otra => otra,
        };
        if c.is_alphanumeric() || c == '\'' {
            hay.last_mut().expect("nunca está vacía").push(c);
        } else if !hay.last().expect("nunca está vacía").is_empty() {
            hay.push(String::new());
        }
    }
    hay.iter()
        .map(|p| {
            let p = p.trim_matches('\'');
            p.strip_suffix("'s").unwrap_or(p).replace('\'', "")
        })
        .filter(|p| !p.is_empty())
        .collect()
}

/// Las que no dicen nada por sí solas.
const VACIAS: &[&str] = &[
    "a", "al", "an", "and", "at", "by", "con", "de", "del", "e", "el", "en", "for", "from", "in",
    "la", "las", "le", "les", "lo", "los", "my", "of", "on", "or", "para", "por", "sin", "su",
    "the", "to", "un", "una", "vol", "volume", "with", "y",
];

/// La misma palabra en singular, si en el léxico solo está así.
fn en_el_lexico(lexico: &'static Lexico, palabra: &str) -> Option<(&'static str, &'static Aporta)> {
    let hay = |p: &str| lexico.get_key_value(p).map(|(k, a)| (*k, a));
    hay(palabra)
        .or_else(|| {
            hay(palabra.strip_suffix("ies")?)
                .or_else(|| hay(&format!("{}y", palabra.strip_suffix("ies")?)))
        })
        .or_else(|| hay(palabra.strip_suffix("es").filter(|p| p.len() > 3)?))
        .or_else(|| hay(palabra.strip_suffix('s').filter(|p| p.len() > 2)?))
}

/// «Moonlight» no está, pero «moon» y «light» sí.
fn en_dos(lexico: &'static Lexico, palabra: &str) -> Vec<(&'static str, &'static Aporta)> {
    // En castellano no se juntan así: «divergente» no es un buzo entre la gente.
    let junta = !["ente", "cion", "dad", "ado", "ada", "ido", "ida"]
        .iter()
        .any(|f| palabra.ends_with(f));
    if !palabra.is_ascii() || palabra.len() < 7 || !junta {
        return Vec::new();
    }
    // Un trozo suelto dentro de otra palabra engaña: tienen que estar las dos.
    (4..=palabra.len() - 3)
        .find_map(|corte| {
            let (a, b) = palabra.split_at(corte);
            Some(vec![en_el_lexico(lexico, a)?, en_el_lexico(lexico, b)?])
        })
        .unwrap_or_default()
}

/// Las frases hechas y los títulos conocidos de varias palabras, escritos todo junto. Uno corto puede ser cualquier otra
/// palabra: no cuenta.
static PEGADAS: LazyLock<HashMap<String, String>> = LazyLock::new(|| {
    let frases = LEXICO[0].keys().map(|f| f.replace('_', " "));
    let mut hay: Vec<(String, String)> = frases
        .chain(OBRAS.keys().cloned())
        .filter(|f| f.contains(' '))
        .map(|f| (f.replace(' ', ""), f))
        .filter(|(junta, _)| junta.len() >= 8)
        .collect();
    // Dos que juntas se escriben igual: siempre gana la misma.
    hay.sort_unstable();
    hay.into_iter().collect()
});

/// De dónde ha salido un archivo no es de lo que va: «WEBRip» no es una red.
const DE_LA_COPIA: &[&str] = &[
    "webrip", "webdl", "bluray", "bdrip", "brrip", "dvdrip", "dvd", "tvrip", "hdrip",
];

/// Las palabras de un título que van pegadas, partidas: «BigBuckBunny» por las mayúsculas y «bigbuckbunny» por lo que ya
/// se conoce. Las demás no, que ya se han leído. Nada si no hay ninguna.
fn despegado(titulo: &str) -> Option<String> {
    let partidas: Vec<String> = titulo
        .split(|c: char| !c.is_alphanumeric())
        .filter(|p| !p.is_empty() && !DE_LA_COPIA.contains(&p.to_lowercase().as_str()))
        .filter_map(|palabra| {
            let junta = palabras(palabra);
            let sueltas: Vec<String> = palabras(&por_sus_mayusculas(palabra))
                .into_iter()
                .map(|p| PEGADAS.get(&p).cloned().unwrap_or(p))
                .collect();
            (sueltas != junta).then(|| sueltas.join(" "))
        })
        .collect();
    (!partidas.is_empty()).then(|| partidas.join(" "))
}

fn por_sus_mayusculas(palabra: &str) -> String {
    let letras: Vec<char> = palabra.chars().collect();
    let mut partida = String::with_capacity(palabra.len() + 4);
    for (i, &c) in letras.iter().enumerate() {
        let empieza = i > 0
            && c.is_uppercase()
            && (letras[i - 1].is_lowercase()
                // La última mayúscula de unas siglas ya es de la palabra siguiente: «VLCPlayer».
                || (letras[i - 1].is_uppercase()
                    && letras.get(i + 1).is_some_and(|c| c.is_lowercase())));
        // «McDonald», «MacGyver» y «OGame» son una sola palabra; la «Y» de «ElFeoYElMalo», no.
        if empieza && !matches!(letras[..i], [_] | ['M', 'c'] | ['M', 'a', 'c']) {
            partida.push(' ');
        }
        partida.push(c);
    }
    partida
}

/// Un número escrito con letras o cifras, si es de los que se pueden dibujar.
fn numero(palabra: &str) -> Option<u8> {
    Some(match palabra {
        "two" | "dos" | "2" => 2,
        "three" | "tres" | "3" => 3,
        "four" | "cuatro" | "4" => 4,
        "five" | "cinco" | "5" => 5,
        "six" | "seis" | "6" => 6,
        "seven" | "siete" | "7" => 7,
        "eight" | "ocho" | "8" | "nine" | "nueve" | "9" | "ten" | "diez" | "10" | "eleven"
        | "once" | "11" | "twelve" | "doce" | "12" => 8,
        _ => return None,
    })
}

/// Qué entrega dice una palabra: «2», «IV». La primera es la cero.
fn entrega(palabra: &str) -> Option<u16> {
    let romanos = [
        "ii", "iii", "iv", "v", "vi", "vii", "viii", "ix", "x", "xi", "xii", "xiii",
    ];
    let n = romanos
        .iter()
        .position(|r| *r == palabra)
        .map(|i| i as u16 + 2)
        .or_else(|| palabra.parse().ok())?;
    (2..=30).contains(&n).then(|| n - 1)
}

/// Lo que va delante de un número sin ser el nombre de nada: «Top 10 playas» no es la décima de «Top».
const NO_NOMBRAN: &[&str] = &[
    "ano",
    "anos",
    "best",
    "caso",
    "cap",
    "capitulo",
    "cd",
    "chapter",
    "curso",
    "day",
    "dia",
    "disc",
    "disco",
    "episode",
    "episodio",
    "fase",
    "leccion",
    "lesson",
    "level",
    "libro",
    "lista",
    "mejores",
    "nivel",
    "numero",
    "over",
    "part",
    "parte",
    "que",
    "season",
    "tema",
    "temporada",
    "tomo",
    "top",
    "under",
    "volumen",
];

/// Un título por partes. Solo mira las palabras: la misma obra viene con dos puntos, con guion o sin nada.
struct Partes {
    /// Lo que comparte toda la familia.
    raiz: Vec<String>,
    /// Cuál de ella es. Cero, la primera.
    entrega: u16,
    ano: Option<u16>,
    /// Detrás del número va el nombre de esa entrega.
    con_subtitulo: bool,
}

fn partes(titulo: &str) -> Partes {
    let mut suyas = palabras(titulo.split(" · ").next().unwrap_or(titulo));
    let mut ano = None;
    while suyas.len() > 1
        && let Some(este) = suyas
            .last()
            .and_then(|p| p.parse().ok())
            .filter(|n: &u16| (1880..2040).contains(n))
    {
        ano = Some(este);
        suyas.pop();
    }
    // En medio, una «v» o un «vi» sueltos son palabras; al final, un número.
    let claro = |p: &str| p.len() > 1 && !matches!(p, "vi" | "xi") || p.parse::<u16>().is_ok();
    let corte = (1..suyas.len()).find_map(|i| {
        let ultima = i + 1 == suyas.len();
        let antes = suyas[i - 1].as_str();
        let nombra = !VACIAS.contains(&antes) && !NO_NOMBRAN.contains(&antes);
        let cual = entrega(&suyas[i]).filter(|_| ultima || (nombra && claro(&suyas[i])))?;
        Some((i, cual, !ultima))
    });
    let (entrega, con_subtitulo) = corte.map_or((0, false), |(i, cual, sigue)| {
        suyas.truncate(i);
        (cual, sigue)
    });
    Partes {
        raiz: suyas,
        entrega,
        ano,
        con_subtitulo,
    }
}

/// El año que dice un título: dos obras que se llaman igual y son de años distintos no llevan las mismas tintas.
#[must_use]
pub fn ano(titulo: &str) -> Option<u16> {
    partes(titulo).ano
}

/// Un título de una serie de entregas sin el número ni lo que venga detrás. Nada si no es una de ellas.
#[must_use]
pub fn sin_entrega(titulo: &str) -> Option<String> {
    let suyas = partes(titulo);
    (suyas.entrega > 0).then(|| suyas.raiz.join(" "))
}

/// Lo que distingue a una obra cuando se dibuja y cuál es de su familia. Con el año o sin él, la misma; y lo de
/// adultos que no se puede leer, uno solo para todas.
#[must_use]
pub fn familia(obra: &Obra<'_>) -> (u64, u16) {
    if obra.clase == Clase::Adultos && !obra.ambiente {
        return (semilla("adultos"), 0);
    }
    let suyas = partes(obra.titulo);
    let variacion = if obra.variacion > 0 {
        obra.variacion
    } else {
        suyas.entrega
    };
    (semilla(&suyas.raiz.join(" ")), variacion)
}

/// Lo que dice un texto, de lo más concreto a lo menos.
fn lo_que_dice(lexico: &'static Lexico, texto: &str) -> (Vec<(&'static str, &'static Aporta)>, u8) {
    let palabras = palabras(texto);
    let mut usada = vec![false; palabras.len()];
    let mut hay: Vec<(usize, usize, &'static str, &'static Aporta)> = Vec::new();
    for largo in (2..=FRASE.min(palabras.len())).rev() {
        for i in 0..=palabras.len() - largo {
            if usada[i..i + largo].contains(&true) {
                continue;
            }
            if let Some((frase, a)) =
                lexico.get_key_value(palabras[i..i + largo].join("_").as_str())
            {
                usada[i..i + largo].fill(true);
                hay.push((largo, i, frase, a));
            }
        }
    }
    for (i, p) in palabras.iter().enumerate() {
        if usada[i] || VACIAS.contains(&p.as_str()) {
            continue;
        }
        match en_el_lexico(lexico, p) {
            Some((k, a)) => hay.push((1, i, k, a)),
            None => hay.extend(en_dos(lexico, p).into_iter().map(|(k, a)| (1, i, k, a))),
        }
    }
    hay.sort_by_key(|(largo, i, _, a)| (a.floja, std::cmp::Reverse(*largo), *i));
    // Solo cuenta lo que va justo detrás: «Dune 2» no son dos gusanos ni «Blender 4.2», cuatro cubos.
    let cuantos = hay
        .iter()
        .filter(|(_, _, _, a)| !a.sujetos.is_empty())
        .find_map(|(_, i, ..)| numero(&palabras[i.checked_sub(1)?]))
        .unwrap_or(0);
    // Una frase hecha dice quién sale; lo que venga detrás es el título de esa entrega y le acompaña: «Harry
    // Potter y el cáliz de fuego». Lo de delante, y lo que sobre si ya lleva a alguien, estorba.
    if let Some(&(largo @ 2.., i, _, a)) = hay.first()
        && !a.sujetos.is_empty()
    {
        let sola = a.companero.is_some() || a.cuantos > 1;
        let mut primera = true;
        hay.retain(|(_, otra, _, _)| std::mem::take(&mut primera) || (!sola && *otra >= i + largo));
    }
    (
        hay.into_iter().map(|(_, _, k, a)| (k, a)).collect(),
        cuantos,
    )
}

/// Lo que se pone cuando solo se sabe la clase: algo suyo y, a veces, algo que lo acompaña.
fn de_su_clase(clase: Clase) -> &'static [&'static str] {
    match clase {
        Clase::Pelicula | Clase::Serie | Clase::Video | Clase::Otro | Clase::Adultos => &[],
        Clase::Musica => &[
            "musica",
            "notas",
            "auriculares",
            "casete",
            "microfono",
            "gramofono",
            "partitura",
            "radio",
            "altavoz",
            "musica+altavoz",
            "auriculares+casete",
            "partitura+pluma",
            "gramofono+copa",
            "microfono+lampara",
            "radio+taza",
            "disco+auriculares",
            "casete+radio",
            "notas+ola",
            "altavoz+notas",
            "partitura+vela",
        ],
        Clase::Libro => &[
            "libro",
            "pila",
            "pluma",
            "libro+vela",
            "pila+gafas",
            "libro+taza",
            "pluma+carta",
            "pila+lampara",
            "libro+gafas",
            "maquina_escribir",
            "maquina_escribir+taza",
            "gafas+pila",
            "libro+hoja",
            "pluma+vela",
            "pila+gato",
            "libro+reloj",
            "pila+silla",
            "lampara+libro",
            "libro+flor",
            "pila+globo_terraqueo",
        ],
        Clase::Comic => &[
            "bocadillos",
            "libro",
            "lapiz",
            "bocadillos+lapiz",
            "lapiz+libro",
            "pila+bocadillos",
            "pincel+bocadillos",
            "bocadillos+estrella",
            "libro+rayo",
            "paleta+lapiz",
            "bocadillos+bombilla",
            "lapiz+taza",
        ],
        Clase::Juego => &[
            "mando",
            "recreativa",
            "portatil",
            "cartucho",
            "dados",
            "disco",
            "ordenador",
            "mando+trofeo",
            "recreativa+moneda",
            "portatil+cartucho",
            "mando+corazon",
            "dados+naipes",
            "cartucho+llave",
            "disco+mando",
            "mando+pocion",
            "recreativa+estrella",
            "ordenador+mando",
            "mando+rayo",
            "cartucho+mando",
            "portatil+moneda",
        ],
        Clase::Programa => &[
            "programa",
            "engranajes",
            "ordenador",
            "caja",
            "programa+llave_inglesa",
            "engranaje+programa",
            "ordenador+taza",
            "caja+engranaje",
            "programa+lupa",
            "llave_inglesa+engranaje",
            "ordenador+bombilla",
            "programa+candado",
            "engranajes+martillo",
            "ordenador+caja",
            "programa+pincel",
        ],
        Clase::Movil => &[
            "movil",
            "portatil",
            "movil+bocadillos",
            "movil+candado",
            "movil+engranaje",
            "movil+estrella",
            "movil+campana",
            "movil+auriculares",
            "movil+brujula",
            "portatil+estrella",
        ],
        Clase::Modelo => &[
            "modelo",
            "atomo",
            "prisma",
            "cerebro",
            "modelo+engranaje",
            "prisma+modelo",
            "cerebro+rayo",
            "robot+modelo",
            "atomo+cerebro",
            "modelo+bombilla",
            "iman+modelo",
            "matraz+atomo",
            "engranajes+modelo",
            "cerebro+engranaje",
            "robot+bombilla",
            "modelo+matraz",
            "balanza+modelo",
            "modelo+lupa",
        ],
        Clase::Recurso => &[
            "cubo",
            "pincel",
            "compas",
            "caballete",
            "paleta",
            "cubo+compas",
            "paleta+pincel",
            "caballete+taza",
            "lapiz+compas",
            "cubo+lampara",
            "piezas+cubo",
            "ladrillo+martillo",
            "prisma+cubo",
            "pincel+cubo_agua",
            "compas+marco",
        ],
        Clase::Documento => &[
            "periodico",
            "pluma",
            "libro",
            "periodico+taza",
            "pluma+sello",
            "periodico+gafas",
            "calendario+pluma",
            "maquina_escribir",
            "libro+lupa",
            "sello+carta",
            "grafica+lapiz",
            "maleta+periodico",
        ],
        Clase::Imagen => &[
            "foto",
            "camara",
            "objetivo",
            "foto+camara",
            "camara+montana",
            "marco+flor",
            "marco",
            "objetivo+foto",
            "camara+maleta",
            "foto+hoja",
            "camara+luna",
        ],
    }
}

/// Por dónde anda algo: un submarino no va por la carretera.
#[derive(Clone, Copy)]
enum Medio {
    Agua,
    Aire,
    Espacio,
    Tierra,
}

fn medio(sujeto: &str) -> Medio {
    match sujeto {
        "pez" | "tiburon" | "ballena" | "delfin" | "pulpo" | "submarino" | "buzo" | "sirena"
        | "tortuga" | "cangrejo" | "barco" | "crucero" | "pirata_barco" | "ancla" | "timon" => {
            Medio::Agua
        }
        "avion" | "avioneta" | "helicoptero" | "globo" | "paracaidas" | "aguila" => Medio::Aire,
        "cohete" | "ovni" | "nave" | "satelite" | "astronauta" | "planeta" | "galaxia" => {
            Medio::Espacio
        }
        _ => Medio::Tierra,
    }
}

/// Algo que no extraña al lado de quien va solo, y que no cuenta nada que el título no diga.
fn cerca_de(sujeto: &str) -> &'static [&'static str] {
    match medio(sujeto) {
        Medio::Agua => return &["barco", "ancla", "isla_palmera", "sol", "luna", "nube"],
        Medio::Aire => return &["nube", "sol", "luna", "montana", "paloma"],
        Medio::Espacio => return &["planeta", "luna", "estrella", "cometa", "satelite"],
        Medio::Tierra => {}
    }
    match sujetos::seccion(sujeto) {
        Seccion::Animales => &[
            "arbol",
            "flor",
            "hoja",
            "nube",
            "arbol_seco",
            "luna",
            "mariposa",
        ],
        Seccion::Criaturas => &[
            "vela",
            "arbol_seco",
            "nube",
            "antorcha",
            "puerta",
            "luna",
            "rayo",
        ],
        Seccion::Vehiculos => &[
            "senal",
            "semaforo",
            "faro_calle",
            "arbol",
            "maleta",
            "nube",
            "sol",
        ],
        Seccion::Edificios => &[
            "arbol",
            "faro_calle",
            "nube",
            "globo",
            "arbol_seco",
            "luna",
            "sol",
        ],
        Seccion::Gente => &[
            "faro_calle",
            "arbol",
            "maleta",
            "gato",
            "paloma",
            "luna",
            "nube",
        ],
        Seccion::Objetos | Seccion::Varios => &[
            "vela", "flor", "taza", "lampara", "hoja", "gato", "reloj", "luna", "mariposa",
        ],
    }
}

/// La de lo de adultos: su ambiente si se puede leer y, si no, la misma para todas.
fn de_adultos(e: &mut Escena, obra: &Obra<'_>, azar: &mut Azar) -> (Certeza, Vec<&'static str>) {
    if !obra.ambiente {
        *e = Escena {
            sujeto: "pelicula".to_owned(),
            // De nada suyo, ni siquiera de lo largo que es su título.
            oleaje: Vec::new(),
            ..e.clone()
        };
        e.vestir(&[]);
        return (Certeza::Clase, Vec::new());
    }
    let lexico = &*adultos::AMBIENTE;
    let (del_titulo, _) = lo_que_dice(lexico, obra.titulo);
    let del_genero = obra.genero.map(|g| lo_que_dice(lexico, g).0);
    let mut por = Vec::new();
    for (palabra, a) in del_titulo
        .into_iter()
        .chain(del_genero.into_iter().flatten())
        .take(3)
    {
        aplicar(e, a);
        por.push(palabra);
    }
    let certeza = if por.is_empty() {
        poner_uno_de(e, azar, adultos::SIN_MAS);
        Certeza::Clase
    } else {
        Certeza::Titulo
    };
    e.vestir(adultos::CERCA);
    (certeza, por)
}

/// Pone uno de esos, con quien lleve al lado.
fn poner_uno_de(e: &mut Escena, azar: &mut Azar, cuales: &[&str]) {
    if cuales.is_empty() {
        return;
    }
    let uno = azar.uno_de(cuales);
    let (suyo, otro) = uno.split_once('+').unwrap_or((uno, ""));
    suyo.clone_into(&mut e.sujeto);
    e.companero = sujetos::conocido(otro).map(str::to_owned);
}

/// Qué escena le toca a una obra.
pub fn entender(obra: &Obra<'_>) -> Entendido {
    let suyas = partes(obra.titulo);
    let (suya, variacion) = familia(obra);
    let mut azar = Azar::nuevo(suya);
    let [del_titulo, de_generos] = &*LEXICO;
    let oleaje = suyas
        .raiz
        .iter()
        .map(|p| p.chars().count().min(12) as u8)
        .take(6)
        .collect();
    let mut e = Escena {
        sujeto: String::new(),
        companero: None,
        cuantos: 1,
        lugar: Lugar::Nada,
        hora: Hora::Cualquiera,
        tiempo: Tiempo::Calma,
        gesto: Gesto::Ninguno,
        tinta: Tinta::Cualquiera,
        oleaje,
        semilla: suya,
        variacion,
    };
    if obra.clase == Clase::Adultos {
        let (certeza, por) = de_adultos(&mut e, obra, &mut azar);
        return Entendido {
            escena: e,
            certeza,
            por,
        };
    }
    let mut por = Vec::new();
    let mut certeza = Certeza::Clase;
    let (titulo, cuantos) = match OBRAS.get(&entero(obra.titulo)) {
        Some((titulo, a)) => (vec![(*titulo, a)], 0),
        // El nombre de una entrega no la saca de su familia.
        None if suyas.con_subtitulo => lo_que_dice(del_titulo, &suyas.raiz.join(" ")),
        None => lo_que_dice(del_titulo, obra.titulo),
    };
    let autor = obra
        .autor
        .map(|a| lo_que_dice(del_titulo, a).0)
        .unwrap_or_default();
    let genero = obra
        .genero
        .map(|g| lo_que_dice(de_generos, g).0)
        .unwrap_or_default();
    let firmes = titulo.iter().filter(|(_, a)| !a.floja);
    let flojas = titulo.iter().filter(|(_, a)| a.floja);
    let mandan = firmes
        .map(|d| (Certeza::Titulo, d))
        // Del nombre de una persona, «Rosa» no es una flor.
        .chain(
            autor
                .iter()
                .filter(|(_, a)| !a.floja && !a.sujetos.is_empty())
                .map(|d| (Certeza::Autor, d)),
        )
        .chain(flojas.map(|d| (Certeza::Floja, d)))
        .chain(genero.iter().map(|d| (Certeza::Genero, d)));
    for (de_donde, (palabra, a)) in mandan {
        // Lo de menos solo completa lo que falta por decir, y si no hay quien salga, lo pone.
        let completa = e.sujeto.is_empty() || de_donde == Certeza::Titulo;
        if !completa {
            break;
        }
        aplicar(&mut e, a);
        certeza = certeza.max(de_donde);
        por.push(*palabra);
        if por.len() == 4 {
            break;
        }
    }
    if cuantos > 1 && e.cuantos == 1 && e.companero.is_none() {
        e.cuantos = cuantos;
    }
    if e.sujeto.is_empty() {
        poner_uno_de(&mut e, &mut azar, de_su_clase(obra.clase));
    }
    let cerca = cerca_de(&e.sujeto);
    e.vestir(cerca);
    Entendido {
        escena: e,
        certeza,
        por,
    }
}

/// La escena de un título con las palabras pegadas, para cuando no hay ninguna otra: ni por lo que dice, ni por su
/// significado, ni por su clase. Con el mismo oleaje y las mismas tintas que tenía.
#[must_use]
pub fn de_palabras_pegadas(obra: &Obra<'_>) -> Option<Escena> {
    if obra.clase == Clase::Adultos {
        return None;
    }
    // Lo que va detrás del número de una entrega no la saca de su familia.
    let suyas = partes(obra.titulo);
    let partido = if suyas.con_subtitulo {
        despegado(&suyas.raiz.join(" "))
    } else {
        despegado(obra.titulo.split(" · ").next().unwrap_or(obra.titulo))
    }?;
    let aporta: Vec<&Aporta> = match OBRAS.get(&entero(&partido)) {
        Some((_, a)) => vec![a],
        None => {
            let dice = lo_que_dice(&LEXICO[0], &partido).0;
            dice.into_iter()
                .map(|(_, a)| a)
                .filter(|a| !a.floja)
                .take(4)
                .collect()
        }
    };
    let mut e = entender(obra).escena;
    let sin_nadie = e.sujeto.is_empty() && !aporta.iter().all(|a| a.sujetos.is_empty());
    sin_nadie.then(|| {
        (e.lugar, e.hora) = (Lugar::Nada, Hora::Cualquiera);
        for a in aporta {
            aplicar(&mut e, a);
        }
        let cerca = cerca_de(&e.sujeto);
        e.vestir(cerca);
        e
    })
}

fn aplicar(e: &mut Escena, a: &Aporta) {
    if !a.sujetos.is_empty() {
        let s = a.sujetos[(e.semilla >> 9) as usize % a.sujetos.len()];
        if e.sujeto.is_empty() {
            s.clone_into(&mut e.sujeto);
            e.companero = a.companero.map(str::to_owned);
            e.cuantos = a.cuantos.max(e.cuantos);
        } else if e.companero.is_none() && e.sujeto != s && e.cuantos == 1 {
            e.companero = Some(s.to_owned());
        }
    } else if a.cuantos > 0 {
        e.cuantos = a.cuantos;
    }
    fn si_falta<T: Copy + Default + PartialEq>(donde: &mut T, que: Option<T>) {
        if let Some(que) = que.filter(|_| *donde == T::default()) {
            *donde = que;
        }
    }
    si_falta(&mut e.lugar, a.lugar);
    si_falta(&mut e.hora, a.hora);
    si_falta(&mut e.tiempo, a.tiempo);
    si_falta(&mut e.gesto, a.gesto);
    si_falta(&mut e.tinta, a.tinta);
}

/// Dónde puede estar algo cuyo título no lo dice: sitios en los que no extraña.
fn sitios(sujeto: &str) -> &'static [Lugar] {
    use Lugar::{
        Bosque, Calle, Campo, Carretera, Cielo, Ciudad, Costa, Desierto, Dunas, Espacio, Fondo,
        Habitacion, Mar, Montanas, Muros, Nada, Nieve, Pueblo, Ruinas, Teatro,
    };
    if sujeto.is_empty() {
        return &[Mar, Mar, Costa, Nada];
    }
    match medio(sujeto) {
        Medio::Agua => return &[Mar, Mar, Costa, Fondo, Nada],
        Medio::Aire => return &[Cielo, Cielo, Montanas, Ciudad, Costa],
        Medio::Espacio => return &[Espacio, Espacio, Dunas, Montanas, Nada],
        Medio::Tierra => {}
    }
    match sujetos::seccion(sujeto) {
        Seccion::Animales => &[Campo, Bosque, Montanas, Costa, Nieve, Dunas, Nada],
        Seccion::Criaturas => &[Ruinas, Bosque, Ciudad, Muros, Montanas, Nada, Nada],
        Seccion::Vehiculos => &[Carretera, Ciudad, Costa, Desierto, Montanas, Pueblo, Nada],
        Seccion::Edificios => &[Campo, Costa, Montanas, Pueblo, Dunas, Ciudad, Nada],
        Seccion::Gente => &[
            Ciudad, Calle, Campo, Pueblo, Habitacion, Costa, Teatro, Nada,
        ],
        Seccion::Objetos | Seccion::Varios => &[
            Habitacion, Ciudad, Costa, Campo, Dunas, Montanas, Cielo, Espacio, Teatro, Nada, Nada,
        ],
    }
}

impl Escena {
    /// La de un sujeto que ha elegido otro, el significado del título por ejemplo, y quien le acompaña si no está
    /// claro cuál de los dos es.
    pub fn con_sujeto(mut self, sujeto: &str, segundo: Option<&str>) -> Option<Self> {
        // De los que quieren decir lo mismo, el que le toque.
        let suyo = |s: &str| {
            let hay = significados().iter().find(|x| x.sujeto == s);
            sujetos::conocido(hay.map_or(s, |x| x.para(self.semilla)))
        };
        let (este, otro) = (suyo(sujeto)?, segundo.and_then(suyo));
        este.clone_into(&mut self.sujeto);
        self.companero = otro.filter(|o| *o != este).map(str::to_owned);
        (self.lugar, self.hora) = (Lugar::Nada, Hora::Cualquiera);
        (self.tiempo, self.gesto) = (Tiempo::Calma, Gesto::Ninguno);
        // Va donde lo lleva el léxico; de varios sitios, siempre al mismo.
        let suyas = LEXICO[0]
            .iter()
            .filter(|(p, a)| a.sujetos.first() == Some(&este) && !a.floja && !p.contains('_'));
        if let Some((_, a)) = suyas.min_by_key(|(p, a)| (a.lugar.is_none(), **p)) {
            let solo_el_sitio = Aporta {
                sujetos: Vec::new(),
                companero: None,
                ..a.clone()
            };
            aplicar(&mut self, &solo_el_sitio);
        }
        self.cuantos = 1;
        let cerca = cerca_de(&self.sujeto);
        self.vestir(cerca);
        Some(self)
    }

    /// Lo que el título no dice lo pone la propia obra, y cada una de su familia lo cambia un poco. De `cerca`
    /// sale quien puede acompañar a uno que va solo.
    fn vestir(&mut self, cerca: &[&str]) {
        let mut azar = Azar::nuevo(self.semilla ^ 0x5eed);
        if self.lugar == Lugar::Nada {
            self.lugar = azar.uno_de(sitios(&self.sujeto));
        }
        let solo = self.companero.is_none() && self.cuantos <= 1 && !self.sujeto.is_empty();
        if solo && !cerca.is_empty() && self.gesto == Gesto::Ninguno && azar.entre(0.0, 1.0) < 0.45
        {
            let otro = azar.uno_de(cerca);
            self.companero = (otro != self.sujeto).then(|| otro.to_owned());
        }
        if self.hora == Hora::Cualquiera && !self.lugar.cerrado() && self.tiempo == Tiempo::Calma {
            self.hora = if self.lugar == Lugar::Nada && self.gesto == Gesto::Ninguno {
                azar.uno_de(&[
                    Hora::Disco,
                    Hora::Disco,
                    Hora::Noche,
                    Hora::Amanecer,
                    Hora::Eclipse,
                ])
            } else if self.gesto == Gesto::Ninguno {
                azar.uno_de(&[
                    Hora::Noche,
                    Hora::Luna,
                    Hora::Dia,
                    Hora::Amanecer,
                    Hora::Disco,
                ])
            } else {
                Hora::Cualquiera
            };
        }
        if self.variacion > 0 && !self.lugar.cerrado() {
            const PASOS: [Hora; 5] = [
                Hora::Dia,
                Hora::Amanecer,
                Hora::Noche,
                Hora::Disco,
                Hora::Luna,
            ];
            let desde = PASOS.iter().position(|h| *h == self.hora).unwrap_or(0);
            self.hora = PASOS[(desde + usize::from(self.variacion) - 1) % PASOS.len()];
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn de(titulo: &str) -> Obra<'_> {
        Obra {
            titulo,
            clase: Clase::Pelicula,
            genero: None,
            autor: None,
            variacion: 0,
            ambiente: false,
        }
    }

    fn escena(titulo: &str) -> Escena {
        entender(&de(titulo)).escena
    }

    #[test]
    fn el_lexico_se_lee_entero_y_sin_repetidos() {
        let [palabras, generos] = leer(include_str!("../datos/lexico.txt")).unwrap();
        assert!(palabras.len() > 1_500 && generos.len() > 50);
        let larga = palabras.keys().map(|p| p.split('_').count()).max();
        assert!(
            larga <= Some(FRASE),
            "{larga:?} palabras: no se encontraría"
        );
        assert!(leer("[palabras]\nfaro = s:faro\nfaro = s:luna").is_err());
        assert!(leer("[palabras]\nfaro = s:no_existe").is_err());
    }

    #[test]
    fn el_titulo_decide_la_escena() {
        for (titulo, sujeto, lugar) in [
            ("Metrópolis", "ciudad", Lugar::Ciudad),
            ("El faro", "faro", Lugar::Costa),
            ("The Lighthouse (2019)", "faro", Lugar::Costa),
            ("Dune", "gusano", Lugar::Dunas),
            ("The Wolves", "lobo", Lugar::Bosque),
            ("Moonlight", "luna", Lugar::Mar),
            ("Sherlock Jr", "lupa", Lugar::Teatro),
        ] {
            let e = escena(titulo);
            assert_eq!((e.sujeto.as_str(), e.lugar), (sujeto, lugar), "{titulo}");
        }
        let puno = escena("One-Punch Man");
        assert_eq!((puno.sujeto.as_str(), puno.gesto), ("puno", Gesto::Onda));
        assert_eq!(escena("Las brujas de rojo").tinta, Tinta::Rojo);
        // No es el plural de «call».
        assert_eq!(escena("Calles de Lugo").lugar, Lugar::Calle);
        // La hora y el tiempo también los dice el título.
        assert_eq!(escena("Medianoche en París").hora, Hora::Luna);
        assert_eq!(escena("Perros bajo la lluvia").tiempo, Tiempo::Lluvia);
    }

    #[test]
    fn una_obra_conocida_se_reconoce_entera_y_no_dentro_de_otra() {
        assert!(
            leer_obras(include_str!("../datos/obras.txt"))
                .unwrap()
                .len()
                > 900
        );
        for titulo in [
            "The Lord of the Flies",
            "Lord of the Flies (1990)",
            "El señor de las moscas",
        ] {
            let e = escena(titulo);
            assert_eq!(
                (e.sujeto.as_str(), e.companero.as_deref()),
                ("cerdo", Some("hoguera")),
                "{titulo}"
            );
        }
        // «Origen» a secas puede ser cualquier cosa: no se toma por la película.
        assert_ne!(escena("Origen").sujeto, "peonza");
        assert_eq!(escena("Inception").sujeto, "peonza");
        // «It» es una obra; dentro de otro título, no.
        assert_eq!(escena("It").sujeto, "payaso");
        assert_eq!(escena("It Follows Zzyzx").sujeto, "");
        assert_eq!(entender(&de("Inception")).certeza, Certeza::Titulo);
    }

    #[test]
    fn un_titulo_con_las_palabras_pegadas_solo_se_parte_si_no_hay_otro_dibujo() {
        let pegadas = |clase, titulo| {
            de_palabras_pegadas(&Obra {
                clase,
                ..de(titulo)
            })
        };
        for titulo in [
            "BigBuckBunny",
            "bigbuckbunny",
            "BIGBUCKBUNNY",
            "BigBuckBunny-master",
        ] {
            let e = pegadas(Clase::Pelicula, titulo).expect(titulo);
            assert!(
                ["conejo", "madriguera"].contains(&e.sujeto.as_str()),
                "{titulo}"
            );
            // Las tintas y el oleaje siguen siendo los del título como está escrito.
            let antes = escena(titulo);
            assert_eq!(
                (e.semilla, e.oleaje),
                (antes.semilla, antes.oleaje),
                "{titulo}"
            );
        }
        assert_eq!(despegado("VLCPlayer").as_deref(), Some("vlc player"));
        assert_eq!(
            despegado("ElFeoYElMalo").as_deref(),
            Some("el feo y el malo")
        );
        for titulo in [
            "El faro",
            "McDonald",
            "OGame",
            "Zzyzx Qwfp",
            "Zzyzx 1080p WEBRip",
        ] {
            assert_eq!(despegado(titulo), None, "{titulo}");
        }
        // Con el dibujo de su clase ya tiene uno.
        for clase in [Clase::Musica, Clase::Programa, Clase::Juego, Clase::Adultos] {
            assert_eq!(pegadas(clase, "BigBuckBunny"), None, "{clase:?}");
        }
    }

    /// Lo que se veía bien en la 64 no cambia: estas salieron de ella.
    #[test]
    fn las_que_ya_tenian_su_dibujo_son_las_de_siempre() {
        let fijas = include_str!("../pruebas/fijas.tsv");
        let mut cuantas = 0;
        for linea in fijas.lines().filter(|l| !l.starts_with('#')) {
            let (titulo, quiere) = linea.split_once('\t').expect("título y escena");
            let obra = de(titulo);
            let e = entender(&obra).escena;
            let hay = format!(
                "{} {} {} {:?} {:?} {:?} {:?} {:?} {:x} {}",
                e.sujeto,
                e.companero.as_deref().unwrap_or("-"),
                e.cuantos,
                e.lugar,
                e.hora,
                e.tiempo,
                e.gesto,
                e.tinta,
                e.semilla,
                e.variacion
            );
            assert_eq!(hay, quiere, "{titulo}");
            assert_eq!(de_palabras_pegadas(&obra), None, "{titulo}");
            cuantas += 1;
        }
        assert!(cuantas > 100);
    }

    #[test]
    fn quien_firma_y_el_genero_mandan_menos_que_el_titulo() {
        let disco = |titulo, autor, genero| {
            let obra = Obra {
                clase: Clase::Musica,
                autor: Some(autor),
                genero: Some(genero),
                ..de(titulo)
            };
            entender(&obra)
        };
        let debussy = disco("Images", "Claude Debussy", "Clásica");
        assert_eq!(debussy.certeza, Certeza::Autor);
        assert_eq!(
            (debussy.escena.sujeto.as_str(), debussy.escena.lugar),
            ("luna", Lugar::Mar)
        );
        assert_eq!(
            disco("El tren", "Claude Debussy", "Clásica").escena.sujeto,
            "tren"
        );
        let de_jazz = disco("Zzyzx", "Nadie", "Jazz");
        assert_eq!(de_jazz.certeza, Certeza::Genero);
        assert!(
            ["saxofon", "trompeta", "piano", "gramofono"].contains(&de_jazz.escena.sujeto.as_str())
        );
    }

    #[test]
    fn los_numeros_cuentan_lo_que_llevan_detras_y_los_de_una_secuela_no() {
        assert_eq!(escena("Tres perros").cuantos, 3);
        assert_eq!(escena("12 Monkeys").cuantos, 8, "más no caben");
        for titulo in ["Dune 2", "Blender 4.2", "Alien 3"] {
            assert_eq!(escena(titulo).cuantos, 1, "{titulo}");
        }
        // Cada entrega es una variación de la primera.
        assert_eq!(escena("Alien 3").variacion, 2);
        assert_eq!(escena("Rocky IV").variacion, 3);
        assert_eq!(escena("Blade Runner 2049").variacion, 0);
    }

    #[test]
    fn la_misma_obra_da_la_misma_escena_y_sus_temporadas_son_familia() {
        assert_eq!(escena("Amélie"), escena("AMELIE"));
        let temporada = |variacion| {
            entender(&Obra {
                variacion,
                ..de("Vikings")
            })
            .escena
        };
        let (una, otra) = (temporada(1), temporada(2));
        assert_eq!((&una.sujeto, una.lugar), (&otra.sujeto, otra.lugar));
        assert_ne!(una.hora, otra.hora);
    }

    #[test]
    fn la_familia_no_depende_de_como_este_escrito_el_titulo() {
        let de = |titulo| {
            let p = partes(titulo);
            (p.raiz.join(" "), p.entrega, p.ano)
        };
        for titulo in [
            "Terminator 2: el juicio final",
            "Terminator 2 - El juicio final",
            "Terminator 2 El juicio final",
            "Terminator II El juicio final",
            "Terminator 2",
        ] {
            assert_eq!(de(titulo), ("terminator".into(), 1, None), "{titulo}");
        }
        assert_eq!(de("Dune 2 (2024)"), ("dune".into(), 1, Some(2024)));
        assert_eq!(de("Silo · T3 · E4"), ("silo".into(), 0, None));
        // Ni un número que cuenta cosas, ni una palabra que parece romana, ni una lista.
        for titulo in [
            "Los 3 cerditos",
            "Lo que vi ayer",
            "Malcolm X vive",
            "Top 10 playas",
            "12 monos",
        ] {
            assert_eq!(de(titulo).1, 0, "{titulo}");
        }
        assert_eq!(escena("Zzyxa 2: el faro").sujeto, escena("Zzyxa").sujeto);
        assert_eq!(sin_entrega("Zzyxa 2 el faro").as_deref(), Some("zzyxa"));
        assert_eq!(sin_entrega("El faro"), None);
    }

    #[test]
    fn lo_que_no_se_entiende_es_su_oleaje_y_lo_de_adultos_no_se_lee() {
        let nada = entender(&de("Zzyzx Qwfp"));
        assert_eq!(nada.certeza, Certeza::Clase);
        assert!(nada.escena.sujeto.is_empty());
        assert_eq!(nada.escena.oleaje, [5, 4]);
        let adultos = entender(&Obra {
            clase: Clase::Adultos,
            ..de("El faro del amor")
        });
        assert_eq!(adultos.escena.sujeto, "pelicula");
        assert!(adultos.por.is_empty());
    }

    #[test]
    fn el_sujeto_que_elige_el_significado_va_a_su_sitio() {
        let e = escena("Zzyzx").con_sujeto("tiburon", None).unwrap();
        assert_eq!((e.sujeto.as_str(), e.lugar), ("tiburon", Lugar::Mar));
        assert_eq!(e, escena("Zzyzx").con_sujeto("tiburon", None).unwrap());
        assert!(escena("Zzyzx").con_sujeto("nadie", None).is_none());
    }
}
