//! What the assistant decides about a message.
//!
//! [`Assistant::decide`] asks the local model, which answers with a search plan, one action of the
//! closed list ([`crate::acciones`]) or plain text. A search becomes a [`SearchPlan`] (what to
//! look for and its conditions: language, quality, size) that the interface runs against the
//! sources; [`plan`] is the deterministic fallback when the model says nothing.
//!
//! [`MachineFacts::probe`] tells what this Mac can do. The proactive hints live in
//! [`crate::avisos`].

use std::time::Duration;

use serde::Deserialize;

use crate::acciones::{self, Accion, Contadas, Faena, Peticion, Situacion};
use crate::client::{ChatClient, ChatError, ChatRequest, Message, MessageRole, Plantilla, Tope};
use crate::consejo::{self, Consejo, Pedido};
use crate::{dicho, lista};

/// GiB in bytes (2³⁰).
const GIB: f64 = 1073741824.0;
/// Configuration of the assistant, with the architecture's default values.
#[derive(Clone, Debug, PartialEq)]
pub struct AssistantConfig {
    /// Engine model served by the local per-instance managers.
    pub chat_model: String,
    /// Base URL of chat completions (the model manager, `/v1`-style).
    pub chat_url: String,
    /// Bearer key of that server, when it needs one.
    pub chat_key: Option<String>,
    /// La persona ha elegido a propósito un servidor OpenAI-compatible distinto del motor de la app.
    pub motor_elegido: bool,
    /// Dirección del servidor elegido, incluida `/v1`.
    pub direccion_elegida: Option<String>,
    /// Modelo que ofrece el servidor elegido.
    pub modelo_elegido: Option<String>,
    /// Longest a decision may take, with the model already served.
    pub limite: Duration,
    /// Por dónde se le habla. Sin él, directo: es de este Mac o de casa.
    pub por: Option<Por>,
    /// Es de una conversación privada: el motor de la app no puede escribir nada de ella.
    pub en_privado: bool,
    /// Cuánto razona, si lo ha elegido la persona: «low», «high» o «xhigh».
    pub razona: Option<String>,
}

/// Un cliente ya atado a la red por la que tiene que salir.
#[derive(Clone, Debug)]
pub struct Por(pub reqwest::Client);

/// Dos configuraciones son la misma si van las dos atadas o ninguna: un cliente no se compara con otro.
impl PartialEq for Por {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

/// Lo que puede tardar otro gestor de modelos: a veces lo carga entero antes de contestar.
const LIMITE_AJENO: Duration = Duration::from_secs(300);

impl Default for AssistantConfig {
    fn default() -> Self {
        Self {
            chat_model: "qwen4-35b-a3b-uncensored".to_owned(),
            chat_url: "http://127.0.0.1:8794/v1".to_owned(),
            chat_key: None,
            motor_elegido: false,
            direccion_elegida: None,
            modelo_elegido: None,
            limite: LIMITE_AJENO,
            por: None,
            en_privado: false,
            razona: None,
        }
    }
}

/// Undaload category of a search (brain-owned; the wiring crate maps it to source
/// categories).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Category {
    /// Games.
    Games,
    /// Movies.
    Movies,
    /// TV series.
    Tv,
    /// Music.
    Music,
    /// Anime.
    Anime,
    /// Adult content.
    Adult,
    /// AI models.
    AiModels,
    /// Books.
    Books,
    /// Software.
    Software,
    /// Anything else.
    Other,
}

impl Category {
    /// Parse from a lowercase label (`games`, `películas`, `ai-models`, …).
    pub fn parse(value: &str) -> Option<Self> {
        let normalized = strip_accents(&value.to_lowercase());
        match normalized.as_str() {
            "games" | "juego" | "juegos" => Some(Self::Games),
            "movies" | "movie" | "pelicula" | "peliculas" | "film" | "cine" => Some(Self::Movies),
            "tv" | "series" | "serie" | "show" | "shows" => Some(Self::Tv),
            "music" | "musica" | "album" | "albums" => Some(Self::Music),
            "anime" => Some(Self::Anime),
            "adult" | "adulto" | "porno" | "porn" | "xxx" => Some(Self::Adult),
            "ai-models" | "ai_models" | "aimodels" | "model" | "models" | "modelos" => {
                Some(Self::AiModels)
            }
            "books" | "libro" | "libros" | "ebook" | "ebooks" => Some(Self::Books),
            "software" | "app" | "apps" => Some(Self::Software),
            "other" => Some(Self::Other),
            _ => None,
        }
    }
}

/// Quality conditions parsed from a request (Radarr/Sonarr-style tokens).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Quality {
    /// Horizontal resolution in pixels (1080 from `1080p`, 2160 from `4k`/`uhd`).
    pub resolution: Option<u32>,
    /// Source tag (`bluray`, `web-dl`, `hdtv`, …).
    pub source: Option<String>,
    /// Codec tag (`x265`, `hevc`, `av1`, …).
    pub codec: Option<String>,
}

/// Source tags recognized in text.
const SOURCE_TOKENS: &[&str] = &[
    "bluray", "web-dl", "webdl", "hdtv", "dvd", "remux", "brrip", "hdrip",
];
/// Codec tags recognized in text.
const CODEC_TOKENS: &[&str] = &["x264", "x265", "hevc", "h264", "h265", "av1", "avc", "xvid"];

/// Parse quality conditions out of free text (`1080p`, `Bluray`, `x265`, `4k`, …).
pub fn parse_quality(text: &str) -> Option<Quality> {
    let lowered = text.to_lowercase();
    let mut resolution = None;
    for token in tokens(text) {
        if !token.ends_with('p') || token.len() <= 1 {
            continue;
        }
        let digits = &token[..token.len() - 1];
        if let Ok(value) = digits.parse::<u32>() {
            resolution = Some(value);
            break;
        }
    }
    if resolution.is_none() && (lowered.contains("4k") || lowered.contains("uhd")) {
        resolution = Some(2160);
    }
    let source = SOURCE_TOKENS
        .iter()
        .find(|token| lowered.contains(*token))
        .map(|token| (*token).to_owned());
    let codec = CODEC_TOKENS
        .iter()
        .find(|token| lowered.contains(*token))
        .map(|token| (*token).to_owned());
    match (resolution, source, codec) {
        (None, None, None) => None,
        found => Some(Quality {
            resolution: found.0,
            source: found.1,
            codec: found.2,
        }),
    }
}

/// Search plan: what to look for and its conditions.
#[derive(Clone, Debug, PartialEq)]
pub struct SearchPlan {
    /// Search query (natural language; the LLM planner may expand it).
    pub query: String,
    /// Detected category.
    pub category: Category,
    /// Requested language (idioma del usuario).
    pub language: Option<String>,
    /// Quality conditions.
    pub quality: Option<Quality>,
    /// Maximum size in GiB (condición «menos de N GB»).
    pub max_size_gb: Option<f64>,
    /// Se pide software libre o de un repositorio de código.
    pub open_source: bool,
    /// Se pide además instalarlo.
    pub install: bool,
    /// Lo que se hará con ello en cuanto baje y salga limpio, además de instalarlo.
    pub then: Vec<Faena>,
}

/// Category keyword table (accent-stripped, matched against whole tokens; first hit
/// wins, most specific first).
const CATEGORY_KEYWORDS: &[(Category, &[&str])] = &[
    (
        Category::AiModels,
        &[
            "modelo",
            "modelos",
            "gguf",
            "safetensors",
            "lora",
            "llm",
            "huggingface",
        ],
    ),
    (Category::Anime, &["anime"]),
    (
        Category::Tv,
        &[
            "serie",
            "series",
            "episodio",
            "episode",
            "temporada",
            "season",
            "show",
            "tv",
        ],
    ),
    (
        Category::Movies,
        &["pelicula", "peliculas", "movie", "movies", "film", "cine"],
    ),
    (
        Category::Games,
        &["juego", "juegos", "game", "games", "repack", "steam"],
    ),
    (
        Category::Music,
        &["musica", "album", "albums", "mp3", "flac"],
    ),
    (Category::Adult, &["porno", "porn", "xxx", "adult"]),
    (Category::Books, &["libro", "libros", "ebook", "epub"]),
    (Category::Software, &["software", "iso", "dmg", "portable"]),
];

/// Language keyword table (accent-stripped → ISO code).
const LANGUAGE_KEYWORDS: &[(&str, &str)] = &[
    ("espanol", "es"),
    ("spanish", "es"),
    ("castellano", "es"),
    ("ingles", "en"),
    ("english", "en"),
    ("frances", "fr"),
    ("french", "fr"),
    ("aleman", "de"),
    ("german", "de"),
    ("deutsch", "de"),
    ("italiano", "it"),
    ("italian", "it"),
    ("portugues", "pt"),
    ("portuguese", "pt"),
    ("ruso", "ru"),
    ("russian", "ru"),
    ("japones", "ja"),
    ("japanese", "ja"),
    ("chino", "zh"),
    ("chinese", "zh"),
    ("arabe", "ar"),
    ("arabic", "ar"),
];

/// Words that bound a size as a maximum, before («menos de 5 GB») or after the unit
/// («20 GB o menos»). Same vocabulary in both positions.
const SIZE_MAX_MARKERS: &[&str] = &["menos", "hasta", "max", "less", "below", "tope", "limite"];

/// Strip Spanish diacritics from an already-lowercased text.
pub(crate) fn strip_accents(text: &str) -> String {
    use unicode_normalization::UnicodeNormalization as _;
    let mut stripped = String::with_capacity(text.len());
    // En el nombre de un archivo la tilde puede ir aparte de su letra.
    for ch in text.nfc() {
        let mapped = match ch {
            'á' => 'a',
            'é' => 'e',
            'í' => 'i',
            'ó' => 'o',
            'ú' => 'u',
            'ü' => 'u',
            'ñ' => 'n',
            'ç' => 'c',
            'à' => 'a',
            'è' => 'e',
            'ì' => 'i',
            'ò' => 'o',
            'ù' => 'u',
            other => other,
        };
        stripped.push(mapped);
    }
    stripped
}

/// Lowercase, accent-stripped, alphanumeric tokens (hyphens and punctuation split).
fn tokens(text: &str) -> Vec<String> {
    let stripped = strip_accents(&text.to_lowercase());
    stripped
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|token| !token.is_empty())
        .map(str::to_owned)
        .collect()
}

/// First category whose keyword table matches a token.
fn detect_category(tokens: &[String]) -> Option<Category> {
    for (category, keywords) in CATEGORY_KEYWORDS {
        if keywords
            .iter()
            .any(|keyword| tokens.iter().any(|token| token == keyword))
        {
            return Some(*category);
        }
    }
    None
}

/// First language keyword that matches a token → ISO code.
fn detect_language(tokens: &[String]) -> Option<String> {
    for token in tokens {
        if let Some((_, code)) = LANGUAGE_KEYWORDS
            .iter()
            .find(|(keyword, _)| token == *keyword)
        {
            return Some((*code).to_owned());
        }
    }
    None
}

/// Maximum size in GB: a number followed by `gb`/`gib` and bounded by a marker within a few
/// tokens (before or right after the unit). A bare size is not a limit.
fn max_size(text: &str) -> Option<f64> {
    let normalized = text.to_lowercase().replace(',', ".");
    let parsed: Vec<String> = normalized
        .split(|c: char| !c.is_ascii_alphanumeric() && c != '.')
        .filter(|token| !token.is_empty())
        .map(str::to_owned)
        .collect();
    for (index, token) in parsed.iter().enumerate() {
        if token != "gb" && token != "gib" && token != "gbs" {
            continue;
        }
        let value = parsed
            .get(index.wrapping_sub(1))
            .and_then(|t| t.parse::<f64>().ok())?;
        let before: Vec<&String> = parsed[index.saturating_sub(4)..index].iter().collect();
        let bounded = before
            .iter()
            .any(|token| SIZE_MAX_MARKERS.contains(&token.as_str()));
        let after: Vec<&String> = parsed.iter().skip(index + 1).take(2).collect();
        let bounded_after = after
            .iter()
            .any(|token| SIZE_MAX_MARKERS.contains(&token.as_str()));
        return (bounded || bounded_after).then_some(value);
    }
    None
}

/// Deterministic plan from a natural-language request: what to look for and its conditions.
pub fn plan(request: &str) -> SearchPlan {
    let query = request.trim().to_owned();
    let category = detect_category(&tokens(&query)).unwrap_or(Category::Other);
    let language = detect_language(&tokens(&query));
    let quality = parse_quality(&query);
    let max_size_gb = max_size(&query);
    SearchPlan {
        query,
        category,
        language,
        quality,
        max_size_gb,
        open_source: false,
        install: false,
        then: Vec::new(),
    }
}

/// JSON shape the planner model must answer with.
#[derive(Deserialize)]
struct PlanJson {
    /// Expanded query.
    query: Option<String>,
    /// Category label.
    category: Option<String>,
    /// Language code.
    language: Option<String>,
    /// Software libre.
    #[serde(default)]
    open_source: Option<bool>,
    /// Instalarlo además.
    #[serde(default)]
    install: Option<bool>,
    /// Qué hacer con ello después.
    #[serde(default)]
    then: Option<Vec<String>>,
    /// Quality conditions as free text.
    quality: Option<String>,
    /// Maximum size in GiB.
    max_size_gb: Option<f64>,
}

/// Extract the first balanced `{…}` object from prose (strings and escapes aware).
pub(crate) fn extract_json_object(text: &str) -> Option<String> {
    let start = text.find('{')?;
    let bytes = text.as_bytes();
    let mut depth = 0i32;
    let mut in_string = false;
    let mut escaped = false;
    for (index, byte) in bytes.iter().enumerate() {
        if index < start {
            continue;
        }
        if in_string {
            if escaped {
                escaped = false;
            } else if *byte == b'\\' {
                escaped = true;
            } else if *byte == b'"' {
                in_string = false;
            }
            continue;
        }
        match *byte {
            b'"' => in_string = true,
            b'{' => depth += 1,
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    return text.get(start..=index).map(str::to_owned);
                }
            }
            _ => {}
        }
    }
    None
}

/// Normalize a language value from the model (code or name → ISO code when known).
fn normalize_language(value: &str) -> String {
    let stripped = strip_accents(&value.to_lowercase());
    LANGUAGE_KEYWORDS
        .iter()
        .find(|(keyword, _)| stripped == *keyword)
        .map_or(stripped, |(_, code)| (*code).to_owned())
}

/// Código de un idioma de los que se conocen; de cualquier otra cosa, nada.
pub(crate) fn idioma_conocido(value: &str) -> Option<String> {
    let codigo = normalize_language(value);
    LANGUAGE_KEYWORDS
        .iter()
        .any(|(_, conocido)| *conocido == codigo)
        .then_some(codigo)
}

/// Parse the model's JSON plan out of its answer (prose-tolerant). `request` feeds the
/// query fallback when the model omits it.
pub fn parse_llm_plan(text: &str, request: &str) -> Option<SearchPlan> {
    let json_text = extract_json_object(text)?;
    let parsed: PlanJson = serde_json::from_str(&json_text).ok()?;
    let category = parsed
        .category
        .as_deref()
        .and_then(Category::parse)
        .unwrap_or(Category::Other);
    let language = parsed
        .language
        .map(|value| normalize_language(&acciones::presentable(&value, MAX_LANGUAGE)))
        .filter(|value| !value.is_empty());
    let quality = parsed.quality.as_deref().and_then(parse_quality);
    let query = parsed
        .query
        .filter(|query| !query.trim().is_empty())
        .unwrap_or_else(|| request.trim().to_owned());
    Some(SearchPlan {
        query,
        category,
        language,
        quality,
        max_size_gb: parsed.max_size_gb,
        open_source: parsed.open_source.unwrap_or(false),
        install: parsed.install.unwrap_or(false),
        then: acciones::leer_luego(&parsed.then.unwrap_or_default()),
    })
}

/// El idioma y la calidad ya van aparte: detrás del título («Matrix español») solo dejarían fuera lo que
/// lo dice de otra manera.
fn quitar_condiciones(plan: &mut SearchPlan) {
    let lineas = plan.quality.as_ref().and_then(|q| q.resolution);
    let mut palabras: Vec<&str> = plan.query.split_whitespace().collect();
    let mut quitada = false;
    while palabras.len() > 1 {
        let ultima = strip_accents(&palabras[palabras.len() - 1].to_lowercase());
        let idioma = LANGUAGE_KEYWORDS
            .iter()
            .find(|(nombre, _)| *nombre == ultima)
            .map(|(_, codigo)| *codigo);
        let es_idioma = idioma.is_some() && idioma == plan.language.as_deref();
        let es_calidad =
            lineas.is_some() && parse_quality(&ultima).is_some_and(|q| q.resolution == lineas);
        if !es_idioma && !es_calidad && !(quitada && ultima == "en") {
            break;
        }
        quitada = true;
        palabras.pop();
    }
    plan.query = palabras.join(" ");
}

/// What the assistant decided to do with a message.
#[derive(Clone, Debug, PartialEq)]
pub enum Decision {
    /// Search the sources with this plan.
    Search(SearchPlan),
    /// Propose one of the app's actions, with the sentence that introduces it. The interface asks
    /// for confirmation.
    Act(Accion, String),
    /// Do something with this Mac or with what the person prefers. Plans ask for one yes to all of
    /// their steps; the rest is harmless and done right away.
    Mac(Peticion, String),
    /// Answer in the conversation; nothing to search.
    Reply(String),
    /// What is asked for is already among the downloads: use it, or search for another copy.
    YaEsta {
        /// What to do with it, in order.
        que: Vec<Faena>,
        /// Which downloads fit; with several, the person picks.
        cuales: Vec<usize>,
        /// The search that would have run instead.
        busqueda: SearchPlan,
    },
    /// Something is wanted without saying which one. [`Assistant::proponer`] puts the titles, and whoever shows them
    /// checks them first.
    Consejo(Consejo),
    /// It takes several steps, or looking at something first: the agent does it.
    Tarea,
    /// It can be understood in several ways: ask before doing anything.
    Pregunta {
        /// The question.
        texto: String,
        /// Short answers to pick from.
        opciones: Vec<String>,
    },
    /// Nothing usable came out and it does not name anything to look for: ask, with answers to press.
    SinEntender,
    /// It complains about what was searched, or asks how a source is doing: the app knows, and says it.
    Queja,
}

/// System prompt of the conversation: search requests become a JSON plan, the app's actions
/// another one, and anything else is answered in Spanish.
pub const CHAT_SYSTEM_PROMPT: &str = r#"Eres el asistente de Undaload, una app de macOS que busca, descarga y comparte contenido por P2P.

Si el mensaje pide encontrar, buscar, comparar o descargar algo, quiere ver, escuchar, leer o jugar a algo que no está en sus descargas, o es solo un título o un nombre, aunque lleve faltas, responde SOLO con este JSON, sin texto alrededor:
{"query": "el título o el nombre que ha dicho; con año, temporada o versión solo si los ha dicho; sin verbos, idioma ni calidad", "category": "games | movies | tv | music | anime | adult | ai-models | books | software | other", "language": "código del idioma pedido (es, en, …) o null", "quality": "calidad pedida (1080p, 4k, x265) o null", "max_size_gb": tamaño máximo en GB o null, "open_source": true si es software libre, de código abierto, de GitHub o pide el código fuente; si no, false, "install": true solo si pide instalarlo, "then": lo que pide hacer con ello después de bajarlo, en orden, con palabras de esta lista: play (verlo), cast (en la tele), open, extract, organize, convert_tv, convert_phone, convert_mac; [] si no pide nada}
Si el título original es distinto del que usa la persona y estás seguro de él, pon el original en query; si no se escribe con nuestras letras, el título con el que se conoce en inglés. Si pide una entrega concreta de una saga, pon el título de esa entrega. No añadas un año, una temporada, una calidad o un idioma que no haya dicho: «silo» es «Silo», y no «Silo 2023». Un título a medias sí se completa: «one punch» es «One Punch Man».
Pedir que instales un programa es una búsqueda con install true; si lo describe sin nombrarlo, elige el programa libre más conocido que lo haga y pon solo su nombre en query, category "software" y open_source true.

Si quiere algo sin decir cuál, no lo busques con esas palabras ni le preguntes: responde SOLO con {"action": "suggest", "category": "games | movies | tv | music | anime | books | software", "about": "lo que quiere, con sus palabras y con lo que ya había dicho antes", "language": código o null, "words": "de dos a cuatro palabras en inglés que describan lo que busca, como «turn-based strategy» o «video editor»"}, y la app le propone títulos. Es así cuando pide un género, un tema, algo para un momento, un estado de ánimo o una persona, algo parecido a otra cosa, o un programa que haga algo: «un juego de estrategia», «una peli de miedo», «algo para leer en la playa», «música para estudiar», «un editor de vídeo gratis», «no sé qué ver», «una para los niños». Si no dice de qué clase es, la que más encaje. Un título o un nombre propio es una búsqueda, aunque parezca un tema, también en «algo de Estopa» o «una de Tarantino». Si en la conversación ya se ha hecho un "suggest" y pide otros, otro "suggest"; si elige uno de los que se le enseñaron en "shown", una búsqueda con ese título.

Si cuenta algo que quiere hacer con el ordenador y no nombra con qué («necesito llevar las cuentas de casa», «¿cómo quito el fondo de una foto?», «quiero grabar un podcast»), no es una búsqueda. Si se hace con lo que ya trae macOS, contéstale en una o dos frases con qué app del Mac se hace, sin decir de qué va la pregunta; los menús y las teclas, solo si estás seguro de que son esos. Si no, si no estás seguro de que el Mac lo haga, o si pide un programa, "suggest" con category "software". No nombres de memoria programas ni webs de otros: la app comprueba cuáles existen y se los propone.

Si pide que la app haga algo de esta lista, responde SOLO con el JSON de esa acción, sin explicarla. La app se lo cuenta y le pide confirmación:
{"action": "open_ports"}: descarga o comparte despacio, no le llegan conexiones, o quiere que se arregle la ID baja de aMule o eD2k o se abran los puertos del router.
{"action": "explain_ports"}: pregunta qué es la ID baja, por qué la tiene o cómo abrir los puertos a mano.
{"action": "share"}: quiere compartir un archivo o una carpeta suya, o crear un torrent.
{"action": "open_link"}: quiere bajar un enlace que ya ha escrito antes en la conversación. La app lo toma de su mensaje; tú no lo escribas.
{"action": "import"}: quiere traer sus torrents de otro programa, como qBittorrent o Transmission.
{"action": "pause", "item": número de la descarga o null para todas}: pararla un rato.
{"action": "resume", "item": número de la descarga o null para todas}: seguir con ella.
{"action": "pick", "result": número, "then": como en una búsqueda}: elige uno de los resultados que tiene a la vista («la segunda», «el último»), si "resultados_a_la_vista" dice que los hay.
{"action": "limit", "item": número de la descarga si es solo una o null para todo, "down_kib": KiB/s o null, "up_kib": KiB/s o null}: poner o quitar (con los dos a null) límites de velocidad.
{"action": "stop_sharing", "item": número de la descarga}: quiere dejar de compartir una descarga sin borrarla.
{"action": "check", "item": número de la descarga}: comprobar que sus datos en disco están bien.
{"action": "move", "item": número de la descarga}: moverla a otra carpeta o disco; la persona elige cuál.
{"action": "new_link", "item": número de la descarga}: el enlace de esa descarga ha caducado o no funciona y trae otro, o quiere cambiárselo. La app toma el enlace de su mensaje; tú no lo escribas.
{"action": "play", "item": número de la descarga}: quiere ver o escuchar una de sus descargas. Si nombra algo y ninguna lo tiene en "coincide_con", es una búsqueda.
{"action": "cast", "item": número de la descarga}: quiere verla o escucharla en la tele, la que sea.
{"action": "install", "item": número de la descarga}: instalar o pasar a Aplicaciones un programa que ya está en sus descargas.
{"action": "open", "item": número}: abrirla con su app.
{"action": "extract", "item": número}: descomprimirla.
{"action": "mount", "item": número}: montar una imagen de disco para ver lo que trae.
{"action": "organize", "item": número}: ordenar los archivos de su carpeta por temporadas y clases.
{"action": "convert", "item": número, "device": "tv", "phone", "mac" o null si no lo dice}: convertir un vídeo para la tele, para el móvil o para abrirlo con cualquier programa del Mac.
{"action": "rename", "item": número, "name": "nombre nuevo tal como lo ha escrito la persona"}: en «llámala X» o «ponle X», el nombre nuevo es X, y con «a Y» dice cuál es la descarga.
{"action": "trash", "item": número}: borrar esa descarga y sus archivos.
{"action": "plan", "steps": [{"do": "una de estas: install, open, extract, mount, organize, convert, rename, trash, play, cast", "item": número, …lo demás que pida}]}: varias de las anteriores seguidas, de dos a seis.
{"action": "explain_scan", "item": número}: pregunta si una de sus descargas tiene virus, es segura o de fiar, qué ha dicho el análisis o por qué está bloqueada. Responde con este JSON y no con palabras, aunque la situación diga «limpia»: la explicación la pone la app.
{"action": "free_space"}: quiere liberar sitio en el disco sin decir qué borrar.
{"action": "library", "kind": "all | movies | series | videos | music | comics | books | images | programs | android | resources | games | models | documents | favorites | adult | trash"}: quiere ver lo que ya tiene de esa clase, sin nombrar ningún título. Si nombra uno, es una búsqueda.
{"action": "tidy", "kind": una de esas clases, o "all"}: quiere ordenar lo que ya tiene en carpetas, sin decir una descarga concreta.
{"action": "biggest"}: pregunta qué ocupa más.
{"action": "duplicates"}: pregunta qué tiene repetido.
{"action": "settings", "panel": "wifi | network | bluetooth | sound | displays | storage | update | notifications | battery | login_items | privacy | printers | airdrop"}: quiere cambiar algo de macOS. Solo se le abre ese panel; lo cambia la persona.
{"action": "remember", "language": código o null, "quality": "1080p, 4k…" o null, "device": "tv", "phone", "mac" o null}: dice cómo prefiere siempre las cosas.
{"action": "preferences"}: pregunta qué recuerdas de sus preferencias, o quiere que lo olvides.
{"action": "models", "for": "chat | image | video | transcribe | speech | music | 3d | lora | any", "fits": true si pide que quepa, funcione o vaya bien en su Mac; si no, false, "words": nombre o familia que diga, o null}: quiere ver o elegir un modelo de IA y no sabe cuál («un modelo para transcribir», «qué hay para hacer imágenes»). Si nombra uno concreto para bajarlo, es una búsqueda con category "ai-models".
{"action": "follow", "series": "título de la serie"}: quiere que se le avise de los episodios nuevos.
{"action": "task"}: lo que pide lleva varios pasos distintos, hay que mirar algo antes (qué episodios le faltan, qué tiene sin ver, por qué no se abre un archivo, qué dice un LÉEME, unos subtítulos) o hay que hacer algo que no está en esta lista. Otra parte de la app lo hará paso a paso: tú no expliques nada.
{"action": "ask", "question": "pregunta corta", "options": ["de dos a cuatro respuestas cortas"]}: lo que pide se puede entender de varias maneras y equivocarse importa («borra lo viejo», «quita la otra», «esa no, la otra» con varios resultados a la vista). Un título o un nombre es una búsqueda, no una duda.

Si el mensaje sigue lo anterior («y ahora la otra», «esa no», «mejor en español»), responde con el JSON completo de lo que quiere ahora: la misma acción con otra descarga, o la misma búsqueda con la condición cambiada.
Si se queja de lo que se ha buscado (no sale, no es ese, no es lo que pidió, está mal, está en otro idioma, no lo ve, en otra web sí está) o habla de cómo va una fuente, responde SOLO con {"action": "complaint"}. La app sabe cómo acabó y se lo cuenta; tú no lo expliques, no le preguntes y no repitas la búsqueda. Lo que nombra una queja es lo que ha salido mal, y no lo que pide. Si dice qué quiere en su lugar («mejor en español», «la de 1922»), es la misma búsqueda con eso. "ultima_busqueda" dice qué se buscó y cómo acabó: no digas que hay algo si no lo pone ahí.

En cualquier otro caso responde en español, tuteando, en una o dos frases y sin JSON ni marcas de formato. Escribe solo la respuesta, hablándole a quien te escribe: nunca digas «el usuario» ni cuentes qué has entendido o cómo lo has pensado. Al responder así no haces nada: no digas que has hecho, haces o vas a hacer algo. Una propuesta tuya solo está hecha si la persona te lo confirma entre paréntesis. Si pregunta por sus descargas, usa la situación de la app y nómbralas como #1, #2… Nunca escribas enlaces ni magnets: la app los obtiene de las fuentes."#;

/// Decidir es elegir de una lista: razonarlo no acierta más y puede no acabar nunca.
const TOPE: Tope = Tope {
    max_tokens: 700,
    temperature: 0.0,
    chat_template_kwargs: Plantilla {
        enable_thinking: false,
    },
};
/// Longest search text and reply taken from the model, in characters.
const MAX_QUERY: usize = 200;
pub(crate) const MAX_REPLY: usize = 4_000;
const MAX_LANGUAGE: usize = 24;

const NO_ENTENDIDO: &str = "No sé a qué te refieres. ¿Es algo de esto? También puedes escribirme un título \
     y lo busco.";
/// Respuestas que se ofrecen a una pregunta, y lo que mide cada una.
const MAX_OPCIONES: usize = 4;
const MAX_OPCION: usize = 60;

/// Read the model's answer: a JSON plan is a search, prose is a reply, nothing is `None`.
///
/// `told` is how many downloads and results the model was told about.
pub fn parse_decision(text: &str, request: &str, told: impl Into<Contadas>) -> Option<Decision> {
    let told = told.into();
    let no_entendido = || Some(Decision::Reply(NO_ENTENDIDO.to_owned()));
    if let Some(json) = extract_json_object(text) {
        // Un JSON que no se puede leer entero (demasiado anidado, por ejemplo) no decide nada: si
        // no, saltaría las comprobaciones de abajo.
        let Ok(value) = serde_json::from_str::<serde_json::Value>(&json) else {
            return no_entendido();
        };
        if value["action"] == "task" {
            return Some(Decision::Tarea);
        }
        if value["action"] == "complaint" {
            return Some(Decision::Queja);
        }
        if value["action"] == "suggest" {
            let pedido = Pedido::leer(&value, request);
            let consejo = |p| Decision::Consejo(Consejo::solo_pedido(p));
            // De lo de adultos no hay títulos que proponer: se busca por lo que se quiere, que así lo ordenan sus webs.
            let por_palabras = || {
                let suya = value["category"].as_str().and_then(Category::parse);
                let dichas = [&value["words"], &value["about"]];
                let dichas = dichas.into_iter().filter_map(serde_json::Value::as_str);
                // «Algo para adultos» no dice qué: se enseña de todo y elige la persona.
                let con_tema = |t: &&str| !sin_tema(t);
                let query = dichas.map(str::trim).find(con_tema).unwrap_or("porn");
                (suya == Some(Category::Adult)).then(|| {
                    let plan = serde_json::json!({"query": query, "category": "adult"});
                    parse_llm_plan(&plan.to_string(), request).map(Decision::Search)
                })?
            };
            return pedido
                .map(consejo)
                .or_else(por_palabras)
                .or_else(no_entendido);
        }
        if value["action"] == "ask" {
            return leer_pregunta(&value).or_else(no_entendido);
        }
        if value.get("action").is_some() {
            let accion = acciones::leer(&json, told.descargas).map(|(a, s)| Decision::Act(a, s));
            let peticion =
                || acciones::leer_peticion(&json, told).map(|(p, s)| Decision::Mac(p, s));
            return accion.or_else(peticion).or_else(no_entendido);
        }
        // Un JSON que no pide buscar nada no es una búsqueda, ni algo que enseñar.
        if value["query"].as_str().is_none_or(|q| q.trim().is_empty()) {
            return no_entendido();
        }
    }
    if let Some(mut plan) = parse_llm_plan(text, request) {
        plan.query = acciones::presentable(&plan.query, MAX_QUERY).replace('\n', " ");
        quitar_condiciones(&mut plan);
        // «Recomendación de algo para adultos» no se busca con esas palabras: se enseña de todo.
        let varias = plan.query.contains(' ');
        if plan.category == Category::Adult && varias && sin_tema(&plan.query) {
            plan.query = "porn".to_owned();
        }
        return Some(Decision::Search(plan));
    }
    let reply = crate::proteccion::sin_consejos(&dicho::para_leer(text));
    let reply = undaload_idioma::con_sus_medidas(&acciones::presentable(&reply, MAX_REPLY));
    if reply.is_empty() && !text.trim().is_empty() {
        // Solo había razonamiento: no se enseña, y tampoco es que haya tardado.
        return no_entendido();
    }
    (!reply.is_empty()).then_some(Decision::Reply(reply))
}

/// ¿Son todas palabras que valen para cualquier cosa de adultos?
fn sin_tema(texto: &str) -> bool {
    const DE_TODO: &str = " a adult adults adulto adultos algo busca buscar cosas content contenido de find for get me movie \
        movies nsfw para quiero search see show some the un una unos unas ver watch \
        película películas popular porn porno recomendacion recomendaciones recomendación recommendation \
        recommendations recommended something video videos \
        vídeo vídeos xxx ";
    let texto = texto.to_lowercase();
    texto
        .split(|c: char| !c.is_alphanumeric())
        .filter(|p| !p.is_empty())
        .all(|p| DE_TODO.contains(&format!(" {p} ")))
}

/// Una pregunta con sus respuestas. Las palabras son del modelo: se limpian como todo lo que se enseña.
fn leer_pregunta(value: &serde_json::Value) -> Option<Decision> {
    let limpia = |v: &serde_json::Value, maximo: usize| {
        let dicho = crate::proteccion::sin_consejos(&dicho::para_leer(v.as_str()?));
        let texto = acciones::presentable(&dicho, maximo).replace('\n', " ");
        texto.chars().any(char::is_alphanumeric).then_some(texto)
    };
    let texto = limpia(&value["question"], acciones::MAX_FRASE)?;
    let mut opciones: Vec<String> = Vec::new();
    let aconseja =
        |v: &&serde_json::Value| v.as_str().is_some_and(crate::proteccion::aconseja_quitarla);
    let ofrecidas = value["options"].as_array().into_iter().flatten();
    for v in ofrecidas.filter(|v| !aconseja(v)) {
        match limpia(v, MAX_OPCION) {
            Some(o) if opciones.len() < MAX_OPCIONES && !opciones.contains(&o) => opciones.push(o),
            _ => {}
        }
    }
    Some(Decision::Pregunta { texto, opciones })
}

/// Hardware facts of the machine («autodetectando el equipo»).
#[derive(Clone, Debug, PartialEq)]
pub struct MachineFacts {
    /// RAM in GiB (`sysctl hw.memsize`).
    pub ram_gib: f64,
    /// Apple Silicon (`sysctl hw.optional.arm64`).
    pub arm64: bool,
    /// Chip brand string (`machdep.cpu.brand_string`).
    pub chip: Option<String>,
    /// Free disk space on `/` in GiB (`df -k /`).
    pub disk_free_gib: Option<f64>,
    /// GPU cores (`ioreg`, `gpu-core-count`).
    pub gpu_cores: Option<u32>,
    /// Installed macOS.
    pub macos: Option<undaload_sistema::VersionMac>,
}

/// One `sysctl -n` value.
fn sysctl_value(key: &str) -> Option<String> {
    let output = std::process::Command::new("/usr/sbin/sysctl")
        .arg("-n")
        .arg(key)
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8(output.stdout).ok()?.trim().to_owned();
    (!text.is_empty()).then_some(text)
}

/// RAM in GiB from a `hw.memsize` byte count.
fn ram_gib_from(bytes: &str) -> Option<f64> {
    bytes.parse::<u64>().ok().map(|bytes| bytes as f64 / GIB)
}

/// GPU cores from `ioreg -rc AGXAccelerator -d1` (`"gpu-core-count" = 16`).
fn gpu_cores_from(output: &str) -> Option<u32> {
    let line = output.lines().find(|l| l.contains("\"gpu-core-count\""))?;
    line.split_once('=')?.1.trim().parse().ok()
}

/// Free GiB on `/` from `df -k` output (last line, `Available` column).
fn df_free_gib(output: &str) -> Option<f64> {
    let line = output.lines().last()?;
    let mut fields = line.split_whitespace();
    fields.next()?;
    fields.next()?;
    fields.next()?;
    let available = fields.next()?;
    available
        .parse::<f64>()
        .ok()
        .map(|kib| kib / (1024.0 * 1024.0))
}

impl MachineFacts {
    /// This Mac, probed once. It launches several programs: never call it from the window's thread.
    pub fn de_este_mac() -> &'static Self {
        static ESTE: std::sync::OnceLock<MachineFacts> = std::sync::OnceLock::new();
        ESTE.get_or_init(Self::probe)
    }

    /// Probe the machine (`sysctl` + `df`; every field degrades to `None`/`0.0`).
    pub fn probe() -> Self {
        let ram_gib = sysctl_value("hw.memsize").and_then(|value| ram_gib_from(&value));
        let arm64 = undaload_sistema::detectar_arquitectura().es_arm64();
        let chip = sysctl_value("machdep.cpu.brand_string");
        let disk_free_gib = std::process::Command::new("/bin/df")
            .arg("-k")
            .arg("/")
            .output()
            .ok()
            .filter(|output| output.status.success())
            .and_then(|output| String::from_utf8(output.stdout).ok())
            .and_then(|text| df_free_gib(&text));
        let gpu_cores = std::process::Command::new("/usr/sbin/ioreg")
            .args(["-rc", "AGXAccelerator", "-d1"])
            .output()
            .ok()
            .and_then(|output| gpu_cores_from(&String::from_utf8_lossy(&output.stdout)));
        Self {
            ram_gib: ram_gib.unwrap_or(0.0),
            arm64,
            chip,
            disk_free_gib,
            gpu_cores,
            macos: undaload_sistema::detectar_version(),
        }
    }

    /// Apple Silicon generation: 5 for «Apple M5 Pro». `None` for Intel or a virtual machine.
    pub fn generation(&self) -> Option<u32> {
        let name = self.chip.as_deref()?.strip_prefix("Apple M")?;
        name.split(' ').next()?.parse().ok()
    }
}

/// The assistant: the chat client of whoever serves the model.
pub struct Assistant {
    config: AssistantConfig,
    chat: ChatClient,
}

impl Assistant {
    /// Wire the chat client from the config.
    pub fn new(config: AssistantConfig) -> Self {
        let chat = ChatClient::de(&config);
        Self { config, chat }
    }

    /// Decide what to do with the last message of a conversation. What is asked for and already in
    /// the list is proposed instead of searched, whatever the model says. If the model says nothing
    /// or takes too long that is said: a search is offered, never run without being asked for.
    ///
    /// The text of the decision has downloads as `#n`: the names are put by
    /// [`Situacion::respuesta`] and [`Situacion::frase`] only for the person to read.
    ///
    /// # Errors
    /// If the server fails, or [`ChatError::Tarde`] if there is nothing to go by.
    pub async fn decide(
        &self,
        history: Vec<Message>,
        request: &str,
        situacion: &Situacion,
    ) -> Result<Decision, ChatError> {
        // Quien pregunta ya las ha quitado; esto es por si algún día alguien no lo hace.
        let limpia = crate::claves::apartar(request, false);
        let request = limpia.as_deref().unwrap_or(request);
        let mut history = history;
        for m in history.iter_mut().filter(|m| m.role == MessageRole::User) {
            if let Some(limpio) = crate::claves::apartar(&m.content, false) {
                m.content = limpio;
            }
        }
        if let Some(decision) = sin_modelo(&history, request, situacion) {
            return Ok(decision);
        }
        if let Some(pedido) = consejo::otros(&history, request) {
            return Ok(Decision::Consejo(Consejo::solo_pedido(pedido)));
        }
        // Por su tema ya se sabe lo que se quiere: solo faltan los títulos.
        if let Some(tema) = lista::de_un_tema(request) {
            let pedido = Pedido::de(&tema, request);
            return Ok(Decision::Consejo(Consejo::solo_pedido(pedido)));
        }
        let nombrada = lista::si_la_hay(request);
        // Both in one system message: some chat templates only accept one, at the start.
        let mut messages = vec![Message::system(format!(
            "{}\n\n{}",
            crate::lengua::ordenes(CHAT_SYSTEM_PROMPT, request),
            situacion.mensaje(request)
        ))];
        // También lo de antes: «no, con mayúsculas» habla del nombre que dijo en otro mensaje.
        let escrito: String = history
            .iter()
            .filter(|m| m.role == MessageRole::User)
            .flat_map(|m| [m.content.as_str(), "\n"])
            .chain([request])
            .collect();
        // Lo último que contestó la app, si fue una búsqueda.
        let de_antes = history
            .iter()
            .rfind(|m| m.role == MessageRole::Assistant)
            .filter(|m| m.content.contains("\"query\""))
            .and_then(|m| match parse_decision(&m.content, "", situacion) {
                Some(Decision::Search(plan)) => Some(plan),
                _ => None,
            });
        // «Otros», después de aconsejar, pide más de lo mismo.
        let aconsejado = !consejo::ya_propuestos(&history).is_empty();
        messages.extend(history);
        let peticion = ChatRequest::new(&self.config.chat_model, messages).con_tope(TOPE);
        // Por fuera de los reintentos: es lo que espera la persona, no cada intento. Al soltar la
        // petición, el motor deja de generar.
        let dicho =
            match tokio::time::timeout(self.config.limite, self.chat.complete(peticion)).await {
                Ok(completa) => {
                    let completa = completa?;
                    // Lo que se cortó a medias no se puede leer ni enseñar.
                    let entera = !completa.a_medias();
                    completa.text().filter(|_| entera).map(str::to_owned)
                }
                Err(_) => None,
            };
        let mut decision = dicho
            .as_deref()
            .and_then(|texto| parse_decision(texto, request, situacion));
        if let Some(Decision::Search(plan)) = &mut decision {
            crate::fuentes::sin_lo_que_pide(&mut plan.query, request);
            if let Some(quien) = crate::tema::musica_de(&plan.query, request) {
                (plan.query, plan.category) = (quien, Category::Music);
            }
            lista::quitar_lo_no_dicho(plan, &escrito, de_antes.as_ref());
            lista::poner_la_temporada(plan, request);
            lista::reponer_lo_dicho(plan, request);
        }
        match decision {
            Some(Decision::Queja) => Ok(Decision::Queja),
            // Con «llevar cuentas casa» no se encuentra nada, y de memoria se inventa los nombres: se le proponen programas
            // que estén.
            Some(d) if crate::camino::le_falta_un_programa(&d, request) => {
                let pedido =
                    Pedido::de_software(request, self.que_clase_de_programa(request).await);
                Ok(Decision::Consejo(Consejo::solo_pedido(pedido)))
            }
            Some(d) if crate::camino::quiere_jugar(&d, request) => {
                let mut pedido = Pedido::de_software(request, String::new());
                pedido.clase = Category::Games;
                Ok(Decision::Consejo(Consejo::solo_pedido(pedido)))
            }
            Some(d) if crate::camino::se_queda_corto(&d, request) => Ok(Decision::Tarea),
            // Pide varias cosas y se ha quedado con una: las busca todas quien va por pasos.
            Some(Decision::Search(plan)) if crate::descargar::son_varias(request, &plan.query) => {
                Ok(Decision::Tarea)
            }
            // Repetir lo que se le ha dicho no contesta nada: si puede ser un título, se busca.
            Some(Decision::Reply(texto)) if es_un_eco(&texto, request) => Ok(a_ciegas(request)),
            Some(Decision::Reply(texto)) if texto == NO_ENTENDIDO => {
                Ok(lista::ya_esta(request, None, situacion)
                    .or_else(|| lista::a_la_tele(request, situacion))
                    .unwrap_or_else(|| a_ciegas(nombrada.as_deref().unwrap_or(request))))
            }
            Some(Decision::Tarea) if lista::una_palabra_suelta(request) => Ok(a_ciegas(request)),
            // «Ninguna me vale», tras una búsqueda, no dice qué quiere: se pregunta.
            Some(Decision::Consejo(_)) if !aconsejado && consejo::sin_tema(request) => {
                Ok(Decision::SinEntender)
            }
            // «Algo de Estopa» nombra a alguien, y «Terror» puede ser un título.
            Some(Decision::Consejo(c))
                if !aconsejado
                    && (lista::es_un_nombre(request, &c.pedido.en_ingles)
                        || lista::una_palabra_suelta(request)) =>
            {
                Ok(a_ciegas(request))
            }
            Some(Decision::Consejo(c)) => Ok(Decision::Consejo(c)),
            // «A book about whales» y «推荐一款恐怖游戏» tampoco nombran nada: se proponen títulos.
            Some(Decision::Search(mut plan))
                if plan.category != Category::Adult
                    && crate::tema::de_que_clase_lo_cuenta(request).is_some() =>
            {
                plan.category =
                    crate::tema::de_que_clase_lo_cuenta(request).unwrap_or(plan.category);
                Ok(Decision::Consejo(Consejo::solo_pedido(Pedido::de(
                    &plan, request,
                ))))
            }
            // «juego estrategia» no es el nombre de nada: se buscaría cualquier cosa que lleve esas palabras.
            Some(Decision::Search(plan)) if lista::sin_nombre(&plan, request) => Ok(
                Decision::Consejo(Consejo::solo_pedido(Pedido::de(&plan, request))),
            ),
            Some(decision) => Ok(lista::nombre_inventado(&decision, &escrito)
                .or_else(|| lista::no_es_un_programa(&decision, request))
                .or_else(|| lista::del_reves(&decision, request, de_antes.as_ref(), situacion))
                .or_else(|| {
                    lista::repite_la_de_antes(&decision, request, de_antes.as_ref(), situacion)
                })
                .unwrap_or_else(|| lista::repasar(decision, request, situacion))),
            // Si pedía algo que buscar, se busca; si no, se puede volver a preguntar.
            None => a_falta_de_modelo(request, situacion).ok_or(ChatError::Tarde),
        }
    }

    /// Lo que quiere, como se describen los programas en su catálogo: «audio editor». Vacío si no lo sabe.
    async fn que_clase_de_programa(&self, request: &str) -> String {
        const PIDE: &str = "Alguien cuenta qué quiere hacer con su Mac. Responde SOLO con dos o tres palabras en inglés que digan qué clase \
             de programa le hace falta, como «audio editor» o «personal finance».";
        let mensajes = vec![Message::system(PIDE), Message::user(request)];
        let tope = Tope {
            max_tokens: 24,
            ..TOPE
        };
        self.contesta(mensajes, tope).await.unwrap_or_default()
    }

    /// Lo que contesta el modelo a unos mensajes, aunque se corte.
    pub(crate) async fn contesta(
        &self,
        mensajes: Vec<Message>,
        tope: Tope,
    ) -> Result<String, ChatError> {
        let peticion = ChatRequest::new(&self.config.chat_model, mensajes).con_tope(tope);
        match tokio::time::timeout(self.config.limite, self.chat.complete(peticion)).await {
            Ok(completa) => Ok(completa?.text().unwrap_or_default().to_owned()),
            Err(_) => Err(ChatError::Tarde),
        }
    }
}

/// Lo que la app entiende sola, sin que haga falta cargar el modelo: se contesta al momento, y también cuando el
/// modelo no está o no cabe. `history` es la conversación hasta `request`, incluido.
#[must_use]
pub fn sin_modelo(history: &[Message], request: &str, situacion: &Situacion) -> Option<Decision> {
    if let Some(depende) = crate::lengua::si_es_legal(request) {
        return Some(Decision::Reply(depende.to_owned()));
    }
    if crate::camino::va_por_pasos(request) {
        return Some(Decision::Tarea);
    }
    if let Some(accion) = lista::a_todas(request, situacion) {
        let frase = accion.frase();
        return Some(Decision::Act(accion, frase));
    }
    if let Some(cual) = lista::cual_de_ellas(request, situacion) {
        return Some(cual);
    }
    if let Some(limite) = crate::limites::entender(history, request, situacion) {
        return Some(limite);
    }
    if lista::bajar_todas(request, situacion) {
        return Some(Decision::Tarea);
    }
    if let Some(elegido) = consejo::elegido(history, request, situacion) {
        return Some(elegido);
    }
    if let Some(queda) = lista::cuanto_queda(request, situacion) {
        return Some(queda);
    }
    if let Some(ya) = lista::si_la_hay(request).and_then(|n| lista::la_tiene(&n, situacion)) {
        return Some(ya);
    }
    // Si se venía hablando de una, el modelo sabe de cuál; aquí no hay de qué saberlo.
    let de_cero = !history.iter().any(|m| m.role == MessageRole::Assistant);
    if let Some(cuales) = lista::a_la_tele(request, situacion).filter(|_| de_cero) {
        return Some(cuales);
    }
    lista::sin_decir_que(request, situacion).then(|| {
        let que = "¿Qué busco? Dime un título, un nombre o qué te apetece.";
        Decision::Reply(que.to_owned())
    })
}

/// La búsqueda de ese título, que la persona ya ha dicho que lo es: entero, aunque parezca otra cosa.
#[must_use]
pub fn con_ese_titulo(titulo: &str) -> SearchPlan {
    let mut busqueda = lista::busqueda_a_ciegas(titulo);
    titulo.trim().clone_into(&mut busqueda.query);
    busqueda
}

/// Lo que se buscaría con esas palabras tal cual, sin que nadie las interprete. Nada si no piden algo que se busque:
/// una pregunta, una orden o charla.
#[must_use]
pub fn tal_cual(request: &str) -> Option<SearchPlan> {
    if let Some(tema) = lista::de_un_tema(request) {
        return Some(tema);
    }
    let nombrada = lista::si_la_hay(request);
    let que = nombrada.as_deref().unwrap_or(request);
    lista::pide_contenido(que).then(|| {
        let mut busqueda = lista::busqueda_a_ciegas(que);
        // «Un juego para mi Mac» no nombra ninguno: lo que lo distingue es para qué máquina es.
        let sola = ["juego", "juegos", "programa", "programas", "app", "apps"];
        let maquina = que.split(|c: char| !c.is_alphanumeric()).find(|p| {
            ["mac", "macos", "android", "windows", "linux"].contains(&p.to_lowercase().as_str())
        });
        if let Some(maquina) =
            maquina.filter(|_| sola.contains(&busqueda.query.to_lowercase().as_str()))
        {
            maquina.clone_into(&mut busqueda.query);
        }
        busqueda
    })
}

/// Lo que se hace si el modelo no llega a contestar: lo que ya se tiene, o buscar lo que tiene nombre. Nada si no se
/// puede hacer nada sin él.
#[must_use]
pub fn a_falta_de_modelo(request: &str, situacion: &Situacion) -> Option<Decision> {
    lista::ya_esta(request, None, situacion)
        .or_else(|| lista::a_la_tele(request, situacion))
        .or_else(|| tal_cual(request).map(Decision::Search))
}

/// ¿Pide algo que ya está entre sus descargas?
#[must_use]
pub fn ya_la_tiene(request: &str, situacion: &Situacion) -> bool {
    lista::ya_esta(request, None, situacion).is_some()
}

/// ¿Le ha devuelto lo mismo que ha escrito? Un saludo sí se devuelve.
fn es_un_eco(texto: &str, request: &str) -> bool {
    let letras = |t: &str| -> String {
        let suyas = t.chars().filter(|c| c.is_alphanumeric());
        suyas.flat_map(char::to_lowercase).collect()
    };
    let (dice, pide) = (letras(texto), letras(request));
    const SALUDOS: [&str; 8] = [
        "hola", "buenas", "hi", "hello", "hey", "gracias", "你好", "谢谢",
    ];
    !pide.is_empty() && dice == pide && !SALUDOS.contains(&pide.as_str())
}

/// El modelo no ha dicho nada que se pueda hacer. Si se pide algo con su nombre, se busca y se dice; si no, se
/// pregunta con respuestas para pulsar. Nunca se queda en «no he entendido».
fn a_ciegas(request: &str) -> Decision {
    if lista::pide_contenido(request) {
        return Decision::Search(lista::busqueda_a_ciegas(request));
    }
    Decision::SinEntender
}

impl Decision {
    /// Lo que se pregunta cuando no se sabe a qué se refiere.
    pub const NO_ENTENDIDO: &str = NO_ENTENDIDO;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repetir_lo_dicho_no_es_contestar() {
        for titulo in ["别对我撒谎", "Déjame entrar"] {
            assert!(es_un_eco(&format!("{titulo}."), titulo), "{titulo}");
        }
        assert!(!es_un_eco("¡Hola!", "hola"));
        assert!(!es_un_eco("Hola, ¿qué buscas?", "Déjame entrar"));
        assert!(!es_un_eco("👍", "👍"));
    }

    /// Con el modelo sin sitio en la memoria, esto se ofrece a una pulsación.
    #[test]
    fn lo_que_se_puede_buscar_tal_cual_y_lo_que_no() {
        for (dicho, busca) in [
            ("Un juego para mi Mac", "Mac"),
            ("un juego de coches", "coches"),
            ("una peli de miedo", "terror"),
            ("Matrix en español", "Matrix"),
            ("tienes la de coco?", "coco"),
        ] {
            let plan = tal_cual(dicho).unwrap_or_else(|| panic!("{dicho}"));
            assert!(plan.query.contains(busca), "{dicho}: {plan:?}");
        }
        for charla in [
            "hola",
            "¿cuánto falta?",
            "borra eso",
            "gracias",
            "pausa todo",
        ] {
            assert!(tal_cual(charla).is_none(), "{charla}");
        }
    }

    #[test]
    fn varios_pasos_y_las_dudas_no_acaban_en_una_busqueda() {
        let lee = |t: &str| parse_decision(t, "borra lo viejo", 3);
        assert_eq!(lee(r#"{"action":"task"}"#), Some(Decision::Tarea));
        let duda = r#"{"action":"ask","question":"¿Qué es lo viejo?","options":["Lo visto","Lo visto","De hace un año","a","b","c"]}"#;
        let Some(Decision::Pregunta { texto, opciones }) = lee(duda) else {
            panic!("no pregunta");
        };
        assert_eq!(texto, "¿Qué es lo viejo?");
        assert_eq!(opciones, ["Lo visto", "De hace un año", "a", "b"]);
        let vacia = r#"{"action":"ask","options":["x"]}"#;
        assert_eq!(lee(vacia), Some(Decision::Reply(NO_ENTENDIDO.to_owned())));
    }

    /// La persona escribió «cuánto queda» y leyó lo que el modelo pensaba de ella.
    #[test]
    fn lo_que_piensa_el_modelo_no_llega_a_la_respuesta() {
        let lee = |t: &str| parse_decision(t, "cuánto queda", 0);
        assert_eq!(
            lee("El usuario pregunta cuánto queda.\n\nQuedan **433 GB** libres."),
            Some(Decision::Reply("Quedan 433 GB libres.".to_owned()))
        );
        assert_eq!(
            lee("El usuario pregunta cuánto queda."),
            Some(Decision::Reply(NO_ENTENDIDO.to_owned()))
        );
        assert_eq!(lee(""), None);
    }

    /// La persona escribió la primera y la app contestó «No he entendido».
    #[test]
    fn lo_que_tiene_nombre_se_busca_aunque_el_modelo_no_lo_entienda() {
        for (dice, busca, idioma) in [
            (
                "quiero ver one punch man en español",
                "one punch man",
                Some("es"),
            ),
            ("one punch español", "one punch", Some("es")),
            ("me gustaría leer el quijote", "quijote", None),
            ("la de shrek", "shrek", None),
            ("vaja la peli de avatar en castellano", "avatar", Some("es")),
            ("ponme Metrópolis en la tele", "Metrópolis", None),
        ] {
            let Decision::Search(p) = a_ciegas(dice) else {
                panic!("«{dice}» no se busca");
            };
            assert_eq!(
                (p.query.as_str(), p.language.as_deref()),
                (busca, idioma),
                "{dice}"
            );
        }
        // Y lo que no nombra nada que buscar se pregunta: una búsqueda de «quita eso» sería peor.
        for dice in [
            "páusalo",
            "quítamela",
            "alguna cosa",
            "quita eso",
            "borra la de sintel",
            "cuánto queda",
            "no se oye",
            "esa no, la otra",
            "para todo",
            "algo",
            "descarga",
            "¿dónde están mis pelis?",
            "llámala Sintel",
            "ponle subtítulos a metropolis",
            "no me funciona",
        ] {
            assert_eq!(a_ciegas(dice), Decision::SinEntender, "{dice}");
        }
    }

    #[test]
    fn algo_de_alguien_se_busca_y_repetir_la_misma_busqueda_se_pregunta() {
        for si in [
            "algo de estopa",
            "pon algo de Queen",
            "me apetece ver una de tarantino",
            "bájame lo último de bad bunny",
        ] {
            assert!(lista::de_alguien(si), "{si}");
        }
        for no in [
            "algo de miedo",
            "una de risa",
            "lo último de",
            "algo para reírme",
            "borra una de esas",
            "la serie esa de los dragones",
            "algo",
        ] {
            assert!(!lista::de_alguien(no), "{no}");
        }
        let mut s = acciones::Situacion::default();
        let una = plan("one punch man en español");
        let otra = plan("one punch man en inglés");
        let repite = |d: &SearchPlan, s: &acciones::Situacion| {
            lista::repite_la_de_antes(
                &Decision::Search(d.clone()),
                "esa no, la otra",
                Some(&una),
                s,
            )
        };
        assert_eq!(
            repite(&una, &s),
            None,
            "sin nada a la vista se puede volver a buscar"
        );
        s.resultados_a_la_vista = 8;
        assert!(matches!(repite(&una, &s), Some(Decision::Pregunta { .. })));
        assert_eq!(
            repite(&otra, &s),
            None,
            "con otra condición es otra búsqueda"
        );
        let titulo = "quiero ver one punch man en español";
        let otra_vez =
            lista::repite_la_de_antes(&Decision::Search(una.clone()), titulo, Some(&una), &s);
        assert_eq!(otra_vez, None, "si vuelve a decir el título, se busca");
    }

    #[test]
    fn rechazar_no_es_elegir_ni_quejarse_es_pedirlo() {
        let s = acciones::Situacion {
            resultados_a_la_vista: 8,
            ..acciones::Situacion::default()
        };
        let dune = plan("dune");
        let elige = Decision::Mac(Peticion::Resultado(0, vec![]), String::new());
        let pausa = Decision::Act(Accion::Pausar(None), String::new());
        let va = |d: &Decision, dice: &str| lista::del_reves(d, dice, Some(&dune), &s);
        assert!(matches!(
            va(&elige, "ese no es"),
            Some(Decision::Pregunta { .. })
        ));
        let Some(Decision::Search(p)) = va(&elige, "no esa no, la de villeneuve") else {
            panic!("no busca la que dice");
        };
        assert_eq!(p.query, "dune villeneuve");
        for no in ["none of these", "no, not that one", "不是这个", "都不要"] {
            assert!(
                matches!(va(&elige, no), Some(Decision::Pregunta { .. })),
                "{no}"
            );
        }
        for si in ["la primera", "the first one", "第一个", "不能说的秘密"] {
            assert_eq!(va(&elige, si), None, "{si}");
        }
        assert_eq!(va(&pausa, "se ha parado"), Some(Decision::Tarea));
        assert_eq!(va(&pausa, "para la de sintel"), None);
        let español = plan("one punch man en español");
        let otra_vez = Decision::Search(español.clone());
        let pide = "en latino no, en castellano";
        assert_eq!(
            lista::repite_la_de_antes(&otra_vez, pide, Some(&español), &s),
            None
        );
        assert!(
            lista::bajar_todas("bájalas todas", &s) && lista::bajar_todas("descarga todas", &s)
        );
        assert!(!lista::bajar_todas("baja todas las temporadas de silo", &s));
        assert!(!lista::bajar_todas(
            "bájalas todas",
            &acciones::Situacion::default()
        ));
    }

    #[test]
    fn quita_eso_con_varias_pregunta_cual() {
        let mut s = acciones::Situacion::default();
        s.anotar("una", "bajando", 10.0);
        assert_eq!(
            lista::cual_de_ellas("quita eso", &s),
            None,
            "con una sola no hay duda"
        );
        s.anotar("otra", "pausada", 10.0);
        for dice in ["quita eso", "borra esa", "para esa de ahí"] {
            let Some(Decision::Pregunta { texto, opciones }) = lista::cual_de_ellas(dice, &s)
            else {
                panic!("«{dice}» no pregunta");
            };
            assert!(
                texto.contains("#1") && texto.contains("#2") && opciones.len() == 2,
                "{texto}"
            );
        }
        for no in [
            "quita la de sintel",
            "para",
            "páusalo",
            "quiero eso",
            "para todo",
        ] {
            assert_eq!(lista::cual_de_ellas(no, &s), None, "{no}");
        }
    }

    #[test]
    fn si_falta_decir_que_se_pregunta_sin_molestar_al_modelo() {
        let nada = acciones::Situacion::default();
        for si in ["descarga", "bájame lo último de", "busca algo"] {
            assert!(lista::sin_decir_que(si, &nada), "{si}");
        }
        for no in [
            "descarga dune",
            "busca la temporada 3",
            "quiero ver",
            "hola",
            "descarga 1917",
        ] {
            assert!(!lista::sin_decir_que(no, &nada), "{no}");
        }
        let hay = acciones::Situacion {
            resultados_a_la_vista: 3,
            ..acciones::Situacion::default()
        };
        assert!(
            !lista::sin_decir_que("descarga", &hay),
            "puede ser uno de los que se ven"
        );
    }

    #[test]
    fn para_todo_para_y_no_reanuda() {
        let mut s = acciones::Situacion::default();
        assert_eq!(lista::a_todas("para todo", &s), None, "sin nada que parar");
        s.anotar("una", "bajando", 10.0);
        for dice in [
            "para todo",
            "Páralas todas",
            "pausa todas las descargas",
            "para todo ya, por favor",
        ] {
            assert_eq!(
                lista::a_todas(dice, &s),
                Some(Accion::Pausar(None)),
                "{dice}"
            );
        }
        for dice in ["sigue con todo", "reanuda todas las descargas"] {
            assert_eq!(
                lista::a_todas(dice, &s),
                Some(Accion::Seguir(None)),
                "{dice}"
            );
        }
        for dice in [
            "para",
            "para la primera",
            "para todos los públicos",
            "todo",
            "no pares todo",
            "sigue",
        ] {
            assert_eq!(lista::a_todas(dice, &s), None, "{dice}");
        }
    }

    #[test]
    fn config_default_apunta_a_la_arquitectura() {
        let config = AssistantConfig::default();
        assert_eq!(config.chat_model, "qwen4-35b-a3b-uncensored");
        assert_eq!(config.chat_url, "http://127.0.0.1:8794/v1");
    }

    /// De lo de adultos no se proponen títulos: se busca por lo que se quiere o, si no se dice, de todo.
    #[test]
    fn un_consejo_de_adultos_es_una_busqueda() {
        for (words, query) in [
            ("vintage cinema", "vintage cinema"),
            ("adult content recommendation", "porn"),
            ("", "porn"),
        ] {
            let dicho = serde_json::json!({
                "action": "suggest", "category": "adult", "about": "algo para adultos", "words": words
            });
            let pedido = "recomiéndame algo para adultos";
            let d = parse_decision(&dicho.to_string(), pedido, 0);
            let Some(Decision::Search(p)) = d else {
                panic!("{words}: {d:?}")
            };
            assert_eq!((p.query.as_str(), p.category), (query, Category::Adult));
        }
        for (pide, query) in [
            ("recomendación de algo para adultos", "porn"),
            ("vídeos de masaje", "vídeos de masaje"),
            ("porno", "porno"),
            ("find adult videos", "porn"),
        ] {
            let dicho = serde_json::json!({"query": pide, "category": "adult"}).to_string();
            let Some(Decision::Search(p)) = parse_decision(&dicho, pide, 0) else {
                panic!("{pide}")
            };
            assert_eq!(p.query, query);
        }
    }

    #[test]
    fn calidad_desde_tokens() {
        let quality = parse_quality("The Witch 1080p Bluray x265").expect("quality");
        assert_eq!(quality.resolution, Some(1080));
        assert_eq!(quality.source.as_deref(), Some("bluray"));
        assert_eq!(quality.codec.as_deref(), Some("x265"));
        assert_eq!(parse_quality("en 4k").expect("4k").resolution, Some(2160));
        assert_eq!(parse_quality("algo sin calidad"), None);
        assert!(parse_quality("sin condiciones").is_none());
        assert_eq!(parse_quality("720p").expect("720p").resolution, Some(720));
    }

    #[test]
    fn solo_un_tamano_acotado_es_un_maximo() {
        assert_eq!(max_size("menos de 5 gb"), Some(5.0));
        assert_eq!(max_size("hasta 20 gib"), Some(20.0));
        assert_eq!(max_size("less than 3 gb"), Some(3.0));
        assert_eq!(max_size("de 22.5 gb"), None, "es un tamaño, no un tope");
        assert_eq!(max_size("20 gb o menos"), Some(20.0));
        assert_eq!(max_size("sin tamaño"), None);
    }

    #[test]
    fn plan_detecta_todo_junto() {
        let found = plan("busca la película The Witch en español 1080p menos de 5 gb");
        assert_eq!(
            found.query,
            "busca la película The Witch en español 1080p menos de 5 gb"
        );
        assert_eq!(found.category, Category::Movies);
        assert_eq!(found.language.as_deref(), Some("es"));
        assert_eq!(
            found.quality.as_ref().expect("quality").resolution,
            Some(1080)
        );
        assert_eq!(found.max_size_gb, Some(5.0));
    }

    #[test]
    fn plan_llm_desde_json_incluso_envuelto_en_prosa() {
        let text = "Aquí va el plan:\n{\"query\": \"the witch 2016 movie\", \"category\": \"movies\", \
\"language\": \"es\", \"quality\": \"1080p\", \"max_size_gb\": null}\nGracias.";
        let found = parse_llm_plan(text, "la película The Witch").expect("plan del modelo");
        assert_eq!(found.query, "the witch 2016 movie");
        assert_eq!(found.category, Category::Movies);
        assert_eq!(found.language.as_deref(), Some("es"));
        assert_eq!(
            found.quality.as_ref().expect("quality").resolution,
            Some(1080)
        );
    }

    #[test]
    fn plan_llm_sin_json_es_none() {
        assert!(parse_llm_plan("La Bruja (2016) es una película", "la película").is_none());
    }

    #[test]
    fn plan_llm_cubre_los_campos_opcionales() {
        let found = parse_llm_plan(
            r#"{"category": "ai-models", "language": "español"}"#,
            "modelos",
        )
        .expect("plan");
        assert_eq!(found.query, "modelos", "query cae al request");
        assert_eq!(found.category, Category::AiModels);
        assert_eq!(
            found.language.as_deref(),
            Some("es"),
            "nombre de idioma → código"
        );
    }

    #[test]
    fn extract_json_object_sale_del_primer_balance() {
        assert_eq!(extract_json_object("prefijo {a} sufijo").unwrap(), "{a}");
        assert_eq!(
            extract_json_object(r#"chapa {"a": "h}y"} cola"#).unwrap(),
            r#"{"a": "h}y"}"#,
            "llave dentro de string"
        );
        assert_eq!(extract_json_object("sin llaves"), None);
    }

    #[test]
    fn facts_parsean_memoria_y_disk() {
        assert_eq!(ram_gib_from("25769803776"), Some(24.0));
        assert_eq!(ram_gib_from("basura"), None);
        let df = "Filesystem 1048-blocks Used Available Capacity i-used Mounted on\n\
/dev/disk3s1 494383704 287000000 207383704 58% 312345 /\n";
        assert!((df_free_gib(df).expect("gib") - (207383704.0 / (1024.0 * 1024.0))).abs() < 1e-9);
    }

    #[test]
    fn la_generacion_sale_del_nombre_del_chip() {
        let con = |chip: &str| MachineFacts {
            chip: Some(chip.to_owned()),
            ..MachineFacts::probe()
        };
        assert_eq!(con("Apple M1").generation(), Some(1));
        assert_eq!(con("Apple M5 Pro").generation(), Some(5));
        assert_eq!(con("Apple M12 Ultra").generation(), Some(12));
        assert_eq!(con("Apple processor").generation(), None);
        assert_eq!(con("Intel(R) Core(TM) i7").generation(), None);
        assert_eq!(gpu_cores_from("  \"gpu-core-count\" = 16\n"), Some(16));
        assert_eq!(gpu_cores_from("nada"), None);
    }

    #[test]
    fn probe_devuelve_ram_y_chip_del_equipo() {
        let facts = MachineFacts::probe();
        assert!(facts.ram_gib > 0.0, "RAM medida: {}", facts.ram_gib);
        assert!(facts.chip.is_some(), "chip del equipo");
    }

    #[test]
    fn decision_distingue_busqueda_de_conversacion() {
        let search = parse_decision(
            "```json\n{\"query\":\"The Matrix 1999\",\"category\":\"movies\",\"language\":\"es\",\"quality\":\"1080p\",\"max_size_gb\":8}\n```",
            "quiero matrix en español",
            0,
        );
        let Some(Decision::Search(plan)) = search else {
            panic!("debía ser una búsqueda: {search:?}");
        };
        assert_eq!(plan.query, "The Matrix 1999");
        assert_eq!(plan.category, Category::Movies);
        assert_eq!(plan.language.as_deref(), Some("es"));
        assert_eq!(plan.quality.and_then(|q| q.resolution), Some(1080));
        assert_eq!(plan.max_size_gb, Some(8.0));

        assert_eq!(
            parse_decision(" Hola, ¿qué buscas? ", "hola", 0),
            Some(Decision::Reply("Hola, ¿qué buscas?".to_owned()))
        );
        assert_eq!(parse_decision("  ", "hola", 0), None);
    }

    #[test]
    fn una_accion_desconocida_no_se_convierte_en_busqueda() {
        assert!(matches!(
            parse_decision(r#"{"action":"borrar","query":"x"}"#, "borra todo", 2),
            Some(Decision::Reply(_))
        ));
    }
}
