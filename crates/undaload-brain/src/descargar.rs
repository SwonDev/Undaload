//! «Descárgame las temporadas de…», «muéstramelas», «la primera»: lo que se pide de una obra entera y de lo que ya se ha
//! encontrado. Se entiende sin modelo: lo que se puede pulsar y lo que se descarga no dependen de que él lo haga.

use crate::assistant::{Category, SearchPlan, plan, strip_accents};
use crate::lista;
use crate::piezas_de_frase::{lo_que_encarga, no_encarga_nada, sueltas};

/// Pide que se descargue: el verbo, como orden.
const BAJA: &[&str] = &[
    "consigue",
    "consigueme",
    "consiguemela",
    "consiguemelo",
    "descarga",
    "descargame",
    "descargar",
    "descargarme",
    "descargarla",
    "descargarlas",
    "descargarlo",
    "descargarlos",
    "descargate",
    "descargas",
    "descargues",
    "descargala",
    "descargalas",
    "descargalo",
    "descargalos",
    "descargamela",
    "descargamelas",
    "descargamelo",
    "descargamelos",
    "baja",
    "bajame",
    "bajar",
    "bajarme",
    "bajarla",
    "bajarlas",
    "bajarlo",
    "bajarlos",
    "bajate",
    "bajas",
    "bajes",
    "bajala",
    "bajalas",
    "bajalo",
    "bajalos",
    "bajamela",
    "bajamelas",
    "bajamelo",
    "bajamelos",
    "consigueme",
    "download",
    "grab",
];
/// Pide que se busque.
const BUSCA: &[&str] = &[
    "busca",
    "buscame",
    "buscar",
    "buscarme",
    "buscas",
    "busques",
    "encuentra",
    "encuentrame",
    "find",
    "search",
    "get",
    "look",
];

/// Pide que se ponga en orden: para eso hay que buscarlo.
const ORDENA: &[&str] = &[
    "ordena",
    "ordename",
    "ordenar",
    "sort",
    "organiza",
    "organizame",
];

/// «Baja el volumen», «baja la velocidad»: es la otra palabra.
const OTRA_COSA: &[&str] = &[
    "volumen",
    "velocidad",
    "brillo",
    "limite",
    "limites",
    "subtitulos",
    "sonido",
    "prioridad",
    "speed",
];

fn llanas(texto: &str) -> Vec<String> {
    strip_accents(&texto.to_lowercase())
        .split(|c: char| !c.is_alphanumeric())
        .filter(|p| !p.is_empty())
        .map(str::to_owned)
        .collect()
}

/// ¿Está en una lista de palabras?
fn en(lista: &[&str], palabra: &str) -> bool {
    lista.contains(&palabra)
}

/// ¿Quiere que se descargue, y no solo verlo? «Búscame las temporadas, listas para descargar» pide poder hacerlo, y «¿cómo
/// descargo un torrent?» pregunta.
#[must_use]
pub fn pide_descargar(dicho: &str) -> bool {
    // Lo que va dentro de una pregunta no lo pide: «¿merece la pena bajarla?».
    let pregunta = dicho.contains(['?', '¿']);
    let tal_cual = dicho;
    let dicho = &lo_que_encarga(dicho);
    /// Con esto delante no es una orden: «para descargar», «la descarga», «¿puedo descargar…?».
    const DELANTE: &[&str] = &[
        "pra", "para", "poder", "listas", "listos", "lista", "listo", "como", "puedo", "pueda",
        "sin", "no", "la", "una", "mi", "esa", "esta", "cada", "ultima", "a", "de", "al", "to",
        "the", "my", "for", "this", "can", "not", "don", "t", "se", "i", "ya", "si", "whether",
        "if",
    ];
    const EN_CHINO: &[&str] = &["下载", "帮我下", "给我下"];
    const NO_EN_CHINO: &[&str] = &[
        "可以下载",
        "可下载",
        "能下载",
        "供下载",
        "方便下载",
        "准备下载",
        "以便下载",
        "为了下载",
        "怎么下载",
        "如何下载",
        "下载好",
        "下载了",
        "正在下载",
        "不要下载",
        "别下载",
        "下载的",
        "下载速度",
        "下载链接",
        "下载列表",
    ];
    if EN_CHINO.iter().any(|p| dicho.contains(p)) {
        return !NO_EN_CHINO.iter().any(|p| dicho.contains(p));
    }
    let palabras = llanas(dicho);
    // «搜索 Marea Baja»: en letras solo va el nombre. «Descarga la película 大都会», al revés.
    let de_alli = |p: &String| p.chars().any(|c| ('\u{4e00}'..='\u{9fff}').contains(&c));
    if palabras
        .iter()
        .find(|p| !en(DE_ENTRADA, p))
        .is_some_and(de_alli)
    {
        return false;
    }
    // «Busca Marea Baja»: ahí «Baja» es del título. «Busca Dune y descárgala» sí lo pide.
    let busca = palabras.iter().position(|p| !en(DE_ENTRADA, p));
    let busca = busca.filter(|n| en(BUSCA, &palabras[*n]) && palabras[*n] != "get");
    let enlaza = |p: &String| en(&["y", "e", "and", "luego", "then", "para"], p);
    palabras.iter().enumerate().any(|(i, p)| {
        // «Dime si está Marea Baja»: con mayúscula y en medio es de un título.
        if p == "baja" && i > 0 && tal_cual.contains(" Baja") && !tal_cual.contains(" baja") {
            return false;
        }
        if p == "baja" && busca.is_some_and(|n| n < i && !palabras[n..i].iter().any(enlaza)) {
            return false;
        }
        // «Get me Sintel», «tráeme el disco».
        let lo_coge = |x: &String| en(&["me", "it", "them"], x);
        let abre = palabras.iter().position(|p| !en(DE_ENTRADA, p)) == Some(i);
        if p == "get" && (abre || palabras.get(i + 1).is_some_and(lo_coge)) || p == "traeme" {
            return true;
        }
        if !en(BAJA, p) {
            return false;
        }
        let antes = i.checked_sub(1).map_or("", |n| palabras[n].as_str());
        // «¿La descargas?», «¿las bajas?»: si es un favor, se lo pide. «Mis descargas» no.
        let de_tu = en(&["descargas", "bajas"], p) && i > 0;
        if de_tu
            && (en(&["la", "lo"], antes)
                || pregunta
                    && en(&["las", "los"], antes)
                    && palabras[..i - 1].iter().all(|x| en(DE_ENTRADA, x)))
        {
            return true;
        }
        // «Bórrame las descargas», «enséñame mis descargas»: ahí son un nombre.
        if p == "descargas"
            && en(
                &[
                    "las", "los", "mis", "tus", "sus", "estas", "esas", "unas", "de", "en",
                ],
                antes,
            )
        {
            return false;
        }
        // «I want to download», «quiero que me descargues».
        let lo_quiere = palabras[..i]
            .iter()
            .any(|p| en(&["want", "need", "like"], p))
            && antes == "to";
        // «¿Me la descargas?»: con ese «me» delante, «la» no es el artículo.
        let me_la =
            i >= 2 && palabras[i - 2] == "me" && ["la", "las", "lo", "los"].contains(&antes);
        // «Ponme a descargar».
        let lo_manda = antes == "a"
            && palabras[..i].iter().any(|p| {
                en(
                    &[
                        "pon", "ponme", "ponte", "ponlo", "ponla", "ponlas", "empieza",
                    ],
                    p,
                )
            });
        let detras = palabras[i + 1..].iter().take(3);
        // «¿Se puede descargar en 720p?» pregunta; «¿puedes descargarla?» lo encarga.
        let si_se_puede = i >= 2 && palabras[i - 2] == "se" && ["puede", "pueden"].contains(&antes);
        !si_se_puede
            && (lo_quiere || lo_manda || me_la || !en(DELANTE, antes))
            && !detras.clone().any(|p| en(OTRA_COSA, p))
    })
}

/// ¿Dice que ha descargado algo, o que lo está descargando? Si no consta, no se puede leer.
#[must_use]
pub fn dice_que_descarga(texto: &str) -> bool {
    let llano = format!(" {} ", llanas(texto).join(" "));
    [
        " he descargado ",
        " he bajado ",
        " estoy descargando ",
        " estoy bajando ",
        " lo descargo ",
        " la descargo ",
        " descargado para ti ",
        " ve downloaded ",
        " have downloaded ",
        " am downloading ",
        " m downloading ",
        " is downloading ",
    ]
    .iter()
    .any(|p| llano.contains(p))
        || ["已下载", "正在下载", "开始下载", "已经下载"]
            .iter()
            .any(|p| texto.contains(p))
}

/// ¿Quiere todo lo de alguien, y no una cosa suya?
#[must_use]
pub fn pide_todo(dicho: &str) -> bool {
    const TODO: &[&str] = &[
        "discografia",
        "discography",
        "todo",
        "todos",
        "todas",
        "all",
        "every",
        "everything",
        "saga",
        "completa",
        "completo",
        "complete",
        "entera",
        "discos",
        "albums",
        "albumes",
        "libros",
        "books",
        "temporadas",
        "seasons",
    ];
    llanas(dicho).iter().any(|p| en(TODO, p))
        || ["全集", "全部", "所有", "全套", "每一季", "全季"]
            .iter()
            .any(|p| dicho.contains(p))
}

/// ¿Habla de las temporadas de una serie, y no de una?
#[must_use]
pub fn quiere_varias_temporadas(dicho: &str) -> bool {
    llanas(dicho)
        .iter()
        .any(|p| en(&["temporadas", "seasons", "entera", "completa", "serie"], p))
        || ["全季", "所有季", "每一季", "全集", "全部"]
            .iter()
            .any(|p| dicho.contains(p))
        || llanas(dicho).windows(2).any(|p| {
            en(&["every", "each", "whole", "cada"], &p[0])
                && en(&["season", "show", "temporada"], &p[1])
        })
}

/// ¿Pregunta algo que hay que contestar con palabras, además de buscar?
#[must_use]
pub fn pregunta_algo(dicho: &str) -> bool {
    const PREGUNTA: &[&str] = &[
        "cual",
        "cuales",
        "cuanto",
        "cuanta",
        "cuantos",
        "cuantas",
        "cuando",
        "quien",
        "dime",
        "explica",
        "explicame",
        "compara",
        "recomienda",
        "recomiendas",
        "recomiendame",
        "resume",
        "resumeme",
        "which",
        "what",
        "how",
        "who",
        "when",
        "tell",
        "compare",
        "recommend",
        "explain",
        "why",
        "porque",
    ];
    llanas(dicho).iter().any(|p| en(PREGUNTA, p))
        || dicho.contains("por qué")
        || [
            "哪",
            "多少",
            "几",
            "什么",
            "为什么",
            "告诉我",
            "比较",
            "推荐",
        ]
        .iter()
        .any(|p| dicho.contains(p))
}

/// Las de verdad y sin tildes, a la par: el título se devuelve como se ha escrito.
struct Dichas<'a> {
    escritas: Vec<&'a str>,
    llanas: Vec<String>,
    i: usize,
}

impl<'a> Dichas<'a> {
    fn de(texto: &'a str) -> Self {
        let escritas: Vec<&str> = texto
            .split_whitespace()
            .filter(|p| p.contains(char::is_alphanumeric))
            .collect();
        let llanas = escritas.iter().map(|p| llanas(p).concat()).collect();
        Self {
            escritas,
            llanas,
            i: 0,
        }
    }

    fn ahora(&self) -> &str {
        self.llanas.get(self.i).map_or("", String::as_str)
    }

    /// Pasa lo que haya de esa lista, y dice si había algo.
    fn salta(&mut self, lista: &[&str]) -> bool {
        let desde = self.i;
        while en(lista, self.ahora()) {
            self.i += 1;
        }
        self.i > desde
    }
}

/// Lo que puede ir detrás del título sin pedir nada más.
const COLA: &[&str] = &[
    "en",
    "espanol",
    "castellano",
    "latino",
    "ingles",
    "japones",
    "audio",
    "doble",
    "version",
    "original",
    "hd",
    "full",
    "4k",
    "uhd",
    "1080",
    "1080p",
    "720",
    "720p",
    "2160p",
    "alta",
    "buena",
    "mejor",
    "maxima",
    "la",
    "las",
    "los",
    "calidad",
    "posible",
    "todas",
    "todos",
    "ordenadas",
    "ordenados",
    "ordenada",
    "orden",
    "lista",
    "listas",
    "listos",
    "para",
    "poder",
    "descargar",
    "descargarla",
    "descargarlas",
    "descargarlos",
    "bajar",
    "bajarlas",
    "bajarlos",
    "completa",
    "completas",
    "completos",
    "entera",
    "enteras",
    "enteros",
    "por",
    "favor",
    "porfa",
    "gracias",
    "con",
    "subtitulos",
    "subtitulada",
    "subtituladas",
    "doblada",
    "dobladas",
    "vose",
    "de",
    "que",
    "esten",
    "este",
    "temporadas",
    "temporada",
    "capitulos",
    "episodios",
    "me",
    "bien",
    "y",
    "a",
    "mano",
    "anime",
    "serie",
    "in",
    "spanish",
    "english",
    "japanese",
    "with",
    "subtitles",
    "ready",
    "to",
    "download",
    "please",
    "sorted",
    "ordered",
    "order",
    "quality",
    "best",
    "good",
    "high",
    "all",
    "seasons",
    "episodes",
    "complete",
    "for",
    "me",
    "so",
    "i",
    "can",
    "them",
    "dubbed",
    "subbed",
    "thanks",
];
/// Con lo que empieza esa cola, si no va detrás de una coma.
const EMPIEZA_LA_COLA: &[&str] = &[
    "en",
    "todas",
    "todos",
    "ordenadas",
    "ordenados",
    "lista",
    "listas",
    "listos",
    "completa",
    "completas",
    "entera",
    "enteras",
    "porfa",
    "gracias",
    "con",
    "subtitulada",
    "subtituladas",
    "doblada",
    "dobladas",
    "in",
    "ready",
    "please",
    "sorted",
    "with",
    "1080p",
    "720p",
    "4k",
    "2160p",
    "vose",
    "para",
    "por",
    "for",
];

/// De qué clase es, por cómo se la llama.
fn clase_de(palabra: &str) -> Option<Category> {
    Some(match palabra {
        "serie" | "series" | "show" | "programa" => Category::Tv,
        "anime" => Category::Anime,
        "grupo" | "banda" | "cantante" | "band" | "singer" => Category::Music,
        _ => return None,
    })
}

/// «Búscame las temporadas de la serie One Punch Man en español, listas para descargar»: qué se busca, si no se pide nada
/// más y consta cómo se llama. Lo que se dice detrás del título tiene que ser todo de cómo se quiere.
#[must_use]
pub fn una_obra_entera(dicho: &str) -> Option<SearchPlan> {
    let dicho = &sueltas(dicho);
    let (titulo, clase) = ordenada_en_chino(dicho)
        .or_else(|| en_chino(dicho))
        .or_else(|| en_letras(dicho))?;
    let mut busca = plan(dicho);
    busca.query = titulo;
    busca.category = clase;
    lista::poner_la_temporada(&mut busca, dicho);
    lista::reponer_lo_dicho(&mut busca, dicho);
    Some(busca)
}

fn en_letras(dicho: &str) -> Option<(String, Category)> {
    const CORTESIA: &[&str] = &[
        "hola", "oye", "buenas", "por", "favor", "porfa", "puedes", "podrias", "me", "quiero",
        "quisiera", "necesito", "que", "please", "can", "could", "you", "i", "want", "need", "to",
        "hey", "hi", "undine", "pon", "ponme", "ponte", "a",
    ];
    const ARTICULOS: &[&str] = &[
        "todas", "todos", "las", "los", "la", "el", "all", "the", "every", "me", "for", "tres",
        "dos", "cuatro", "cinco", "primeras", "primeros",
    ];
    /// Lo que se quiere de ella.
    const DE_ELLA: &[&str] = &[
        "temporadas",
        "capitulos",
        "episodios",
        "seasons",
        "episodes",
    ];
    const DE_MUSICA: &[&str] = &["discografia", "discography"];
    const ORDINALES: &[&str] = &[
        "primera", "segunda", "tercera", "cuarta", "quinta", "sexta", "septima", "octava", "first",
        "second", "third", "fourth", "fifth", "sixth",
    ];
    const UNA: &[&str] = &["temporada", "season"];
    const ENTERAS: &[&str] = &["completas", "enteras", "completa", "entera", "completos"];
    /// Más largo es que se cuenta otra cosa.
    const LARGO: usize = 8;
    let mut d = Dichas::de(dicho);
    d.salta(CORTESIA);
    if !en(BAJA, d.ahora()) && !en(BUSCA, d.ahora()) && !en(ORDENA, d.ahora()) {
        return None;
    }
    d.i += 1;
    d.salta(ARTICULOS);
    let mut clase = None;
    let de_musica = d.salta(DE_MUSICA);
    if de_musica {
        clase = Some(Category::Music);
    } else if d.salta(DE_ELLA)
        || d.i > 0 && en(&["every", "each", "cada"], &d.llanas[d.i - 1]) && d.salta(UNA)
    {
        clase = Some(Category::Tv);
    } else if en(ORDINALES, d.ahora()) || en(UNA, d.ahora()) {
        // «La segunda temporada de», «la temporada 2 de».
        let ordinal = d.salta(ORDINALES);
        if !d.salta(UNA) {
            return None;
        }
        let cifra = !d.ahora().is_empty() && d.ahora().bytes().all(|b| b.is_ascii_digit());
        if cifra {
            d.i += 1;
        }
        if !ordinal && !cifra {
            return None;
        }
        clase = Some(Category::Tv);
    }
    d.salta(ENTERAS);
    if clase.is_some() && !d.salta(&["de", "del", "of", "from"]) {
        return None;
    }
    // En «de la serie Dark» el artículo es de «serie»; en «de La casa de papel», del título.
    let detras = d.llanas.get(d.i + 1).map_or("", String::as_str);
    if en(&["la", "el", "the"], d.ahora()) && clase_de(detras).is_some() {
        d.i += 1;
    }
    // «La serie One Punch Man», «el anime Frieren».
    if let Some(suya) = clase_de(d.ahora()) {
        clase = Some(if de_musica { Category::Music } else { suya });
        d.i += 1;
        d.salta(&["de", "completa", "entera", "llamada", "called"]);
    }
    // «Descárgame Silo entera» también es la serie; «Silo», sola, puede ser cualquier cosa.
    let dice_entera = d.llanas[d.i..].iter().any(|p| {
        en(
            &[
                "entera",
                "enteras",
                "completa",
                "completas",
                "temporadas",
                "seasons",
            ],
            p,
        )
    });
    let clase = clase.or(dice_entera.then_some(Category::Tv))?;
    let desde = d.i;
    while d.i < d.escritas.len() {
        let suya = d.escritas[d.i];
        let detras = d.i > desde;
        let cierra = d.i > desde && d.escritas[d.i - 1].ends_with([',', ';', '.', ':']);
        if cierra || detras && en(EMPIEZA_LA_COLA, d.ahora()) && cola(&d, d.i) {
            break;
        }
        // «Dark y Silo» son dos y «Rick y Morty» es una: no consta.
        if en(&["y", "e", "and"], d.ahora()) || suya.contains(['/', '@']) {
            return None;
        }
        d.i += 1;
    }
    if d.i == desde || d.i - desde > LARGO || !cola(&d, d.i) {
        return None;
    }
    let titulo = d.escritas[desde..d.i].join(" ");
    let sobra = |c: char| !c.is_alphanumeric() && c != ')' && c != '(';
    let titulo = titulo.trim_matches(sobra).to_owned();
    (titulo.chars().filter(|c| c.is_alphanumeric()).count() > 1).then_some((titulo, clase))
}

fn cola(d: &Dichas<'_>, desde: usize) -> bool {
    d.llanas[desde..].iter().all(|p| en(COLA, p))
}

/// «把 Faro Norte 的各季排好»: ponerlas en orden es verlas.
fn ordenada_en_chino(dicho: &str) -> Option<(String, Category)> {
    let resto = dicho.trim().strip_prefix('把')?;
    let (titulo, detras) = resto.split_once('的')?;
    let suya = ["各季", "所有季", "每一季", "全部季"]
        .iter()
        .any(|q| detras.starts_with(q));
    let titulo = titulo.trim().trim_matches(['《', '》']);
    (suya && detras.contains('排') && (1..=24).contains(&titulo.chars().count()))
        .then(|| (titulo.to_owned(), Category::Tv))
}

/// «下载《进击的巨人》全部季», «帮我找老友记的所有季».
fn en_chino(dicho: &str) -> Option<(String, Category)> {
    const ANTES: &[&str] = &[
        "请", "麻烦", "你", "帮我", "给我", "我想", "我要", "把", "下载", "搜索", "寻找", "找",
        "搜", "下", "一下", "一个",
    ];
    const CLASES: &[(&str, Category)] = &[
        ("电视剧", Category::Tv),
        ("美剧", Category::Tv),
        ("剧集", Category::Tv),
        ("动漫", Category::Anime),
        ("动画", Category::Anime),
        ("番剧", Category::Anime),
    ];
    const DETRAS: &[(&str, Category)] = &[
        ("所有季", Category::Tv),
        ("全部季", Category::Tv),
        ("每一季", Category::Tv),
        ("全季", Category::Tv),
        ("全集", Category::Tv),
        ("所有剧集", Category::Tv),
        ("所有专辑", Category::Music),
        ("全部专辑", Category::Music),
    ];
    const COLA: &[&str] = &[
        "中文字幕",
        "中文",
        "字幕",
        "高清",
        "1080p",
        "720p",
        "4K",
        "4k",
        "吧",
        "谢谢",
        "的",
        "，",
        "。",
        "！",
        "都",
        "要",
        "版",
        "带",
        "有",
        " ",
        ",",
        ".",
    ];
    let mut resto = dicho.trim();
    let mut manda = false;
    while let Some(p) = ANTES.iter().find(|p| resto.starts_with(**p)) {
        manda |= ["下载", "搜索", "寻找", "找", "搜", "下"].contains(p);
        resto = resto[p.len()..].trim_start();
    }
    if !manda {
        return None;
    }
    let mut clase = None;
    for (como, suya) in CLASES {
        if let Some(sin) = resto.strip_prefix(como) {
            (resto, clase) = (sin.trim_start(), Some(*suya));
        }
    }
    let (donde, como, suya) = DETRAS
        .iter()
        .filter_map(|(como, suya)| resto.find(como).map(|n| (n, como.len(), *suya)))
        .min_by_key(|(n, largo, _)| (*n, std::cmp::Reverse(*largo)))?;
    let mut fin = &resto[donde + como..];
    while let Some(p) = COLA.iter().find(|p| fin.starts_with(**p)) {
        fin = &fin[p.len()..];
    }
    let titulo = resto[..donde].trim_end().trim_end_matches('的');
    let titulo = titulo.trim_matches(['《', '》', '「', '」', '“', '”', ' ']);
    let cabe = (1..=24).contains(&titulo.chars().count())
        && !titulo.contains(['，', '。', '？', '、', ','])
        && !titulo.contains('和');
    (fin.is_empty() && cabe).then(|| (titulo.to_owned(), clase.unwrap_or(suya)))
}

/// Lo que se dice delante de lo que se pide: no cambia nada.
const DE_ENTRADA: &[&str] = &[
    "hola", "oye", "buenas", "por", "favor", "porfa", "puedes", "podrias", "me", "quiero", "que",
    "please", "can", "could", "you", "i", "want", "to", "hey", "hi", "undine", "pon", "ponme", "a",
    "no", "mejor", "ahora", "luego", "despues", "tambien", "y", "then", "now", "also", "and",
    "venga", "vale", "espera", "wait", "hold", "on", "actually", "bueno", "ok", "okay", "please",
    "necesito", "quisiera", "need", "dale", "hala", "anda", "venga", "go", "ahead", "sure", "yes",
    "si", "claro", "bien", "perfecto", "necesito", "lets", "va",
];

/// De qué clase es, por su nombre corriente.
fn de_clase(palabra: &str) -> Option<Category> {
    Some(match palabra {
        "pelicula" | "peli" | "movie" | "film" => Category::Movies,
        "libro" | "novela" | "book" | "novel" => Category::Books,
        "disco" | "album" | "cancion" | "song" => Category::Music,
        "juego" | "game" => Category::Games,
        "programa" | "app" | "aplicacion" | "program" => Category::Software,
        otra => return clase_de(otra),
    })
}

/// «Busca Marea Baja», «descárgame la película Nosferatu», «下载电影大都会»: un verbo y un nombre, y nada que interpretar. Con una
/// palabra que pueda ser otra cosa, no: «una de miedo», «algo de Estopa», «el libro de…» los entiende el modelo.
#[must_use]
pub fn por_su_nombre(dicho: &str) -> Option<SearchPlan> {
    let dicho = &sueltas(dicho);
    con_ese_nombre(dicho, nombre_en_letras(dicho, false))
}

/// Un formato pedido detrás del título.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeFormato {
    /// La frase sin él.
    pub queda: String,
    /// Como se escribe en el nombre de un archivo.
    pub formato: &'static str,
    /// De qué clase son los que lo llevan.
    pub clase: Category,
}

/// «El Quijote en EPUB», «Kind of Blue in FLAC», «堂吉诃德 epub 格式»: el formato dice cómo se quiere, y no cómo se llama.
#[must_use]
pub fn formato_dicho(dicho: &str) -> Option<DeFormato> {
    const FORMATOS: &[(&str, Category)] = &[
        ("epub", Category::Books),
        ("pdf", Category::Books),
        ("mobi", Category::Books),
        ("azw3", Category::Books),
        ("cbr", Category::Books),
        ("cbz", Category::Books),
        ("flac", Category::Music),
        ("mp3", Category::Music),
        ("m4b", Category::Books),
    ];
    let limpia = dicho.trim_end_matches(['.', '!', '?', '。', '！', '？', ' ']);
    let suelto = limpia
        .trim_end_matches("格式")
        .trim_end_matches("版")
        .trim_end()
        .to_lowercase();
    let (formato, clase) = FORMATOS.iter().find(|(f, _)| suelto.ends_with(f))?;
    // Lo que se quita son letras corrientes: mide lo mismo en minúsculas.
    let delante = limpia.get(..suelto.len() - formato.len())?;
    let de_fuera = delante.trim_end_matches(['(', '[', ' ']);
    let corta = [" en formato", " en", " in", " as", " formato", "的"]
        .iter()
        .find_map(|p| {
            let n = de_fuera.len().checked_sub(p.len())?;
            de_fuera
                .get(n..)
                .filter(|c| c.eq_ignore_ascii_case(p))
                .map(|_| &de_fuera[..n])
        });
    // «Aprende PDF» se llama así: hace falta que diga que es un formato, o que vaya aparte en chino.
    let en_chino = limpia.len() > suelto.len()
        || delante
            .chars()
            .any(|c| ('\u{4e00}'..='\u{9fff}').contains(&c));
    let queda = corta.or(en_chino.then_some(de_fuera))?.trim();
    (!queda.is_empty()).then(|| DeFormato {
        queda: queda.to_owned(),
        formato,
        clase: *clase,
    })
}

fn con_ese_nombre(
    dicho: &str,
    en_letras: Option<(String, Option<Category>)>,
) -> Option<SearchPlan> {
    let (titulo, clase) = nombre_en_chino(dicho).or(en_letras)?;
    let (titulo, clase) = match formato_dicho(&titulo) {
        Some(f) => (f.queda, clase.or(Some(f.clase))),
        None => (titulo, clase),
    };
    if lista::de_un_tema(dicho).is_some() {
        return None;
    }
    let mut busca = plan(dicho);
    busca.query = titulo;
    busca.category = clase.unwrap_or(Category::Other);
    if lista::sin_nombre(&busca, dicho) {
        return None;
    }
    lista::poner_la_temporada(&mut busca, dicho);
    lista::reponer_lo_dicho(&mut busca, dicho);
    Some(busca)
}

/// `con_de`: vale también «el libro X de Fulana Mengana», que sin quien lo entienda es mejor que nada.
fn nombre_en_letras(dicho: &str, con_de: bool) -> Option<(String, Option<Category>)> {
    /// Lo que puede no ser parte de un nombre: con ello decide el modelo.
    const DUDOSAS: &[&str] = &[
        "de",
        "del",
        "of",
        "by",
        "from",
        "con",
        "para",
        "que",
        "y",
        "e",
        "o",
        "with",
        "about",
        "sobre",
        "un",
        "una",
        "unos",
        "unas",
        "algo",
        "alguna",
        "algun",
        "algunas",
        "algunos",
        "otro",
        "otra",
        "otros",
        "otras",
        "mas",
        "menos",
        "todo",
        "todos",
        "todas",
        "eso",
        "esa",
        "ese",
        "esos",
        "esas",
        "esto",
        "esta",
        "este",
        "estas",
        "estos",
        "lo",
        "ellas",
        "me",
        "mi",
        "mis",
        "tu",
        "tus",
        "some",
        "any",
        "something",
        "another",
        "more",
        "my",
        "your",
        "that",
        "this",
        "these",
        "those",
        "it",
        "them",
        "all",
        "a",
        "an",
        "donde",
        "como",
        "cuando",
        "sin",
        "entre",
        "for",
        "to",
        "and",
        "or",
        "like",
        "best",
        "mejor",
        "mejores",
        "nuevo",
        "nueva",
        "nuevos",
        "nuevas",
        "new",
        "ultimo",
        "ultima",
        "ultimos",
        "ultimas",
        "last",
        "latest",
        "bueno",
        "buena",
        "buenos",
        "buenas",
        "good",
        "gratis",
        "free",
        "libre",
        "antigua",
        "antiguo",
        "vieja",
        "old",
        "temporada",
        "temporadas",
        "capitulo",
        "capitulos",
        "episodio",
        "season",
        "seasons",
        "episode",
        "episodes",
        "primera",
        "segunda",
        "tercera",
        "first",
        "second",
        "third",
        "one",
        "fuentes",
        "fuente",
        "web",
        "webs",
        "subtitulos",
        "actualizaciones",
        "duplicados",
        "repetidos",
        "virus",
        "archivos",
        "carpeta",
        "discografia",
        "saga",
        "trilogia",
        "coleccion",
        "peliculas",
        "pelis",
        "series",
        "libros",
        "juegos",
        "programas",
        "canciones",
        "discos",
        "musica",
        "movies",
        "books",
        "games",
        "songs",
        "music",
        "whole",
        "entera",
        "completa",
    ];
    const ARTICULOS: &[&str] = &["el", "la", "the"];
    const LARGO: usize = 6;
    let sin_final = dicho.trim().trim_end_matches(['.', '!', '?', '…']);
    // «Search for Marea Baja instead», «busca Dune anda».
    let sin_final = sin_final
        .trim_end_matches(" instead")
        .trim_end_matches(" anda")
        .trim_end_matches(" porfa");
    if sin_final.contains(['¿', '"', '«', ':', ';']) || dicho.trim_end().ends_with('?') {
        return None;
    }
    let mut d = Dichas::de(sin_final);
    d.salta(DE_ENTRADA);
    let verbo = d.ahora().to_owned();
    if !en(BAJA, &verbo) && !en(BUSCA, &verbo) || verbo == "look" {
        return None;
    }
    d.i += 1;
    if en(&["search", "get", "find"], &verbo) {
        d.salta(&["for", "me"]);
    } else {
        d.salta(&["me"]);
    }
    // El artículo es de la clase si va delante de ella; si no, puede ser del nombre: «La Niebla».
    let detras = d.llanas.get(d.i + 1).map_or("", String::as_str);
    if en(ARTICULOS, d.ahora()) && de_clase(detras).is_some() {
        d.i += 1;
    }
    let clase = de_clase(d.ahora());
    if clase.is_some() {
        d.i += 1;
    }
    let desde = d.i;
    if d.llanas[desde..].iter().take(3).any(|p| en(OTRA_COSA, p)) {
        return None;
    }
    // «Y ponla en la tele», «y avísame cuando acabe»: es otra orden.
    if lista::es_orden(d.ahora()) || otra_orden(d.ahora()) {
        return None;
    }
    // «Los otros», «La casa de papel»: con el artículo en mayúscula a mitad de la frase, lo que sigue es el título.
    let de_titulo = desde > 0
        && d.escritas.get(desde).is_some_and(|p| {
            ["El", "La", "Los", "Las", "The", "Un", "Una", "Lo"]
                .contains(&p.trim_matches(|c: char| !c.is_alphanumeric()))
        });
    while d.i < d.escritas.len() {
        let cierra = d.i > desde && d.escritas[d.i - 1].ends_with([',', ';']);
        if cierra || d.i > desde && en(EMPIEZA_LA_COLA, d.ahora()) && cola(&d, d.i) {
            break;
        }
        let enlaza =
            con_de && d.i > desde && en(&["de", "del", "by", "of", "con", "y", "and"], d.ahora());
        // «Pioneer One», «One Punch Man»: con algo más al lado es del nombre.
        let del_nombre = d.ahora() == "one" && (d.i > desde || d.llanas.len() > d.i + 1);
        if !del_nombre && en(DUDOSAS, d.ahora()) && !enlaza && !de_titulo
            || d.escritas[d.i].contains(['/', '@'])
        {
            return None;
        }
        d.i += 1;
    }
    const DE_ESA: &[&str] = &["la", "lo", "las", "los", "el", "it", "them", "me", "the"];
    if d.llanas[desde..d.i].iter().all(|p| en(DE_ESA, p)) {
        return None;
    }
    if d.i == desde || d.i - desde > LARGO || !cola(&d, d.i) {
        return None;
    }
    let mut palabras = d.escritas[desde..d.i].to_vec();
    // «De Ana Ruiz» es quien lo escribe; «de los anillos», parte del título.
    if let Some(n) = (desde..d.i).rfind(|n| en(&["de", "by"], &d.llanas[*n])) {
        let de_quien = &d.escritas[n + 1..d.i];
        let con_mayuscula = |p: &&str| p.chars().next().is_some_and(char::is_uppercase);
        if (2..=3).contains(&de_quien.len()) && de_quien.iter().all(|p| con_mayuscula(&&**p)) {
            palabras.remove(n - desde);
        }
    }
    let titulo = palabras.join(" ");
    let titulo = titulo.trim_matches(|c: char| !c.is_alphanumeric() && !"()+#".contains(c));
    (titulo.chars().filter(|c| c.is_alphanumeric()).count() > 1).then(|| (titulo.to_owned(), clase))
}

/// «Ponla», «conviértela», «avísame»: lleva detrás a quién o a qué.
fn otra_orden(palabra: &str) -> bool {
    [
        "ala", "alo", "ela", "elo", "alas", "alos", "elas", "elos", "ame", "eme", "melo", "mela",
        "nla", "nlo", "nlas", "nlos",
    ]
    .iter()
    .any(|f| palabra.len() > f.len() + 1 && palabra.ends_with(f))
        || en(
            &[
                "dime", "di", "tell", "let", "put", "play", "convert", "avisa",
            ],
            palabra,
        )
}

fn nombre_en_chino(dicho: &str) -> Option<(String, Option<Category>)> {
    const ANTES: &[&str] = &[
        "不，", "不,", "请", "麻烦", "你", "帮我", "给我", "我想", "我要", "还是", "现在", "然后",
        "再", "，", ",",
    ];
    const VERBOS: &[&str] = &[
        "下载",
        "搜索",
        "寻找",
        "查找",
        "找一下",
        "搜一下",
        "找",
        "搜",
    ];
    const CLASES: &[(&str, Category)] = &[
        ("电影", Category::Movies),
        ("电视剧", Category::Tv),
        ("动漫", Category::Anime),
        ("专辑", Category::Music),
        ("歌曲", Category::Music),
        ("游戏", Category::Games),
        ("软件", Category::Software),
        ("小说", Category::Books),
    ];
    const DUDOSAS: &[&str] = &[
        "的", "，", "、", "和", "哪", "什么", "一部", "一个", "一些", "几", "吗", "最", "新",
        "好看", "好听", "推荐", "它", "这", "那", "第", "全部", "所有", "关于", "类似", "免费",
        "视频", "音乐", "字幕", "来源", "网站", "更多", "别的", "其他", "?", "？",
    ];
    if !dicho
        .chars()
        .any(|c| ('\u{4e00}'..='\u{9fff}').contains(&c))
    {
        return None;
    }
    let mut resto = dicho.trim().trim_end_matches(['。', '！', '.', '!']);
    while let Some(p) = ANTES.iter().find(|p| resto.starts_with(**p)) {
        resto = resto[p.len()..].trim_start();
    }
    let verbo = VERBOS.iter().find(|v| resto.starts_with(**v))?;
    resto = resto[verbo.len()..].trim_start().trim_start_matches("一下");
    let mut clase = None;
    for (como, suya) in CLASES {
        if let Some(sin) = resto.strip_prefix(como) {
            (resto, clase) = (sin, Some(*suya));
        }
    }
    // «Ana Ruiz 写的书 Marea Baja», «El Muelle 这本书», «西班牙语的 El Muelle», «Faro Norte 第三季».
    const DE_LETRAS: &[(&str, Category)] = &[
        ("这本书", Category::Books),
        ("这部电影", Category::Movies),
        ("这部剧", Category::Tv),
        ("这张专辑", Category::Music),
        ("这个游戏", Category::Games),
    ];
    let mut de_quien = "";
    if let Some((quien, obra)) = resto.split_once("写的书") {
        (de_quien, resto, clase) = (quien.trim(), obra.trim(), Some(Category::Books));
    }
    for (como, suya) in DE_LETRAS {
        if let Some(sin) = resto.trim_end().strip_suffix(como) {
            (resto, clase) = (sin, Some(*suya));
        }
    }
    if let Some((lengua, obra)) = resto.split_once("语的") {
        // En qué idioma lo leen las señas de la frase.
        if (1..=4).contains(&lengua.chars().count()) {
            resto = obra.trim_start();
        }
    }
    if let Some((obra, temporada)) = resto.split_once('第')
        && let Some(numero) = temporada.trim_end().strip_suffix('季')
        && numero.chars().count() <= 3
    {
        (resto, clase) = (obra, clase.or(Some(Category::Tv)));
    }
    let titulo = resto.trim_end_matches('吧').trim();
    let titulo = titulo.trim_matches(['《', '》', '“', '”', ' ']);
    let cabe = (2..=40).contains(&titulo.chars().count());
    // «诺斯费拉图1922»: el año va pegado.
    let corte = titulo.trim_end_matches(|c: char| c.is_ascii_digit()).len();
    let con_año = titulo.len() - corte == 4 && corte > 0 && !titulo[..corte].ends_with(' ');
    let suelto = if con_año {
        format!("{} {}", &titulo[..corte], &titulo[corte..])
    } else {
        titulo.to_owned()
    };
    let titulo = suelto.as_str();
    let titulo_y_autor = || format!("{titulo} {de_quien}").trim_end().to_owned();
    (cabe && !DUDOSAS.iter().any(|x| titulo.contains(x))).then(|| (titulo_y_autor(), clase))
}

/// Varias cosas pedidas de una vez.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Juntas {
    /// Cada una, con lo que se ha dicho de ella.
    pub cosas: Vec<(SearchPlan, String)>,
    /// Se ha entendido todo. Si no, falta algo que tiene que entender el modelo.
    pub todas: bool,
    /// Puede que no sean varias: «Rick y Morty» es una. Lo que se buscaría entonces.
    pub quiza_una: Option<SearchPlan>,
}

/// «Quiero ver Marea Negra, ponla a bajar» es «descarga Marea Negra», y «bájame Marea Negra, que la quiero ver», también. Si no lleva la
/// orden detrás, se queda como está.
fn con_lo_que_desea(dicho: &str) -> String {
    /// Se quitan de delante, de una en una.
    const ANTES: &[&str] = &[
        "oye",
        "hola",
        "vale",
        "venga",
        "bueno",
        "hey",
        "hi",
        "ok",
        "okay",
        "please",
        "por favor",
        "undine",
    ];
    const DESEA: &[&str] = &[
        "quiero",
        "quisiera",
        "queria",
        "querria",
        "necesito",
        "me apetece",
        "me apeteceria",
        "me gustaria",
        "me muero por",
        "tengo ganas de",
        "tengo que",
        "i want to",
        "i wanna",
        "i would like to",
        "i d like to",
        "i need to",
        "i feel like",
        "id like to",
    ];
    const HACER: &[&str] = &[
        "ver",
        "volver a ver",
        "oir",
        "escuchar",
        "leer",
        "jugar a",
        "jugar al",
        "watch",
        "watching",
        "see",
        "listen to",
        "read",
        "reading",
        "play",
        "playing",
    ];
    const EN_CHINO: &[&str] = &[
        "我想看",
        "我想听",
        "我想读",
        "我想玩",
        "我要看",
        "我要听",
        "我要读",
        "我要玩",
        "想看",
        "想听",
        "想读",
        "想玩",
    ];
    const PORQUE: &[&str] = &[
        " que la quiero ver",
        " que lo quiero ver",
        " que quiero verla",
        " que quiero verlo",
        " que me apetece",
        " que la quiero",
        " que lo quiero",
        " so i can watch it",
        " i want to watch it",
        " because i want to watch it",
        "我想看",
        "我要看",
    ];
    /// Lo que puede ir en la orden de detrás, además del verbo.
    const DE_LA_ORDEN: &[&str] = &[
        "the",
        "begin",
        "it",
        "go",
        "ahead",
        "right",
        "away",
        "empieza",
        "descarga",
        "get",
        "grab",
        "a",
        "to",
        "me",
        "la",
        "lo",
        "las",
        "los",
        "it",
        "them",
        "pon",
        "ponla",
        "ponlo",
        "ponmela",
        "ponmelo",
        "put",
        "ve",
        "vete",
        "bajandola",
        "bajandolo",
        "descargandola",
        "descargandolo",
        "downloading",
        "for",
        "start",
        "empieza",
    ];
    let llano = |t: &str| strip_accents(&t.to_lowercase());
    // Sin tilde ni mayúscula mide lo mismo en letras: con eso se corta el original.
    let sin_lo_de_detras = |t: &str, cola: &str| {
        let suyo = llano(t.trim_end_matches(['.', '!', '。', '！', ' ']));
        let queda = suyo.strip_suffix(cola)?.chars().count();
        Some(
            t.chars()
                .take(queda)
                .collect::<String>()
                .trim_end_matches([',', '，', ' '])
                .to_owned(),
        )
    };
    if pide_descargar(dicho)
        && let Some(corta) = PORQUE
            .iter()
            .find_map(|c| sin_lo_de_detras(dicho, c))
            .filter(|t| pide_descargar(t))
    {
        return corta;
    }
    let Some((delante, orden)) = [", ", "，", ". ", "。", "; ", " y ", " and ", ","]
        .iter()
        .find_map(|c| dicho.rsplit_once(*c))
    else {
        return dicho.to_owned();
    };
    let suyas = llanas(orden);
    let de_bajar = |p: &String| {
        en(BAJA, p)
            || [
                "bajandola",
                "bajandolo",
                "descargandola",
                "descargandolo",
                "downloading",
            ]
            .contains(&p.as_str())
    };
    let en_chino = ["下载", "下吧", "下下来"].iter().any(|v| orden.contains(v))
        && !orden.contains(|c: char| c.is_ascii_alphanumeric());
    let manda = (suyas.iter().any(de_bajar) || pide_descargar(orden))
        && suyas
            .iter()
            .all(|p| de_bajar(p) || en(DE_ENTRADA, p) || en(DE_LA_ORDEN, p));
    if !manda && !en_chino {
        return dicho.to_owned();
    }
    if let Some(titulo) = EN_CHINO
        .iter()
        .find_map(|d| delante.trim_start().strip_prefix(d))
    {
        return format!("下载 {}", titulo.trim());
    }
    let mut resto = delante.trim_start_matches(['¡', '¿', ' ']);
    let quita = |t: &str, lista: &[&str]| -> Option<usize> {
        let suyo = llano(t).replace(['\'', '’'], " ");
        let cabe = |p: &&&str| {
            suyo.strip_prefix(**p)
                .is_some_and(|d| d.starts_with([' ', ',']))
        };
        let largo = lista.iter().filter(cabe).map(|p| p.chars().count()).max()?;
        t.char_indices().nth(largo).map(|(i, _)| i)
    };
    while let Some(i) = quita(resto, ANTES) {
        resto = resto[i..].trim_start_matches([',', ' ']);
    }
    let titulo = quita(resto, DESEA)
        .map(|i| resto[i..].trim_start())
        .and_then(|r| Some(r[quita(r, HACER)?..].trim_start()));
    match titulo {
        Some(t) if !t.is_empty() => format!("descarga {t}"),
        _ => dicho.to_owned(),
    }
}

/// «Y descárgame también Marea Alta»: «también» es de lo que ya había pedido. Sin la «y» delante puede ser su nombre.
fn sin_tambien(dicho: &str) -> String {
    let palabras: Vec<&str> = dicho.split_whitespace().collect();
    match &palabras[..] {
        [
            y @ ("y" | "Y" | "and" | "And"),
            verbo,
            "también" | "tambien" | "also",
            resto @ ..,
        ] if !resto.is_empty() => {
            format!("{y} {verbo} {}", resto.join(" "))
        }
        _ => dicho.to_owned(),
    }
}

/// Las cosas que se piden de una vez, cada una con su búsqueda. «La segunda» y «la tercera» son de la primera, y no otra cosa.
#[must_use]
pub fn cada_una(dicho: &str) -> Juntas {
    let mut suyas = las_que_pide(&sin_tambien(dicho));
    suyas.cosas.retain(|(p, _)| !es_una_condicion(&p.query));
    suyas
}

/// «Bájalo en FLAC», «en español», «la de 1080p»: dice cómo lo quiere, y no cómo se llama.
fn es_una_condicion(nombre: &str) -> bool {
    const COMO: &[&str] = &[
        "flac",
        "mp3",
        "wav",
        "ogg",
        "m4a",
        "m4b",
        "aac",
        "alac",
        "epub",
        "pdf",
        "mobi",
        "azw3",
        "cbr",
        "cbz",
        "mkv",
        "avi",
        "mp4",
        "hd",
        "4k",
        "2160p",
        "1080p",
        "1080",
        "720p",
        "720",
        "480p",
        "hdr",
        "espanol",
        "castellano",
        "latino",
        "ingles",
        "spanish",
        "english",
        "vose",
        "vo",
        "subtitulada",
        "subtitulado",
        "subtitulos",
        "subtitles",
        "doblada",
        "doblado",
    ];
    const UNEN: &[&str] = &[
        "en", "in", "con", "with", "la", "lo", "el", "de", "y", "and",
    ];
    let palabras = llanas(nombre);
    palabras.iter().any(|p| en(COMO, p)) && palabras.iter().all(|p| en(COMO, p) || en(UNEN, p))
}

fn las_que_pide(dicho: &str) -> Juntas {
    let juntas = por_trozos(dicho);
    if no_encarga_nada(dicho) {
        return juntas;
    }
    // «The Four Seasons», todo en mayúsculas, se llama así: no son las temporadas de «Four».
    let recorta = |t: &crate::tal_como::TalComo| {
        let de_nombre = |p: &str| p.chars().next().is_some_and(char::is_uppercase);
        let [(p, _)] = &juntas.cosas[..] else {
            return false;
        };
        let falta = p.query.len() < t.titulo.len() && t.titulo.contains(&p.query);
        // «0 A.D.»: el punto es suyo.
        let punto = t.titulo.trim_end_matches('.') == p.query;
        falta && (punto || t.titulo.split_whitespace().all(de_nombre))
    };
    let suyo = crate::tal_como::leer(dicho);
    if juntas.todas && !juntas.cosas.is_empty() && !suyo.as_ref().is_some_and(recorta) {
        return juntas;
    }
    // «Quiero Asalto y robo de un tren», «I want The Time Machine»: escrito como un nombre, es ese entero.
    match suyo {
        Some(t)
            if !t.pregunta
                && crate::tal_como::parece_un_nombre(&t.titulo)
                && !lleva_otra_orden(&t.titulo) =>
        {
            una_sola(dicho, t)
        }
        _ => juntas,
    }
}

/// «Dune y ponla en la tele»: detrás hay algo más que hacer.
fn lleva_otra_orden(titulo: &str) -> bool {
    let p = llanas(titulo);
    p.iter()
        .skip(1)
        .any(|x| lista::es_orden(x) || otra_orden(x) || en(BAJA, x))
        || lista::de_un_tema(titulo).is_some()
}

fn una_sola(dicho: &str, t: crate::tal_como::TalComo) -> Juntas {
    let (titulo, clase) = match formato_dicho(&t.titulo) {
        Some(f) => (f.queda, t.clase.or(Some(f.clase))),
        None => (t.titulo, t.clase),
    };
    let mut busca = plan(dicho);
    busca.query = titulo;
    busca.category = clase.unwrap_or(Category::Other);
    let como = if t.descarga { "descarga" } else { "busca" };
    let como = format!("{como} {}", busca.query);
    Juntas {
        cosas: vec![(busca, como)],
        todas: true,
        quiza_una: None,
    }
}

fn por_trozos(dicho: &str) -> Juntas {
    // De una pregunta no sale nada que hacer.
    if no_encarga_nada(dicho) {
        return Juntas::default();
    }
    let dicho = &con_lo_que_desea(&sueltas(dicho));
    const CORTE: char = '\u{1}';
    let mut juntas = dicho
        .replace("再然后", "\u{1}")
        .replace("然后", "\u{1}")
        .replace([',', ';', '，', '；', '、', '和'], "\u{1}");
    for y in [
        " y luego ",
        " y después ",
        " y despues ",
        " luego ",
        " and then ",
        " then ",
        " y ",
        " and ",
    ] {
        juntas = juntas.replace(y, "\u{1}");
    }
    let de_nombre = |t: &str| {
        t.chars().next().is_some_and(|c| {
            c.is_uppercase() || c.is_ascii_digit() || ('\u{4e00}'..='\u{9fff}').contains(&c)
        })
    };
    let entera = |x: &str| una_obra_entera(x).or_else(|| por_su_nombre(x));
    // «Every season of Dark», sin verbo delante, también dice qué es.
    let dice_que_es = |t: &str| de_nombre(t) || una_obra_entera(&format!("descarga {t}")).is_some();
    let mut sale = Juntas {
        todas: true,
        ..Juntas::default()
    };
    let (mut verbo, mut prestado) = ("", false);
    // «El Muelle en español, descárgala»: el título va delante, y la orden detrás.
    let trozos: Vec<&str> = juntas
        .split(CORTE)
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .collect();
    let mut trozos = trozos;
    let manda = |t: &str| {
        let suyas = llanas(t);
        !suyas.is_empty()
            && suyas.iter().any(|p| en(BAJA, p) || en(BUSCA, p))
            && suyas.iter().all(|p| {
                en(BAJA, p)
                    || en(BUSCA, p)
                    || en(DE_ENTRADA, p)
                    || ["me", "la", "lo", "las", "los", "it", "them", "for"].contains(&p.as_str())
            })
    };
    // «Necesito Nosferatu, bájamela».
    if let [primero, .., _] = &mut trozos[..] {
        let palabras = primero.split_whitespace();
        let entra = palabras
            .take_while(|p| en(DE_ENTRADA, &llanas(p).concat()))
            .map(|p| p.len() + 1)
            .sum::<usize>();
        if entra > 0 && entra < primero.len() && dice_que_es(&primero[entra..]) {
            *primero = &primero[entra..];
        }
    }
    if let [titulo, .., orden] = trozos[..]
        && dice_que_es(titulo)
        && entera(titulo).is_none()
        && manda(orden)
    {
        verbo = if pide_descargar(orden) {
            "descarga"
        } else {
            "busca"
        };
        trozos.pop();
    }
    for t in trozos {
        // «Y la de Metropolis también», «and Metropolis too», «Metropolis 也要»: es otra, y lo dice.
        let (t, tambien) = otra_mas(t);
        // «Esa no, baja la de 720p».
        let esa_no = llanas(t).iter().all(|p| {
            ["esa", "ese", "no", "esas", "esos", "that", "one", "not"].contains(&p.as_str())
        });
        if esa_no {
            continue;
        }
        let de_ella = de_lo_hallado(t, &[]).is_some_and(|q| q != DeLoHallado::Ensenar)
            || t.contains('第') && t.contains('季')
            || en(&["luego", "then", "after"], &llanas(t).join(" "));
        // «No, mejor busca…», «oye, y descárgame…».
        let de_entrada = !llanas(t).is_empty() && llanas(t).iter().all(|p| en(DE_ENTRADA, p))
            || [
                "不",
                "好",
                "那",
                "嗯",
                "请",
                "对了",
                "等等",
                "等一下",
                "等下",
            ]
            .contains(&t);
        // «Busca Frieren y descárgala en castellano»: la orden es para ella, con lo que diga detrás.
        if de_ella
            && pide_descargar(t)
            && let Some((plan, como)) = sale.cosas.last_mut()
        {
            let suelta = sueltas(t);
            let cola = suelta.split_whitespace().filter(|p| {
                let p = llanas(p).concat();
                !en(BAJA, &p)
                    && !en(DE_ENTRADA, &p)
                    && !["me", "la", "lo", "las", "los", "it", "them"].contains(&p.as_str())
            });
            let nuevo = format!(
                "descarga {} {}",
                plan.query,
                cola.collect::<Vec<_>>().join(" ")
            );
            let nuevo = nuevo.trim_end().to_owned();
            if let Some(p) = entera(&nuevo) {
                plan.language = p.language.or(plan.language.take());
                plan.quality = p.quality.or(plan.quality.take());
            }
            *como = nuevo;
            continue;
        }
        if de_ella && !sale.cosas.is_empty() || de_entrada {
            continue;
        }
        let suya = match entera(t) {
            Some(p) => Some((p, t.to_owned())),
            // «Descárgame Dune y Metropolis»: el verbo vale para las dos.
            None if !verbo.is_empty() && dice_que_es(t) => {
                let con_verbo = format!("{verbo} {t}");
                // El verbo es de la primera que lo lleva, y ahí no hay duda de cuántas son.
                prestado |= !sale.cosas.is_empty() && !tambien;
                entera(&con_verbo).map(|p| (p, con_verbo))
            }
            None => None,
        };
        match suya {
            Some((p, como)) => {
                if verbo.is_empty() {
                    verbo = if pide_descargar(t) {
                        "descarga"
                    } else {
                        "busca"
                    };
                }
                sale.cosas.push((p, como));
            }
            None => sale.todas = false,
        }
    }
    if prestado
        && let Some((primera, _)) = sale.cosas.first()
        && let Some(desde) = dicho.find(&primera.query)
    {
        let entero = dicho[desde..].trim_end_matches(['.', '!', '。', '！', ' ']);
        sale.quiza_una = Some(SearchPlan {
            query: entero.to_owned(),
            ..primera.clone()
        });
    }
    sale
}

/// «La de Metropolis también» es Metropolis. Dice además si lo dice así, que entonces no puede ser parte del título de antes.
fn otra_mas(trozo: &str) -> (&str, bool) {
    const DELANTE: &[&str] = &[
        "y la de ",
        "y el de ",
        "y lo de ",
        "y ",
        "la de ",
        "el de ",
        "lo de ",
        "tambien ",
        "también ",
        "and ",
        "also ",
        "还有",
        "也要",
        "也下载",
    ];
    const DETRAS: &[&str] = &[
        " también",
        " tambien",
        " too",
        " as well",
        "也要",
        "也下载",
        "也下",
        "也",
    ];
    let con_mayuscula = |t: &str| {
        t.chars()
            .next()
            .is_some_and(|c| c.is_uppercase() || ('\u{4e00}'..='\u{9fff}').contains(&c))
    };
    let (mut t, mut tambien) = (trozo.trim(), false);
    while let Some(p) = DETRAS.iter().find_map(|p| t.strip_suffix(p)) {
        (t, tambien) = (p.trim_end(), true);
    }
    while let Some(p) = DELANTE
        .iter()
        .find_map(|p| t.strip_prefix(p))
        .filter(|p| con_mayuscula(p))
    {
        (t, tambien) = (p, true);
    }
    if con_mayuscula(t) {
        (t, tambien)
    } else {
        (trozo, false)
    }
}

/// Lo que se puede buscar de una frase sin que la entienda nadie: sus nombres y, si no se separan, la frase sin el verbo. Es para
/// cuando el modelo no contesta. Vacío si no pide encontrar nada.
#[must_use]
pub fn lo_que_nombra(dicho: &str) -> Juntas {
    let dicho = &sueltas(&sin_tambien(dicho));
    /// «Busca duplicados»: es de la app, y no un título.
    const DE_AQUI: &[&str] = &[
        "duplicados",
        "repetidos",
        "duplicates",
        "actualizaciones",
        "updates",
        "virus",
        "malware",
        "fuentes",
        "fuente",
        "sources",
        "source",
        "ajustes",
        "settings",
        "papelera",
        "trash",
        "descargas",
        "downloads",
        "biblioteca",
        "library",
        "disco",
        "modo",
        "mode",
        "tema",
        "theme",
        "volumen",
        "volume",
        "idioma",
        "language",
        "mac",
    ];
    let suyas = cada_una(dicho);
    if !suyas.cosas.is_empty() {
        return suyas;
    }
    // Nadie lo va a entender mejor: con lo que queda al quitar cómo lo pide. «¿Tienes Blender?» también, que si está lo enseña.
    if let Some(t) = crate::tal_como::leer(dicho)
        && !llanas(dicho).iter().any(|p| en(DE_AQUI, p))
        && !lleva_otra_orden(&t.titulo)
        && !es_una_condicion(&t.titulo)
        && (crate::tal_como::parece_un_nombre(&t.titulo)
            || !t.pregunta && con_ese_nombre(dicho, nombre_en_letras(dicho, true)).is_some())
    {
        return una_sola(dicho, t);
    }
    let palabras = llanas(dicho);
    let con_su_nombre = con_ese_nombre(dicho, nombre_en_letras(dicho, true));
    if con_su_nombre.is_none() && !lista::quiere_algo(dicho)
        || palabras.iter().any(|p| en(DE_AQUI, p))
        || pregunta_algo(dicho)
    {
        return Juntas::default();
    }
    let plan = con_su_nombre.or_else(|| crate::assistant::tal_cual(dicho));
    let Some(plan) = plan.filter(|p| !es_una_condicion(&p.query)) else {
        return Juntas::default();
    };
    Juntas {
        cosas: vec![(plan, dicho.to_owned())],
        todas: !palabras
            .iter()
            .any(|p| en(&["y", "and", "luego", "then"], p))
            && !dicho.contains("然后"),
        quiza_una: None,
    }
}

/// «Esa no es», «te has equivocado», «that's the wrong one»: lo que se acaba de hacer no es lo que quería. Es el permiso para quitarlo.
#[must_use]
pub fn rechaza_lo_hecho(dicho: &str) -> bool {
    if dicho.contains(['?', '¿', '？']) {
        return false;
    }
    let palabras = llanas(dicho);
    let niega = palabras.windows(2).any(|p| {
        en(&["no", "not", "isn", "wasn"], &p[0])
            && en(
                &["es", "era", "son", "eran", "it", "that", "what", "the", "t"],
                &p[1],
            )
    });
    let señala = palabras
        .windows(2)
        .any(|p| en(&["esa", "ese", "eso", "esta", "este"], &p[0]) && p[1] == "no");
    let error = palabras.iter().any(|p| {
        ["equivoc", "confund", "wrong", "mistake"]
            .iter()
            .any(|r| p.starts_with(r))
    });
    niega
        || señala
        || error
        || ["不是", "错了", "搞错", "弄错"]
            .iter()
            .any(|p| dicho.contains(p))
}

/// «No la descargues, solo dime si está»: dice que no se descargue.
#[must_use]
pub fn dice_que_no_se_descargue(dicho: &str) -> bool {
    let palabras = llanas(dicho);
    let no = |p: &String| en(&["no", "sin", "not", "don", "dont", "without"], p);
    let en_chino = ["不要下载", "别下载", "先不下载"]
        .iter()
        .any(|p| dicho.contains(p));
    en_chino
        || palabras
            .iter()
            .enumerate()
            .any(|(i, p)| en(BAJA, p) && palabras[i.saturating_sub(3)..i].iter().any(no))
}

/// ¿Acaba mandando descargarlo, después de decir cuál? «La última, bájala», «el de Motomami descárgamelo». «No la descargues» no.
#[must_use]
pub fn manda_descargar(dicho: &str) -> bool {
    const NIEGAN: &[&str] = &[
        "no", "sin", "not", "don", "dont", "never", "nunca", "tampoco", "ni",
    ];
    let palabras = llanas(dicho);
    let manda = |p: &String| {
        en(BAJA, p)
            && ["la", "las", "lo", "los"].iter().any(|f| p.ends_with(f))
            && !p.contains("rl")
    };
    let niega = |i: usize| i.checked_sub(1).is_some_and(|n| en(NIEGAN, &palabras[n]));
    !dicho.contains(['?', '¿'])
        && palabras
            .iter()
            .enumerate()
            .any(|(i, p)| manda(p) && !niega(i))
}

/// ¿Pide encontrar o descargar algo que nombra? Contestarle de palabra no le sirve: hay que buscarlo.
#[must_use]
pub fn pide_algo_con_nombre(dicho: &str) -> bool {
    let busca = llanas(dicho)
        .iter()
        .find(|p| !en(DE_ENTRADA, p))
        .is_some_and(|p| en(BUSCA, p))
        || ["搜索", "寻找", "查找", "找"]
            .iter()
            .any(|p| dicho.contains(p));
    (busca || pide_descargar(dicho)) && !lo_que_nombra(dicho).cosas.is_empty()
}

/// ¿Se hace en la página que tiene delante? «Busca faros en esta página», y lo que se rellena con lo suyo: «con mi nombre», «con mi
/// correo». Eso no se les pregunta a las fuentes.
#[must_use]
pub fn es_de_la_pagina(dicho: &str) -> bool {
    const AHI: &[&str] = &[
        "en esta pagina",
        "en esa pagina",
        "en la pagina",
        "en esta web",
        "en esa web",
        "de esta pagina",
        "con mi nombre",
        "con mi correo",
        "con mis datos",
        "con mi usuario",
        "on this page",
        "on that page",
        "on the page",
        "on this site",
        "on this website",
        "with my name",
        "with my email",
        "with my details",
    ];
    const EN_CHINO: &[&str] = &[
        "这个页面",
        "这个网页",
        "这页",
        "本页",
        "网页上",
        "页面上",
        "这个网站",
        "用我的名字",
        "用我的邮箱",
        "我的信息",
    ];
    let llano = format!(" {} ", llanas(dicho).join(" "));
    AHI.iter().any(|p| llano.contains(&format!(" {p} ")))
        || EN_CHINO.iter().any(|p| dicho.contains(p))
}

/// ¿Pide encontrar algo, aunque no diga su nombre? «Quiero algo de miedo», «búscame otra». Sin un verbo así, lo que dice es de lo que
/// ya se habla.
#[must_use]
pub fn pide_buscar(dicho: &str) -> bool {
    const QUIERE: &[&str] = &[
        "quiero",
        "quisiera",
        "necesito",
        "apetece",
        "ver",
        "leer",
        "jugar",
        "escuchar",
        "oir",
        "recomienda",
        "recomiendame",
        "recomiendas",
        "sugiere",
        "propon",
        "otra",
        "otro",
        "want",
        "need",
        "watch",
        "read",
        "play",
        "listen",
        "recommend",
        "suggest",
        "another",
        "other",
        "hay",
        "tienes",
        "existe",
    ];
    let encarga = lo_que_encarga(dicho);
    let palabras = llanas(&encarga);
    palabras
        .iter()
        .any(|p| en(BUSCA, p) || en(BAJA, p) || en(ORDENA, p) || en(QUIERE, p))
        || [
            "搜",
            "找",
            "下载",
            "想看",
            "想听",
            "想要",
            "推荐",
            "有没有",
            "别的",
            "其他",
        ]
        .iter()
        .any(|p| dicho.contains(p))
}

/// Los nombres de lo que se pide, si se han podido separar: con ellos se comprueba que lo que se va a descargar es eso.
#[must_use]
pub fn como_se_llaman(dicho: &str) -> Vec<String> {
    // Entre comillas está el nombre, y nada más: «descarga la película «Marea Baja»».
    let citados = crate::salida::citas(dicho);
    if !citados.is_empty() {
        return citados;
    }
    let suyas = cada_una(dicho).cosas.into_iter().map(|(p, _)| p.query);
    let suyas: Vec<String> = suyas.collect();
    if suyas.is_empty() {
        let suya = con_ese_nombre(dicho, nombre_en_letras(dicho, true));
        let suya = suya.into_iter().map(|p| p.query);
        return suya.filter(|n| !es_una_condicion(n)).collect();
    }
    suyas
}

/// Las palabras que dicen algo de lo que se pide: «descárgame algo de Estopa» deja «estopa». Vacío si es de un tema, como «una de
/// miedo», que no nombra nada.
#[must_use]
pub fn palabras_de_lo_pedido(dicho: &str) -> Vec<String> {
    const VACIAS: &[&str] = &[
        "bien",
        "buena",
        "bueno",
        "good",
        "best",
        "mejor",
        "mejores",
        "ver",
        "leer",
        "jugar",
        "escuchar",
        "oir",
        "watch",
        "read",
        "listen",
        "play",
        "espanol",
        "castellano",
        "ingles",
        "latino",
        "spanish",
        "english",
        "calidad",
        "quality",
        "tele",
        "movil",
        "mac",
        "gratis",
        "free",
        "esta",
        "este",
        "algo",
        "luego",
        "cuando",
        "acabe",
        "nueva",
        "nuevo",
        "ultima",
        "ultimo",
        "temporada",
        "temporadas",
        "capitulo",
        "capitulos",
        "season",
        "seasons",
        "episode",
        "episodes",
        "1080p",
        "720p",
        "2160p",
    ];
    if lista::de_un_tema(dicho).is_some() {
        return Vec::new();
    }
    let mut suyas = llanas(dicho);
    suyas.retain(|p| {
        p.chars().count() > 2
            && ![BAJA, BUSCA, ORDENA, DE_ENTRADA, VACIAS]
                .iter()
                .any(|l| en(l, p))
            && de_clase(p).is_none()
            && !lista::es_orden(p)
            && !otra_orden(p)
    });
    suyas
}

/// ¿Nombra varias cosas y lo que se iba a buscar es solo una? «Descárgame Nosferatu, Charade y el libro Trafalgar» son tres.
#[must_use]
pub fn son_varias(dicho: &str, busca: &str) -> bool {
    if !pide_descargar(dicho) && !llanas(dicho).first().is_some_and(|p| en(BUSCA, p)) {
        return false;
    }
    let comas = dicho.replace(['、', '，', '；', ';', '和'], ",");
    let comas = comas
        .replace(" y ", ",")
        .replace(" e ", ",")
        .replace(" and ", ",");
    let buscadas = llanas(busca);
    // Lo que nombra algo, y no cómo se quiere: «en castellano y en 1080p» no son dos.
    let nombra = |t: &str| {
        let suyas = llanas(t);
        let suyas = suyas.into_iter().filter(|p| {
            !en(COLA, p) && !en(BAJA, p) && !en(BUSCA, p) && !p.bytes().all(|b| b.is_ascii_digit())
        });
        suyas.collect::<Vec<_>>()
    };
    let trozos: Vec<Vec<String>> = comas.split(',').map(nombra).collect();
    let trozos: Vec<&Vec<String>> = trozos.iter().filter(|t| !t.is_empty()).collect();
    let dentro = trozos
        .iter()
        // En chino el verbo va pegado al título: «下载大都会».
        .filter(|t| {
            t.iter().any(|p| {
                buscadas
                    .iter()
                    .any(|b| b == p || !b.is_ascii() && p.contains(b.as_str()))
            })
        })
        .count();
    // «El bueno, el feo y el malo» entra entera en la búsqueda: es una.
    // Con dos, quien lo ha entendido se ha quedado con una: «Dune y Metropolis». «Rick y Morty» entra entera, y «Dune y ponla en
    // la tele» sigue hablando de la misma.
    let sigue_con_ella = |t: &Vec<String>| {
        const DE_ELLA: &[&str] = &["la", "lo", "las", "los", "me"];
        let primera = t.first().map_or("", String::as_str);
        primera.len() > 4 && DE_ELLA.iter().any(|x| primera.ends_with(x))
            || en(
                &[
                    "pon",
                    "avisa",
                    "dime",
                    "abre",
                    "instala",
                    "convierte",
                    "manda",
                    "then",
                    "put",
                    "tell",
                    "let",
                    "open",
                    "install",
                ],
                primera,
            )
    };
    let son = trozos.len() > 2 || trozos.len() == 2 && !sigue_con_ella(trozos[1]);
    son && dentro > 0 && dentro < trozos.len()
}

/// «¿Te encargas de bajarla?», «can you start the download?», «mind grabbing it for me?»: puede ser un favor. En la duda no se descarga:
/// se le enseña la que tiene delante, con su botón.
#[must_use]
pub fn puede_que_pida_descargarla(dicho: &str) -> bool {
    const A_ELLA: &[&str] = &[
        "te",
        "puedes",
        "podrias",
        "puede",
        "podria",
        "quieres",
        "encargas",
        "importa",
        "importaria",
        "can",
        "could",
        "would",
        "will",
        "mind",
        "you",
        "wanna",
    ];
    const BAJANDO: &[&str] = &[
        "bajando",
        "bajandola",
        "bajandolo",
        "descargando",
        "descargandola",
        "descargandolo",
        "bajarla",
        "bajarlo",
        "bajarmela",
        "bajarmelo",
        "descargarla",
        "descargarlo",
        "descargarmela",
        "descargarmelo",
        "bajar",
        "descargar",
        "download",
        "downloading",
        "downloaded",
        "grab",
        "grabbing",
        "getting",
        "get",
        "fetch",
        "fetching",
    ];
    const LARGA: usize = 11;
    if ["帮", "能", "可以", "麻烦"]
        .iter()
        .any(|c| dicho.contains(c))
        && ["下载", "下一下", "下下来"]
            .iter()
            .any(|c| dicho.contains(c))
    {
        return dicho.chars().count() <= 20;
    }
    let palabras = llanas(dicho);
    palabras.len() <= LARGA
        && palabras.iter().any(|p| en(A_ELLA, p))
        && palabras.iter().any(|p| en(BAJANDO, p))
}

/// «Vuelve a bajarla», «download it again», «再下载一次»: la misma, otra vez. No nombra ninguna.
#[must_use]
pub fn pide_otra_vez(dicho: &str) -> bool {
    const LETRAS: &[&str] = &[
        "vuelve a bajarla",
        "vuelve a bajarlo",
        "vuelve a descargarla",
        "vuelve a descargarlo",
        "vuelvela a bajar",
        "vuelvelo a bajar",
        "vuelvela a descargar",
        "vuelvelo a descargar",
        "bajala otra vez",
        "bajalo otra vez",
        "descargala otra vez",
        "descargalo otra vez",
        "bajala de nuevo",
        "bajalo de nuevo",
        "descargala de nuevo",
        "descargalo de nuevo",
        "download it again",
        "get it again",
        "redownload it",
        "re download it",
    ];
    if no_encarga_nada(dicho) {
        return false;
    }
    let letras = llanas(dicho).join(" ");
    let chino = ["重新下载", "再下载", "再下一次", "重新下", "再次下载"]
        .iter()
        .any(|p| dicho.contains(p));
    // «重新下载 Sintel» nombra una.
    chino && !dicho.contains(|c: char| c.is_ascii_alphabetic()) && dicho.chars().count() <= 16
        || LETRAS.iter().any(|p| letras.contains(p))
}

/// ¿Pide deshacer lo último, con esa palabra?
#[must_use]
pub fn dice_deshacer(dicho: &str) -> bool {
    let palabras = llanas(dicho);
    let suya = ["deshaz", "deshazlo", "deshacer", "deshacelo", "undo"];
    !no_encarga_nada(dicho) && palabras.len() <= 5 && palabras.iter().any(|p| en(&suya, p))
        || dicho.trim_matches(['。', '！', '吧']) == "撤销"
}

/// ¿Pide que vuelva lo que se acaba de borrar? «Quítala» no: es otra vez lo mismo.
#[must_use]
pub fn pide_que_vuelva(dicho: &str) -> bool {
    const VUELVE: &[&str] = &[
        "deshazlo",
        "deshaz",
        "deshacer",
        "deshacelo",
        "devuelvela",
        "devuelvelo",
        "devuelvemela",
        "devuelvemelo",
        "recuperala",
        "recuperalo",
        "recupera",
        "restaurala",
        "restauralo",
        "undo",
        "restore",
        "vuelvela",
        "vuelvelo",
        "vuelve",
        "ponla",
        "ponlo",
        "ponerla",
        "ponerlo",
        "poner",
        "dejala",
        "dejalo",
    ];
    const RELLENO: &[&str] = &[
        "no",
        "lo",
        "la",
        "las",
        "los",
        "eso",
        "esa",
        "por",
        "favor",
        "porfa",
        "mejor",
        "bueno",
        "it",
        "that",
        "them",
        "please",
        "the",
        "vale",
        "me",
        "he",
        "equivocado",
        "perdona",
        "ahora",
        "espera",
        "uy",
        "ups",
        "oops",
        "wait",
        "actually",
        "a",
        "otra",
        "vez",
        "como",
        "estaba",
        "donde",
        "ahi",
        "q",
        "que",
        "de",
        "anda",
        "back",
        "keep",
    ];
    /// Se dice sola, y se entiende.
    const ARREPENTIDA: &[&str] = &[
        "era broma",
        "es broma",
        "que era broma",
        "q era broma",
        "me he equivocado",
        "me equivoque",
        "perdona me he equivocado",
        "no queria",
        "no queria borrarla",
        "no queria borrarlo",
        "just kidding",
        "i was kidding",
        "my mistake",
        "my bad",
        "i didn t mean that",
        "keep it",
        "bring it back",
        "put it back",
        "get it back",
        "que vuelva",
    ];
    if no_encarga_nada(dicho) || crate::turno::quita_eso(dicho) {
        return false;
    }
    if [
        "撤销",
        "恢复",
        "还原",
        "放回去",
        "拿回来",
        "开玩笑",
        "放回来",
        "留着吧",
    ]
    .iter()
    .any(|c| dicho.contains(c))
    {
        return true;
    }
    // «Q era broma, vuélvela a poner»: vale con que lo diga un trozo.
    let trozos = dicho.split([',', '，', '.', '。', ';', '!', '！']);
    trozos.map(llanas).any(|p| {
        let suelta = |x: &String| en(VUELVE, x) || en(RELLENO, x);
        p.iter().any(|x| en(VUELVE, x)) && p.iter().all(suelta)
            || ARREPENTIDA.contains(&p.join(" ").as_str())
    })
}

/// ¿Pide deshacer lo que se acaba de poner a descargar? Solo se pregunta justo después.
#[must_use]
pub fn pide_deshacerlo(dicho: &str) -> bool {
    const QUITA: &[&str] = &[
        "deshazlo",
        "deshaz",
        "deshacer",
        "deshacelo",
        "cancela",
        "cancelalo",
        "cancelala",
        "cancelalas",
        "cancelalos",
        "cancelar",
        "quitalo",
        "quitala",
        "quitalas",
        "quitalos",
        "undo",
        "cancel",
    ];
    const RELLENO: &[&str] = &[
        "no",
        "lo",
        "la",
        "las",
        "los",
        "eso",
        "esa",
        "esas",
        "esos",
        "por",
        "favor",
        "porfa",
        "mejor",
        "descarga",
        "descargas",
        "todo",
        "todas",
        "it",
        "that",
        "them",
        "please",
        "all",
        "the",
        "ya",
        "vale",
        "me",
        "he",
        "equivocado",
        "perdona",
    ];
    let palabras = llanas(dicho);
    if ["撤销", "取消", "取消下载", "不要了"].contains(&dicho.trim().trim_end_matches(['。', '！']))
    {
        return true;
    }
    palabras.iter().any(|p| en(QUITA, p)) && palabras.iter().all(|p| en(QUITA, p) || en(RELLENO, p))
}

/// Lo que se pide de lo que ya se ha encontrado.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeLoHallado {
    /// Que se enseñe, para elegir.
    Ensenar,
    /// Que se descargue todo.
    Todo,
    /// Que se descargue la que va en ese puesto, desde cero.
    Una(usize),
    /// La última.
    Ultima,
    /// Esa temporada.
    Temporada(u32),
    /// La que es así: «la de 1080», «la de castellano».
    Como {
        /// Sus líneas.
        lineas: Option<u32>,
        /// Su idioma, con su código.
        idioma: Option<&'static str>,
    },
}

/// «Muéstramelas para poder descargarlas», «esas», «la primera», «baja la temporada 2». Con una palabra que no sea de esto
/// ni del título, se pide otra cosa. `titulos` es cómo se llama lo que se encontró.
#[must_use]
pub fn de_lo_hallado(dicho: &str, titulos: &[String]) -> Option<DeLoHallado> {
    // «Vale, pues para esa» la para: no es descargarla.
    let manda_otra_cosa = |t: crate::turno::Turno| t.actos.iter().any(|a| a.cambia());
    if !pide_descargar(dicho) && crate::turno::leer(dicho).is_some_and(manda_otra_cosa) {
        return None;
    }
    let solo_pregunta = no_encarga_nada(dicho);
    let dicho = &sueltas(dicho);
    // «Esa no, la de 720p»: lo de delante solo dice cuál no es.
    let dicho = [
        "esa no,",
        "ese no,",
        "Esa no,",
        "Ese no,",
        "not that one,",
        "Not that one,",
        "不是这个，",
        "不是那个，",
    ]
    .iter()
    .find_map(|p| dicho.strip_prefix(p))
    .unwrap_or(dicho);
    const ENSENA: &[&str] = &[
        "muestra",
        "muestras",
        "muestrame",
        "muestramela",
        "muestramelas",
        "muestramelo",
        "muestramelos",
        "ensena",
        "ensenas",
        "ensename",
        "ensenamela",
        "ensenamelas",
        "ensenamelos",
        "listalas",
        "listalos",
        "sacamelas",
        "sacalas",
        "show",
        "list",
    ];
    /// Solo si es para descargarlas: «ponlas» sin más es verlas.
    const PON: &[&str] = &[
        "ponlas",
        "ponmelas",
        "ponlos",
        "ponmelos",
        "dejalas",
        "dejamelas",
        "dejamelos",
    ];
    const RELLENO: &[&str] = &[
        "bueno",
        "otra",
        "vez",
        "again",
        "actually",
        "nuevo",
        "vuelve",
        "volver",
        "te",
        "importa",
        "importaria",
        "would",
        "mind",
        "you",
        "could",
        "can",
        "puedes",
        "podrias",
        "get",
        "grab",
        "dale",
        "hala",
        "venga",
        "claro",
        "si",
        "sure",
        "yes",
        "go",
        "ahead",
        "bien",
        "perfecto",
        "in",
        "mejor",
        "anda",
        "va",
        "me",
        "la",
        "las",
        "lo",
        "los",
        "el",
        "les",
        "por",
        "favor",
        "porfa",
        "pero",
        "y",
        "de",
        "pra",
        "para",
        "poder",
        "que",
        "pueda",
        "puedo",
        "aqui",
        "ahora",
        "ya",
        "pues",
        "vale",
        "ok",
        "si",
        "venga",
        "entonces",
        "quiero",
        "otra",
        "vez",
        "a",
        "en",
        "lista",
        "listas",
        "listos",
        "ordenadas",
        "ordenados",
        "con",
        "boton",
        "botones",
        "su",
        "sus",
        "capitulos",
        "capitulo",
        "episodios",
        "episodio",
        "temporadas",
        "temporada",
        "resultados",
        "opciones",
        "enlaces",
        "tarjetas",
        "serie",
        "puedes",
        "podrias",
        "them",
        "me",
        "please",
        "the",
        "ones",
        "one",
        "so",
        "i",
        "can",
        "to",
        "for",
        "it",
        "yes",
        "you",
        "could",
        "of",
        "episodes",
        "episode",
        "seasons",
        "season",
        "results",
        "ready",
        "just",
        "and",
        "links",
        "here",
        "again",
    ];
    const ESAS: &[&str] = &[
        "esas", "esos", "esa", "ese", "estas", "estos", "esta", "este", "todas", "todos", "todo",
        "these", "those", "that", "this", "all", "both", "ambas", "ambos", "ellas",
    ];
    const ORDEN: &[&[&str]] = &[
        &["primera", "primero", "primer", "first", "1", "1a"],
        &["segunda", "segundo", "second", "2", "2a"],
        &["tercera", "tercero", "tercer", "third", "3", "3a"],
        &["cuarta", "cuarto", "fourth", "4", "4a"],
        &["quinta", "quinto", "fifth", "5", "5a"],
        &["sexta", "sexto", "sixth", "6"],
        &["septima", "septimo", "seventh", "7"],
        &["octava", "octavo", "eighth", "8"],
    ];
    const LINEAS: &[(&str, u32)] = &[
        ("2160p", 2160),
        ("2160", 2160),
        ("4k", 2160),
        ("uhd", 2160),
        ("1080p", 1080),
        ("1080", 1080),
        ("720p", 720),
        ("720", 720),
        ("480p", 480),
        ("480", 480),
    ];
    const IDIOMAS: &[(&str, &str)] = &[
        ("espanol", "es"),
        ("castellano", "es"),
        ("latino", "es"),
        ("spanish", "es"),
        ("ingles", "en"),
        ("english", "en"),
    ];
    /// Con una que se ha encontrado, «ponme esa» también es descargarla.
    const PONME: &[&str] = &[
        "pon", "ponme", "ponmela", "ponmelo", "ponla", "ponlo", "play",
    ];
    /// Con más palabras se cuenta otra cosa.
    const CORTA: usize = 16;
    if !dicho.is_ascii()
        && dicho
            .chars()
            .any(|c| ('\u{4e00}'..='\u{9fff}').contains(&c))
    {
        return hallado_en_chino(dicho, titulos);
    }
    let del_titulo: Vec<String> = titulos.iter().flat_map(|t| llanas(t)).collect();
    let palabras = llanas(dicho);
    if palabras.is_empty() || palabras.len() > CORTA {
        return None;
    }
    // «¿La primera está en español?» pregunta por ella: no es descargarla.
    let pregunta = solo_pregunta || crate::parar::pregunta(dicho) || dicho.contains('¿');
    if pregunta && !pide_descargar(dicho) && !palabras.iter().any(|p| en(ENSENA, p)) {
        return None;
    }
    let (mut ensena, mut pon, mut baja, mut esas) = (false, false, false, false);
    let (mut puesto, mut ultima) = (None, false);
    let (mut de_temporada, mut para_bajar, mut ordinales) = (false, false, 0);
    let (mut lineas, mut idioma, mut ponme) = (None, None, false);
    // «No, la de 4K»: en vez de la que se le ha ofrecido, esa.
    let corrige = palabras[0] == "no" && palabras.len() > 1;
    for (i, p) in palabras.iter().enumerate().skip(usize::from(corrige)) {
        let p = p.as_str();
        // «T2», «S02».
        let corta = p
            .strip_prefix(['t', 's'])
            .and_then(|n| n.parse::<u32>().ok());
        if en(BAJA, p) {
            let antes = i.checked_sub(1).map_or("", |n| palabras[n].as_str());
            if en(
                &[
                    "para", "poder", "to", "listas", "listos", "can", "pueda", "puedo",
                ],
                antes,
            ) {
                para_bajar = true;
            } else {
                baja = true;
            }
        } else if en(ENSENA, p) {
            ensena = true;
        } else if en(PON, p) {
            pon = true;
        } else if let Some((_, n)) = LINEAS.iter().find(|(l, _)| *l == p) {
            lineas = Some(*n);
        } else if let Some((_, i)) = IDIOMAS.iter().find(|(l, _)| *l == p) {
            idioma = Some(*i);
        } else if en(PONME, p) {
            ponme = true;
        } else if let Some(n) = ORDEN.iter().position(|o| en(o, p)) {
            (puesto, ordinales) = (Some(n), ordinales + 1);
        } else if let Some(n) = corta.filter(|n| (1..60).contains(n)) {
            (puesto, ordinales) = (Some(n as usize - 1), ordinales + 1);
            de_temporada = true;
        } else if en(&["ultima", "ultimo", "last"], p) {
            ultima = true;
        } else if en(ESAS, p) {
            esas = true;
        } else if !en(RELLENO, p) && !del_titulo.iter().any(|t| t == p) {
            return None;
        }
        de_temporada |= en(&["temporada", "season"], p);
    }
    // «La primera y la tercera»: no se elige por ella. «Pon» solo sigue lo que ya está puesto.
    if ordinales > 1 || ponme && !esas && puesto.is_none() && lineas.is_none() && idioma.is_none() {
        return None;
    }
    // «No, esas no» no elige ninguna.
    if corrige && puesto.is_none() && !ultima && lineas.is_none() && idioma.is_none() {
        return None;
    }
    if ensena || pon && para_bajar {
        return Some(DeLoHallado::Ensenar);
    }
    if pon {
        return None;
    }
    // «El último capítulo» se busca.
    if (ultima || puesto.is_some())
        && palabras
            .iter()
            .any(|p| en(&["capitulo", "episodio", "episode"], p))
    {
        return None;
    }
    if let Some(n) = puesto {
        return Some(match u32::try_from(n + 1) {
            Ok(t) if de_temporada => DeLoHallado::Temporada(t),
            _ => DeLoHallado::Una(n),
        });
    }
    if ultima {
        return Some(DeLoHallado::Ultima);
    }
    if lineas.is_some() || idioma.is_some() {
        return Some(DeLoHallado::Como { lineas, idioma });
    }
    (baja || esas).then_some(DeLoHallado::Todo)
}

fn hallado_en_chino(dicho: &str, titulos: &[String]) -> Option<DeLoHallado> {
    const RELLENO: &[&str] = &[
        "算了", "还是", "重新", "再次", "再", "请", "麻烦", "你", "帮我", "给我", "我要", "我想",
        "把", "吧", "就", "好的", "好", "的", "一下", "能", "吗", "？", "?", "都", "它们", "它",
        "来", "出", "以便", "方便", "可以", "我", "，", "。", "！", " ", ",", "那", "这些", "那些",
        "这个", "那个", "个", "行",
    ];
    const ENSENA: &[&str] = &[
        "列出来",
        "显示出来",
        "显示",
        "列出",
        "给我看看",
        "给我看",
        "展示",
    ];
    const TODO: &[&str] = &["全部", "全都", "所有", "都下", "这些", "那些", "都要"];
    const CIFRAS: &[&str] = &["一", "二", "三", "四", "五", "六", "七", "八"];
    // «可以下载720p的吗？» pregunta si se puede; «你能帮我下载它吗？» lo pide.
    let pide = ["帮我", "给我", "你能"].iter().any(|p| dicho.contains(p));
    if dicho.contains(['吗', '？', '?']) && !pide {
        return None;
    }
    let mut resto = dicho.to_owned();
    for t in titulos.iter().filter(|t| !t.trim().is_empty()) {
        resto = resto.replace(t.trim(), "");
    }
    let ensena = ENSENA.iter().any(|p| resto.contains(p));
    let baja = resto.contains("下载") || resto.contains('下');
    let todo = TODO.iter().any(|p| resto.contains(p));
    let mut una = None;
    if let Some((antes, detras)) = resto.clone().split_once('第') {
        let fin = detras.find(['个', '季', '部'])?;
        let numero = detras[..fin].trim();
        let n = CIFRAS.iter().position(|c| *c == numero);
        let n = n.or_else(|| numero.parse::<usize>().ok()?.checked_sub(1))?;
        una = Some(if detras[fin..].starts_with('季') {
            DeLoHallado::Temporada(u32::try_from(n + 1).ok()?)
        } else {
            DeLoHallado::Una(n)
        });
        let sigue = detras[fin..].chars().skip(1).collect::<String>();
        resto = format!("{antes}{sigue}");
    }
    // «下载1080p的那个»: la que es así.
    let (mut lineas, mut idioma) = (None, None);
    for (como, n) in [
        ("2160p", 2160),
        ("4k", 2160),
        ("4K", 2160),
        ("1080p", 1080),
        ("720p", 720),
    ] {
        if resto.contains(como) {
            (lineas, resto) = (Some(n), resto.replace(como, ""));
        }
    }
    for (como, i) in [
        ("西班牙语", "es"),
        ("西语", "es"),
        ("英语", "en"),
        ("英文", "en"),
    ] {
        if resto.contains(como) {
            (idioma, resto) = (Some(i), resto.replace(como, ""));
        }
    }
    for p in ENSENA
        .iter()
        .chain(TODO)
        .chain(&["下载", "下"])
        .chain(RELLENO)
    {
        resto = resto.replace(p, "");
    }
    if !resto.trim().is_empty() {
        return None;
    }
    if ensena {
        return Some(DeLoHallado::Ensenar);
    }
    if una.is_none() && (lineas.is_some() || idioma.is_some()) {
        return Some(DeLoHallado::Como { lineas, idioma });
    }
    una.or((baja || todo).then_some(DeLoHallado::Todo))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Lo que pidió la persona, y cómo se pide lo mismo de otras maneras.
    #[test]
    fn una_serie_entera_se_entiende_sin_modelo() {
        use Category::{Anime, Music, Tv};
        for (dicho, titulo, clase, idioma) in [
            (
                "Búscame las temporadas de la serie one punch man en español todas ordenadas, listas para descargar",
                "one punch man",
                Tv,
                Some("es"),
            ),
            (
                "Descárgame las temporadas de One Punch Man",
                "One Punch Man",
                Tv,
                None,
            ),
            (
                "descarga todas las temporadas de Dark en 1080p",
                "Dark",
                Tv,
                None,
            ),
            ("¿Me descargas el anime Frieren?", "Frieren", Anime, None),
            ("Bájame la serie Silo entera, por favor", "Silo", Tv, None),
            ("descárgame Silo entera", "Silo", Tv, None),
            (
                "búscame los capítulos de La casa de papel",
                "La casa de papel",
                Tv,
                None,
            ),
            (
                "ponme a descargar la segunda temporada de one punch man",
                "one punch man S02",
                Tv,
                None,
            ),
            (
                "quiero que me descargues la segunda temporada de Silo",
                "Silo S02",
                Tv,
                None,
            ),
            ("descárgame la temporada 3 de Dark", "Dark S03", Tv, None),
            ("descárgame la discografía de Estopa", "Estopa", Music, None),
            (
                "Download all the seasons of Severance in English",
                "Severance",
                Tv,
                Some("en"),
            ),
            (
                "find me every season of The Wire, ready to download",
                "The Wire",
                Tv,
                None,
            ),
            ("下载《进击的巨人》全部季", "进击的巨人", Tv, None),
            ("帮我找动漫葬送的芙莉莲的全集", "葬送的芙莉莲", Anime, None),
        ] {
            let sale = una_obra_entera(dicho).unwrap_or_else(|| panic!("{dicho}"));
            assert_eq!(sale.query, titulo, "{dicho}");
            assert_eq!(sale.category, clase, "{dicho}");
            if idioma.is_some() {
                assert_eq!(sale.language.as_deref(), idioma, "{dicho}");
            }
        }
        for otra in [
            "Descárgame las temporadas de Dark y ponlas en la tele",
            "descarga los capítulos de Dark y Silo",
            "Busca las temporadas que me faltan de Dark",
            "¿cuántas temporadas tiene Dark?",
            "descárgame Dune",
            "Búscame la serie esa de los faros que salía un perro y no me acuerdo de cómo se llama",
            "descarga el último capítulo de Dark",
            "borra las temporadas de Dark",
            "Descárgame las temporadas de Dark y avísame cuando salga la nueva",
        ] {
            assert_eq!(una_obra_entera(otra), None, "{otra}");
        }
    }

    #[test]
    fn varias_cosas_a_la_vez_no_son_una() {
        let tres = "descárgame Nosferatu, Charade y el libro Trafalgar";
        assert!(son_varias(tres, "Nosferatu"));
        assert!(son_varias("download Dune, Metropolis and Charade", "Dune"));
        assert!(son_varias("下载大都会、将军号和淘金记", "大都会"));
        assert!(son_varias("descárgame Dune y Metropolis", "Dune"));
        for (dicho, busca) in [
            (tres, "Nosferatu Charade Trafalgar"),
            (
                "descárgame El bueno, el feo y el malo",
                "El bueno, el feo y el malo",
            ),
            ("descárgame Dune, en castellano y en 1080p", "Dune"),
            ("descárgame Rick y Morty", "Rick y Morty"),
            ("descárgame Dune y ponla en la tele", "Dune"),
            ("descárgame Dune y avísame", "Dune"),
            ("¿qué tal Nosferatu, Charade y Trafalgar?", "Nosferatu"),
        ] {
            assert!(!son_varias(dicho, busca), "{dicho}");
        }
        assert!(pide_deshacerlo("deshazlo") && pide_deshacerlo("no, mejor cancélalas"));
        assert!(!pide_deshacerlo("quita la primera") && !pide_deshacerlo("no"));
        for dicho in [
            "deshazlo",
            "uy no, devuélvela",
            "undo that please",
            "bring it back",
            "恢复它",
            "q era broma, vuelvela a poner",
            "no, déjala",
            "me he equivocado",
            "just kidding",
            "keep it",
            "我开玩笑的",
        ] {
            assert!(pide_que_vuelva(dicho), "{dicho}");
        }
        for dicho in [
            "mejor quítala",
            "quítala",
            "cancel it",
            "不要了",
            "¿vuelve?",
        ] {
            assert!(!pide_que_vuelva(dicho), "{dicho}");
        }
    }

    #[test]
    fn descargame_no_es_listas_para_descargar() {
        for pide in [
            "Descárgame Dune en 1080p",
            "puedes descargar la película Metropolis",
            "quiero descargar todos los discos de Estopa",
            "Bájame ubuntu",
            "I want to download Sintel",
            "Download the latest episode of Dark",
            "下载诺斯费拉图",
            "búscala y descárgala",
            "¿me la descargas?",
            "get me the movie Sintel",
            "ponme a descargar la segunda temporada de Dark",
        ] {
            assert!(pide_descargar(pide), "{pide}");
        }
        for no in [
            "Búscame las temporadas de Dark listas para descargar",
            "Pero me las muestras pra poder descargar los capítulos por favor",
            "¿cómo descargar un torrent?",
            "baja el volumen",
            "baja la velocidad de la descarga",
            "¿por qué no avanza la descarga?",
            "¿se puede descargar en 720p?",
            "¿la has descargado?",
            "no descargues nada",
            "怎么下载电影？",
            "find Dark, ready to download",
            "Nosferatu",
        ] {
            assert!(!pide_descargar(no), "{no}");
        }
    }

    #[test]
    fn lo_que_se_dice_de_lo_ya_encontrado() {
        use DeLoHallado::{Como, Ensenar, Temporada, Todo, Ultima, Una};
        let de = |lineas, idioma| Como { lineas, idioma };
        let suyo = ["One Punch Man".to_owned(), "一拳超人".to_owned()];
        for (dicho, que) in [
            (
                "Pero me las muestras pra poder descargar los capítulos por favor",
                Ensenar,
            ),
            ("muéstramelas", Ensenar),
            ("ponlas para descargar", Ensenar),
            ("enséñame las temporadas de one punch man", Ensenar),
            ("show me the seasons so I can download them", Ensenar),
            ("列出来", Ensenar),
            ("descárgalas", Todo),
            ("descárgalas todas", Todo),
            ("esas", Todo),
            ("todas", Todo),
            ("vale, bájamelas", Todo),
            ("download them all", Todo),
            ("全部下载", Todo),
            ("la primera", Una(0)),
            ("baja la segunda", Una(1)),
            ("第一个", Una(0)),
            ("la temporada 2", Temporada(2)),
            ("descárgame la primera temporada", Temporada(1)),
            ("baja la t3", Temporada(3)),
            ("下载第二季", Temporada(2)),
            ("la última", Ultima),
            ("descargala", Todo),
            ("ponme esa, la de 1080", de(Some(1080), None)),
            ("la de 4K", de(Some(2160), None)),
            ("mejor la de castellano", de(None, Some("es"))),
            ("the 1080p one", de(Some(1080), None)),
            ("下载1080p的那个", de(Some(1080), None)),
            ("下载西班牙语的那个", de(None, Some("es"))),
            ("no, la de 4k", de(Some(2160), None)),
            ("no, la segunda", Una(1)),
            ("ponme la primera", Una(0)),
        ] {
            assert_eq!(de_lo_hallado(dicho, &suyo), Some(que), "{dicho}");
        }
        for otra in [
            "ponlas",
            "ponla",
            "pon",
            "ponla en la tele",
            "muéstrame las de Dune",
            "la primera y la tercera",
            "el último capítulo",
            "¿cuál es la primera?",
            "borra esas",
            "no, esas no",
            "gracias",
            "vale",
            "¿cuánto ocupan todas?",
            "quita la primera",
            "这些是什么？",
        ] {
            assert_eq!(de_lo_hallado(otra, &suyo), None, "{otra}");
        }
    }

    /// Con un verbo y un nombre no hace falta el modelo; con cualquier otra cosa, sí.
    #[test]
    fn un_verbo_y_un_nombre_se_buscan_solos() {
        for (dicho, titulo) in [
            ("Busca Marea Baja", "Marea Baja"),
            ("busca pioneer one", "pioneer one"),
            ("busca one punch man", "one punch man"),
            ("busca La casa de papel", "La casa de papel"),
            ("Descárgame Los otros", "Los otros"),
            ("busca La Niebla", "La Niebla"),
            ("Descárgame la película Nosferatu", "Nosferatu"),
            ("descárgame Dune en castellano", "Dune"),
            ("no, mejor busca Marea Baja", "Marea Baja"),
            ("Search for Marea Baja", "Marea Baja"),
            ("no, search for Marea Baja instead", "Marea Baja"),
            ("Download the movie 大都会", "大都会"),
            ("搜索 La Niebla", "La Niebla"),
            ("下载诺斯费拉图1922", "诺斯费拉图 1922"),
            ("下载 El Muelle 这本书", "El Muelle"),
            ("下载西班牙语的 El Muelle", "El Muelle"),
            ("找 Ana Ruiz 写的书 Marea Baja", "Marea Baja Ana Ruiz"),
            ("下载 Faro Norte 第三季", "Faro Norte S03"),
            ("下载电影大都会", "大都会"),
            ("不，还是搜索 Marea Baja 吧", "Marea Baja"),
            ("bajame sintel anda", "sintel"),
        ] {
            let sale = por_su_nombre(dicho).unwrap_or_else(|| panic!("{dicho}"));
            assert_eq!(sale.query, titulo, "{dicho}");
        }
        for otra in [
            "busca una peli de miedo",
            "busca algo de Estopa",
            "descarga la segunda",
            "descárgala",
            "busca otra",
            "busca más a fondo",
            "Busca el libro Marea Baja de Ana Ruiz",
            "busca música tranquila",
            "descárgame Dune y ponla en la tele",
            "busca duplicados",
            "baja el límite general a 5 megas",
            "baja un poco el volumen",
            "下载720p的那个",
            "下载它",
            "找一部好看的电影",
            "Nosferatu",
            "¿puedes buscar algo para leer?",
        ] {
            assert_eq!(por_su_nombre(otra), None, "{otra}");
        }
    }

    #[test]
    fn lo_que_se_pide_de_una_vez_se_parte() {
        let nombres = |dicho: &str| {
            let j = cada_una(dicho);
            (
                j.cosas
                    .into_iter()
                    .map(|(p, _)| p.query)
                    .collect::<Vec<_>>(),
                j.todas,
            )
        };
        for (dicho, son) in [
            (
                "Bájame Marea Baja y La Niebla",
                &["Marea Baja", "La Niebla"][..],
            ),
            (
                "Download Marea Baja and La Niebla",
                &["Marea Baja", "La Niebla"],
            ),
            ("下载 Marea Baja 和 La Niebla", &["Marea Baja", "La Niebla"]),
            (
                "Ordéname las temporadas de Faro Norte y luego búscame Marea Baja",
                &["Faro Norte", "Marea Baja"],
            ),
            (
                "Sort the seasons of Faro Norte and then find Marea Baja",
                &["Faro Norte", "Marea Baja"],
            ),
            (
                "把 Faro Norte 的各季排好，然后找 Marea Baja",
                &["Faro Norte", "Marea Baja"],
            ),
            (
                "Ordéname las temporadas de Faro Norte, luego la segunda y luego la tercera",
                &["Faro Norte"],
            ),
            (
                "把 Faro Norte 的各季排好，然后第二季，再然后第三季",
                &["Faro Norte"],
            ),
        ] {
            assert_eq!(
                nombres(dicho),
                (son.iter().map(|x| (*x).to_owned()).collect(), true),
                "{dicho}"
            );
        }
        for a_medias in [
            "Ordéname las temporadas de Faro Norte y dime cuál me falta",
            "Descárgame Dune y ponla en la tele",
            "Descárgame Dune y Avísame cuando acabe",
        ] {
            let j = cada_una(a_medias);
            assert!(j.cosas.len() == 1 && !j.todas, "{a_medias}: {j:?}");
        }
        // Puede ser una sola, y entonces se busca entera.
        let una = cada_una("Descárgame Rick y Morty")
            .quiza_una
            .map(|p| p.query);
        assert_eq!(una.as_deref(), Some("Rick y Morty"));
        assert_eq!(
            cada_una("Busca Dune y luego busca Nosferatu").quiza_una,
            None
        );
    }

    /// Cuando el modelo no contesta se busca lo que se nombra, y lo que es de la app no se busca fuera.
    #[test]
    fn sin_quien_lo_entienda_se_busca_lo_que_nombra() {
        for (dicho, busca) in [
            ("Busca el libro Marea Baja de Ana Ruiz", "Marea Baja"),
            ("descárgame una peli de miedo", "terror"),
            ("Descárgame La Sombra del Molino", "La Sombra del Molino"),
            ("Download La Sombra del Molino", "La Sombra del Molino"),
        ] {
            let j = lo_que_nombra(dicho);
            assert!(
                j.cosas
                    .first()
                    .is_some_and(|(p, _)| p.query.contains(busca)),
                "{dicho}: {j:?}"
            );
        }
        for otra in [
            "busca duplicados",
            "busca actualizaciones",
            "hola",
            "¿qué puedes hacer?",
            "pon el modo oscuro",
        ] {
            assert_eq!(lo_que_nombra(otra), Juntas::default(), "{otra}");
        }
    }

    /// «Baja» puede ser del título, y con ella delante no se pide descargar.
    #[test]
    fn buscar_algo_que_se_llama_baja_no_es_descargarlo() {
        for busca in [
            "搜索 Marea Baja",
            "Busca Marea Baja",
            "busca la película Marea Baja",
            "no, mejor busca Marea Baja",
        ] {
            assert!(!pide_descargar(busca), "{busca}");
        }
        for baja in [
            "baja Marea Baja",
            "Descarga la película 大都会",
            "Download the movie 大都会",
            "Busca Dune y bájala",
            "busca y descarga Dune",
            "Descárgame Marea Baja",
        ] {
            assert!(pide_descargar(baja), "{baja}");
        }
        assert!(cada_una("no, mejor busca Marea Baja").todas);
        assert!(!cada_una("oye, y bájame Blender").cosas.is_empty());
    }

    #[test]
    fn con_que_se_comprueba_que_es_lo_pedido() {
        assert_eq!(
            como_se_llaman("descárgame Marea Alta y conviértela para la tele"),
            ["Marea Alta"]
        );
        assert_eq!(
            palabras_de_lo_pedido("descárgame algo de Estopa"),
            ["estopa"]
        );
        assert!(palabras_de_lo_pedido("descárgame una peli de miedo").is_empty());
    }

    #[test]
    fn preguntar_por_la_primera_no_la_elige() {
        for dicho in [
            "¿la primera está en español?",
            "¿y la segunda?",
            "第一个有西班牙语吗？",
            "可以下载720p的吗？",
        ] {
            assert_eq!(de_lo_hallado(dicho, &[]), None, "{dicho}");
        }
        assert_eq!(
            de_lo_hallado("你能帮我下载它吗？", &[]),
            Some(DeLoHallado::Todo)
        );
        assert_eq!(
            de_lo_hallado("¿me descargas la primera?", &[]),
            Some(DeLoHallado::Una(0))
        );
        assert_eq!(
            de_lo_hallado("¿me las enseñas?", &[]),
            Some(DeLoHallado::Ensenar)
        );
    }

    /// Lo mismo dicho con otras piezas: el título delante, el pronombre pegado, la cifra.
    #[test]
    fn lo_mismo_con_otras_piezas() {
        let nombres = |d: &str| {
            cada_una(d)
                .cosas
                .into_iter()
                .map(|(p, _)| p.query)
                .collect::<Vec<_>>()
        };
        assert_eq!(nombres("El Muelle en español, descárgala"), ["El Muelle"]);
        assert_eq!(
            nombres("quiero descargar Los otros y también Metropolis"),
            ["Los otros", "Metropolis"]
        );
        assert_eq!(
            nombres("descárgame La Niebla y Los otros"),
            ["La Niebla", "Los otros"]
        );
        assert_eq!(nombres("Nosferatu, download it"), ["Nosferatu"]);
        assert_eq!(nombres("necesito Nosferatu, bájamela"), ["Nosferatu"]);
        assert_eq!(nombres("I need Nosferatu, get it for me"), ["Nosferatu"]);
        assert_eq!(
            nombres("I need Nosferatu, download it for me"),
            ["Nosferatu"]
        );
        for como in [
            "I need Nosferatu, get it for me",
            "I need Nosferatu, download it for me",
            "necesito Nosferatu, bájamela",
        ] {
            assert!(
                cada_una(como).cosas.iter().all(|(_, d)| pide_descargar(d)),
                "{como}: la descarga, no solo la busca"
            );
        }
        // «También» dice que es otra: no se busca antes el título entero.
        for dos in [
            "Descárgame Dune, y la de Metropolis también",
            "Download Dune, and Metropolis too",
            "下载 Dune，Metropolis 也要",
        ] {
            assert_eq!(nombres(dos), ["Dune", "Metropolis"], "{dos}");
            assert_eq!(cada_una(dos).quiza_una, None, "{dos}");
        }
        let entera = cada_una("I want every season of Dark, go ahead and download them");
        assert!(
            entera.todas && entera.cosas.len() == 1 && quiere_varias_temporadas(&entera.cosas[0].1),
            "{entera:?}"
        );
        for (dicho, que) in [
            ("go ahead, download", DeLoHallado::Todo),
            (
                "not that one, get the 720p",
                DeLoHallado::Como {
                    lineas: Some(720),
                    idioma: None,
                },
            ),
            (
                "不是这个，下载720p的",
                DeLoHallado::Como {
                    lineas: Some(720),
                    idioma: None,
                },
            ),
            ("¿te importa descargarla?", DeLoHallado::Todo),
            ("¿la descargas?", DeLoHallado::Todo),
            ("¿la bajas?", DeLoHallado::Todo),
            ("¿las descargas?", DeLoHallado::Todo),
            ("¿me la pones a bajar?", DeLoHallado::Todo),
            (
                "不是那个，下载720p的",
                DeLoHallado::Como {
                    lineas: Some(720),
                    idioma: None,
                },
            ),
            ("would you mind downloading it?", DeLoHallado::Todo),
        ] {
            assert_eq!(de_lo_hallado(dicho, &[]), Some(que), "{dicho}");
        }
        // Sin nombrar nada, es de lo que se ve.
        for de_eso in [
            "dale, descarga",
            "esa no, bájate la de 720p",
            "venga, bájala",
        ] {
            assert!(cada_una(de_eso).cosas.is_empty(), "{de_eso}");
        }
        assert_eq!(
            de_lo_hallado("dale, descarga", &[]),
            Some(DeLoHallado::Todo)
        );
        assert_eq!(
            de_lo_hallado("esa no, bájate la de 720p", &[]),
            Some(DeLoHallado::Como {
                lineas: Some(720),
                idioma: None
            })
        );
        // La orden de detrás es para ella: se descarga, y en ese idioma.
        for dicho in [
            "busca Frieren y descárgala en castellano",
            "find Frieren and download it in Spanish",
        ] {
            let j = cada_una(dicho);
            let [(p, como)] = &j.cosas[..] else {
                panic!("{dicho}: {j:?}")
            };
            assert!(
                p.query == "Frieren"
                    && pide_descargar(como)
                    && p.language.as_deref() == Some("es")
                    && j.todas,
                "{dicho}: {j:?}"
            );
        }
        assert_eq!(
            nombres("Descárgame Dune y también Metropolis"),
            ["Dune", "Metropolis"]
        );
        assert!(cada_una("espera, busca Metropolis").todas);
        for (dicho, que) in [
            ("la número 2, descárgala", DeLoHallado::Una(1)),
            ("baja la 3", DeLoHallado::Una(2)),
            ("download number 2", DeLoHallado::Una(1)),
            ("ponla a descargar", DeLoHallado::Todo),
            ("¿puedes descargármela?", DeLoHallado::Todo),
            ("¿puedes bajarme la segunda?", DeLoHallado::Una(1)),
        ] {
            assert!(pide_descargar(dicho), "{dicho}");
            assert_eq!(de_lo_hallado(dicho, &[]), Some(que), "{dicho}");
        }
        for no in [
            "¿dónde están las descargas?",
            "¿me borras las descargas?",
            "enséñame mis descargas",
            "¿puedo descargarla?",
            "no sé si descargarla",
        ] {
            assert!(!pide_descargar(no), "no: {no}");
        }
    }

    #[test]
    fn lo_que_se_hace_en_la_pagina_no_se_busca_fuera() {
        for dicho in [
            "busca faros en esta página",
            "busca faros con mi nombre, Ana Ruiz",
            "find lighthouses on this page",
            "在这个网页搜灯塔",
        ] {
            assert!(es_de_la_pagina(dicho), "{dicho}");
        }
        for dicho in [
            "busca faro uno y descárgamela",
            "find faro uno",
            "帮我找灯塔",
        ] {
            assert!(!es_de_la_pagina(dicho), "{dicho}");
        }
    }

    #[test]
    fn sin_pedir_buscar_se_habla_de_lo_que_ya_hay() {
        for dicho in [
            "bórrala anda",
            "is it worth getting the 1080 one?",
            "ok, go on",
            "先暂停一下",
        ] {
            assert!(!pide_buscar(dicho), "{dicho}");
        }
        for dicho in [
            "quiero algo de miedo",
            "búscame otra",
            "find me something else",
            "帮我找一部喜剧",
        ] {
            assert!(pide_buscar(dicho), "{dicho}");
        }
    }

    /// Pedirla como un deseo, con la orden detrás o con el porqué, es pedir que se descargue esa.
    #[test]
    fn desearla_y_mandarla_es_descargarla() {
        for dicho in [
            "quiero ver Marea Negra, ponla a bajar",
            "me apetece ver marea negra, descárgala",
            "oye, me gustaría ver Marea Negra, ve bajándola",
            "tengo ganas de ver Marea Negra. Bájamela",
            "bájame Marea Negra, que la quiero ver",
            "I want to watch Marea Negra, download it",
            "i wanna watch marea negra and put it to download",
            "I'd like to watch Marea Negra, get it for me",
            "我想看 Marea Negra，下载吧",
            "我想看Marea Negra，帮我下载",
        ] {
            let juntas = cada_una(dicho);
            let suyas: Vec<String> = juntas
                .cosas
                .iter()
                .map(|(p, _)| p.query.to_lowercase())
                .collect();
            assert!(
                juntas.todas && suyas == ["marea negra"],
                "{dicho}: {suyas:?}"
            );
            assert_eq!(como_se_llaman(dicho).len(), 1, "{dicho}");
        }
        // Un tema no es un título, y sin la orden no se descarga nada por esto.
        for dicho in [
            "me apetece algo de miedo, ponlo a bajar",
            "quiero ver algo de miedo",
            "quiero ver Marea Negra",
        ] {
            assert!(cada_una(dicho).cosas.is_empty(), "{dicho}");
        }
    }

    #[test]
    fn el_formato_no_es_parte_del_titulo() {
        for (dicho, queda, formato) in [
            ("el quijote en epub", "el quijote", "epub"),
            ("Kind of Blue in FLAC", "Kind of Blue", "flac"),
            ("Dune en formato PDF", "Dune", "pdf"),
            ("堂吉诃德 epub 格式", "堂吉诃德", "epub"),
        ] {
            let f = formato_dicho(dicho).expect(dicho);
            assert_eq!((f.queda.as_str(), f.formato), (queda, formato), "{dicho}");
        }
        for dicho in ["Aprende PDF", "epub", "El Quijote", "Sleep"] {
            assert_eq!(formato_dicho(dicho), None, "{dicho}");
        }
        assert_eq!(como_se_llaman("bájame el quijote en epub"), ["el quijote"]);
        assert_eq!(
            cada_una("bájame el quijote en epub").cosas[0].0.category,
            Category::Books
        );
    }

    #[test]
    fn un_favor_que_no_se_reconoce_se_nota() {
        for dicho in [
            "¿te encargas de bajarla?",
            "oye, puedes ir bajándola?",
            "can you start the download?",
            "mind grabbing it for me?",
            "能不能帮我下载一下",
        ] {
            assert!(puede_que_pida_descargarla(dicho), "{dicho}");
        }
        for dicho in [
            "¿cuánto tarda en bajarse?",
            "¿es legal descargarla?",
            "what is it about?",
            "¿de qué va?",
        ] {
            assert!(!puede_que_pida_descargarla(dicho), "{dicho}");
        }
    }

    /// Las peticiones en las que se perdía el nombre: se pregunta por él entero.
    #[test]
    fn se_busca_el_nombre_entero() {
        for (dicho, titulo) in [
            ("I want Hamlet", "Hamlet"),
            ("I want The Time Machine", "The Time Machine"),
            ("can you find me Debian?", "Debian"),
            ("can you find me The Four Seasons?", "The Four Seasons"),
            (
                "Search for the book Journey to the West",
                "Journey to the West",
            ),
            ("quiero La isla del tesoro", "La isla del tesoro"),
            ("Busca Asalto y robo de un tren", "Asalto y robo de un tren"),
            (
                "Búscame Don Quijote de la Mancha",
                "Don Quijote de la Mancha",
            ),
            ("我想要 大雄兔", "大雄兔"),
            ("Búscame 0 A.D.", "0 A.D."),
            ("consigueme el quijote en epub", "el quijote"),
            ("consígueme Dune", "Dune"),
        ] {
            let juntas = cada_una(dicho);
            let suyas: Vec<&str> = juntas.cosas.iter().map(|(p, _)| p.query.as_str()).collect();
            assert!(juntas.todas && suyas == [titulo], "{dicho}: {suyas:?}");
        }
        assert_eq!(lo_que_nombra("tienes Blender?").cosas[0].0.query, "Blender");
        assert!(
            cada_una("tienes Blender?").cosas.is_empty(),
            "primero se mira si la tiene"
        );
        // Dos cosas siguen siendo dos.
        assert_eq!(cada_una("descárgame Dune y Metropolis").cosas.len(), 2);
        for dicho in [
            "quiero algo de miedo",
            "busca duplicados",
            "quiero dormir",
            "necesito un programa para grabar la pantalla",
        ] {
            assert!(cada_una(dicho).cosas.is_empty(), "{dicho}");
        }
    }

    #[test]
    fn otra_vez_es_la_misma() {
        for dicho in [
            "vuelve a bajarla",
            "bueno no, bájala otra vez",
            "ok download it again",
            "再下载一次",
            "算了，重新下载一次吧",
        ] {
            assert!(pide_otra_vez(dicho), "{dicho}");
        }
        for dicho in [
            "重新下载 Sintel",
            "¿la vuelvo a bajar?",
            "bájala",
            "otra vez",
        ] {
            assert!(!pide_otra_vez(dicho), "{dicho}");
        }
        assert_eq!(
            como_se_llaman("I want to watch Marea Negra, start the download"),
            ["Marea Negra"]
        );
    }
}
