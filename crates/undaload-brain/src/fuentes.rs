//! Cuando se habla de una fuente: si va, si se la tiene puesta, o que algo que se ha buscado no sale. No es un título, y no se
//! busca. Se decide por cómo está dicho, sin preguntar al modelo: lo que conste de ella lo sabe la app, y él se lo inventaría.

use crate::assistant::strip_accents;

/// De qué se habla. Las fuentes van por su puesto en la lista que se dio.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Habla {
    /// Cómo está esa, o esas.
    ComoEsta(Vec<usize>),
    /// Cómo está una que no se tiene, con el nombre que le ha dado.
    NoEsta(String),
    /// Cómo van en general, o cuáles no contestan.
    Todas,
    /// Lo que se le ha enseñado no es lo que quería.
    NoEraEso,
    /// Ha buscado algo y no sale.
    NoSale {
        /// Dónde dice que está.
        en: Vec<usize>,
        /// Lo que buscaba, si lo dice.
        que: Option<String>,
    },
}

/// Con esto delante se pide otra cosa, y lo que sigue puede ser un título: «busca No me sale nada».
const PIDE: &[&str] = &[
    "busca",
    "buscame",
    "encuentrame",
    "localizame",
    "consigueme",
    "traeme",
    "dame",
    "baja",
    "bajame",
    "descarga",
    "descargame",
    "pon",
    "ponme",
    "quiero",
    "quisiera",
    "abre",
    "abreme",
    "apaga",
    "enciende",
    "activa",
    "desactiva",
    "quita",
    "anade",
    "borra",
    "usa",
    "avisame",
    "search",
    "find",
    "download",
    "play",
    "open",
    "add",
    "remove",
    "enable",
    "disable",
    "delete",
    "turn",
    "get",
    "watch",
];
/// Lo que se dice antes de pedir algo: «oye, busca…».
const LLAMA: &[&str] = &[
    "oye", "undine", "hola", "hey", "hi", "please", "porfa", "por", "favor",
];
/// «Quiero saber si va», «busca a ver si contesta».
const SALVO: &[&str] = &[
    " saber ",
    " a ver si ",
    " know if ",
    " know whether ",
    " see if ",
];
const PIDE_EN_CHINO: &[&str] = &[
    "搜索",
    "下载",
    "播放",
    "打开",
    "关闭",
    "添加",
    "删除",
    "帮我找",
    "帮我搜",
    "帮我下",
    "我想看",
    "我要看",
    "我想听",
    "我想玩",
];

/// Que ha buscado.
const HA_BUSCADO: &[&str] = &[
    " he buscado ",
    " busque ",
    " buscando ",
    " buscaba ",
    " busco ",
    " lo busco ",
    " he mirado ",
    " mi busqueda ",
    " la busqueda ",
    " i searched ",
    " i've searched ",
    " ive searched ",
    " i have searched ",
    " searching for ",
    " i looked for ",
    " i've looked for ",
    " i was looking for ",
    " i'm looking for ",
    " looking for ",
    " my search ",
];
const HA_BUSCADO_EN_CHINO: &[&str] = &[
    "搜了",
    "找了",
    "搜过",
    "找过",
    "搜索了",
    "搜索过",
    "我搜",
    "我找",
    "在找",
];

/// Que no está, dicho de una manera que solo se dice de lo que se busca.
const NO_SALE: &[&str] = &[
    " no lo encuentr",
    " no la encuentr",
    " no los encuentr",
    " no las encuentr",
    " no encuentr",
    " no me encuentr",
    " no me lo encuentr",
    " no me la encuentr",
    " no sale",
    " no me sale",
    " no salen",
    " no aparece",
    " no me aparece",
    " no da nada",
    " no me da nada",
    " no da ningun",
    " sin resultados",
    " ni rastro",
    " can't find",
    " cant find",
    " cannot find",
    " couldn't find",
    " could not find",
    " doesn't find",
    " does not find",
    " didn't find",
    " not finding",
    " no results",
    " doesn't show",
    " not showing",
    " doesn't come up",
    " isn't coming up",
    " didn't come up",
    " finds nothing",
    " found nothing",
    " gives nothing",
    " never finds",
];
/// Que no salió, contado después. Solo no basta: puede hablar de otra cosa.
const NO_SALIO: &[&str] = &[
    " no ha salido",
    " no me ha salido",
    " no salio",
    " no me salio",
    " no ha encontrado",
    " no has encontrado",
    " no me has encontrado",
    " no encontro",
    " no encontraste",
    " no aparecio",
    " no ha aparecido",
    " no me ha dado nada",
    " no dio nada",
    " no me dio nada",
    " no habia nada",
    " sigue sin salir",
    " sigue sin aparecer",
    " sigo sin encontrar",
    " no lo ves",
    " no la ves",
    " nothing came",
    " didn't get anything",
    " got nothing",
    " got no ",
    " didn't come",
    " didn't show",
    " can't you see",
    " can't you find",
    " can't see it",
    " don't you see",
    " still missing",
    " still can't",
    " still nothing",
];
/// Que habla de algo que ya se ha hecho, o pregunta por qué.
const DE_ANTES: &[&str] = &[
    " antes ",
    " ayer ",
    " hace un rato ",
    " hace un momento ",
    " la ultima ",
    " lo ultimo ",
    " la otra vez ",
    " otra vez ",
    " por que ",
    " como es que ",
    " como puede ser ",
    " earlier ",
    " before ",
    " just now ",
    " last time ",
    " last search ",
    " yesterday ",
    " again ",
    " why ",
    " how come ",
];
const DE_ANTES_EN_CHINO: &[&str] = &[
    "刚才",
    "刚刚",
    "上次",
    "之前",
    "昨天",
    "为什么",
    "怎么",
    "还是",
];

/// Que lo que se le ha enseñado no es lo que quería.
const NO_ERA_ESO: &[&str] = &[
    " no es lo que te ",
    " no es lo que yo ",
    " no es lo que quer",
    " no es lo que quier",
    " no es lo que busc",
    " no es lo que ped",
    " no es lo que he ",
    " no era lo que ",
    " no son los que ",
    " no son las que ",
    " no es eso ",
    " eso no es ",
    " esto no es ",
    " esa no es ",
    " ese no es ",
    " no era eso ",
    " no era ese ",
    " no era esa ",
    " no me vale ",
    " no me sirve ",
    " no me valen ",
    " no me sirven ",
    " te has equivocado",
    " te equivocas",
    " te has confundido",
    " no me has entendido",
    " no me entiendes ",
    " not what i ",
    " that's not it ",
    " thats not it ",
    " that's not the one ",
    " not the one i ",
    " this isn't what ",
    " that isn't what ",
    " isn't what i ",
    " wasn't what i ",
    " wrong one ",
    " you got it wrong",
    " you misunderstood",
    " porqueria",
    " menuda basura ",
    " vaya basura ",
    " una basura ",
    " es basura ",
    " son basura ",
    " basura de ",
    " nada que ver ",
    " no tiene que ver ",
    " no tienen que ver ",
    " poco que ver ",
    " no se parece",
    " vaya resultados ",
    " que resultados ",
    " malos resultados ",
    " resultados malos ",
    " garbage results ",
    " bad results ",
    " useless results ",
    " results are bad ",
    " results are useless ",
    " nothing to do with ",
];
const NO_ERA_ESO_EN_CHINO: &[&str] = &[
    "不是我要",
    "不是我想",
    "不是这个",
    "不是这些",
    "不是那个",
    "搞错了",
    "弄错了",
    "理解错",
    "不是我说的",
    "不相关",
    "没关系的结果",
    "乱七八糟",
    "结果不对",
];

/// Con esto y una fuente, lo que falla es ella; con lo de tenerlo o verlo, lo que se buscaba.
const NIEGA: &[&str] = &[" no ", " nunca ", " not ", " never ", "n't ", " cannot "];
const NIEGA_EN_CHINO: &[&str] = &["不", "没"];
const TENERLO: &[&str] = &[
    " tiene",
    " esta ",
    " estan ",
    " hay ",
    " sale",
    " salen",
    " da ",
    " ve ",
    " ves ",
    " encuentr",
    " muestra",
    " ensena",
    " has it",
    " have it",
    " has them",
    " have them",
    " see ",
    " find",
    " show",
    " there ",
    " giv",
    " anything ",
];
const TENERLO_EN_CHINO: &[&str] = &["有", "找", "搜", "看"];
/// Preguntar qué es, o el programa del mismo nombre en este Mac, no es hablar de buscar en ella.
const OTRA_COSA: &[&str] = &[
    " que es ",
    " qué es ",
    " quien es ",
    " what is ",
    " what's ",
    " who is ",
    " en mi mac ",
    " en este mac ",
    " on my mac ",
    " on this mac ",
    " instal",
    " abrir ",
    " open ",
    " cuenta ",
    " account ",
    " actualiz",
    " update",
];
const OTRA_COSA_EN_CHINO: &[&str] = &["是什么", "安装", "更新", "账号", "打开"];

/// Lo mismo, con palabras que solas no lo dicen: hace falta que haya buscado.
const NO_ESTA: &[&str] = &[
    " no esta",
    " no lo tiene",
    " no la tiene",
    " no lo da",
    " no hay ",
    " nada ",
    " no lo veo ",
    " no la veo ",
    " nothing ",
    " not there ",
    " isn't there ",
    " it's not ",
    " don't see it ",
];
const NO_SALE_EN_CHINO: &[&str] = &[
    "找不到",
    "没找到",
    "没有找到",
    "搜不到",
    "没搜到",
    "没有结果",
    "没结果",
    "不出来",
    "没出来",
    "没显示",
];

/// Que pregunta cómo está.
const COMO: &[&str] = &[
    " verifica",
    " comprueb",
    " comproba",
    " revisa",
    " mira si ",
    " mirar si ",
    " mira a ver ",
    " va bien",
    " van bien",
    " va mal",
    " van mal",
    " funciona",
    " no va ",
    " no van ",
    " si va ",
    " esta bien",
    " este bien",
    " estan bien",
    " esten bien",
    " esta mal",
    " correct",
    " rota",
    " roto",
    " caida",
    " caido",
    " contesta",
    " responde",
    " no carga",
    " encendida",
    " encendido",
    " activada",
    " activado",
    " activa ",
    " puesta",
    " puesto",
    " apagada",
    " apagado",
    " desactivada",
    " tienes ",
    " teneis ",
    " esta en la lista",
    " usas ",
    " buscas en ",
    " busca en ",
    " miras en ",
    " preguntas a ",
    " preguntado a ",
    " has mirado en ",
    " miraste en ",
    " has buscado en ",
    " buscaste en ",
    " has probado en ",
    " have you checked ",
    " did you check ",
    " have you looked ",
    " did you look ",
    " did you search ",
    " have you tried ",
    " did you try ",
    " que le pasa a ",
    " qué le pasa a ",
    " que pasa con ",
    " qué pasa con ",
    " que tal ",
    " qué tal ",
    " como va ",
    " como van ",
    " como esta ",
    " como estan ",
    " sigue viva",
    " falla",
    " check ",
    " verify ",
    " working",
    " works",
    " does it work",
    " work ",
    " down ",
    " broken",
    " respond",
    " answer",
    " alive",
    " ok ",
    " okay ",
    " fine ",
    " enabled",
    " turned on",
    " turned off",
    " do you have ",
    " do you use ",
    " do you search ",
    " do you look ",
    " what's wrong with ",
    " whats wrong with ",
    " what's up with ",
    " online ",
    " correct",
];
const COMO_EN_CHINO: &[&str] = &[
    "正常",
    "能用",
    "坏了",
    "没反应",
    "检查",
    "有没有",
    "开着",
    "挂了",
    "响应",
    "可用",
    "怎么了",
    "问题",
    "好用",
    "启用",
    "在用",
    "回应",
    "开启了",
    "打不开",
    "是不是",
    "查过",
    "搜过",
];

/// Que una web no se abra es de la conexión o del navegador, y no de buscar en ella.
const SU_PAGINA: &[&str] = &[" web ", " pagina ", " page ", " website ", " site "];
const SE_ABRE: &[&str] = &[" abre", " abrir", " carga", " open", " load"];

/// Lo que es suyo no se busca en las fuentes.
const LO_SUYO: &[&str] = &[
    " biblioteca",
    " mis descargas ",
    " en descargas ",
    " carpeta",
    " ajustes ",
    " la tele",
    " boton",
    " opcion",
    " puerto",
    " wifi ",
    " mi mac ",
    " en el mac ",
    " library ",
    " my downloads ",
    " folder",
    " settings ",
    " the tv ",
    " button",
    " this mac ",
    " my mac ",
];

/// Lo que se dice de algo sin decir cómo se llama.
const SIN_NOMBRE: &[&str] = &[
    "el",
    "la",
    "los",
    "las",
    "un",
    "una",
    "unos",
    "unas",
    "al",
    "algo",
    "lo",
    "de",
    "del",
    "eso",
    "esto",
    "esa",
    "ese",
    "aquello",
    "alguno",
    "alguna",
    "otro",
    "otra",
    "cosa",
    "cosas",
    "juego",
    "juegos",
    "jueguito",
    "peli",
    "pelis",
    "pelicula",
    "peliculas",
    "serie",
    "series",
    "libro",
    "libros",
    "disco",
    "discos",
    "cancion",
    "canciones",
    "programa",
    "programas",
    "app",
    "archivo",
    "titulo",
    "nombre",
    "muy",
    "mucho",
    "muchas",
    "varias",
    "veces",
    "mil",
    "ya",
    "antes",
    "ayer",
    "hoy",
    "ahora",
    "siempre",
    "tambien",
    "dos",
    "tres",
    "por",
    "todas",
    "todos",
    "partes",
    "sitios",
    "nada",
    "aqui",
    "ahi",
    "alli",
    "viejo",
    "vieja",
    "antiguo",
    "antigua",
    "conocido",
    "conocida",
    "concreto",
    "concreta",
    "tu",
    "mi",
    "the",
    "a",
    "an",
    "some",
    "my",
    "it",
    "that",
    "this",
    "one",
    "something",
    "anything",
    "game",
    "games",
    "movie",
    "movies",
    "film",
    "book",
    "books",
    "song",
    "songs",
    "album",
    "show",
    "thing",
    "stuff",
    "old",
    "everywhere",
    "for",
    "of",
    "again",
    "twice",
    "just",
    "file",
    "program",
    "que",
    "se",
    "called",
    "llamado",
    "llamada",
];
/// Donde acaba lo que se nombra.
const CORTA: &[&str] = &[
    "y", "e", "pero", "que", "porque", "aunque", "en", "no", "ni", "and", "but", "that", "which",
    "in", "on", "at", "from", "because", "though", "it", "with", "desde", "hace", "sin",
];

/// Palabras de una pregunta por una fuente, como mucho.
const LARGA: usize = 14;

fn es_chino(c: char) -> bool {
    matches!(c, '\u{3400}'..='\u{4dbf}' | '\u{4e00}'..='\u{9fff}')
}

/// En palabras llanas, con un espacio a cada lado. Lo chino va aparte de lo que no lo es. El apóstrofo se queda: «can't».
fn llanas(texto: &str) -> String {
    let mut fin = String::from(" ");
    let mut antes = ' ';
    for c in texto.replace('’', "'").to_lowercase().chars() {
        let c = if c.is_alphanumeric() || c == '\'' {
            c
        } else {
            ' '
        };
        if c != ' ' && antes != ' ' && es_chino(c) != es_chino(antes) {
            fin.push(' ');
        }
        if !(c == ' ' && fin.ends_with(' ')) {
            fin.push(c);
        }
        antes = c;
    }
    if !fin.ends_with(' ') {
        fin.push(' ');
    }
    // «Sí» contesta, «qué» pregunta: en lo demás la tilde no cuenta.
    fin.split(' ')
        .map(|p| match p {
            "qué" => p.to_owned(),
            _ => strip_accents(p),
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn lleva(texto: &str, trozos: &[&str]) -> bool {
    trozos.iter().any(|t| texto.contains(t))
}

/// «Nothing Came Before»: cada palabra con su mayúscula, como en una portada. Una queja no se escribe así.
fn escrito_como_titulo(peticion: &str) -> bool {
    let largas: Vec<&str> = peticion
        .split_whitespace()
        .map(|p| p.trim_matches(|c: char| !c.is_alphanumeric()))
        .filter(|p| p.chars().count() > 3)
        .collect();
    largas.len() > 1
        && largas
            .iter()
            .all(|p| p.starts_with(|c: char| c.is_uppercase()))
}

/// Algo de la app, de la tele o del sonido, y no de lo que se busca.
fn habla_de_lo_suyo(d: &str) -> bool {
    lleva(d, LO_SUYO)
        || lleva(
            d,
            &[
                " sonido",
                " imagen",
                " video ",
                " subtitul",
                " aviso",
                " ventana",
                " descarga",
                " sound",
                " picture",
                " window",
                " notification",
                " download",
            ],
        )
}

/// Las que se nombran ahí, por su puesto en `nombres`, donde cada una trae los suyos. En el orden en que se dicen.
#[must_use]
pub fn nombradas(peticion: &str, nombres: &[Vec<String>]) -> Vec<usize> {
    /// También son palabras corrientes: solo valen si se dice que es una fuente.
    const CORRIENTES: [&str; 5] = [" arte ", " met ", " sistemas ", " tiendas ", " rehechos "];
    let dicho = llanas(peticion);
    let mut son: Vec<(usize, usize, usize)> = Vec::new();
    for (i, suyos) in nombres.iter().enumerate() {
        let mejor = suyos
            .iter()
            .map(|n| llanas(n))
            .filter(|n| n.trim().chars().count() > 2)
            // En chino el nombre va pegado a lo demás.
            .map(|n| {
                if n.chars().any(es_chino) {
                    n.trim().to_owned()
                } else {
                    n
                }
            })
            .filter_map(|n| dicho.find(&n).map(|donde| (donde, n)))
            .filter(|(donde, n)| {
                let antes = &dicho[..*donde + usize::from(n.starts_with(' '))];
                !CORRIENTES.contains(&n.as_str())
                    || [" fuente ", " fuente de ", " source ", " 源 "]
                        .iter()
                        .any(|f| antes.ends_with(f))
            })
            .max_by_key(|(_, n)| n.len());
        if let Some((donde, n)) = mejor {
            son.push((donde, donde + n.len(), i));
        }
    }
    // «Homebrew Casks» no nombra también a Homebrew.
    let dentro = |a: &(usize, usize, usize)| {
        son.iter()
            .any(|b| b.0 <= a.0 && a.1 <= b.1 && b.1 - b.0 > a.1 - a.0)
    };
    let mut quedan: Vec<_> = son.iter().filter(|a| !dentro(a)).copied().collect();
    quedan.sort_unstable();
    quedan.into_iter().map(|(.., i)| i).collect()
}

/// De qué habla, si habla de fuentes o de algo que ha buscado y no sale. Nada si pide otra cosa.
#[must_use]
pub fn de_que_habla(peticion: &str, nombres: &[Vec<String>]) -> Option<Habla> {
    let d = llanas(peticion);
    let primera = d.split_whitespace().next()?;
    let pide = PIDE.contains(&primera)
        || PIDE_EN_CHINO
            .iter()
            .any(|p| peticion.trim_start().starts_with(p));
    if escrito_como_titulo(peticion) {
        return None;
    }
    let en = nombradas(peticion, nombres);
    if pide && !lleva(&d, SALVO) || en.is_empty() && lleva(&d, LO_SUYO) {
        return None;
    }
    let ha_buscado = lleva(&d, HA_BUSCADO) || lleva(peticion, HA_BUSCADO_EN_CHINO);
    let no_sale = lleva(&d, NO_SALE) || lleva(peticion, NO_SALE_EN_CHINO);
    let de_antes = lleva(&d, DE_ANTES) || lleva(peticion, DE_ANTES_EN_CHINO);
    let no_salio = no_sale || lleva(&d, NO_SALIO);
    let corta = d.split_whitespace().count() <= LARGA;
    if no_sale && (ha_buscado || !en.is_empty())
        || ha_buscado && lleva(&d, NO_ESTA)
        || no_salio && (de_antes || ha_buscado || !en.is_empty()) && corta && !habla_de_lo_suyo(&d)
    {
        let que = lo_que_buscaba(peticion, nombres);
        return Some(Habla::NoSale { en, que });
    }
    if en.is_empty() && corta && (lleva(&d, NO_ERA_ESO) || lleva(peticion, NO_ERA_ESO_EN_CHINO)) {
        return Some(Habla::NoEraEso);
    }
    let de_fuentes = lleva(&d, &[" fuentes ", " sources "]) || peticion.contains('源');
    if lleva(&d, SU_PAGINA) && lleva(&d, SE_ABRE) && !lleva(&d, &[" fuente ", " source "]) {
        return None;
    }
    let como = lleva(&d, COMO) || lleva(peticion, COMO_EN_CHINO);
    // «GitHub no tira», «I know GitHub has it, why don't you»: se nombra una y se dice que no.
    let niega = lleva(&d, NIEGA) || lleva(peticion, NIEGA_EN_CHINO);
    let otra_cosa = lleva(&d, OTRA_COSA) || lleva(peticion, OTRA_COSA_EN_CHINO);
    // «Libros de Gutenberg que no sean de poesía» pide, y dice cómo.
    let otra_cosa = otra_cosa
        || lleva(&d, &[" que no "])
            && !lleva(
                &d,
                &[
                    " dice que no ",
                    " que no hay ",
                    " que no esta",
                    " que no lo ",
                    " que no la ",
                    " que no sale",
                ],
            );
    if !en.is_empty() && niega && corta && !otra_cosa && !como {
        let tenerlo = lleva(&d, TENERLO) || lleva(peticion, TENERLO_EN_CHINO);
        return Some(if tenerlo {
            let que = lo_que_buscaba(peticion, nombres);
            Habla::NoSale { en, que }
        } else {
            Habla::ComoEsta(en)
        });
    }
    let cuales = de_fuentes
        && lleva(
            &d,
            &[" que fuentes ", " qué fuentes ", " cuales ", " which "],
        )
        || peticion.contains("哪些源");
    if !como && !(cuales && (no_sale || lleva(&d, &[" han ", " no ", " didn't ", " aren't "]))) {
        return None;
    }
    if !en.is_empty() {
        // Un encargo largo que la nombra de paso no pregunta por ella.
        let de_paso = !lleva(&d, &[" fuente ", " source "]) && d.split_whitespace().count() > LARGA;
        return (!de_paso).then_some(Habla::ComoEsta(en));
    }
    if let Some(nombre) = una_que_no_esta(peticion) {
        return Some(Habla::NoEsta(nombre));
    }
    de_fuentes.then_some(Habla::Todas)
}

/// Lo que se dice hablando con alguien, y casi nunca en un título: quien habla, a quién le habla y lo que ha pasado.
const HABLANDO: &[&str] = &[
    " buscado ",
    " buscabas ",
    " mirado ",
    " miras ",
    " encuentras ",
    " encuentra ",
    " me sale",
    " no sale",
    " sale nada ",
    " me pones ",
    " me aparec",
    " tendria ",
    " deberias ",
    " te pedi",
    " te dije",
    " te he dicho ",
    " lo que pido ",
    " resultados ",
    " seguro que ",
    " hace rato ",
    " ni siquiera ",
    " solo me ",
    " esta mal ",
    " que raro ",
    " i searched ",
    " you missed ",
    " you keep ",
    " you gave ",
    " you found ",
    " you should ",
    " giving me ",
    " gives me ",
    " shows me ",
    " showing me ",
    " how come ",
    " sigue sin ",
    " sigo sin ",
    " sin aparecer ",
    " sin salir ",
    " i asked for ",
    " i searched for ",
    " i'm looking for ",
    " i was looking for ",
    " keeps giving ",
    " keeps showing ",
    " shows up ",
    " has it ",
    " me salen ",
    " me sale ",
    " lo he buscado ",
    " he buscado ",
    " has puesto ",
    " me has ",
    " no lo tienes ",
    " no lo encuentr",
    " no la encuentr",
    " in german ",
    " in spanish ",
    " in english ",
    " en ingles ",
    " en español ",
    " no era ",
    " no es el ",
    " no es la ",
    " no es lo que ",
];
/// Lo mismo, pero que también dicen las canciones: «I want it that way», «Creo en ti». Solo cuenta si ya se venía buscando.
const PUEDE_SER_CANCION: &[&str] = &[
    " he ",
    " has ",
    " me ha",
    " te he ",
    " te has ",
    " lo he ",
    " busco ",
    " busque ",
    " buscando ",
    " encuentro ",
    " salen ",
    " sigue ",
    " sigo ",
    " estoy ",
    " estas ",
    " creo ",
    " pues ",
    " vaya ",
    " oye ",
    " porque ",
    " a mi ",
    " me dice",
    " me da ",
    " me dan ",
    " me das ",
    " deberia ",
    " podrias ",
    " puedes ",
    " tienes ",
    " quiero ",
    " queria ",
    " quisiera ",
    " un rato ",
    " otra vez ",
    " todavia ",
    " tampoco ",
    " no hay ",
    " si que ",
    " i've ",
    " i'm ",
    " i am ",
    " i was ",
    " i want ",
    " i need ",
    " i asked ",
    " i said ",
    " i told ",
    " can't ",
    " cannot ",
    " couldn't ",
    " doesn't ",
    " didn't ",
    " isn't ",
    " wasn't ",
    " aren't ",
    " won't ",
    " you're ",
    " you never ",
    " keeps ",
    " have it ",
    " results ",
    " still ",
    " please ",
    " actually ",
    " it's ",
    " that's ",
    " there's ",
    " what's ",
    " why is ",
    " why are ",
    " why do ",
    " why does ",
    " why did ",
];
/// Lo mismo en chino, donde no hay espacios.
const HABLANDO_EN_CHINO: &[&str] = &[
    "我要",
    "我想",
    "我在",
    "我搜",
    "我找",
    "我说",
    "给我",
    "帮我",
    "你给",
    "你找",
    "你搜",
    "怎么",
    "为什么",
    "是不是",
    "能不能",
    "有没有",
    "没有",
    "找不到",
    "搜不到",
    "结果",
    "还是",
    "刚才",
    "刚刚",
    "明明",
    "不了",
    "不对",
    "不行",
    "不是",
    "了吗",
    "吗",
    "吧",
    "呢",
    "都是",
    "这个",
    "那个",
    "版本",
];

/// «Encuéntrame La isla del tesoro» se ha llegado a buscar con el verbo delante.
pub(crate) fn sin_lo_que_pide(busca: &mut String, dicho: &str) {
    // «Dame veneno» es una canción: solo lo que no puede ser otra cosa.
    const VERBOS: &[&str] = &[
        "busca",
        "buscame",
        "encuentrame",
        "localizame",
        "consigueme",
        "descargame",
    ];
    if llanas(busca) != llanas(dicho) {
        return;
    }
    if let Some(queda) = crate::tema::para_buscar(busca).map(str::to_owned) {
        *busca = queda;
        return;
    }
    if let Some((primera, resto)) = busca.trim().split_once(char::is_whitespace)
        && VERBOS.contains(&llanas(primera).trim())
        && !resto.trim().is_empty()
    {
        *busca = resto.trim().to_owned();
    }
}

/// ¿Habla de cómo va lo que nombra, y no pide que se haga algo ni pregunta qué es? «Ábreme GitHub», «¿qué es Gutenberg?».
#[must_use]
pub fn habla_de_como_va(dicho: &str) -> bool {
    const PIDEN: &[&str] = &[
        " abrir ",
        " bajar ",
        " descargar ",
        " anadir ",
        " quitar ",
        " apagar ",
        " encender ",
        " buscar ",
        " busca ",
        " pon ",
        " anade ",
        " quita ",
        " entra ",
        " entrar ",
        " open ",
        " download ",
        " add ",
        " remove ",
        " search ",
        " que es ",
        " qué es ",
        " que son ",
        " qué son ",
        " quien ",
        " what is ",
        " what's ",
        " who ",
    ];
    const EN_CHINO: &[&str] = &["什么是", "是什么", "打开", "下载", "添加", "删除", "搜"];
    /// «I have it open on Wikisource» cuenta algo, y no pide que se abra.
    const CUENTAN: &[&str] = &[
        " it open ",
        " is open ",
        " page open ",
        " my search ",
        " the search ",
    ];
    let d = llanas(dicho);
    let d = CUENTAN.iter().fold(d, |d, c| d.replace(c, " "));
    let primera = d.split_whitespace().find(|p| !LLAMA.contains(p));
    !primera.is_some_and(|p| PIDE.contains(&p)) && !lleva(&d, PIDEN) && !lleva(dicho, EN_CHINO)
}

/// Con estas solas no se nombra nada: «esto no funciona ni a la de tres», «¿y dónde está lo que te he dicho?».
const NO_NOMBRAN: &[&str] = &[
    "y",
    "e",
    "o",
    "a",
    "de",
    "del",
    "al",
    "la",
    "el",
    "lo",
    "las",
    "los",
    "un",
    "una",
    "uno",
    "me",
    "te",
    "se",
    "le",
    "nos",
    "que",
    "cual",
    "donde",
    "como",
    "cuando",
    "por",
    "para",
    "con",
    "sin",
    "en",
    "ni",
    "no",
    "si",
    "ya",
    "ha",
    "he",
    "has",
    "han",
    "hay",
    "es",
    "son",
    "era",
    "fue",
    "esta",
    "estan",
    "este",
    "esto",
    "ese",
    "esa",
    "eso",
    "va",
    "van",
    "sale",
    "salen",
    "salir",
    "sigue",
    "siguen",
    "sirve",
    "funciona",
    "funcionan",
    "dicho",
    "pedido",
    "puesto",
    "buscado",
    "tampoco",
    "nada",
    "nunca",
    "siempre",
    "todavia",
    "aun",
    "otra",
    "otro",
    "vez",
    "veces",
    "mas",
    "menos",
    "mismo",
    "misma",
    "igual",
    "asi",
    "ahora",
    "hoy",
    "pero",
    "pues",
    "entonces",
    "porque",
    "tan",
    "tanto",
    "dos",
    "tres",
    "cuatro",
    "cien",
    "mil",
    "manera",
    "forma",
    "mal",
    "bien",
    "fatal",
    "roto",
    "rota",
    "vaya",
    "menudo",
    "menuda",
    "desastre",
    "asco",
    "cosa",
    "the",
    "an",
    "and",
    "it",
    "it's",
    "its",
    "this",
    "that",
    "that's",
    "these",
    "those",
    "there",
    "is",
    "isn't",
    "are",
    "aren't",
    "was",
    "not",
    "nothing",
    "works",
    "work",
    "working",
    "doesn't",
    "does",
    "do",
    "did",
    "didn't",
    "don't",
    "still",
    "again",
    "same",
    "at",
    "all",
    "what",
    "where",
    "where's",
    "why",
    "how",
    "i",
    "you",
    "my",
    "to",
    "of",
    "told",
    "said",
    "asked",
    "found",
    "comes",
    "up",
    "matter",
    "just",
    "even",
    "once",
    "times",
    "ever",
    "never",
    "anything",
    "broken",
    "bad",
    "wrong",
    "here",
    "show",
    "shows",
    "thing",
    "llevo",
    "llevamos",
    "llevas",
    "media",
    "medio",
    "hora",
    "horas",
    "rato",
    "minuto",
    "minutos",
    "dia",
    "dias",
    "todo",
    "toda",
    "todos",
    "todas",
    "aqui",
    "intentando",
    "intentado",
    "probado",
    "probando",
    "imposible",
    "harto",
    "harta",
    "encima",
    "been",
    "hour",
    "hours",
    "half",
    "minutes",
    "ages",
    "day",
    "for",
    "trying",
    "tried",
    "tired",
    "sick",
    "i've",
    "i'm",
    "keep",
    "keeps",
    "stuff",
    "empty",
    "nope",
    "useless",
    "have",
];
/// Y con alguna de estas, se queja.
const SE_QUEJA: &[&str] = &[
    "no",
    "ni",
    "nada",
    "nunca",
    "tampoco",
    "donde",
    "sin",
    "mal",
    "fatal",
    "igual",
    "mismo",
    "sigue",
    "siguen",
    "roto",
    "rota",
    "desastre",
    "asco",
    "not",
    "isn't",
    "doesn't",
    "didn't",
    "don't",
    "nothing",
    "never",
    "still",
    "same",
    "where",
    "where's",
    "broken",
    "bad",
    "wrong",
    "imposible",
    "harto",
    "harta",
    "tired",
    "sick",
    "empty",
    "nope",
    "useless",
];

/// ¿Se queja sin nombrar nada? Lo único de lo que puede hablar es de lo último que se ha hecho.
#[must_use]
pub fn se_queja_sin_nombrar_nada(dicho: &str) -> bool {
    let d = strip_accents(&llanas(dicho));
    let palabras: Vec<&str> = d.split_whitespace().collect();
    palabras.len() >= 3
        && palabras.iter().all(|p| NO_NOMBRAN.contains(p))
        && palabras.iter().any(|p| SE_QUEJA.contains(p))
        && habla_de_como_va(dicho)
}

/// ¿Pide algo, o pregunta qué es? Quien no hace ninguna de las dos cosas cuenta lo que le pasa.
#[must_use]
pub fn pide_algo(dicho: &str) -> bool {
    /// Como se pide sin mandar, y preguntar qué es.
    const TAMBIEN: &[&str] = &[
        " puedes ",
        " podrias ",
        " me puedes ",
        " quiero que ",
        " quisiera ",
        " me gustaria ",
        " can you ",
        " could you ",
        " would you ",
        " please ",
        " i want you ",
        " i'd like ",
        " que es ",
        " que son ",
        " quien es ",
        " what is ",
        " what's ",
        " what are ",
        " who is ",
    ];
    const EN_CHINO: &[&str] = &[
        "什么是",
        "是什么",
        "打开",
        "下载",
        "添加",
        "删除",
        "能不能帮",
        "请",
    ];
    /// «搜索引擎找不到» y «搜索不了» cuentan lo que pasa, y no mandan nada.
    const CUENTA: &[&str] = &[
        "引擎", "功能", "结果", "框", "栏", "记录", "速度", "列表", "了", "不", "没", "失败",
        "出错",
    ];
    let d = strip_accents(&llanas(dicho));
    let primera = d.split_whitespace().find(|p| !LLAMA.contains(p));
    primera.is_some_and(|p| PIDE.contains(&p))
        || lleva(&d, TAMBIEN)
        || lleva(dicho, EN_CHINO)
        || PIDE_EN_CHINO
            .iter()
            .filter_map(|p| dicho.trim_start().strip_prefix(p))
            .any(|resto| !CUENTA.iter().any(|c| resto.starts_with(c)))
}

/// ¿Encarga algo, lo pregunta o sigue con lo de antes? «¿Y la segunda parte?», «otra parecida», «en español». Quien no hace nada de eso
/// cuenta algo.
#[must_use]
pub fn encarga_o_pregunta(dicho: &str) -> bool {
    /// Querer es encargar, aunque no se mande.
    const QUIERE: &[&str] = &[
        " quiero ",
        " queria ",
        " prefiero ",
        " necesito ",
        " me apetece ",
        " mejor ",
        " a ver si ",
        " vamos a ",
        " i want ",
        " i need ",
        " i'd rather ",
        " i prefer ",
        " let's ",
        " how do ",
        " how can ",
        " how to ",
    ];
    /// «Lo que quiero no sale» lo cuenta.
    const NO_QUIERE: &[&str] = &[
        " lo que quiero ",
        " what i want ",
        " lo que necesito ",
        " what i need ",
    ];
    /// Con esto empieza lo que sigue a lo de antes, si es corto.
    const SIGUE: &[&str] = &[
        "la",
        "el",
        "las",
        "los",
        "esa",
        "ese",
        "eso",
        "otra",
        "otro",
        "otras",
        "otros",
        "en",
        "y",
        "e",
        "mas",
        "menos",
        "sin",
        "con",
        "pero",
        "ahora",
        "tambien",
        "solo",
        "de",
        "del",
        "algo",
        "una",
        "uno",
        "un",
        "unas",
        "unos",
        "the",
        "that",
        "those",
        "another",
        "other",
        "one",
        "in",
        "with",
        "without",
        "and",
        "but",
        "same",
        "more",
        "less",
        "something",
        "a",
        "an",
        "some",
    ];
    const VA: &[&str] = &[
        "sale",
        "salen",
        "va",
        "van",
        "funciona",
        "funcionan",
        "aparece",
        "aparecen",
        "esta",
        "estan",
        "se",
        "me",
        "carga",
        "cargan",
        "abre",
        "abren",
        "hay",
        "encuentro",
        "encuentra",
        "veo",
        "puedo",
        "deja",
        "suena",
        "oigo",
        "tiene",
    ];
    /// Más largo ya es contar algo.
    const CORTO: usize = 6;
    /// Una cosa cualquiera de las que se piden: «un juego de naves para mi sobrino».
    const UNA: &[&str] = &[
        "algo",
        "un",
        "una",
        "unos",
        "unas",
        "a",
        "an",
        "some",
        "something",
        "musica",
        "music",
    ];
    const LARGA: usize = 9;
    /// Mandar algo. Lo demás que se manda acaba en «me» o en «nos»: «recomiéndame», «enséñanos».
    const MANDA: &[&str] = &[
        "busco",
        "mira",
        "dime",
        "di",
        "recomienda",
        "muestra",
        "ensena",
        "cambia",
        "sigue",
        "para",
        "repite",
        "vuelve",
        "recommend",
        "suggest",
        "show",
        "tell",
        "give",
        "fetch",
        "bring",
        "grab",
        "make",
        "change",
        "try",
        "keep",
        "stop",
        "let",
    ];
    const PREGUNTA: &[&str] = &[
        "que", "cual", "cuales", "cuanto", "cuanta", "cuantos", "cuantas", "donde", "como", "why",
        "what", "which", "how", "can", "could", "do", "does", "is", "are",
    ];
    const EN_CHINO: &[&str] = &[
        "吗",
        "呢",
        "什么",
        "怎么",
        "为什么",
        "哪",
        "多少",
        "有没有",
        "能不能",
        "我要",
        "想要",
        "想看",
        "想听",
        "想玩",
        "想读",
        "想找",
        "推荐",
        "换",
        "给我",
        "帮我",
        "再来",
        "下一",
        "第二",
        "第一",
        "另一",
        "要",
    ];
    if dicho.contains(['?', '¿', '？']) || pide_algo(dicho) || entre_comillas(dicho).is_some() {
        return true;
    }
    if dicho.contains(es_chino) {
        let empieza = dicho
            .trim_start()
            .starts_with(['找', '搜', '来', '放', '听', '看']);
        return lleva(dicho, EN_CHINO) || empieza && !cuenta_un_problema(dicho);
    }
    let d = strip_accents(&llanas(dicho));
    let d = NO_QUIERE.iter().fold(d, |d, p| d.replace(p, " "));
    // «No, la de 1931» sigue igual que «la de 1931».
    let palabras: Vec<&str> = d
        .split_whitespace()
        .skip_while(|p| ["no", "nope", "si", "yes"].contains(p) || LLAMA.contains(p))
        .collect();
    let primera = palabras.first().copied().unwrap_or_default();
    // «Esa no, la de 1931» corrige. «La otra no sale» cuenta que no va.
    let va_mal = palabras.iter().any(|p| *p != "no" && FALLA.contains(p))
        || palabras
            .windows(2)
            .any(|v| v[0] == "no" && VA.contains(&v[1]));
    lleva(&d, QUIERE)
        || PREGUNTA.contains(&primera)
        || MANDA.contains(&primera)
        || primera.chars().count() > 5 && (primera.ends_with("me") || primera.ends_with("nos"))
        || palabras.len() <= CORTO && SIGUE.contains(&primera) && !va_mal
        || palabras.len() <= LARGA && UNA.contains(&primera) && !va_mal
}

/// ¿Añade una condición a lo que ya se ha buscado? «En catalán», «con subtítulos», «de 1962».
#[must_use]
pub fn anade_una_condicion(dicho: &str) -> bool {
    const EMPIEZA: &[&str] = &["en", "con", "de", "del", "in", "with", "from"];
    /// «En serio» y «de verdad» no añaden nada.
    const HECHAS: &[&str] = &[
        "serio",
        "fin",
        "verdad",
        "vano",
        "absoluto",
        "broma",
        "momento",
        "seriously",
        "vain",
        "fact",
        "general",
        "seguida",
        "nuevo",
        "repente",
        "todo",
        "all",
    ];
    const EN_CHINO: &[&str] = &["语", "文版", "配音", "字幕", "版的"];
    /// Más largo ya es contar algo.
    const CORTO: usize = 4;
    if cuenta_un_problema(dicho) {
        return false;
    }
    if dicho.contains(es_chino) {
        return dicho.chars().count() <= 8 && lleva(dicho, EN_CHINO);
    }
    let d = strip_accents(&llanas(dicho));
    let palabras: Vec<&str> = d.split_whitespace().collect();
    (2..=CORTO).contains(&palabras.len())
        && EMPIEZA.contains(&palabras[0])
        && !HECHAS.contains(&palabras[1])
}

/// Con esto se cuenta que algo va mal.
const FALLA: &[&str] = &[
    "no",
    "ni",
    "nada",
    "nunca",
    "tampoco",
    "sin",
    "mal",
    "peor",
    "fatal",
    "falla",
    "fallan",
    "fallo",
    "error",
    "errores",
    "falta",
    "faltan",
    "roto",
    "rota",
    "desaparecido",
    "desaparecieron",
    "desaparecio",
    "raro",
    "rara",
    "raros",
    "raras",
    "lento",
    "lenta",
    "corta",
    "cortes",
    "equivocado",
    "equivocada",
    "problema",
    "problemas",
    "not",
    "nothing",
    "never",
    "cannot",
    "wrong",
    "missing",
    "disappeared",
    "removed",
    "broken",
    "fails",
    "failing",
    "failed",
    "error",
    "errors",
    "random",
    "slow",
    "crash",
    "crashes",
    "weird",
    "bad",
    "issue",
    "issues",
    "problem",
    "problems",
    "stuck",
    "gone",
    "lost",
];

/// ¿Cuenta un problema? En los tres idiomas.
#[must_use]
pub fn cuenta_un_problema(dicho: &str) -> bool {
    const EN_CHINO: &[&str] = &["不", "没", "空", "错", "坏", "慢", "卡", "烂", "失败", "丢"];
    if dicho.contains(es_chino) {
        let d = ["有没有", "是不是", "能不能"]
            .iter()
            .fold(dicho.to_owned(), |d, p| d.replace(p, ""));
        return lleva(&d, EN_CHINO);
    }
    let d = strip_accents(&llanas(dicho));
    d.split_whitespace()
        .any(|p| FALLA.contains(&p) || p.ends_with("n't"))
}

/// ¿Es un cumplido, un saludo o una despedida? A eso se contesta como a cualquiera.
#[must_use]
pub fn es_cortesia(dicho: &str) -> bool {
    const SON: &[&str] = &[
        "gracias",
        "vale",
        "ok",
        "okay",
        "perfecto",
        "genial",
        "guay",
        "hola",
        "buenas",
        "buenos",
        "adios",
        "hasta",
        "encanta",
        "gusta",
        "gusto",
        "bonito",
        "bonita",
        "jaja",
        "jajaja",
        "dejalo",
        "olvidalo",
        "importa",
        "preocupes",
        "thanks",
        "thank",
        "hello",
        "bye",
        "love",
        "loved",
        "great",
        "nice",
        "awesome",
        "cool",
        "lol",
        "mind",
        "fine",
        "forget",
    ];
    const DUDOSAS: &[&str] = &[
        "vale", "ok", "okay", "fine", "great", "nice", "mind", "importa", "hasta",
    ];
    if dicho.contains(es_chino) {
        return lleva(
            dicho,
            &[
                "谢谢",
                "你好",
                "好的",
                "喜欢",
                "再见",
                "算了",
                "太好了",
                "哈哈",
            ],
        );
    }
    let d = strip_accents(&llanas(dicho));
    // «Is it ok?» pregunta, y no da las gracias.
    let pregunta = dicho.contains(['?', '？']);
    d.split_whitespace()
        .any(|p| SON.contains(&p) && !(pregunta && DUDOSAS.contains(&p)))
}

/// A un problema, ¿le pone una causa o un remedio que no constan? La red, los puertos, una licencia u otra app: la app no los ha mirado, y él
/// tampoco. Si de eso hablaba ella, o la app se lo ha contado (`sabe`), sí.
#[must_use]
pub fn se_inventa_la_causa(contesta: &str, dicho: &str, sabe: &str) -> bool {
    cuenta_un_problema(dicho) && (nombra_una_causa(contesta, dicho, sabe) || supone(contesta))
}

/// ¿Lo supone? «Suena a que», «sounds like».
fn supone(contesta: &str) -> bool {
    const SUPONE: &[&str] = &[
        " suena a que ",
        " parece que ",
        " probablemente ",
        " seguramente ",
        " puede que ",
        " puede ser que ",
        " sera que ",
        " sounds like ",
        " seems like ",
        " probably ",
        " might be ",
        " could be ",
        " may be ",
        " that's likely ",
    ];
    const SUPONE_EN_CHINO: &[&str] = &["可能是", "应该是", "通常是", "估计是", "大概是"];
    lleva(&strip_accents(&llanas(contesta)), SUPONE) || lleva(contesta, SUPONE_EN_CHINO)
}

/// Las causas y los remedios que nadie ha mirado, si no los ha nombrado ella ni los sabe la app.
fn nombra_una_causa(contesta: &str, dicho: &str, sabe: &str) -> bool {
    const CAUSAS: &[&str] = &[
        " dns",
        " puerto",
        " port ",
        " ports ",
        " router",
        " vpn ",
        " proxy",
        " cortafuegos",
        " firewall",
        " problema de red ",
        " problema de conexion ",
        " conectividad",
        " network issue",
        " network problem",
        " connectivity",
        " permisos de red ",
        " licencia",
        " licens",
        " region",
        " derechos de autor",
        " copyright",
        " catalogo",
        " catalog",
        " streaming",
        " tu cuenta ",
        " your account ",
        " cerrar sesion ",
        " sign out ",
        " signing out ",
        " signed out ",
        " sync",
        " sincroniz",
        " cable ",
        " usb ",
        " ajustes del sistema ",
        " system settings ",
        " servidor caido ",
        " server is down ",
        " actualizar macos ",
        " spotify ",
        " netflix ",
        " audible ",
        " kindle ",
        " itunes ",
        " apple music ",
        " youtube music ",
        " hbo ",
        " disney ",
    ];
    const EN_CHINO: &[&str] = &[
        "DNS",
        "端口",
        "路由器",
        "防火墙",
        "网络接口",
        "网络设置",
        "系统设置",
        "版权",
        "账号",
        "代理",
    ];
    let llano = |t: &str| strip_accents(&llanas(t));
    let (c, d, s) = (llano(contesta), llano(dicho), llano(sabe));
    let nueva = |p: &&&str| c.contains(**p) && !d.contains(**p) && !s.contains(**p);
    let en_chino = |p: &&&str| contesta.contains(**p) && !dicho.contains(**p);
    CAUSAS.iter().any(|p| nueva(&p)) || EN_CHINO.iter().any(|p| en_chino(&p))
}

/// ¿Dice algo de la app, de lo suyo o de la red que solo se sabe mirando? Preguntar no es decirlo, y con el número de una descarga delante ya
/// sale de lo que le ha contado la app.
#[must_use]
pub fn afirma_sin_mirar(contesta: &str, dicho: &str) -> bool {
    const SOBRE: &[&str] = &[
        " undaload ",
        " la app ",
        " la aplicacion ",
        " the app ",
        " en ajustes ",
        " in settings ",
        " tu archivo",
        " el archivo",
        " los archivos ",
        " your file",
        " the file",
        " tu descarga",
        " la descarga ",
        " las descargas ",
        " tus descargas ",
        " your download",
        " the download",
        " la fuente ",
        " las fuentes ",
        " the source",
        " tu biblioteca ",
        " la biblioteca ",
        " your library ",
        " the library ",
        " la busqueda ",
        " the search ",
        " tu red ",
        " la red ",
        " your network ",
        " the network ",
        " wifi ",
        " internet ",
    ];
    const EN_CHINO: &[&str] = &[
        "应用",
        "设置",
        "文件",
        "下载",
        "来源",
        "资料库",
        "搜索",
        "网络",
    ];
    if es_cortesia(dicho) || contesta.contains('#') {
        return false;
    }
    crate::dicho::frases(contesta).iter().any(|f| {
        let pregunta = f.trim_end().ends_with(['?', '？']);
        !pregunta && (lleva(&strip_accents(&llanas(f)), SOBRE) || lleva(f, EN_CHINO))
    })
}

/// ¿Es solo conversación? Ella no cuenta un problema ni habla de nada de aquí, y lo que se le contesta no afirma nada que haya que mirar: «hoy ha
/// llovido todo el día», «buenos días».
#[must_use]
pub fn solo_conversa(contesta: &str, dicho: &str) -> bool {
    /// Con esto empieza lo que nombra algo de la app o de lo que se busca en ella.
    const DE_AQUI: &[&str] = &[
        "sale",
        "salir",
        "aparec",
        "suena",
        "sonido",
        "oye",
        "carga",
        "abre",
        "abri",
        "baja",
        "descarg",
        "archivo",
        "peli",
        "video",
        "libro",
        "cancion",
        "disco",
        "musica",
        "serie",
        "juego",
        "busc",
        "encuentr",
        "encontr",
        "resultado",
        "app",
        "undaload",
        "ventana",
        "portada",
        "lista",
        "titulo",
        "file",
        "movie",
        "film",
        "book",
        "song",
        "music",
        "game",
        "play",
        "load",
        "open",
        "show",
        "search",
        "find",
        "found",
        "result",
        "download",
        "sound",
        "title",
        "mac",
        "novela",
        "bibliotec",
        "capitulo",
        "episodio",
        "temporada",
        "carpeta",
        "tele",
        "movil",
        "subtitulo",
        "audio",
        "imagen",
        "pantalla",
        "ordenador",
        "internet",
        "wifi",
        "conexion",
        "reproduc",
        "guard",
        "borr",
        "formate",
        "autor",
        "letra",
        "library",
        "librar",
        "episode",
        "season",
        "folder",
        "disk",
        "tv",
        "phone",
        "subtitle",
        "picture",
        "screen",
        "computer",
        "page",
        "playlist",
        "cover",
        "author",
        "chapter",
        "close",
        "crash",
        "delete",
        "save",
        "tarda",
        "tardan",
        "eternidad",
        "forever",
    ];
    const DE_AQUI_EN_CHINO: &[&str] = &[
        "出来",
        "显示",
        "下载",
        "播放",
        "书",
        "电影",
        "视频",
        "歌",
        "音乐",
        "游戏",
        "文件",
        "列表",
        "搜",
        "找",
        "打开",
        "封面",
        "歌词",
        "字幕",
        "屏幕",
        "手机",
        "电脑",
        "资料库",
        "作者",
        "退出",
        "连接",
    ];
    let d = strip_accents(&llanas(dicho));
    let de_aqui = lleva(dicho, DE_AQUI_EN_CHINO)
        || d.split_whitespace()
            .any(|p| DE_AQUI.iter().any(|a| p.starts_with(a)));
    !de_aqui
        && !cuenta_un_problema(dicho)
        && !afirma_sin_mirar(contesta, dicho)
        && !supone(contesta)
        && !nombra_una_causa(contesta, dicho, "")
        && !cuenta_la_busqueda(contesta)
        && !dice_que_lo_ensena(contesta)
        && !le_manda_algo(contesta)
}

/// ¿Le dice que haga algo? «Conéctalo», «prueba a reiniciar»: es un remedio, y nadie ha mirado qué pasa.
fn le_manda_algo(contesta: &str) -> bool {
    const MANDA: &[&str] = &[
        "prueba",
        "reinicia",
        "comprueba",
        "revisa",
        "conecta",
        "abre",
        "cierra",
        "instala",
        "actualiza",
        "asegurate",
        "ve",
        "try",
        "check",
        "restart",
        "reconnect",
        "connect",
        "make",
        "install",
        "update",
        "reinstall",
    ];
    crate::dicho::frases(contesta).iter().any(|f| {
        let f = strip_accents(&llanas(f));
        let Some(primera) = f.split_whitespace().next() else {
            return false;
        };
        let con_lo = ["alo", "ala", "alos", "alas", "elo", "ela", "elos", "elas"];
        MANDA.contains(&primera) || primera.len() > 5 && con_lo.iter().any(|a| primera.ends_with(a))
    }) || lleva(contesta, &["试试", "重启", "检查一下", "重新连接"])
}

/// ¿Habla de las fuentes? Cuántas hay, cuáles contestan y por qué no lo sabe la app.
#[must_use]
pub fn habla_de_las_fuentes(contesta: &str) -> bool {
    lleva(&strip_accents(&llanas(contesta)), &[" fuente", " source"])
        || lleva(contesta, &["来源", "片源"])
}

/// Sin las frases que hablan de cómo está hecho por dentro.
#[must_use]
pub fn sin_lo_de_dentro(contesta: &str, dicho: &str) -> String {
    let frases = crate::dicho::frases(contesta).into_iter();
    let quedan: String = frases.filter(|f| !habla_por_dentro(f, dicho)).collect();
    quedan.trim().to_owned()
}

/// ¿Habla de cómo está hecho por dentro? «Te lo he puesto en JSON» no le sirve a nadie, salvo que lo haya preguntado.
#[must_use]
pub fn habla_por_dentro(contesta: &str, dicho: &str) -> bool {
    const SUYO: &[&str] = &[
        " json",
        " prompt",
        " tool call",
        " function call",
        " llamada a la herramienta ",
        " mis instrucciones ",
        " my instructions ",
        " system message ",
        " mensaje de sistema ",
        " modelo de lenguaje ",
        " language model ",
        " el id ",
        " los ids ",
        " the id ",
        " su id ",
        " ningun id ",
        " mis herramientas ",
        " my tools ",
    ];
    const EN_CHINO: &[&str] = &["提示词", "系统消息", "语言模型", "工具调用", "我的工具"];
    let (c, d) = (
        strip_accents(&llanas(contesta)),
        strip_accents(&llanas(dicho)),
    );
    let nombra_una = || {
        // Solo los que no son palabras corrientes: «pausar» lo dice cualquiera, y «que_falla», no.
        let trozos = contesta.split(|c: char| !(c.is_alphanumeric() || c == '_'));
        trozos
            .filter(|t| t.contains('_') && !dicho.contains(t))
            .any(crate::agente::orden::es_una_herramienta)
    };
    SUYO.iter().any(|p| c.contains(p) && !d.contains(p))
        || nombra_una()
        || EN_CHINO
            .iter()
            .any(|p| contesta.contains(p) && !dicho.contains(p))
}

/// ¿Nombra una descarga por un número que no tiene? `hay` es cuántas son.
#[must_use]
pub fn nombra_una_que_no_hay(contesta: &str, hay: usize) -> bool {
    contesta.split('#').skip(1).any(|t| {
        let cifras: String = t.chars().take_while(char::is_ascii_digit).collect();
        cifras.parse::<usize>().is_ok_and(|n| n == 0 || n > hay)
    })
}

/// Lo que queda al quitar lo que dice de cómo acabó una búsqueda, de cómo están las fuentes y de quién tiene la culpa: esa cuenta la pone la
/// app.
#[must_use]
pub fn sin_la_cuenta(contesta: &str, dicho: &str) -> String {
    const DE_ELLAS: &[&str] = &[
        " fuente",
        " source",
        " resultado",
        " result ",
        " results ",
        " busque ",
        " he buscado ",
        " la busqueda ",
        " se ha intentado buscar ",
        " i searched ",
        " the search ",
    ];
    const EN_CHINO: &[&str] = &["个来源", "搜索结果", "个结果", "源没有"];
    let suya = |f: &String| {
        lleva(&strip_accents(&llanas(f)), DE_ELLAS)
            || lleva(f, EN_CHINO)
            || cuenta_la_busqueda(f)
            || nombra_una_causa(f, dicho, "")
    };
    // Un punto de una lista se queda entero o se va entero: a medias no hay quien lo lea.
    let es_punto = |l: &str| {
        let l = l.trim_start();
        let detras = l.trim_start_matches(|c: char| c.is_ascii_digit());
        l.starts_with(['•', '-', '*']) || detras.len() < l.len() && detras.starts_with(['.', ')'])
    };
    let lineas = contesta.lines().map(|l| {
        let frases = crate::dicho::frases(l);
        if es_punto(l) && frases.iter().any(suya) {
            return String::new();
        }
        frases.into_iter().filter(|f| !suya(f)).collect()
    });
    let mut quedan: Vec<String> = Vec::new();
    // Se mira desde el final: un encabezado sin nada debajo sobra.
    for l in lineas.collect::<Vec<String>>().into_iter().rev() {
        let encabeza = l.trim_end().ends_with(':');
        let debajo = quedan.iter().rev().find(|q| !q.trim().is_empty());
        if encabeza && debajo.is_none_or(|q| q.trim_end().ends_with(':'))
            || l.trim().is_empty() && debajo.is_none()
        {
            continue;
        }
        quedan.push(l);
    }
    quedan.reverse();
    let texto = quedan.join("\n");
    // Un «Qué ha pasado:» suelto no dice nada.
    let dice = texto
        .lines()
        .any(|l| l.split_whitespace().count() > 3 && !l.trim_end().ends_with(':'));
    if dice {
        texto.trim().to_owned()
    } else {
        String::new()
    }
}

/// ¿Lo que se va a buscar es solo un trozo de lo que cuenta? De «por más vueltas que le doy no da con ella» no se busca «vueltas que le doy».
#[must_use]
pub fn es_un_trozo(busca: &str, dicho: &str) -> bool {
    if encarga_o_pregunta(dicho) || !cuenta_un_problema(dicho) || escrito_como_titulo(dicho) {
        return false;
    }
    let (b, d) = (strip_accents(&llanas(busca)), strip_accents(&llanas(dicho)));
    let chinas = |t: &str| t.chars().filter(|c| es_chino(*c)).count();
    if chinas(dicho) > 0 {
        let (suyas, todas) = (chinas(busca), chinas(dicho));
        return suyas > 0 && busca.chars().all(|c| dicho.contains(c)) && suyas * 5 < todas * 4;
    }
    let (suyas, todas) = (b.split_whitespace().count(), d.split_whitespace().count());
    // Con su mayúscula en medio de la frase, es un nombre: «no encuentro Casablanca».
    let primera = busca.split_whitespace().next().unwrap_or_default();
    let nombre = primera.starts_with(char::is_uppercase)
        && dicho
            .split_whitespace()
            .skip(1)
            .any(|p| p.trim_matches(|c: char| !c.is_alphanumeric()) == primera);
    !nombre
        && todas >= 4
        && suyas < todas
        && b.split_whitespace().all(|p| d.contains(&format!(" {p} ")))
}

/// ¿Se queja sin decir de qué, justo después de buscar? «Llevo media hora y no hay manera». No depende de las palabras con que lo diga: basta
/// con que niegue algo, no pida nada y no nombre ni un título ni nada de lo que hay en su Mac.
#[must_use]
pub fn se_queja_de_lo_buscado(dicho: &str) -> bool {
    /// Habla de algo suyo, y no de lo que ha buscado.
    const SUYO: &[&str] = &[
        "descarga",
        "archivo",
        "carpeta",
        "video",
        "audio",
        "sonido",
        "subtitulo",
        "capitulo",
        "episodio",
        "temporada",
        "disco",
        "mac",
        "instal",
        "abre",
        "abrir",
        "oye",
        "suena",
        "ve ",
        "reproduc",
        "tele",
        "movil",
        "wifi",
        "internet",
        "conexion",
        "torrent",
        "emule",
        "puerto",
        "papelera",
        "biblioteca",
        "pantalla",
        "memoria",
        "boton",
        "ventana",
        "download",
        "file",
        "folder",
        "sound",
        "subtitle",
        "episode",
        "season",
        "disk",
        "install",
        "play",
        "phone",
        "screen",
        "connection",
        "library",
        "trash",
        "button",
        "window",
    ];
    /// Se despide, o lo deja.
    const LO_DEJA: &[&str] = &[
        "gracias",
        "vale",
        "ok",
        "okay",
        "perfecto",
        "genial",
        "dejalo",
        "olvidalo",
        "importa",
        "preocupes",
        "thanks",
        "thank",
        "mind",
        "fine",
        "great",
        "forget",
    ];
    const NIEGA_EN_CHINO: &[&str] = &["不", "没", "空"];
    const SUYO_EN_CHINO: &[&str] = &[
        "文件", "字幕", "声音", "视频", "下载", "电脑", "集", "季", "网络", "谢谢",
    ];
    if pide_algo(dicho)
        || entre_comillas(dicho).is_some()
        || dicho.contains(|c: char| c.is_ascii_digit())
    {
        return false;
    }
    if dicho.contains(es_chino) {
        // «有没有» pregunta si hay, y no niega nada.
        let d = ["有没有", "是不是", "能不能"]
            .iter()
            .fold(dicho.to_owned(), |d, p| d.replace(p, ""));
        return lleva(&d, NIEGA_EN_CHINO) && !lleva(&d, SUYO_EN_CHINO);
    }
    // Con una mayúscula por el medio, nombra algo.
    let nombra = dicho.split_whitespace().skip(1).any(|p| {
        p.chars().next().is_some_and(char::is_uppercase) && !p.starts_with("I'") && p != "I"
    });
    let d = strip_accents(&llanas(dicho));
    let palabras: Vec<&str> = d.split_whitespace().collect();
    let empieza = |lista: &[&str]| {
        palabras
            .iter()
            .any(|p| lista.iter().any(|l| p.starts_with(l)))
    };
    !nombra
        && palabras.len() >= 3
        && palabras
            .iter()
            .any(|p| SE_QUEJA.contains(p) || p.ends_with("n't"))
        && !empieza(SUYO)
        && !palabras.iter().any(|p| LO_DEJA.contains(p))
}

/// De las que han salido, cuál quiere, si solo dice eso: «no, la otra, la más vieja».
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PorAño {
    LaVieja,
    LaNueva,
}

/// ¿Corrige lo que ha salido diciendo solo si es más viejo o más nuevo? Esas palabras no son del título.
#[must_use]
pub fn la_quiere_por_año(dicho: &str) -> Option<PorAño> {
    const VIEJA: &[&str] = &[
        "vieja", "viejo", "antigua", "antiguo", "viejas", "viejos", "antiguas", "antiguos", "old",
        "older", "oldest",
    ];
    const NUEVA: &[&str] = &[
        "nueva",
        "nuevo",
        "reciente",
        "moderna",
        "moderno",
        "nuevas",
        "nuevos",
        "recientes",
        "new",
        "newer",
        "newest",
        "latest",
        "recent",
    ];
    const SENALA: &[&str] = &[
        "la", "el", "las", "los", "otra", "otro", "esa", "ese", "the", "one", "ones",
    ];
    const ADEMAS: &[&str] = &[
        "quiero", "queria", "version", "one", "ones", "want", "wanted", "other", "most", "more",
        "edicion",
    ];
    const EN_CHINO: &str = "不对是要想我那这个部本版的更最早旧老新一点了吧";
    let chinas: Vec<char> = dicho.chars().filter(|c| c.is_alphanumeric()).collect();
    if chinas.iter().any(|c| es_chino(*c)) {
        let solo = chinas.len() >= 3 && chinas.iter().all(|c| EN_CHINO.contains(*c));
        let lleva = |cual: &str| dicho.contains(|c: char| cual.contains(c));
        return match (solo, lleva("旧老早"), lleva("新")) {
            (true, true, false) => Some(PorAño::LaVieja),
            (true, false, true) => Some(PorAño::LaNueva),
            _ => None,
        };
    }
    let d = strip_accents(&llanas(dicho));
    let palabras: Vec<&str> = d.split_whitespace().collect();
    let dice = |lista: &[&str]| palabras.iter().any(|p| lista.contains(p));
    let vale = |p: &&str| {
        [NO_NOMBRAN, VIEJA, NUEVA, SENALA, ADEMAS]
            .iter()
            .any(|l| l.contains(p))
    };
    if dicho.contains('?') || !dice(SENALA) || !palabras.iter().all(vale) {
        return None;
    }
    match (dice(VIEJA), dice(NUEVA)) {
        (true, false) => Some(PorAño::LaVieja),
        (false, true) => Some(PorAño::LaNueva),
        _ => None,
    }
}

/// ¿Cuenta cómo ha acabado una búsqueda? Eso lo sabe la app, y él se ha llegado a inventar que no había nada.
#[must_use]
pub fn cuenta_la_busqueda(dicho: &str) -> bool {
    const CUENTA: &[&str] = &[
        " no encontro nada ",
        " no ha encontrado nada ",
        " no he encontrado nada ",
        " no se ha encontrado nada ",
        " no devolvio resultados ",
        " no devolvio nada ",
        " no ha devuelto ",
        " no dio resultados ",
        " no ha dado resultados ",
        " no hay resultados ",
        " no hubo resultados ",
        " no ha habido resultados ",
        " sin resultados ",
        " 0 resultados ",
        " cero resultados ",
        " ningun resultado ",
        " ninguna fuente ",
        " fuentes no ",
        " fuentes estan caidas ",
        " fuentes no estan ",
        " no han respondido ",
        " no estan respondiendo ",
        " sources aren't ",
        " sources are not ",
        " sources didn't ",
        " sources are down ",
        " no source ",
        " no salio nada ",
        " no ha salido nada ",
        " no aparecio en ninguna ",
        " no respondieron ",
        " didn't respond ",
        " did not respond ",
        " returned nothing ",
        " found nothing ",
        " didn't find anything ",
        " no results ",
        " 0 results ",
    ];
    lleva(&strip_accents(&llanas(dicho)), CUENTA)
        || lleva(
            dicho,
            &[
                "没有结果",
                "没有找到任何",
                "没找到任何",
                "没有搜到",
                "0 个结果",
            ],
        )
}

/// ¿Dice que lo está enseñando? Sin nada a la vista no es verdad.
#[must_use]
pub fn dice_que_lo_ensena(dicho: &str) -> bool {
    const ENSENA: &[&str] = &[
        " aqui lo tienes ",
        " aqui la tienes ",
        " aqui los tienes ",
        " aqui las tienes ",
        " ahi lo tienes ",
        " ahi la tienes ",
        " aqui esta ",
        " aqui estan ",
        " here it is ",
        " here they are ",
    ];
    lleva(&llanas(dicho), ENSENA) || lleva(dicho, &["在这里", "就在这"])
}

/// Si unas palabras son una frase dicha a alguien.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Frase {
    No,
    /// Lo es, o es el nombre de algo que se dice igual.
    Quiza,
    Si,
}

/// ¿Lo que se va a buscar es la frase entera de la persona, y habla con alguien en vez de nombrar algo? `busca` es lo que se
/// buscaría. No dice de qué se queja: solo que ahí no hay un título. Si pide que se busque, o lo pone entre comillas, vale lo que
/// ha dicho. Si es larga no hace falta más: así de largo no se llama casi nada, y si algo se llama así lo mira quien
/// pregunta.
#[must_use]
pub fn es_una_frase(dicho: &str, busca: &str) -> Frase {
    /// Con menos palabras no hay frase, y en chino, con menos letras.
    const PALABRAS: usize = 3;
    const LETRAS: usize = 5;
    let d = llanas(dicho);
    let palabras: Vec<&str> = d.split_whitespace().collect();
    let chinas = dicho.chars().filter(|c| es_chino(*c)).count();
    let primera = palabras.iter().find(|p| !LLAMA.contains(p));
    let pide = primera.is_some_and(|p| PIDE.contains(p))
        || PIDE_EN_CHINO
            .iter()
            .any(|p| dicho.trim_start().starts_with(p));
    // Un título entre comillas dentro de una frase larga es de lo que habla, y no todo lo que hay que buscar.
    let entre = entre_comillas(dicho)
        .is_some_and(|t| !es_larga(dicho) || t.chars().count() * 2 >= dicho.chars().count());
    if pide && !lleva(&d, SALVO) || entre || escrito_como_titulo(dicho) {
        return Frase::No;
    }
    // Lo que se dice sin contar lo corto, que al buscar se quita, está casi todo en lo que se buscaría.
    let q = llanas(busca);
    let largas: Vec<&&str> = palabras.iter().filter(|p| p.chars().count() > 3).collect();
    let estan = largas
        .iter()
        .filter(|p| q.contains(&format!(" {p} ")))
        .count();
    let entera = if chinas >= LETRAS {
        let suyas = busca.chars().filter(|c| es_chino(*c)).count();
        suyas * 3 >= chinas * 2
    } else {
        palabras.len() >= PALABRAS && estan * 3 >= largas.len() * 2 && estan > 0
    };
    if !entera {
        return Frase::No;
    }
    let pregunta = dicho.contains(['?', '¿', '？']);
    if es_larga(dicho) || lleva(&d, HABLANDO) || lleva(dicho, HABLANDO_EN_CHINO) {
        Frase::Si
    } else if lleva(&d, PUEDE_SER_CANCION) || pregunta {
        Frase::Quiza
    } else {
        Frase::No
    }
}

/// ¿Es más largo de lo que suele medir un título? Ocho palabras o más. El chino no las separa: cada una son 1,7 letras.
#[must_use]
pub fn es_larga(dicho: &str) -> bool {
    const PALABRAS: usize = 8;
    let d = llanas(dicho);
    let palabras = d.split_whitespace().filter(|p| !p.contains(es_chino));
    let chinas = dicho.chars().filter(|c| es_chino(*c)).count();
    palabras.count() * 17 + chinas * 10 >= PALABRAS * 17
}

/// ¿Contesta que sí o que no a lo que se le ha preguntado?
#[must_use]
pub fn si_o_no(texto: &str) -> Option<bool> {
    const SI: &[&str] = &[
        "si", "sip", "vale", "eso", "exacto", "correcto", "claro", "ese", "esa", "yes", "yeah",
        "yep", "right", "是", "对", "是的", "对的",
    ];
    const NO: &[&str] = &[
        "no", "nop", "que", "nope", "otra", "otro", "不", "不是", "不对",
    ];
    let d = llanas(texto);
    let palabras: Vec<&str> = d.split_whitespace().collect();
    if palabras.len() > 4 {
        return None;
    }
    match palabras.first() {
        Some(p) if NO.contains(p) => Some(false),
        Some(p) if SI.contains(p) => Some(true),
        _ => None,
    }
}

/// Cómo dice que se llama, sin lo de delante: «no, era Zak McKracken». Nada si no lo dice, o si es otra cosa.
#[must_use]
pub fn el_nombre_dicho(texto: &str) -> Option<String> {
    const SOBRA: &[&str] = &[
        "no", "si", "era", "es", "se", "llama", "llamaba", "titula", "buscaba", "busco", "otra",
        "otro", "cosa", "it", "was", "is", "it's", "called", "named", "nope", "yes", "i",
        "looking", "for", "eso", "pues", "creo", "que",
    ];
    /// Con más ya no es un título.
    const PALABRAS: usize = 9;
    if let Some(dicho) = entre_comillas(texto) {
        return Some(dicho);
    }
    let trozos: Vec<&str> = texto.split_whitespace().collect();
    if trozos.len() > PALABRAS || texto.contains(['?', '？']) {
        return None;
    }
    let sobra = |t: &&str| {
        let l = llanas(t);
        l.trim().is_empty() || SOBRA.contains(&l.trim())
    };
    let desde = trozos.iter().position(|t| !sobra(t))?;
    // «Busca otra cosa», «pon música»: ya no contesta a esto.
    if PIDE.contains(&llanas(trozos[desde]).trim())
        || PIDE_EN_CHINO.iter().any(|p| texto.trim().starts_with(p))
    {
        return None;
    }
    let nombre = trozos[desde..].join(" ");
    let nombre = nombre.trim_start_matches("不是").trim_start_matches("是");
    let nombre = nombre.trim_matches(|c: char| !c.is_alphanumeric());
    let vacio = nombre.is_empty() || ["不", "对", "不对", "对的"].contains(&nombre);
    (!vacio).then(|| nombre.to_owned())
}

/// Lo que va entre comillas, si va algo.
fn entre_comillas(texto: &str) -> Option<String> {
    const PARES: [(char, char); 7] = [
        ('«', '»'),
        ('“', '”'),
        ('"', '"'),
        ('《', '》'),
        ('「', '」'),
        ('‘', '’'),
        ('『', '』'),
    ];
    PARES.iter().find_map(|(abre, cierra)| {
        let desde = texto.find(*abre)? + abre.len_utf8();
        let hasta = desde + texto[desde..].find(*cierra)?;
        let dentro = texto[desde..hasta].trim();
        (!dentro.is_empty()).then(|| dentro.to_owned())
    })
}

/// Cómo se llama lo que buscaba, si lo ha dicho: «he buscado Nosferatu y no sale». De «un juego que sé que está» no se sabe.
fn lo_que_buscaba(peticion: &str, nombres: &[Vec<String>]) -> Option<String> {
    if let Some(dicho) = entre_comillas(peticion) {
        return Some(dicho);
    }
    if peticion.chars().any(es_chino) {
        return en_chino(peticion);
    }
    // Detrás de esto va lo que se buscaba.
    const DELANTE: &[&[&str]] = &[
        &["he", "buscado"],
        &["busque"],
        &["buscando"],
        &["buscaba"],
        &["busco"],
        &["searched", "for"],
        &["searching", "for"],
        &["looked", "for"],
        &["looking", "for"],
        &["searched"],
        &["no", "encuentra"],
        &["no", "encuentro"],
        &["no", "encuentras"],
        &["no", "me", "encuentra"],
        &["can't", "find"],
        &["cannot", "find"],
        &["couldn't", "find"],
        &["doesn't", "find"],
        &["didn't", "find"],
        &["not", "finding"],
        &["no", "sale"],
        &["no", "me", "sale"],
        &["no", "aparece"],
        &["no", "me", "aparece"],
    ];
    let trozos: Vec<&str> = peticion.split_whitespace().collect();
    let llano = |t: &str| llanas(t).trim().to_owned();
    let llanos: Vec<String> = trozos.iter().map(|t| llano(t)).collect();
    DELANTE.iter().find_map(|delante| {
        let i = llanos
            .windows(delante.len())
            .position(|v| v.iter().zip(*delante).all(|(a, b)| a == b))?;
        // Lo que se dice detrás de una coma ya es otra cosa.
        if trozos[i + delante.len() - 1].ends_with([',', '.', ';', ':', '!', '?']) {
            return None;
        }
        let mut suyo: Vec<&str> = Vec::new();
        for j in i + delante.len()..trozos.len() {
            let (t, l) = (trozos[j], llanos[j].as_str());
            if CORTA.contains(&l) && !(suyo.is_empty() && l == "it") {
                break;
            }
            suyo.push(t);
            if t.ends_with([',', '.', ';', ':', '!', '?']) {
                break;
            }
        }
        sin_lo_que_sobra(&suyo, nombres)
    })
}

/// ¿Es la frase, que sigue? «No encuentro canciones cuando las busco», «no encuentra absolutamente nada de lo que busco», «no me sale para verla».
/// Con mayúscula, vale lo que haya escrito.
fn no_es_un_nombre(suyo: &[&str]) -> bool {
    const EMPIEZA: &[&str] = &[
        "cuando", "aunque", "si", "porque", "pues", "ni", "mientras", "para", "por", "nada",
        "ningun", "ninguno", "ninguna", "casi", "en", "a", "al", "con", "sin", "when", "whenever",
        "if", "because", "although", "while", "to", "for", "nothing", "anything", "almost", "in",
        "on", "at", "with", "without",
    ];
    const ACABA: &[&str] = &[
        "lo", "la", "las", "los", "el", "de", "del", "que", "para", "por", "con", "en", "y", "o",
        "un", "una", "mi", "mis", "se", "me", "ni", "nada", "the", "of", "to", "for", "with", "in",
        "on", "and", "or", "a", "an", "my", "i", "what", "that", "nothing", "anything",
    ];
    let limpia = |t: &str| t.trim_matches(|c: char| !c.is_alphanumeric()).to_owned();
    let (Some(primera), Some(ultima)) = (suyo.first(), suyo.last()) else {
        return true;
    };
    let (primera, ultima) = (limpia(primera), strip_accents(&limpia(ultima)));
    !primera.starts_with(|c: char| c.is_uppercase() || c.is_ascii_digit())
        && (EMPIEZA.contains(&strip_accents(&primera).as_str())
            || primera.ends_with("mente")
            || ACABA.contains(&ultima.as_str()))
}

/// Sin artículos ni «el juego»; y nada, si con eso no queda un nombre.
fn sin_lo_que_sobra(suyo: &[&str], nombres: &[Vec<String>]) -> Option<String> {
    let llano = |t: &str| llanas(t).trim().to_owned();
    let vago = |t: &str| {
        let l = llano(t);
        l.is_empty() || SIN_NOMBRE.contains(&l.as_str())
    };
    // «Un juego de piratas» no dice cuál; «el juego de Tetris», sí.
    let uno = suyo.first().is_some_and(|t| {
        [
            "un",
            "una",
            "unos",
            "unas",
            "a",
            "an",
            "some",
            "algun",
            "alguna",
            "algo",
            "something",
        ]
        .contains(&llano(t).as_str())
    });
    let desde = suyo.iter().position(|t| !vago(t))?;
    if no_es_un_nombre(&suyo[desde..]) {
        return None;
    }
    let mayuscula = |t: &str| {
        t.trim_start_matches(|c: char| !c.is_alphanumeric())
            .starts_with(|c: char| c.is_uppercase() || c.is_ascii_digit())
    };
    if uno && !suyo[desde..].iter().any(|t| mayuscula(t)) {
        return None;
    }
    // «The Lost Vikings»: el artículo es suyo si va escrito como nombre.
    let desde = (0..desde)
        .find(|j| *j > 0 && mayuscula(suyo[*j]) || *j == 0 && desde == 1 && mayuscula(suyo[0]))
        .unwrap_or(desde);
    let nombre = suyo[desde..].join(" ");
    let nombre = nombre
        .trim_matches(|c: char| !c.is_alphanumeric())
        .to_owned();
    // «No encuentra Gutenberg» habla de la fuente, y no de un libro.
    let es_una = nombres
        .iter()
        .flatten()
        .any(|n| llanas(n) == llanas(&nombre));
    (!nombre.is_empty() && !es_una).then_some(nombre)
}

fn en_chino(peticion: &str) -> Option<String> {
    const DELANTE: [&str; 10] = [
        "搜索了",
        "搜索过",
        "搜了",
        "搜过",
        "找了",
        "找过",
        "找不到",
        "搜不到",
        "没找到",
        "在找",
    ];
    const VAGO: [&str; 12] = [
        "一个", "一款", "一本", "一部", "游戏", "电影", "东西", "书", "歌", "软件", "那个", "这个",
    ];
    /// Cuánto lleva buscando. Detrás puede ir el nombre: «找了半天红楼梦».
    const CUANTO: [&str; 9] = [
        "半天", "好久", "很久", "几天", "几次", "多次", "几遍", "小时", "分钟",
    ];
    /// Con esto sigue la frase, y no empieza un nombre: «找了老半天就算了».
    const SIGUE: [&str; 6] = ["就", "也", "还", "都", "才", "了"];
    DELANTE.iter().find_map(|d| {
        let suyo = &peticion[peticion.find(d)? + d.len()..];
        let hasta = [
            "，", ",", "。", "？", "?", "！", "但", "可是", "却", "找不", "没", "搜不", "在", "，",
        ]
        .iter()
        .filter_map(|c| suyo.find(c))
        .min()
        .unwrap_or(suyo.len());
        let suyo = &suyo[..hasta];
        let cuanto = CUANTO
            .iter()
            .filter_map(|c| Some(suyo.find(c)? + c.len()))
            .max();
        let suyo = &suyo[cuanto.unwrap_or(0)..];
        if cuanto.is_some() && SIGUE.iter().any(|p| suyo.starts_with(p)) {
            return None;
        }
        let queda = VAGO.iter().fold(suyo.to_owned(), |t, v| t.replace(v, ""));
        let queda = queda.trim_matches(|c: char| !c.is_alphanumeric() || c == '的' || c == '了');
        (queda.chars().count() > 1).then(|| queda.to_owned())
    })
}

/// «La fuente Tal»: cómo la llama, si no es ninguna de las que hay. Tiene que ir escrita como un nombre: «la fuente está rota» no
/// nombra nada.
fn una_que_no_esta(peticion: &str) -> Option<String> {
    let trozos: Vec<&str> = peticion.split_whitespace().collect();
    let i = trozos
        .iter()
        .position(|t| ["fuente", "source"].contains(&llanas(t).trim()))?;
    let resto = &trozos[i + 1..];
    let desde = resto
        .iter()
        .position(|t| !["de", "llamada", "called"].contains(&llanas(t).trim()))?;
    if let Some(dicho) = entre_comillas(&resto.join(" ")) {
        return Some(dicho);
    }
    let como_nombre = |t: &&&str| {
        let t = t.trim_matches(|c: char| !c.is_alphanumeric());
        t.contains('.') || t.starts_with(|c: char| c.is_uppercase() || c.is_ascii_digit())
    };
    let suyo: Vec<&str> = resto[desde..]
        .iter()
        .take_while(como_nombre)
        .copied()
        .collect();
    let nombre = suyo.join(" ");
    let nombre = nombre.trim_matches(|c: char| !c.is_alphanumeric());
    (!nombre.is_empty()).then(|| nombre.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_la_charla_se_le_contesta_y_a_lo_que_falla_no_se_le_supone_nada() {
        for (contesta, dicho) in [
            ("¡Buenos días! ¿Qué te apetece?", "good morning"),
            (
                "Pues buen día para quedarse en casa.",
                "hoy ha llovido todo el día",
            ),
            ("¡Gracias!", "eres un sol"),
            ("好好休息。", "今天好累"),
        ] {
            assert!(solo_conversa(contesta, dicho), "{dicho}");
        }
        for (contesta, dicho) in [
            ("Vaya.", "ahí sale entera y suena de lujo"),
            ("Vaya.", "las portadas están mal"),
            (
                "Probablemente es la hora.",
                "desde el lunes tarda una eternidad",
            ),
            (
                "Reinicia la app y ya está.",
                "desde el lunes tarda una eternidad",
            ),
            ("No hay resultados.", "hoy ha llovido todo el día"),
            ("Conéctalo.", "ayer se fue todo a la porra"),
            ("Vaya.", "ayer formateé el Mac y han volado mis novelas"),
            ("Vaya.", "it closes by itself every evening"),
        ] {
            assert!(!solo_conversa(contesta, dicho), "{dicho}: {contesta}");
        }
    }

    #[test]
    fn cuanto_lleva_buscando_no_es_lo_que_busca() {
        let busca = |d: &str| match de_que_habla(d, &[]) {
            Some(Habla::NoSale { que, .. }) => que,
            _ => None,
        };
        assert_eq!(busca("找了老半天就算了，还是找不到"), None);
        assert_eq!(busca("找了好几天也没有，搜不到"), None);
        assert_eq!(busca("搜了好久还搜不到"), None);
        assert_eq!(
            busca("找了半天红楼梦，还是找不到").as_deref(),
            Some("红楼梦")
        );
    }

    #[test]
    fn detras_de_no_encuentro_no_siempre_va_un_nombre() {
        let busca = |d: &str| match de_que_habla(d, &[]) {
            Some(Habla::NoSale { que, .. }) => que,
            _ => None,
        };
        assert_eq!(
            busca("a veces no encuentro canciones cuando las busco"),
            None
        );
        assert_eq!(busca("I can't find songs when I look for them"), None);
        assert_eq!(
            busca("no encuentra absolutamente nada de lo que le pido"),
            None
        );
        assert_eq!(
            busca("busco una serie y no me sale para ponerla, solo la foto"),
            None
        );
        assert_eq!(
            busca("casi todas las que busco con su nombre en gallego no me salen"),
            None
        );
        assert_eq!(
            busca("he buscado tetris y no sale").as_deref(),
            Some("tetris")
        );
        assert_eq!(
            busca("he buscado Cuando ruge la marabunta y no sale").as_deref(),
            Some("Cuando ruge la marabunta")
        );
    }

    #[test]
    fn al_quitar_la_cuenta_no_quedan_listas_a_medias() {
        let dicho = "no sale nada y lo he mirado todo";
        let contesta = "Qué queda hecho:\n• He buscado en dos fuentes.\n\nQué salida hay:\n1. Mirar otras fuentes.\n2. Rastrear más webs, que tarda más.\n3. Otra fuente.";
        assert_eq!(
            sin_la_cuenta(contesta, dicho),
            "Qué salida hay:\n\n2. Rastrear más webs, que tarda más."
        );
        assert_eq!(
            sin_la_cuenta("Qué ha pasado:\n1. No hay resultados.", dicho),
            ""
        );
    }

    #[test]
    fn lo_de_dentro_se_quita_y_lo_demas_se_queda() {
        let dicho = "el vídeo se queda en negro";
        let contesta = "He mirado tu Biblioteca. No consigo el id del archivo.\n¿Cuál es?";
        assert_eq!(
            sin_lo_de_dentro(contesta, dicho),
            "He mirado tu Biblioteca.\n¿Cuál es?"
        );
        assert_eq!(
            sin_lo_de_dentro("Con mis herramientas no llego.", dicho),
            ""
        );
        assert_eq!(
            sin_lo_de_dentro(
                "No se abre. Cuando termine de leer, llamo a que_falla para el vídeo.",
                dicho
            ),
            "No se abre."
        );
        // El nombre de un archivo también puede llevar una raya.
        let archivo = "Se llama que_falla_aqui.mkv.";
        assert_eq!(sin_lo_de_dentro(archivo, dicho), archivo);
        assert!(
            habla_de_las_fuentes("Tienes 0 fuentes.")
                && !habla_de_las_fuentes("Está en tu Biblioteca.")
        );
    }

    #[test]
    fn en_chino_la_misma_palabra_manda_o_cuenta() {
        for manda in ["搜索红楼梦", "下载 Blender", "播放音乐"] {
            assert!(pide_algo(manda), "{manda}");
        }
        for cuenta in ["搜索引擎找不到东西", "搜索不了", "播放没声音"] {
            assert!(!pide_algo(cuenta), "{cuenta}");
        }
    }

    #[test]
    fn una_condicion_nueva_no_es_una_queja() {
        for dicho in [
            "en catalán",
            "con subtítulos",
            "de 1962",
            "in Catalan",
            "with subtitles",
            "加泰罗尼亚语的",
        ] {
            assert!(anade_una_condicion(dicho), "{dicho}");
        }
        for dicho in [
            "en serio",
            "de nada",
            "de verdad",
            "con esa no va",
            "en mi casa no la tengo",
            "otra vez lo mismo",
            "语言不对",
        ] {
            assert!(!anade_una_condicion(dicho), "{dicho}");
        }
    }

    /// Dichas como habla la gente, en los tres idiomas, y otras que no hablan de esto. En cada línea, lo que se entiende.
    const DICHAS: &str = include_str!("../datos/dicho-de-fuentes.tsv");
    const IDS: [&str; 6] = [
        "gutenberg",
        "github",
        "scummvm",
        "inventada",
        "perdido",
        "met",
    ];

    fn nombres() -> Vec<Vec<String>> {
        [
            &["Proyecto Gutenberg", "Gutenberg", "古腾堡"][..],
            &["GitHub"],
            &["ScummVM"],
            &["Biblioteca Inventada"],
            &["Lost Forum"],
            &["Met"],
        ]
        .iter()
        .map(|suyos| suyos.iter().map(|n| (*n).to_owned()).collect())
        .collect()
    }

    fn entendido(dicho: &str) -> String {
        let cuales = |v: &[usize]| match v {
            [] => "-".to_owned(),
            _ => v.iter().map(|i| IDS[*i]).collect::<Vec<_>>().join(","),
        };
        match de_que_habla(dicho, &nombres()) {
            None => "-".to_owned(),
            Some(Habla::Todas) => "todas".to_owned(),
            Some(Habla::NoEraEso) => "noeraeso".to_owned(),
            Some(Habla::ComoEsta(v)) => format!("como {}", cuales(&v)),
            Some(Habla::NoEsta(nombre)) => format!("noesta {nombre}"),
            Some(Habla::NoSale { en, que }) => {
                let que = que.unwrap_or_else(|| "?".to_owned());
                format!("nosale {} {que}", cuales(&en))
            }
        }
    }

    #[test]
    fn una_queja_que_no_nombra_nada_no_es_un_encargo() {
        for queja in [
            "esto no funciona ni a la de tres",
            "¿y dónde está lo que te he dicho?",
            "sigue igual de mal",
            "vaya desastre, no sale nada",
            "llevo una hora y es imposible",
            "I've been trying for ages, still nothing",
            "it still doesn't work",
            "where is what I asked",
        ] {
            assert!(se_queja_sin_nombrar_nada(queja), "{queja}");
        }
        for otra in [
            "¿cuánto le queda a la ISO?",
            "el segundo capítulo no se oye",
            "gracias, así está bien",
            "no, busca otra cosa",
            "¿qué es esto?",
            "no",
            "la segunda",
        ] {
            assert!(!se_queja_sin_nombrar_nada(otra), "{otra}");
        }
    }

    /// Que no se vuelva muda es tan importante como que no se invente nada.
    #[test]
    fn un_encargo_o_una_pregunta_siguen_siendo_suyos() {
        for encargo in [
            "¿Y la tercera entrega?",
            "esa no, la de 1962",
            "recomiéndame una de naufragios",
            "un juego de granjas para mi portátil",
            "fetch me the newest Krita",
            "找王菲的歌",
            "otra por el estilo",
            "en catalán",
            "la primera",
            "no, la de Hitchcock",
            "algo más corto",
            "pero con subtítulos",
            "prefiero la larga",
            "necesito una para mañana",
            "cuánto ocupa",
            "another like that one",
            "the third one",
            "in Italian",
            "how do I change the folder",
            "I want the short version",
            "换成意大利语",
            "第二个",
            "有没有更短的",
        ] {
            assert!(encarga_o_pregunta(encargo), "{encargo}");
            assert!(!es_un_trozo("tercera", encargo), "{encargo}");
        }
        for cuenta in [
            "ayer formateé el Mac y han volado mis novelas",
            "las canciones salen con ruidos por el medio",
            "lo que quiero no está nunca",
            "la otra no sale",
            "my playlists vanished after I moved house",
            "the pages come out scrambled in every chapter I open",
            "歌词全是错的",
        ] {
            assert!(!encarga_o_pregunta(cuenta), "{cuenta}");
        }
        for amable in [
            "muchas gracias, maja",
            "me encanta esta peli",
            "that was great",
            "太好了，谢谢",
        ] {
            assert!(es_cortesia(amable), "{amable}");
        }
    }

    #[test]
    fn a_un_problema_no_se_le_pone_una_causa_que_no_consta() {
        let raro = "se me ha quedado raro el catálogo de pelis";
        for (dicho, contesta) in [
            ("los libros salen con errores", "Prueba a cambiar el DNS."),
            (
                "no me carga ninguna portada",
                "Seguramente es la licencia de tu país.",
            ),
            ("my songs are missing", "Sounds like Audible removed them."),
            ("歌单丢了", "这可能是网络接口的问题。"),
        ] {
            assert!(se_inventa_la_causa(contesta, dicho, ""), "{contesta}");
        }
        for (dicho, contesta, sabe) in [
            // Lo ha dicho ella, o lo sabe la app.
            (
                "no se me abren los puertos",
                "Los puertos se abren desde Ajustes.",
                "",
            ),
            (
                "va fatal de lento",
                "Tienes los puertos cerrados.",
                "puertos: cerrados",
            ),
            // Pregunta, no supone.
            (
                "no me carga ninguna portada",
                "¿En qué pantalla te pasa?",
                "",
            ),
            // No es un problema.
            (
                "¿cómo protejo el Mac?",
                "Con el cortafuegos, en Ajustes del Sistema.",
                "",
            ),
        ] {
            assert!(!se_inventa_la_causa(contesta, dicho, sabe), "{contesta}");
        }
        assert!(!se_inventa_la_causa(
            "El catálogo se rehace solo.",
            raro,
            ""
        ));
    }

    #[test]
    fn de_como_esta_hecho_no_habla_si_no_se_lo_preguntan() {
        assert!(habla_por_dentro(
            "Ya te lo he puesto en JSON.",
            "calla un rato"
        ));
        assert!(!habla_por_dentro(
            "JSON es un formato de texto.",
            "¿qué es JSON?"
        ));
        assert!(nombra_una_que_no_hay("¿La #1 o la #2?", 0));
        assert!(!nombra_una_que_no_hay("¿La #1 o la #2?", 2));
    }

    #[test]
    fn la_cuenta_de_una_busqueda_se_quita_y_lo_demas_se_queda() {
        let dicho = "Te faltan los episodios 3 y 7 de la segunda temporada. De 9 fuentes, 8 no respondieron.";
        assert_eq!(
            sin_la_cuenta(dicho, "¿cuáles me faltan?"),
            "Te faltan los episodios 3 y 7 de la segunda temporada."
        );
        assert_eq!(
            sin_la_cuenta(
                "Qué ha pasado:\nBusqué dos veces y no salió nada. Será cosa del router.",
                ""
            ),
            ""
        );
    }

    #[test]
    fn un_trozo_de_lo_que_cuenta_no_se_busca() {
        for (busca, dicho) in [
            (
                "de ninguna forma",
                "no me la enseña de ninguna forma que yo sepa",
            ),
            ("solo el trailer", "falla siempre y solo el trailer se deja"),
            ("老师都", "这里连老师都说找不到的书太多"),
        ] {
            assert!(es_un_trozo(busca, dicho), "{dicho}");
        }
        for (busca, dicho) in [
            ("Casablanca", "no encuentro Casablanca por ninguna parte"),
            (
                "No es bueno que el hombre esté solo",
                "No es bueno que el hombre esté solo",
            ),
            ("vampiros", "esa no, quiero otra de vampiros"),
            ("不能说的秘密", "不能说的秘密"),
        ] {
            assert!(!es_un_trozo(busca, dicho), "{dicho}");
        }
    }

    /// Lo que cuenta es que se queje y no diga de qué: con otras palabras es lo mismo.
    #[test]
    fn quejarse_sin_decir_de_que_es_hablar_de_lo_buscado() {
        for queja in [
            "llevo media hora y no hay manera",
            "madre mía, ni con lupa aparece esto",
            "menudo rollo, siempre igual y nunca acierta",
            "me tenéis frito, esto no tira",
            "honestly this never works for me",
            "I've tried everything and it won't show",
            "试了好几遍都不行",
        ] {
            assert!(se_queja_de_lo_buscado(queja), "{queja}");
        }
        for otra in [
            "busca otra vez, que no lo veo",
            "¿puedes mirar por qué no va?",
            "el segundo capítulo no se oye",
            "no se abre el archivo",
            "no, gracias, ya está",
            "no era esa, era la de Kubrick",
            "no, la de 1931",
            "never mind",
            "字幕不对",
            "算了，谢谢，不用了",
            "ponme algo sin violencia",
            "有没有关于鲸鱼的书",
        ] {
            assert!(!se_queja_de_lo_buscado(otra), "{otra}");
        }
    }

    #[test]
    fn se_sabe_si_pide_algo_de_una_fuente_o_cuenta_lo_que_le_pasa() {
        for cuenta in [
            "I literally opened it on Zenodo a minute ago",
            "en Zenodo le di a descargar y ahí estaba",
            "我在 Zenodo 上看到了",
        ] {
            assert!(!pide_algo(cuenta), "{cuenta}");
        }
        for pide in [
            "ábreme la web de Zenodo",
            "¿qué es Zenodo?",
            "can you open Zenodo",
            "¿me puedes quitar Zenodo?",
            "打开 Zenodo",
        ] {
            assert!(pide_algo(pide), "{pide}");
        }
    }

    #[test]
    fn la_mas_vieja_no_es_parte_del_titulo() {
        for (dicho, cual) in [
            ("no, la otra, la más vieja", Some(PorAño::LaVieja)),
            ("esa no, quiero la antigua", Some(PorAño::LaVieja)),
            ("the older one", Some(PorAño::LaVieja)),
            ("no, the newest one", Some(PorAño::LaNueva)),
            ("la versión más reciente", Some(PorAño::LaNueva)),
            ("不对，要老的那个", Some(PorAño::LaVieja)),
            ("我要新版的", Some(PorAño::LaNueva)),
            // Nombran algo, o piden otra cosa.
            ("El viejo y el mar", None),
            ("la nueva de Almodóvar", None),
            ("algo nuevo", None),
            ("¿cuál es la más nueva?", None),
            ("我想看新的电影", None),
            ("老友记", None),
        ] {
            assert_eq!(la_quiere_por_año(dicho), cual, "{dicho}");
        }
    }

    #[test]
    fn se_ve_si_cuenta_como_acabo_la_busqueda() {
        assert!(cuenta_la_busqueda("La búsqueda no encontró nada."));
        assert!(cuenta_la_busqueda("Lo siento, no hay resultados para eso."));
        assert!(cuenta_la_busqueda("I looked and found nothing."));
        assert!(cuenta_la_busqueda(
            "Lo que pasa es que 5 de 6 fuentes no están respondiendo."
        ));
        assert!(!cuenta_la_busqueda("No hay descargas en marcha."));
        assert!(!cuenta_la_busqueda(
            "No he encontrado subtítulos en chino para esa."
        ));
    }

    #[test]
    fn una_queja_no_es_un_titulo_y_un_titulo_no_es_una_queja() {
        let mal: Vec<String> = DICHAS
            .lines()
            .map(|l| l.split_once('\t').expect("dos columnas"))
            .filter(|(dicho, es)| entendido(dicho) != *es)
            .map(|(dicho, es)| format!("{dicho}: {}, y es {es}", entendido(dicho)))
            .collect();
        assert!(mal.is_empty(), "{mal:#?}");
    }

    /// Lo que las reglas no entienden acaba en una pregunta, y no en una búsqueda de la frase entera.
    #[test]
    fn una_frase_entera_no_se_busca_como_un_titulo() {
        for dicho in [
            "llevo un rato con esto y sigue sin aparecer",
            "solo me salen cosas en inglés",
            "está mal, ese libro no es el de Cervantes",
            "vaya porquería de resultados",
            "you missed the audiobook, LibriVox has it",
            "pues me has puesto uno que no conozco de nada",
            "why is everything here in German",
            "怎么都是英文的",
        ] {
            assert_ne!(es_una_frase(dicho, dicho), Frase::No, "{dicho}");
        }
        // Tal como la dejaría una búsqueda a ciegas, sin lo corto.
        let dicho = "pero he buscado un juego que sé que está en X y no lo encuentra";
        let busca = "pero buscado juego que está encuentra";
        assert_eq!(es_una_frase(dicho, busca), Frase::Si);
        // Esto también lo dice una canción: solo cuenta si ya se venía buscando.
        for dicho in ["i want it that way", "creo en ti", "puedes contar conmigo"] {
            assert_eq!(es_una_frase(dicho, dicho), Frase::Quiza, "{dicho}");
        }
        // El modelo ha sacado el título de la frase: se busca.
        let dicho = "oye, creo que quiero ver Nosferatu";
        assert_eq!(es_una_frase(dicho, "Nosferatu"), Frase::No);
        for titulo in [
            "Nada nuevo en el frente",
            "Where the Wild Things Are",
            "No es país para viejos",
            "I Know What You Did Last Summer",
            "busca ¿Quién engañó a Roger Rabbit?",
            "«Porque esta es mi primera vida»",
            "帮我找《西游记》",
            "西游记",
            "el señor de los anillos",
        ] {
            assert_eq!(es_una_frase(titulo, titulo), Frase::No, "{titulo}");
        }
    }

    /// Sin mirar qué dice: una frase así de larga no se busca entera, salvo que se pida.
    #[test]
    fn una_frase_larga_tampoco_se_busca_entera() {
        for dicho in [
            "ayer había doce capítulos y hoy la lista acaba en el cuarto",
            "every single link here takes me to a page about shoes",
            "昨天还有十二集今天列表里只剩四集",
            "昨天《西游记》还有十二集今天列表里只剩四集",
        ] {
            assert!(es_larga(dicho), "{dicho}");
            assert_eq!(es_una_frase(dicho, dicho), Frase::Si, "{dicho}");
            // Lo que se ha sacado de ella sí.
            assert_eq!(es_una_frase(dicho, "Nosferatu"), Frase::No, "{dicho}");
        }
        for dicho in [
            "busca el hombre que confundió a su mujer con un sombrero",
            "oye, busca el hombre que confundió a su mujer con un sombrero",
            "«el hombre que confundió a su mujer con un sombrero»",
            "find the curious incident of the dog in the night time",
            "帮我找昨天还有十二集今天列表里只剩四集",
        ] {
            assert_eq!(es_una_frase(dicho, dicho), Frase::No, "{dicho}");
        }
        for corto in ["el señor de los anillos", "银河系漫游指南", ""] {
            assert!(!es_larga(corto), "{corto}");
        }
    }

    #[test]
    fn se_sabe_si_habla_de_como_va_o_pide_algo() {
        for si in [
            "si voy a la web de Gutenberg sí que me sale",
            "pero si está ahí, lo estoy viendo en GitHub",
            "¿LibriVox sigue viva?",
            "LibriVox 上明明有",
        ] {
            assert!(habla_de_como_va(si), "{si}");
        }
        assert!(habla_de_como_va("I've got it open on Zenodo right now"));
        assert!(!habla_de_como_va("can you open Zenodo"));
        for no in [
            "ábreme GitHub",
            "oye, busca Loom en ScummVM",
            "¿puedes abrir la web de Gutenberg?",
            "¿qué es Gutenberg?",
            "what is LibriVox?",
            "打开 GitHub",
        ] {
            assert!(!habla_de_como_va(no), "{no}");
        }
        for (dicho, si) in [
            ("Aquí lo tienes, en la parte de arriba de la app.", true),
            ("Here it is.", true),
            ("Aquí tienes cómo se hace: abre Vista Previa.", false),
            ("No lo sé.", false),
        ] {
            assert_eq!(dice_que_lo_ensena(dicho), si, "{dicho}");
        }
    }

    #[test]
    fn lo_que_se_pide_no_se_busca_con_el_verbo() {
        for (dicho, busca, queda) in [
            (
                "encuéntrame La isla del tesoro",
                "encuéntrame La isla del tesoro",
                "La isla del tesoro",
            ),
            ("busca Dune", "Dune", "Dune"),
            ("Dame veneno", "Dame veneno", "Dame veneno"),
            (
                "La isla del tesoro",
                "La isla del tesoro",
                "La isla del tesoro",
            ),
        ] {
            let mut suyo = busca.to_owned();
            sin_lo_que_pide(&mut suyo, dicho);
            assert_eq!(suyo, queda);
        }
        let largo = "encuéntrame La vuelta al mundo en ochenta días en audio";
        assert_eq!(es_una_frase(largo, largo), Frase::No);
    }

    #[test]
    fn se_entiende_lo_que_se_contesta_a_si_era_eso() {
        for (dicho, si, nombre) in [
            ("sí", Some(true), None),
            ("sí, eso", Some(true), None),
            ("no", Some(false), None),
            ("no, era Zak McKracken", Some(false), Some("Zak McKracken")),
            ("Zak McKracken", None, Some("Zak McKracken")),
            ("se llama «El faro»", None, Some("El faro")),
            ("it was called Loom", None, Some("Loom")),
            ("yes", Some(true), None),
            ("不对", Some(false), None),
            ("是", Some(true), None),
            ("busca otra cosa", None, None),
            ("¿qué tiempo hace?", None, None),
        ] {
            assert_eq!(si_o_no(dicho), si, "{dicho}");
            assert_eq!(el_nombre_dicho(dicho).as_deref(), nombre, "{dicho}");
        }
    }
}
