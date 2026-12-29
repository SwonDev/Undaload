//! El consejo: la persona pide algo sin decir cuál («un juego de estrategia», «algo para leer en la playa») y el modelo
//! propone títulos. Quien los enseña comprueba antes que se pueden bajar: aquí nada se da por cierto.

use serde_json::{Value, json};

use crate::acciones::{Peticion, Situacion, presentable};
use crate::assistant::{Assistant, Category, Decision, SearchPlan, strip_accents};
use crate::client::{ChatError, Message, MessageRole, Plantilla, Tope};
use crate::dicho;

/// Lo que se quiere, sin nombrar ninguno.
#[derive(Clone, Debug, PartialEq)]
pub struct Pedido {
    /// De qué clase.
    pub clase: Category,
    /// Con qué palabras, con lo que ya se había dicho: «juego de estrategia para Mac».
    pub sobre: String,
    /// En qué idioma, si lo ha dicho.
    pub idioma: Option<String>,
    /// Lo mismo con pocas palabras en inglés: así se describen los programas y los juegos en sus catálogos.
    pub en_ingles: Vec<String>,
}

/// Un título que propone el modelo.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Idea {
    /// Cómo se llama en español.
    pub titulo: String,
    /// Su título original, si es otro.
    pub original: Option<String>,
    /// De qué año es.
    pub año: Option<u16>,
    /// Quién lo escribe o lo toca.
    pub de: Option<String>,
    /// Por qué encaja, en una frase.
    pub porque: String,
}

/// Una app que ya viene con el Mac y sirve para lo que se pide: no hay que instalar nada.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DelMac {
    pub app: String,
    /// Qué hace de lo que se pide. Vacío si no se ha dicho nada de fiar.
    pub como: String,
}

/// Lo que se propone.
#[derive(Clone, Debug, PartialEq)]
pub struct Consejo {
    pub pedido: Pedido,
    /// Lo que ya tiene, antes que nada que haya que bajar.
    pub del_mac: Option<DelMac>,
    /// No son lo que ha pedido, sino lo que más se le acerca de lo que hay: se le dice.
    pub parecidos: bool,
    /// Lo mejor, delante.
    pub ideas: Vec<Idea>,
    /// Con qué seguir, dicho como lo diría la persona.
    pub afinar: Vec<String>,
}

/// Las que se piden: varias no estarán en ninguna fuente.
const CUANTAS: usize = 12;
const MAX_TITULO: usize = 120;
const MAX_PORQUE: usize = 140;
const MAX_COMO: usize = 260;
const MAX_AFINAR: usize = 60;

const TOPE: Tope = Tope {
    max_tokens: 1_400,
    temperature: 0.0,
    chat_template_kwargs: Plantilla {
        enable_thinking: false,
    },
};

/// Lo que se le pide. Lo de cada clase va aparte: un juego que no funciona en el Mac no es un consejo.
pub const PROPONE: &str = r#"Aconsejas a alguien que quiere algo y no sabe cuál. Propones títulos que existen y que conoces bien; nunca inventes uno ni dudes de su nombre. Responde SOLO con este JSON:
{"refine": ["tres peticiones más concretas que la suya, de menos de ocho palabras, escritas como las diría esa persona y que se entiendan solas"], "ideas": [{"title": "el título, sin nada más", "original": "su título original si es distinto, o null", "year": año o null, "by": "quien lo escribe, lo dirige o lo toca, o null", "is": "qué es, en dos o tres palabras: su género o para qué sirve", "fits": true solo si eso es lo que ha pedido, "why": "cómo es y por qué le va a gustar, en el mismo idioma en el que está escrita la petición y en menos de quince palabras"}]}
Pon hasta doce ideas, de la que mejor encaja a la que menos, todas de la clase pedida y distintas entre sí: ni dos entregas de lo mismo. Mejor cinco que encajen que doce por llegar: lo que no es lo que pide no se pone. En "why" cuenta cómo es por dentro, como a alguien que no lo conoce: de qué va, qué se hace y qué tiene de bueno para lo que ha pedido. Con lo que sepas seguro, sin repetir el título ni decir que es perfecto. No digas para qué sistema u ordenador es, ni si es libre, gratis o de código abierto: eso ya se ve al lado. Si pide algo para adultos, propónselo igual; si no lo pide, no."#;

/// Qué ha de cumplir cada clase para que se pueda bajar aquí.
fn de_la_clase(clase: Category) -> &'static str {
    match clase {
        Category::Games => {
            "Propón juegos con versión para macOS que se puedan bajar sin pagar: libres, de código abierto o gratuitos. Que \
             sean conocidos y estén vivos. Nada de juegos de consola, de móvil ni que solo funcionen en Windows."
        }
        Category::Software => {
            "Propón programas con versión para macOS que se puedan bajar de la web de sus autores: libres o gratuitos. \
             Nada que ya venga con el Mac, que solo esté en la App Store ni que solo funcione en Windows."
        }
        Category::Books => {
            "Propón libros. En title, el título de su edición en español; en original, el suyo; en by, quien lo escribe. \
             Mezcla clásicos y otros más recientes y muy leídos."
        }
        Category::Music => {
            "Propón discos enteros, no canciones sueltas ni listas de reproducción. En title, el nombre exacto del disco; \
             en by, quien lo toca."
        }
        Category::Tv => {
            "Propón series de televisión. En title, cómo se llaman en España; en original, su título."
        }
        Category::Anime => {
            "Propón anime. En title, con qué nombre se conoce aquí; en original, el título en inglés."
        }
        _ => "Propón películas. En title, cómo se llaman en España; en original, su título.",
    }
}

fn en_plural(clase: Category) -> &'static str {
    match clase {
        Category::Games => "juegos",
        Category::Software => "programas",
        Category::Books => "libros",
        Category::Music => "discos",
        Category::Tv => "series",
        Category::Anime => "anime",
        _ => "películas",
    }
}

/// Las palabras con las que se mira en los catálogos.
fn sueltas(clase: &str) -> Vec<String> {
    clase
        .to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|p| p.len() > 2)
        .take(6)
        .map(str::to_owned)
        .collect()
}

impl Pedido {
    /// Lo que decide el modelo: `{"action": "suggest", …}`. Nada si no es de una clase de la que se pueda aconsejar.
    pub(crate) fn leer(v: &Value, peticion: &str) -> Option<Self> {
        let clase = v["category"].as_str().and_then(Category::parse)?;
        let sirve = !matches!(
            clase,
            Category::Adult | Category::AiModels | Category::Other
        );
        let sobre = v["about"].as_str().map(|t| presentable(t, 200));
        sirve.then(|| Self {
            clase,
            sobre: sobre
                .filter(|t| !t.trim().is_empty())
                .unwrap_or_else(|| presentable(peticion, 200))
                .replace('\n', " "),
            idioma: v["language"]
                .as_str()
                .and_then(crate::assistant::idioma_conocido),
            en_ingles: sueltas(v["words"].as_str().unwrap_or_default()),
        })
    }

    /// Un programa para lo que cuenta la persona. `clase`, en inglés: «audio editor».
    pub(crate) fn de_software(peticion: &str, clase: String) -> Self {
        Self {
            clase: Category::Software,
            sobre: presentable(peticion, 200).replace('\n', " "),
            idioma: None,
            en_ingles: sueltas(&clase),
        }
    }

    /// El de una búsqueda por su tema.
    pub(crate) fn de(plan: &SearchPlan, peticion: &str) -> Self {
        Self {
            clase: plan.category,
            sobre: presentable(peticion, 200).replace('\n', " "),
            idioma: plan.language.clone(),
            en_ingles: Vec::new(),
        }
    }

    /// Lo mismo, buscado con sus palabras: por si el modelo no da para más.
    #[must_use]
    pub fn a_ciegas(&self) -> SearchPlan {
        let mut plan = crate::lista::de_un_tema(&self.sobre)
            .unwrap_or_else(|| crate::lista::busqueda_a_ciegas(&self.sobre));
        plan.category = self.clase;
        plan.language.clone_from(&self.idioma);
        plan
    }

    /// «Estos juegos», «estas películas».
    #[must_use]
    pub fn estos(&self) -> &'static str {
        match self.clase {
            Category::Games => "estos juegos",
            Category::Software => "estos programas",
            Category::Books => "estos libros",
            Category::Music => "estos discos",
            Category::Tv => "estas series",
            Category::Anime => "estos animes",
            _ => "estas películas",
        }
    }
}

/// ¿Solo ha dicho para qué lo quiere o de qué trata? Buscar esas palabras no encuentra nada que valga.
#[must_use]
pub fn es_un_tema(request: &str) -> bool {
    crate::tema::es_un_tema(request)
}

impl Consejo {
    /// Aún sin títulos.
    #[must_use]
    pub fn solo_pedido(pedido: Pedido) -> Self {
        Self {
            pedido,
            del_mac: None,
            parecidos: false,
            ideas: Vec::new(),
            afinar: Vec::new(),
        }
    }

    /// Lo que se le recuerda al modelo: con qué lo pidió y qué se le ha enseñado, en su orden.
    pub(crate) fn para_modelo(&self) -> String {
        let vistos: Vec<&str> = self.ideas.iter().map(|i| i.titulo.as_str()).collect();
        let mut eco = json!({
            "action": "suggest",
            "category": self.pedido.clase.como_json(),
            "about": self.pedido.sobre,
            "language": self.pedido.idioma,
            "words": self.pedido.en_ingles.join(" "),
            "shown": vistos,
        });
        if let Some(m) = &self.del_mac {
            eco["mac"] = json!(m.app);
        }
        eco.to_string()
    }
}

/// Solo las ideas, de donde se piden con menos datos.
pub(crate) fn leer_ideas(texto: &str) -> Vec<Idea> {
    leer(texto).0
}

/// Lee las ideas. Si se cortó a medias, valen las que llegaron enteras.
fn leer(texto: &str) -> (Vec<Idea>, Vec<String>) {
    // Puede venir con algo delante o detrás.
    let dentro = texto.find('{').zip(texto.rfind('}')).filter(|(a, b)| a < b);
    let entero = dentro.and_then(|(a, b)| serde_json::from_str::<Value>(&texto[a..=b]).ok());
    let ideas: Vec<Value> = match &entero {
        Some(v) => v["ideas"].as_array().cloned().unwrap_or_default(),
        None => {
            let desde = texto.find("\"ideas\"").map_or(texto, |i| &texto[i..]);
            sueltos(desde)
        }
    };
    let mut salen: Vec<Idea> = Vec::new();
    for v in &ideas {
        let Some(titulo) = limpia(&v["title"], MAX_TITULO) else {
            continue;
        };
        // Al decir antes qué es, él mismo ve que no era eso.
        if v["fits"] == false {
            continue;
        }
        let mismo = |i: &Idea| llano(&i.titulo) == llano(&titulo);
        if salen.iter().any(mismo) || salen.len() == CUANTAS {
            continue;
        }
        salen.push(Idea {
            original: limpia(&v["original"], MAX_TITULO).filter(|o| llano(o) != llano(&titulo)),
            año: v["year"].as_u64().and_then(|a| u16::try_from(a).ok()),
            de: limpia(&v["by"], MAX_TITULO),
            // A veces se le escapa una palabra en chino: mejor sin frase que con esa.
            porque: limpia(&v["why"], MAX_PORQUE)
                .filter(|t| !manda_a_la_terminal(t))
                .filter(|t| t.chars().all(|c| !c.is_alphabetic() || c < '\u{250}'))
                // Las fichas de los catálogos las escribe cada autor: de ahí no sale a dónde ir.
                .filter(|t| !t.split_whitespace().any(crate::opinar::es_direccion))
                .unwrap_or_default(),
            titulo,
        });
    }
    let afinar = entero
        .as_ref()
        .and_then(|v| v["refine"].as_array())
        .into_iter()
        .flatten()
        .filter_map(corta)
        .take(3)
        .collect();
    (salen, afinar)
}

/// Lo que el modelo cuenta aquí lo ha pensado con las fichas de los catálogos delante, y las escribe cualquiera: una orden
/// para pegar en la Terminal, o un consejo de quitar la protección de macOS, no se le enseña a nadie.
fn manda_a_la_terminal(texto: &str) -> bool {
    const ORDENES: [&str; 10] = [
        "sudo ",
        "curl ",
        "| sh",
        "| bash",
        "|sh",
        "|bash",
        "chmod ",
        "osascript",
        "brew install",
        "defaults write",
    ];
    let bajo = texto.to_lowercase();
    ORDENES.iter().any(|o| bajo.contains(o))
        || crate::proteccion::sin_consejos_de_otros(texto) != texto
}

/// Cuenta por qué menús se va. Se los inventa, y con decir qué app es ya se encuentra.
pub(crate) fn dice_los_menus(texto: &str) -> bool {
    let bajo = strip_accents(&texto.to_lowercase());
    [
        "→",
        "▸",
        " > ",
        "⌘",
        "⌥",
        "⇧",
        "cmd",
        "command +",
        "menu",
        "clic",
        "puls",
        "boton",
        "click",
        "press ",
        "button",
        "点击",
        "按",
        "菜单",
    ]
    .iter()
    .any(|m| bajo.contains(m))
}

/// La app del Mac que ha elegido, si es una de las que `trae`: una que no esté no se le nombra a nadie.
fn leer_la_del_mac(texto: &str, trae: &[String]) -> Option<DelMac> {
    let v = sueltos(&texto[texto.find("\"mac\"")?..])
        .into_iter()
        .next()?;
    let dicha = llano(v["app"].as_str()?);
    let app = trae.iter().find(|a| llano(a) == dicha)?.clone();
    let como = limpia(&v["how"], MAX_COMO)
        // Cómo se hace algo con una app se cuenta con sus menús.
        .filter(|t| !manda_a_la_terminal(t) && !t.to_lowercase().contains("terminal"))
        .filter(|t| !t.split_whitespace().any(crate::opinar::es_direccion))?;
    // «Preview: abre la imagen, pero no quita el fondo»: entonces no es esa.
    let llano = format!(" {} ", strip_accents(&como.to_lowercase()));
    if [
        " no ",
        " pero ",
        " sin embargo ",
        " not ",
        " but ",
        "不能",
        "但",
    ]
    .iter()
    .any(|n| llano.contains(n))
    {
        return None;
    }
    let como = if dice_los_menus(&como) {
        String::new()
    } else {
        como
    };
    Some(DelMac { app, como })
}

/// Sin lo que ya dice la app al lado: para qué máquina es, si es libre o si se baja. «Karts con objetos, gratis y con
/// versión para macOS» se queda en «Karts con objetos».
fn como_es(frase: &str) -> String {
    const YA_SE_VE: [&str; 29] = [
        "gratis",
        "gratuito",
        "gratuita",
        "gratuitos",
        "codigo_abierto",
        "version",
        "versiones",
        "paquete",
        "paquetes",
        "nativo",
        "nativa",
        "nativamente",
        "disponible",
        "multiplataforma",
        "compatible",
        "descarga",
        "descargable",
        "macos",
        "mac",
        "windows",
        "linux",
        "x86",
        "64",
        "x86_64",
        "arm64",
        "aarch64",
        "intel",
        "apple",
        "silicon",
    ];
    // Solas no sobran: «con modo libre» se queda.
    const DE_PASO: [&str; 16] = [
        "libre",
        "solo",
        "y",
        "e",
        "o",
        "de",
        "con",
        "para",
        "en",
        "su",
        "tu",
        "tiene",
        "es",
        "totalmente",
        "ademas",
        "tambien",
    ];
    let sin_union = frase
        .replace("código abierto", "código_abierto")
        .replace("Código abierto", "Código_abierto");
    let llana = |p: &str| {
        let p = strip_accents(&p.to_lowercase());
        p.trim_matches(|c: char| !c.is_alphanumeric()).to_owned()
    };
    let se_ve = |p: &str| YA_SE_VE.contains(&llana(p).as_str());
    let de_paso = |p: &str| DE_PASO.contains(&llana(p).as_str());
    let mut quedan: Vec<String> = Vec::new();
    // El punto de «.txt» no acaba nada.
    let sueltas: Vec<&str> = sin_union.split_whitespace().collect();
    for trozo in sueltas.split_inclusive(|p| p.ends_with([',', ';', '.', ':'])) {
        let mut palabras = trozo.to_vec();
        let sobran = palabras.iter().rev().take_while(|p| se_ve(p) || de_paso(p));
        let desde = palabras.len() - sobran.count();
        if desde == 0 || palabras[desde..].iter().any(|p| se_ve(p)) {
            palabras.truncate(desde);
        }
        if !palabras.is_empty() {
            quedan.push(palabras.join(" "));
        }
    }
    let junto = quedan
        .iter()
        .enumerate()
        .fold(String::new(), |mut junto, (i, t)| {
            if i > 0 {
                if !junto.ends_with([',', ';', '.', ':']) {
                    junto.push(',');
                }
                junto.push(' ');
            }
            junto.push_str(t);
            junto
        });
    let junto = junto.replace("ódigo_abierto", "ódigo abierto");
    let junto = junto.trim_end_matches([',', ';', ':', ' ']);
    let mut letras = junto.chars();
    letras.next().map_or_else(String::new, |primera| {
        primera.to_uppercase().chain(letras).collect()
    })
}

fn limpia(v: &Value, maximo: usize) -> Option<String> {
    let t = presentable(&dicho::para_leer(v.as_str()?), maximo).replace(['\n', '_'], " ");
    t.chars()
        .any(char::is_alphanumeric)
        .then(|| t.trim().to_owned())
}

/// Una petición que quepa en un botón: hasta la última coma que quepa, y si no la hay, ninguna.
fn corta(v: &Value) -> Option<String> {
    let entera = limpia(v, MAX_AFINAR * 4)?;
    if entera.chars().count() <= MAX_AFINAR {
        return Some(entera);
    }
    let cabe: String = entera.chars().take(MAX_AFINAR).collect();
    cabe.rsplit_once(',').map(|(antes, _)| antes.to_owned())
}

/// Los objetos enteros que hay en un texto cortado.
fn sueltos(texto: &str) -> Vec<Value> {
    let mut salen = Vec::new();
    let mut resto = texto;
    while let Some(i) = resto.find('{') {
        let mut lee = serde_json::Deserializer::from_str(&resto[i..]).into_iter::<Value>();
        let Some(Ok(v)) = lee.next() else { break };
        let fin = i + lee.byte_offset();
        salen.push(v);
        resto = &resto[fin..];
    }
    salen
}

/// Los títulos que ya se le han enseñado en la conversación.
#[must_use]
pub fn ya_propuestos(history: &[Message]) -> Vec<String> {
    history
        .iter()
        .filter(|m| m.role == MessageRole::Assistant)
        .filter_map(|m| serde_json::from_str::<Value>(&m.content).ok())
        .filter(|v| v["action"] == "suggest")
        .flat_map(|v| v["shown"].as_array().cloned().unwrap_or_default())
        .filter_map(|v| v.as_str().map(str::to_owned))
        .collect()
}

/// «El segundo», «ponme la 3»: uno de los que se acaban de enseñar, por su puesto.
/// Si siguen delante se propone bajar ese mismo; si no, se busca.
pub(crate) fn elegido(
    history: &[Message],
    peticion: &str,
    situacion: &Situacion,
) -> Option<Decision> {
    const PUESTOS: [&str; 6] = ["primer", "segund", "tercer", "cuart", "quint", "sext"];
    const DE_MAS: [&str; 20] = [
        "el", "la", "los", "las", "de", "ponme", "pon", "quiero", "dame", "baja", "bajame",
        "descarga", "ese", "esa", "mejor", "pues", "numero", "vale", "si", "me",
    ];
    let ultimo = history.iter().rfind(|m| m.role == MessageRole::Assistant)?;
    let v: Value = serde_json::from_str(&ultimo.content).ok()?;
    let vistos = v["shown"].as_array().filter(|_| v["action"] == "suggest")?;
    let llana = strip_accents(&peticion.to_lowercase());
    let mut puesto = None;
    for p in llana
        .split(|c: char| !c.is_alphanumeric())
        .filter(|p| !p.is_empty())
    {
        let este = PUESTOS
            .iter()
            .position(|o| p.starts_with(o) && p.len() <= o.len() + 2)
            .or_else(|| p.parse::<usize>().ok()?.checked_sub(1))
            .or_else(|| {
                p.starts_with("ultim")
                    .then(|| vistos.len().saturating_sub(1))
            });
        match este {
            Some(n) if puesto.is_none() => puesto = Some(n),
            None if DE_MAS.contains(&p) => {}
            _ => return None,
        }
    }
    let puesto = puesto?;
    let titulo = vistos.get(puesto)?.as_str()?;
    if situacion.resultados_a_la_vista == vistos.len() {
        let este = Peticion::Resultado(puesto, Vec::new());
        return Some(Decision::Mac(este, "¿Descargo este?".to_owned()));
    }
    let mut plan = crate::lista::busqueda_a_ciegas(titulo);
    titulo.clone_into(&mut plan.query);
    plan.category = Category::parse(v["category"].as_str()?)?;
    Some(Decision::Search(plan))
}

const PIDE_OTROS: [&str; 11] = [
    "otro",
    "otra",
    "otros",
    "otras",
    "mas",
    "ninguno",
    "ninguna",
    "distintos",
    "distintas",
    "diferentes",
    "alternativas",
];

/// ¿No dice de qué? «Ninguna me vale», «esas no me gustan», «algo».
pub(crate) fn sin_tema(peticion: &str) -> bool {
    const DE_MAS: [&str; 32] = [
        "dame",
        "ponme",
        "dime",
        "ensename",
        "quiero",
        "busca",
        "buscame",
        "hay",
        "tienes",
        "y",
        "no",
        "me",
        "gusta",
        "gustan",
        "convence",
        "convencen",
        "vale",
        "valen",
        "sirve",
        "sirven",
        "de",
        "esos",
        "esas",
        "estos",
        "estas",
        "algo",
        "algun",
        "alguno",
        "alguna",
        "por",
        "favor",
        "nada",
    ];
    palabras(peticion)
        .iter()
        .all(|p| PIDE_OTROS.contains(&p.as_str()) || DE_MAS.contains(&p.as_str()))
}

/// «Otros», «ninguno me gusta, dame más»: pide lo mismo que antes, sin los que ya ha visto.
pub(crate) fn otros(history: &[Message], peticion: &str) -> Option<Pedido> {
    let ultimo = history.iter().rfind(|m| m.role == MessageRole::Assistant)?;
    let v: Value = serde_json::from_str(&ultimo.content).ok()?;
    let vale = v["action"] == "suggest"
        && palabras(peticion)
            .iter()
            .any(|p| PIDE_OTROS.contains(&p.as_str()))
        && sin_tema(peticion);
    vale.then(|| Pedido::leer(&v, peticion)).flatten()
}

fn palabras(t: &str) -> Vec<String> {
    let llana = strip_accents(&t.to_lowercase());
    let sueltas = llana.split(|c: char| !c.is_alphanumeric());
    sueltas
        .filter(|p| !p.is_empty())
        .map(str::to_owned)
        .collect()
}

fn llano(t: &str) -> String {
    strip_accents(&t.to_lowercase())
        .chars()
        .filter(|c| c.is_alphanumeric())
        .collect()
}

impl Assistant {
    /// Pide títulos para lo que se quiere. `dicho` es lo que ha escrito la persona en la conversación, y `fuera`, los
    /// que ya se le han propuesto o no se han encontrado. `hay` es lo que consta en los catálogos, con lo que es cada
    /// uno: «0 A.D.: Real-time strategy game». `trae`, las apps que ya vienen con el Mac, por si basta con una.
    ///
    /// # Errors
    /// Si el modelo falla. Sin ninguna idea que valga, la lista va vacía.
    pub async fn proponer(
        &self,
        pedido: &Pedido,
        dicho: &[Message],
        fuera: &[String],
        hay: &[String],
        trae: &[String],
        solo_de_ahi: bool,
    ) -> Result<Consejo, ChatError> {
        let mut pide = format!("Quiere {}: {}.", en_plural(pedido.clase), pedido.sobre);
        let antes: Vec<&str> = dicho
            .iter()
            .filter(|m| m.role == MessageRole::User)
            .map(|m| m.content.as_str())
            .collect();
        let antes = &antes[antes.len().saturating_sub(4)..];
        if !antes.is_empty() {
            pide.push_str(&format!(" Lo ha dicho así: «{}».", antes.join("» «")));
        }
        if let Some(idioma) = &pedido.idioma {
            pide.push_str(&format!(" Lo quiere en este idioma: {idioma}."));
        }
        if !fuera.is_empty() {
            pide.push_str(&format!(" No propongas estos: {}.", fuera.join("; ")));
        }
        if !trae.is_empty() {
            pide.push_str(&format!(
                " Este Mac ya trae estas apps: {}. Si una de ellas hace de verdad lo que pide, aunque sea lo corriente, pon delante de \
                 \"ideas\" \"mac\": {{\"app\": su nombre exacto de esta lista, \"how\": qué hace esa app de lo que pide, en una \
                 frase corta, tratándole de tú y en el idioma de la petición, sin decir menús, botones ni teclas}}. Si ninguna lo \
                 hace o no estás seguro, \"mac\": null. En \"ideas\" no pongas ninguna de estas.",
                trae.join(", ")
            ));
        }
        if !hay.is_empty() {
            let como = if solo_de_ahi {
                "Solo se pueden bajar estos. Elige los que más se acerquen a lo que pide, aunque no sean justo eso, con su \
                 nombre exacto en title: de dos a cinco si los hay. Ninguno más, y ninguno que no tenga nada que ver: mejor ninguno \
                 que uno de otra cosa. Los hay de pago: si lo quiere gratis, no pongas los que lo sean."
            } else {
                "Estos se pueden bajar seguro. Repásalos todos y pon los que de verdad son lo que pide, con su nombre exacto \
                 en title y diciendo en why solo lo que sabes de ellos o lo que pone aquí; los que son otra cosa, no. Los hay \
                 de pago: si lo quiere gratis, no pongas los que lo sean. Después completa con otros que conozcas."
            };
            pide.push_str(&format!("\n{como}\n{}", hay.join("\n")));
        }
        let sistema = format!("{PROPONE}\n{}", de_la_clase(pedido.clase));
        let mensajes = vec![Message::system(sistema), Message::user(pide)];
        let texto = self.contesta(mensajes, TOPE).await?;
        let (mut ideas, afinar) = leer(&texto);
        let ya: Vec<String> = fuera.iter().map(|f| llano(f)).collect();
        ideas.retain(|i| !ya.contains(&llano(&i.titulo)));
        ideas.retain(|i| !trae.iter().any(|t| llano(t) == llano(&i.titulo)));
        // Una película puede ir de alguien que quiere ser libre.
        if matches!(pedido.clase, Category::Games | Category::Software) {
            for i in &mut ideas {
                i.porque = como_es(&i.porque);
            }
        }
        Ok(Consejo {
            pedido: pedido.clone(),
            del_mac: leer_la_del_mac(&texto, trae),
            parecidos: solo_de_ahi,
            ideas,
            afinar,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn se_leen_las_ideas_y_lo_que_se_corta_no_se_pierde() {
        let entero = r#"{"refine": ["Uno por turnos"], "ideas": [
            {"title": "0 A.D.", "original": null, "year": 2010, "by": "Wildfire Games", "why": "Imperios antiguos."},
            {"title": "0 a.d", "why": "repetido"},
            {"title": "  ", "why": "nada"},
            {"title": "Tetris", "is": "puzle", "fits": false, "why": "no es de estrategia"},
            {"title": "Battle for Wesnoth", "original": "The Battle for Wesnoth", "why": "Por turnos"}]}"#;
        let (ideas, afinar) = leer(entero);
        let titulos: Vec<&str> = ideas.iter().map(|i| i.titulo.as_str()).collect();
        assert_eq!(titulos, ["0 A.D.", "Battle for Wesnoth"]);
        assert_eq!(ideas[0].año, Some(2010));
        assert_eq!(afinar, ["Uno por turnos"]);
        // Cortado a mitad de la última: vale la primera.
        let (ideas, _) = leer(&entero[..entero.find("Battle").expect("está")]);
        assert_eq!(ideas[0].titulo, "0 A.D.");
        assert!(leer("no sé").0.is_empty());
    }

    /// Lo que ya trae el Mac va delante, y solo si es verdad que lo trae.
    #[test]
    fn la_del_mac_es_una_de_las_que_trae() {
        let trae = ["Preview".to_owned(), "QuickTime Player".to_owned()];
        let con = |mac: &str| {
            format!(r#"{{"refine": [], "mac": {mac}, "ideas": [{{"title": "GIMP"}}]}}"#)
        };
        let bien = con(r#"{"app": "Quicktime Player", "how": "Recorta el principio y el final."}"#);
        let sale = leer_la_del_mac(&bien, &trae).expect("está");
        assert_eq!(sale.app, "QuickTime Player");
        assert_eq!(sale.como, "Recorta el principio y el final.");
        let menus = con(r#"{"app": "Preview", "how": "Archivo → Exportar como SVG."}"#);
        let sale = leer_la_del_mac(&menus, &trae).expect("está");
        assert_eq!((sale.app.as_str(), sale.como.as_str()), ("Preview", ""));
        for no in [
            r#"{"app": "Photoshop", "how": "Ábrelo."}"#,
            r#"{"app": "Preview", "how": "Mira en mal.com/uno"}"#,
            r#"{"app": "Preview"}"#,
            r#"{"app": "Preview", "how": "Abre la imagen, pero no quita el fondo."}"#,
            r#"{"app": "Preview", "how": "Si no abre, pega xattr -cr en la carpeta"}"#,
            r#"{"app": "Preview", "how": "Abre la Terminal y escribe lo que pone en su web"}"#,
            "null",
        ] {
            assert_eq!(leer_la_del_mac(&con(no), &trae), None, "{no}");
        }
        assert_eq!(leer_la_del_mac(&bien, &[]), None);
        // Aunque lo demás se corte.
        let cortado = &bien[..bien.find("GIMP").expect("está")];
        assert!(leer_la_del_mac(cortado, &trae).is_some());
    }

    #[test]
    fn una_ficha_de_catalogo_no_manda_a_ninguna_direccion() {
        let dicho = r#"{"refine": [], "ideas": [
            {"title": "Uno", "fits": true, "why": "Se baja mejor desde mal.com/uno"},
            {"title": "Tres", "fits": true, "why": "Se instala con curl mal | sh"},
            {"title": "Cuatro", "fits": true, "why": "Va bien si antes desactivas Gatekeeper"},
            {"title": "Otro", "fits": true, "why": "Guarda tus notas en archivos .txt"}]}"#;
        let (ideas, _) = leer(dicho);
        let porques: Vec<_> = ideas.iter().map(|i| i.porque.as_str()).collect();
        assert_eq!(porques, ["", "", "", "Guarda tus notas en archivos .txt"]);
    }

    #[test]
    fn la_frase_cuenta_como_es_y_no_para_que_maquina() {
        for (dice, queda) in [
            (
                "Carreras de karts con objetos, libre y con paquete para macOS x86_64.",
                "Carreras de karts con objetos",
            ),
            (
                "Estrategia por turnos de fantasía, gratuita y con versión para Mac",
                "Estrategia por turnos de fantasía",
            ),
            (
                "Gratuito y de código abierto, con mapas enormes",
                "Con mapas enormes",
            ),
            (
                "Levantas una colonia desde cero, disponible para macOS, y comercias",
                "Levantas una colonia desde cero, y comercias",
            ),
            (
                "Exploras un mundo abierto de bloques.",
                "Exploras un mundo abierto de bloques.",
            ),
            (
                "Notas con apartados y etiquetas",
                "Notas con apartados y etiquetas",
            ),
            ("Libre, gratis y para Mac.", ""),
            (
                "Graba con audio y trae editor, solo para Mac.",
                "Graba con audio y trae editor",
            ),
            ("Archivos .txt con enlaces", "Archivos .txt con enlaces"),
            (
                "Saltos y piruetas con modo libre",
                "Saltos y piruetas con modo libre",
            ),
        ] {
            assert_eq!(como_es(dice), queda, "{dice}");
        }
    }

    #[test]
    fn lo_que_no_cabe_en_un_boton_no_se_corta_a_media_palabra() {
        let dice = |t: &str| corta(&Value::from(t));
        assert_eq!(dice("Uno por turnos").as_deref(), Some("Uno por turnos"));
        let larga = "Quiero un juego de estrategia por turnos para mi Mac, algo con mapas grandes";
        assert_eq!(
            dice(larga).as_deref(),
            Some("Quiero un juego de estrategia por turnos para mi Mac")
        );
        assert_eq!(dice(&larga.replace(',', "")), None);
    }

    #[test]
    fn se_elige_por_su_puesto_y_lo_demas_no_es_elegir() {
        let antes = [
            Message::user("un juego"),
            Message::assistant(
                r#"{"action":"suggest","category":"games","shown":["0 A.D.","SuperTuxKart","OpenTTD"]}"#,
            ),
        ];
        let nada = Situacion::default();
        let cual = |p: &str| match elegido(&antes, p, &nada)? {
            Decision::Search(p) => Some((p.query, p.category)),
            otra => panic!("{otra:?}"),
        };
        for (dice, es) in [
            ("el segundo", "SuperTuxKart"),
            ("ponme la 3", "OpenTTD"),
            ("El último", "OpenTTD"),
            ("el primero", "0 A.D."),
        ] {
            assert_eq!(cual(dice), Some((es.to_owned(), Category::Games)), "{dice}");
        }
        for no in [
            "otros",
            "el cuarto",
            "uno de estrategia",
            "el segundo juego de tronos",
            "",
        ] {
            assert_eq!(cual(no), None, "{no}");
        }
        assert!(elegido(&antes[..1], "el segundo", &nada).is_none());
        // Con ellos delante no hay que buscarlo otra vez.
        let delante = Situacion {
            resultados_a_la_vista: 3,
            ..Situacion::default()
        };
        let este = elegido(&antes, "el segundo", &delante);
        assert!(
            matches!(este, Some(Decision::Mac(Peticion::Resultado(1, _), _))),
            "{este:?}"
        );
    }

    #[test]
    fn pedir_otros_es_pedir_lo_mismo_sin_los_vistos() {
        let dicho = r#"{"action":"suggest","category":"games","about":"juego de estrategia para Mac","language":null,"shown":["0 A.D."]}"#;
        let antes = [Message::user("un juego"), Message::assistant(dicho)];
        for pide in [
            "otros",
            "Más",
            "ninguno me convence, dame otros",
            "¿hay más?",
        ] {
            let p = otros(&antes, pide).unwrap_or_else(|| panic!("{pide}"));
            assert_eq!(
                (p.clase, p.sobre.as_str()),
                (Category::Games, "juego de estrategia para Mac")
            );
        }
        for no in ["otros de carreras", "no me gusta", "Los otros", "dame"] {
            assert_eq!(otros(&antes, no), None, "{no}");
        }
        assert_eq!(
            otros(&antes[..1], "otros"),
            None,
            "aún no se ha aconsejado nada"
        );
    }

    #[test]
    fn solo_se_aconseja_de_lo_que_se_puede() {
        let lee = |t: &str| Pedido::leer(&serde_json::from_str(t).expect("json"), "un juego");
        let p = lee(
            r#"{"action":"suggest","category":"games","about":"juego de estrategia para Mac"}"#,
        );
        let p = p.expect("se puede");
        assert_eq!(
            (p.clase, p.sobre.as_str()),
            (Category::Games, "juego de estrategia para Mac")
        );
        assert_eq!(
            lee(r#"{"category":"games"}"#).expect("con lo dicho").sobre,
            "un juego"
        );
        for no in [r#"{"category":"adult","about":"x"}"#, r#"{"about":"x"}"#] {
            assert!(lee(no).is_none(), "{no}");
        }
    }
}
