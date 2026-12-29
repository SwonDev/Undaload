//! Una frase, en sus piezas: qué se pide, sin el pronombre pegado, y a cuál, con cifra o con letra. «Bájamela», «¿puedes
//! bajármela?» y «ponla a bajar» son lo mismo, y «la número 2» es «la segunda». Lo demás se deja como está escrito: puede ser
//! un título.

use crate::assistant::strip_accents;

/// Cada verbo, en imperativo y en infinitivo, y con cuál se queda.
const VERBOS: &[(&str, &str)] = &[
    ("descargar", "descarga"),
    ("descarga", "descarga"),
    ("bajar", "baja"),
    ("baja", "baja"),
    ("buscar", "busca"),
    ("busca", "busca"),
    ("encontrar", "busca"),
    ("encuentra", "busca"),
    ("conseguir", "consigue"),
    ("consigue", "consigue"),
    ("borrar", "borra"),
    ("borra", "borra"),
    ("eliminar", "elimina"),
    ("elimina", "elimina"),
    ("instalar", "instala"),
    ("instala", "instala"),
    ("parar", "pausa"),
    ("para", "pausa"),
    ("pausar", "pausa"),
    ("pausa", "pausa"),
    ("abrir", "abre"),
    ("abre", "abre"),
];
/// «¿Me borras Zeta?» manda lo mismo que «borra Zeta».
const TU: &[(&str, &str)] = &[
    ("borras", "borra"),
    ("eliminas", "elimina"),
    ("instalas", "instala"),
    ("abres", "abre"),
    ("pausas", "pausa"),
    ("quitas", "quita"),
    ("tiras", "tira"),
    ("buscas", "busca"),
    ("consigues", "consigue"),
    ("reanudas", "reanuda"),
];
/// Lo que va pegado detrás, de más largo a más corto.
const PEGADO: &[(&str, &str)] = &[
    ("melas", "me las"),
    ("melos", "me los"),
    ("mela", "me la"),
    ("melo", "me lo"),
    ("telas", "las"),
    ("telos", "los"),
    ("tela", "la"),
    ("telo", "lo"),
    ("me", "me"),
    ("te", ""),
    ("las", "las"),
    ("los", "los"),
    ("la", "la"),
    ("lo", "lo"),
];
const ORDINALES: [&str; 9] = [
    "primera", "segunda", "tercera", "cuarta", "quinta", "sexta", "septima", "octava", "novena",
];
const EN_INGLES: [&str; 9] = [
    "first", "second", "third", "fourth", "fifth", "sixth", "seventh", "eighth", "ninth",
];
const EN_CHINO: [&str; 9] = ["一", "二", "三", "四", "五", "六", "七", "八", "九"];

/// «bájamela» → «baja me la». Nada si no es un verbo de aquí con algo pegado.
fn suelto(llana: &str) -> Option<String> {
    PEGADO.iter().find_map(|(como, son)| {
        let verbo = llana.strip_suffix(como)?;
        let (_, suyo) = VERBOS.iter().find(|(v, _)| *v == verbo)?;
        Some(format!("{suyo} {son}").trim_end().to_owned())
    })
}

/// «Mira si hay Nosferatu», «a ver si encuentras…», «check if there is…»: es buscarlo.
fn a_ver_si_hay(dicho: &str) -> Option<String> {
    const MIRA: &[&str] = &[
        "mira a ver si hay",
        "mira a ver si encuentras",
        "mira a ver si esta",
        "mira si hay",
        "mira si esta",
        "mira si encuentras",
        "mira si tienes",
        "a ver si hay",
        "a ver si encuentras",
        "a ver si esta",
        "comprueba si hay",
        "comprueba si esta",
        "check if there is",
        "check if there s",
        "see if there is",
        "see if there s",
        "see if you can find",
        "see if you have",
        "check whether there is",
        "look for",
        "look up",
    ];
    const EN_CHINO: &[&str] = &[
        "看看有没有",
        "看一下有没有",
        "查查有没有",
        "有没有",
        "看看有无",
    ];
    if let Some(p) = EN_CHINO.iter().find(|p| dicho.contains(**p)) {
        let (antes, detras) = dicho.split_once(p)?;
        let suelta = detras.trim_end_matches(['?', '？', '吗', '。']);
        return (antes.chars().count() <= 4 && !suelta.trim().is_empty())
            .then(|| format!("搜索 {}", suelta.trim()));
    }
    let palabras: Vec<&str> = dicho.split_whitespace().collect();
    let llanas: Vec<String> = palabras
        .iter()
        .map(|p| strip_accents(&pelada(p).1.to_lowercase()).replace(['\'', '’'], " "))
        .collect();
    for desde in 0..palabras.len().min(4) {
        for hasta in (desde + 2..=palabras.len().min(desde + 6)).rev() {
            if MIRA.contains(&llanas[desde..hasta].join(" ").as_str()) && hasta < palabras.len() {
                let resto = palabras[hasta..].join(" ");
                let resto = resto.trim_end_matches(['?', '？']);
                return Some(
                    format!("{} busca {resto}", palabras[..desde].join(" "))
                        .trim_start()
                        .to_owned(),
                );
            }
        }
    }
    None
}

/// «De Dark solo la temporada 2, bájala» es «baja la temporada 2 de Dark».
fn de_ella_solo(dicho: &str) -> Option<String> {
    let palabras: Vec<&str> = dicho.split_whitespace().collect();
    let llana = |n: usize| {
        palabras
            .get(n)
            .map_or_else(String::new, |p| strip_accents(&pelada(p).1.to_lowercase()))
    };
    let empieza = ["de", "from", "of"].contains(&llana(0).as_str());
    let t = (2..palabras.len()).find(|n| ["temporada", "season"].contains(&llana(*n).as_str()))?;
    let numero = llana(t + 1);
    if !empieza || numero.is_empty() || !numero.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let mut fin = t;
    while fin > 1
        && ["solo", "solamente", "unicamente", "only", "just", "la"]
            .contains(&llana(fin - 1).as_str())
    {
        fin -= 1;
    }
    let titulo = palabras[1..fin].join(" ");
    let titulo = titulo.trim_end_matches(',');
    let orden = palabras.get(t + 2..).unwrap_or_default().join(" ");
    let baja = orden.is_empty() || crate::descargar::pide_descargar(&orden);
    let verbo = if baja { "descarga" } else { "busca" };
    (!titulo.is_empty()).then(|| [verbo, "la temporada", numero.as_str(), "de", titulo].join(" "))
}

/// Lo que no es letra ni cifra de los dos lados, y lo de en medio.
fn pelada(palabra: &str) -> (&str, &str, &str) {
    let dentro = palabra.trim_matches(|c: char| !c.is_alphanumeric());
    let desde = palabra.find(dentro).unwrap_or(0);
    (&palabra[..desde], dentro, &palabra[desde + dentro.len()..])
}

/// La frase con sus piezas sueltas. Los nombres se quedan como los ha escrito.
#[must_use]
pub fn sueltas(dicho: &str) -> String {
    let dicho = dicho
        .replace(" y también ", " y ")
        .replace(" y tambien ", " y ")
        .replace(" and also ", " and ")
        .replace(" as well as ", " and ")
        .replace("还有", "，");
    let mut dicho = dicho;
    for (n, c) in EN_CHINO.iter().enumerate() {
        for como in [
            format!("第{}个", n + 1),
            format!("第 {} 个", n + 1),
            format!("{}号", n + 1),
        ] {
            dicho = dicho.replace(&como, &format!("第{c}个"));
        }
    }
    let dicho = a_ver_si_hay(&dicho).unwrap_or(dicho);
    let dicho = de_ella_solo(&dicho).unwrap_or(dicho);
    let escritas: Vec<&str> = dicho.split_whitespace().collect();
    let llana = |n: usize| {
        escritas
            .get(n)
            .map_or_else(String::new, |p| strip_accents(&pelada(p).1.to_lowercase()))
    };
    let mut sale: Vec<String> = Vec::with_capacity(escritas.len());
    let mut n = 0;
    while n < escritas.len() {
        let (delante, dentro, detras) = pelada(escritas[n]);
        let esta = llana(n);
        // «Ponla a descargar», «ponme a bajar la segunda».
        let pone = esta
            .strip_prefix("poner")
            .or_else(|| esta.strip_prefix("pon"))
            .map(|r| if r == "es" { "" } else { r })
            .filter(|r| r.is_empty() || PEGADO.iter().any(|(p, _)| p == r));
        let a_bajar =
            ["descargar", "bajar", "descargarse", "bajarse"].contains(&llana(n + 2).as_str());
        if let Some(resto) = pone.filter(|_| llana(n + 1) == "a" && a_bajar) {
            let (_, _, cierra) = pelada(escritas[n + 2]);
            let que = PEGADO
                .iter()
                .find(|(p, _)| *p == resto)
                .map_or("", |(_, son)| *son);
            // «¿Me la pones a bajar?» sigue siendo de tú: es lo que dice que es un favor.
            let verbo = if esta == "pones" {
                "descargas"
            } else {
                "descarga"
            };
            sale.push(format!("{delante}{verbo} {que}").trim_end().to_owned() + cierra);
            n += 3;
            continue;
        }
        if let Some(son) = suelto(&esta) {
            sale.push(format!("{delante}{son}{detras}"));
            n += 1;
            continue;
        }
        if let Some((_, manda)) = TU.iter().find(|(p, _)| *p == esta) {
            sale.push(format!("{delante}{manda}{detras}"));
            n += 1;
            continue;
        }
        // «Would you mind downloading it?».
        let gerundio = [
            ("downloading", "download"),
            ("getting", "get"),
            ("deleting", "delete"),
            ("removing", "remove"),
            ("installing", "install"),
        ];
        let importa = n.checked_sub(1).is_some_and(|m| llana(m) == "mind");
        if let Some((_, manda)) = gerundio.iter().find(|(g, _)| importa && *g == esta) {
            sale.push(format!("{delante}{manda}{detras}"));
            n += 1;
            continue;
        }
        // «La número 2», «la 2», «el nº 3», «#2», «number 2», «the 2nd».
        let numero = ["numero", "num", "number", "n", "nº", "no"].contains(&esta.as_str())
            && cifra(&llana(n + 1)).is_some()
            && (esta != "no" || delante.is_empty() && detras.starts_with('.'));
        if numero {
            n += 1;
            continue;
        }
        let antes = n.checked_sub(1).map_or_else(String::new, llana);
        let ingles =
            ["the", "number", "no", "download", "get", "delete", "open"].contains(&antes.as_str());
        let articulo = ["la", "el", "the", "numero", "num", "number", "n", "nº"]
            .contains(&antes.as_str())
            || delante.ends_with('#');
        // «El 2 de mayo» es un título, y «la 2 temporada» la lee quien sabe de temporadas.
        let de = ["de", "del", "of", "temporada", "season", "p"].contains(&llana(n + 1).as_str());
        if let Some(c) = cifra(&esta).filter(|_| articulo && !de) {
            let suya = if ingles { EN_INGLES[c] } else { ORDINALES[c] };
            sale.push(format!("{}{suya}{detras}", delante.trim_end_matches('#')));
            n += 1;
            continue;
        }
        sale.push(format!("{delante}{dentro}{detras}"));
        n += 1;
    }
    sale.join(" ")
}

/// Los verbos de hacer, como se mandan.
const MANDA: &[&str] = &[
    "descarga",
    "baja",
    "borra",
    "elimina",
    "quita",
    "tira",
    "instala",
    "abre",
    "pausa",
    "para",
    "sigue",
    "continua",
    "reanuda",
    "busca",
    "consigue",
    "pon",
    "trae",
    "vacia",
    "manda",
    "mueve",
    "cancela",
    "pasa",
    "convierte",
    "ordena",
    "guarda",
    "download",
    "get",
    "grab",
    "delete",
    "remove",
    "install",
    "open",
    "pause",
    "stop",
    "resume",
    "find",
    "search",
    "empty",
    "cancel",
    "convert",
    "move",
    "put",
    "play",
];
/// Lo que se le pide a alguien de tú: «¿me la bajas?».
const DE_TU: &[&str] = &[
    "descargas",
    "bajas",
    "borras",
    "eliminas",
    "quitas",
    "tiras",
    "instalas",
    "abres",
    "pausas",
    "paras",
    "sigues",
    "continuas",
    "reanudas",
    "buscas",
    "consigues",
    "pones",
    "traes",
    "vacias",
    "mandas",
    "mueves",
    "cancelas",
    "pasas",
    "conviertes",
    "ordenas",
    "guardas",
];
/// Lo mismo detrás de «¿puedes…?».
const HACER: &[&str] = &[
    "descargar",
    "bajar",
    "borrar",
    "eliminar",
    "quitar",
    "tirar",
    "instalar",
    "abrir",
    "pausar",
    "parar",
    "seguir",
    "continuar",
    "reanudar",
    "buscar",
    "buscarme",
    "encontrar",
    "encontrarme",
    "find",
    "search",
    "look",
    "conseguir",
    "poner",
    "traer",
    "vaciar",
    "mandar",
    "mover",
    "cancelar",
    "pasar",
    "convertir",
    "ordenar",
    "guardar",
    "deleting",
    "downloading",
    "removing",
    "installing",
    "getting",
    "stopping",
    "pausing",
    "opening",
];
const EN_CHINO_HACER: &[&str] = &[
    "下载", "删", "安装", "打开", "暂停", "停", "继续", "搜", "找", "清空", "播放", "移",
];
/// Con lo que se empieza a hablar, que no dice nada.
const DE_ENTRADA: &[&str] = &[
    "y", "oye", "pero", "pues", "entonces", "vale", "venga", "por", "favor", "please", "so", "and",
    "but", "hey", "undine", "hola", "luego", "then", "ok",
];

/// Lo que encarga una frase. Si pregunta, nada, lleve el verbo que lleve: «¿merece la pena bajarla?», «¿descargarla tarda mucho?».
/// Solo cuentan los favores, que son pocos («¿me la bajas?», «¿puedes…?»), y lo que va fuera de la pregunta. En la duda, pregunta:
/// equivocarse así cuesta un clic, y al revés, una descarga que nadie ha pedido.
#[must_use]
pub fn lo_que_encarga(dicho: &str) -> String {
    let suelta = sueltas(dicho);
    // «Mira si hay Nosferatu?» ya se ha entendido como buscarla.
    if dicho.contains(['?', '？']) && !suelta.contains(['?', '？', '¿']) {
        return suelta;
    }
    if !dicho.contains(['?', '？', '¿']) {
        return if pregunta_sin_signo(dicho) {
            la_orden_de_detras(dicho)
        } else {
            suelta
        };
    }
    let mut encarga: Vec<&str> = Vec::new();
    let mut resto = dicho;
    loop {
        // Se abre y no se cierra: hasta el final.
        let fin = resto
            .find(['?', '？'])
            .or_else(|| resto.contains('¿').then_some(resto.len()));
        let Some(fin) = fin else { break };
        let antes = &resto[..fin];
        // Sin «¿», la pregunta empieza donde empieza la frase.
        let corte = |c: char| ['.', '!', ';', '。', '！', '；', '\n'].contains(&c);
        let desde = antes
            .rfind('¿')
            .or_else(|| antes.rfind(corte))
            .map_or(0, |n| {
                n + antes[n..].chars().next().map_or(0, char::len_utf8)
            });
        let (fuera, pregunta) = antes.split_at(desde);
        // «Metropolis, ¿la descargas?»: lo de delante es de qué habla.
        if pide_un_favor(pregunta, antes.contains('¿')) {
            encarga.extend([fuera, pregunta]);
        } else if !es_de_la_pregunta(fuera) {
            encarga.push(fuera);
        }
        resto = &resto[fin + resto[fin..].chars().next().map_or(0, char::len_utf8)..];
    }
    if !pregunta_sin_signo(resto) {
        encarga.push(resto);
    }
    let suyo = encarga.join(" ").replace(['¿', '¡'], " ");
    sueltas(suyo.trim())
}

/// Lo que va pegado delante de una pregunta es suyo, salvo que mande algo sin duda: «si quito Zeta, ¿se pierde algo?» y «bajarla ahora
/// o luego, ¿tú qué dices?» preguntan; «descárgame Dune, ¿vale?» y «quiero bajar Dune, ¿puede ser?» lo piden.
fn es_de_la_pregunta(fuera: &str) -> bool {
    let suyas = palabras(fuera);
    if suyas
        .first()
        .is_some_and(|p| ["si", "if"].contains(&p.as_str()))
        || pregunta_sin_signo(fuera)
    {
        return true;
    }
    if fuera
        .trim_end()
        .ends_with(['.', '!', ';', '。', '！', '；'])
    {
        return false;
    }
    let quiere = suyas
        .iter()
        .any(|p| ["quiero", "necesito", "want", "need"].contains(&p.as_str()));
    let duda = suyas.iter().any(|p| ["o", "or"].contains(&p.as_str())) || fuera.contains("还是");
    duda || !quiere && !en_chino(fuera) && !fuera.split(',').any(empieza_mandando)
}

/// Pregunta aunque no lleve el signo: «merece la pena bajarla», «cuánto tarda en bajar», «值得下载吗».
fn pregunta_sin_signo(dicho: &str) -> bool {
    const EMPIEZA: &[&str] = &[
        "merece la pena",
        "vale la pena",
        "me merece la pena",
        "conviene",
        "me conviene",
        "compensa",
        "me compensa",
        "deberia",
        "debo",
        "cuanto",
        "cuanta",
        "cuantos",
        "cuantas",
        "donde",
        "cual",
        "cuales",
        "quien",
        "quienes",
        "por que",
        "en que",
        "de que",
        "a que",
        "se puede",
        "se pueden",
        "puedo",
        "es mejor",
        "es seguro",
        "is",
        "are",
        "was",
        "does",
        "do i",
        "do you",
        "did",
        "should",
        "how",
        "what",
        "which",
        "who",
        "why",
        "where",
        "can i",
        "can it",
        "can they",
        "could i",
        "will it",
        "has",
        "have you",
    ];
    if en_chino(dicho) {
        const PREGUNTA: &[&str] = &[
            "吗",
            "哪",
            "什么",
            "怎么",
            "多少",
            "多久",
            "多大",
            "谁",
            "值不值得",
            "要不要",
            "该不该",
            "是不是",
            "会不会",
            "有没有必要",
            "好不好",
            "几",
            "为什么",
            "有没有",
            "多长",
        ];
        let suyo = dicho.trim().trim_end_matches(['。', '！', '.', '!']);
        let elige = suyo.contains("还是") && !suyo.ends_with('吧') && !suyo.starts_with("还是");
        return (suyo.ends_with('呢')
            || elige
            || a_no_a(suyo)
            || PREGUNTA.iter().any(|p| suyo.contains(p)))
            && !favor_en_chino(suyo);
    }
    let bajo = dicho.to_lowercase();
    let primera = |t: &str| {
        t.split(|c: char| !c.is_alphanumeric())
            .find(|p| !p.is_empty() && !DE_ENTRADA.contains(p))
            .map(str::to_owned)
    };
    // Con su tilde no hay duda: «cómo», «qué», «cuándo».
    if primera(&bajo).is_some_and(|p| {
        ["cómo", "qué", "cuándo", "quién", "dónde", "cuál", "cuánto"].contains(&p.as_str())
    }) {
        return true;
    }
    let palabras = palabras(dicho);
    let desde = palabras
        .iter()
        .take_while(|p| DE_ENTRADA.contains(&p.as_str()) && p.as_str() != "por")
        .count();
    let llana = format!("{} ", palabras[desde..].join(" "));
    const ACABA: &[&str] = &[
        "que dices",
        "que opinas",
        "que crees",
        "que te parece",
        "que me dices",
        "que harias",
        "what do you think",
        "what do you say",
        "what would you do",
        "you think",
    ];
    let elige = palabras.iter().any(|p| ["o", "or"].contains(&p.as_str()))
        && palabras
            .get(desde)
            .is_some_and(|p| HACER.iter().any(|v| p.starts_with(v)));
    elige
        || ACABA.iter().any(|f| llana.trim_end().ends_with(f))
        || EMPIEZA.iter().any(|p| llana.starts_with(&format!("{p} ")))
}

/// «慢不慢», «好不好»: lo mismo dicho y negado es preguntar.
fn a_no_a(dicho: &str) -> bool {
    let letras: Vec<char> = dicho.chars().collect();
    letras
        .windows(3)
        .any(|l| ['不', '没'].contains(&l[1]) && l[0] == l[2])
}

/// «Cuál es la mejor, descárgala»: detrás de lo que pregunta, sí manda algo.
fn la_orden_de_detras(dicho: &str) -> String {
    let trozos = dicho.replace(" y ", ",").replace(" and ", ",");
    let mandan = trozos
        .split([',', '.', ';', '，', '。'])
        .skip(1)
        .filter(|t| empieza_mandando(t));
    sueltas(&mandan.collect::<Vec<_>>().join(", "))
}

/// Empieza por un imperativo, y no por un infinitivo: «descárgala» manda, y «descargarla tarda» no.
fn empieza_mandando(trozo: &str) -> bool {
    let escritas = palabras(trozo);
    let Some(primera) = escritas.iter().find(|p| !DE_ENTRADA.contains(&p.as_str())) else {
        return false;
    };
    let infinitivo = HACER.iter().any(|v| {
        primera == v
            || primera
                .strip_prefix(v)
                .is_some_and(|r| PEGADO.iter().any(|(p, _)| *p == r))
    });
    let sola = palabras(&sueltas(primera));
    !infinitivo && sola.first().is_some_and(|p| MANDA.contains(&p.as_str()))
}

fn en_chino(texto: &str) -> bool {
    texto
        .chars()
        .any(|c| ('\u{4e00}'..='\u{9fff}').contains(&c))
}

fn palabras(texto: &str) -> Vec<String> {
    strip_accents(&texto.to_lowercase())
        .split(|c: char| !c.is_alphanumeric())
        .filter(|p| !p.is_empty())
        .map(str::to_owned)
        .collect()
}

/// «你能帮我下载它吗», «能删除 Zeta 吗». «可以下载720p的吗» y «能下载吗» preguntan si se puede.
fn favor_en_chino(pregunta: &str) -> bool {
    let suyo = pregunta
        .trim()
        .trim_end_matches(['?', '？', '吗', '呢', ' ']);
    if ["帮我", "给我", "帮忙", "麻烦"]
        .iter()
        .any(|p| suyo.contains(p))
    {
        return true;
    }
    let como_es = ["720", "1080", "2160", "4K", "4k", "语的"]
        .iter()
        .any(|p| suyo.contains(p));
    let pide = [
        "你能不能",
        "你能",
        "你可以",
        "能不能",
        "可不可以",
        "可以",
        "能",
        "请",
    ]
    .iter()
    .find_map(|p| suyo.strip_prefix(p));
    // Tiene que decir qué: «能删除 Zeta», y no «能删除».
    pide.is_some_and(|r| {
        let hace = EN_CHINO_HACER
            .iter()
            .filter_map(|v| r.trim_start().strip_prefix(v))
            .min_by_key(|x| x.len());
        !como_es
            && hace.is_some_and(|que| {
                que.trim_start_matches('除')
                    .trim()
                    .chars()
                    .any(char::is_alphanumeric)
            })
    })
}

/// «¿Me la bajas?», «¿puedes borrar Zeta?», «can you…»: pregunta por la forma, y es un encargo. Solo estos. `abre` dice si lleva «¿».
fn pide_un_favor(pregunta: &str, abre: bool) -> bool {
    /// «Descárgame Dune, vale?» manda, y pregunta si está bien.
    const COLETILLA: &[&str] = &[
        "vale", "ok", "okay", "porfa", "favor", "please", "si", "no", "eh", "right", "ser", "yes",
    ];
    if en_chino(pregunta) {
        return favor_en_chino(pregunta);
    }
    let p = palabras(pregunta);
    let es = |lista: &[&str], n: usize| p.get(n).is_some_and(|x| lista.contains(&x.as_str()));
    let hace = |n: usize| {
        let suelto = p.get(n).map(|x| palabras(&sueltas(x))).unwrap_or_default();
        es(HACER, n) || es(MANDA, n) || suelto.len() > 1 && MANDA.contains(&suelto[0].as_str())
    };
    let coletilla = p.len() > 1 && es(COLETILLA, p.len() - 1);
    let para_mi = p
        .iter()
        .find(|x| !DE_ENTRADA.contains(&x.as_str()))
        .is_some_and(|x| {
            ["me", "mela", "melo", "melas", "melos"]
                .iter()
                .any(|f| x.ends_with(f))
                && x.len() > 4
        });
    if empieza_mandando(pregunta) && (!abre && coletilla || para_mi) {
        return true;
    }
    (0..p.len()).any(|n| {
        let pronombre = usize::from(es(&["la", "lo", "las", "los"], n + 1));
        // «¿Las descargas?» lo pide; «¿dónde están las descargas?» habla de ellas.
        let de_entrada = p[..n].iter().all(|x| DE_ENTRADA.contains(&x.as_str()));
        let la = es(&["la", "lo"], n) || de_entrada && es(&["las", "los"], n);
        if es(&["me"], n) && es(DE_TU, n + 1 + pronombre) || la && es(DE_TU, n + 1) {
            return true;
        }
        let ingles = es(&["can", "could", "would", "will"], n) && es(&["you"], n + 1);
        if !ingles
            && !es(
                &[
                    "puedes",
                    "podrias",
                    "importa",
                    "importaria",
                    "quieres",
                    "querrias",
                ],
                n,
            )
        {
            return false;
        }
        let mut detras = n + 1 + usize::from(ingles);
        while es(&["please", "mind", "me", "por", "favor", "just"], detras) {
            detras += 1;
        }
        hace(detras)
    })
}

/// ¿Solo pregunta? Entonces no cambia nada.
#[must_use]
pub fn no_encarga_nada(dicho: &str) -> bool {
    !palabras(dicho).is_empty() && palabras(&lo_que_encarga(dicho)).is_empty()
}

/// Una cifra sola, o «2nd» y «2ª», contada desde cero.
fn cifra(llana: &str) -> Option<usize> {
    let sola = llana.trim_end_matches(['ª', 'º']);
    let sola = ["st", "nd", "rd", "th"]
        .iter()
        .find_map(|f| sola.strip_suffix(f))
        .unwrap_or(sola);
    let n: usize = sola.parse().ok()?;
    (sola.len() == 1 && n > 0).then(|| n - 1)
}

/// Cuál señala, si señala una por su puesto: «la segunda», «la número 2», «第二个». Con dos distintas no se sabe.
#[must_use]
pub fn puesto(dicho: &str) -> Option<usize> {
    const TERCEROS: [(&str, usize); 6] = [
        ("primero", 0),
        ("primer", 0),
        ("segundo", 1),
        ("tercero", 2),
        ("cuarto", 3),
        ("quinto", 4),
    ];
    let suelta = sueltas(dicho);
    let llana = strip_accents(&suelta.to_lowercase());
    let palabras: Vec<&str> = llana
        .split(|c: char| !c.is_alphanumeric())
        .filter(|p| !p.is_empty())
        .collect();
    let mut puestos: Vec<usize> = Vec::new();
    for (i, p) in palabras.iter().enumerate() {
        let cual = ORDINALES
            .iter()
            .position(|o| o == p)
            .or_else(|| EN_INGLES.iter().position(|o| o == p));
        let cual = cual.or_else(|| TERCEROS.iter().find(|(o, _)| o == p).map(|(_, n)| *n));
        // «La primera temporada», «la primera película de Nolan»: no es la primera que se ve.
        let de_otra = [
            "temporada",
            "season",
            "pelicula",
            "peli",
            "parte",
            "part",
            "movie",
            "film",
            "capitulo",
            "episode",
            "episodio",
            "vez",
            "time",
        ];
        if let Some(n) = cual.filter(|_| !palabras.get(i + 1).is_some_and(|x| de_otra.contains(x)))
        {
            puestos.push(n);
        }
    }
    puestos.extend(
        EN_CHINO
            .iter()
            .enumerate()
            .filter(|(_, c)| suelta.contains(&format!("第{c}个")))
            .map(|(n, _)| n),
    );
    puestos.sort_unstable();
    puestos.dedup();
    match puestos[..] {
        [una] => Some(una),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn el_pronombre_se_suelta_y_la_cifra_es_un_puesto() {
        for (dicho, son) in [
            ("bájamela", "baja me la"),
            ("¿puedes descargármela?", "¿puedes descarga me la?"),
            ("ponla a descargar", "descarga la"),
            ("bájate la segunda", "baja la segunda"),
            ("ponme a bajar la segunda", "descarga me la segunda"),
            ("la número 2, descárgala", "la segunda, descarga la"),
            ("baja la 3", "baja la tercera"),
            ("download number 2", "download second"),
            ("delete the 2nd one", "delete the second one"),
            ("第2个，下载", "第二个，下载"),
            ("Dune y también Metropolis", "Dune y Metropolis"),
            ("mira si hay Nosferatu", "busca Nosferatu"),
            ("oye, a ver si encuentras Nosferatu", "oye, busca Nosferatu"),
            ("see if there's Nosferatu", "busca Nosferatu"),
            ("看看有没有大都会", "搜索 大都会"),
            (
                "de Dark solo la temporada 2, bájala",
                "descarga la temporada 2 de Dark",
            ),
            ("párala un momento", "pausa la un momento"),
            ("¿me borras Zeta?", "¿me borra Zeta?"),
        ] {
            assert_eq!(sueltas(dicho), son, "{dicho}");
        }
        for igual in [
            "Busca El 2 de mayo",
            "Marea Baja",
            "One Punch Man 2",
            "descarga la 2 temporada",
            "la de 1080p",
            "Pamela",
        ] {
            assert_eq!(sueltas(igual), igual);
        }
    }

    #[test]
    fn a_cual_senala() {
        for (dicho, cual) in [
            ("la número 2, descárgala", Some(1)),
            ("quiero la segunda", Some(1)),
            ("el primero, bájalo", Some(0)),
            ("下载第二个", Some(1)),
            ("la primera temporada de Dark", None),
            ("la primera y la tercera", None),
            ("descárgame Dune", None),
        ] {
            assert_eq!(puesto(dicho), cual, "{dicho}");
        }
    }

    /// Una pregunta no cambia nada, lleve el verbo que lleve. Un favor, sí.
    #[test]
    fn una_pregunta_no_encarga_nada() {
        for pregunta in [
            "¿descargarla tarda mucho?",
            "¿descargarla ocupa mucho?",
            "¿bajar la segunda es buena idea?",
            "¿descarga rápido?",
            "¿me descarga bien con esta conexión?",
            "¿cuánto tarda en bajar?",
            "cuánto tarda en bajar la segunda",
            "cómo se borra Zeta",
            "¿se puede instalar Zeta?",
            "¿puedes con la de 4K si la descargo?",
            "so did you get it?",
            "does downloading it take long?",
            "will it delete Zeta?",
            "how long does it take to download",
            "下载要多久",
            "该下载哪个好",
            "为什么下载这么慢",
            "下载第一个要多久",
            "现在下载还是等一下",
            "descargarla ahora o luego, ¿tú qué dices?",
            "la descargo ahora o espero, ¿tú qué dices?",
            "descargar la primera o la segunda, ¿cuál es mejor?",
            "descargarla ahora o luego, tú qué dices",
            "download it now or later, what do you think?",
            "Zeta me sobra, ¿la borro?",
            "下载慢不慢",
            "¿la has descargado?",
            "¿la descargarías?",
            "¿dónde están las descargas?",
            "能下载吗？",
            "下载第一个会很慢吗",
            "¿merece la pena bajarla en 1080p?",
            "si quito Zeta se pierde algo?",
            "Si quito Zeta, ¿se pierde algo?",
            "¿me conviene descargar la segunda?",
            "¿puedo borrar Zeta?",
            "¿la descarga es segura?",
            "¿qué pasa si instalo Zeta?",
            "¿puedes decirme si merece la pena bajarla?",
            "is it worth downloading in 1080p?",
            "should I delete Zeta?",
            "if I remove Zeta, do I lose anything?",
            "can you tell me whether to delete Zeta?",
            "删除 Zeta 会丢失什么吗？",
            "值得下载1080p的吗？",
            "值得下载1080p的吗",
            "值不值得下载1080p的",
            "merece la pena bajarla en 1080p",
            "should I delete Zeta",
            "可以下载720p的吗？",
        ] {
            assert!(
                no_encarga_nada(pregunta),
                "{pregunta}: {}",
                lo_que_encarga(pregunta)
            );
        }
        for favor in [
            "¿me la descargas?",
            "¿puedes borrar Zeta?",
            "¿te importa quitar Zeta?",
            "¿me borras Zeta?",
            "¿la borras?",
            "descárgame Dune, ¿vale?",
            "descárgame Dune, vale?",
            "¿cuál es la mejor? Descárgala",
            "cuál es la mejor, descárgala",
            "bájame la segunda?",
            "Metropolis, ¿la descargas?",
            "quiero descargar Dune, ¿puede ser?",
            "不，还是搜索 Marea Baja 吧",
            "¿la descargas?",
            "¿la bajas?",
            "¿las descargas?",
            "¿me la pones a bajar?",
            "¿te importaría bajármela?",
            "¿puedes descargármela?",
            "could you please download it?",
            "麻烦下载第一个",
            "能帮我删掉它吗",
            "no sé cuál es mejor, descarga la primera",
            "¿qué sobra? tira lo que sobra",
            "can you delete Zeta?",
            "would you mind deleting Zeta?",
            "你能帮我下载它吗？",
            "能删除 Zeta 吗？",
            "可以下载第二个吗？",
            "borra Zeta",
        ] {
            assert!(!no_encarga_nada(favor), "{favor}");
        }
    }
}
