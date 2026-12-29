//! Los límites que pone la persona al pedir algo: «no borres nada», «como mucho cinco», «de menos de 2 GB», «solo los
//! EPUB». Los que la app sabe medir los hace cumplir ella, diga lo que diga el modelo. De los demás («solo si no hay otra»)
//! se sabe que están, y entonces no se da nada por encargado: se pregunta.

use std::collections::BTreeSet;

use regex::Regex;

use crate::assistant::strip_accents;

/// Una expresión que se prepara una vez.
macro_rules! busca {
    ($t:expr) => {{
        static R: ::std::sync::LazyLock<::regex::Regex> =
            ::std::sync::LazyLock::new(|| ::regex::Regex::new($t).expect("se entiende"));
        &*R
    }};
}
pub(crate) use busca;

/// Lo que se puede hacer con algo, para prohibirlo o para que se pregunte.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Accion {
    Bajar,
    Instalar,
    Tirar,
    Convertir,
    Mover,
    Renombrar,
    Abrir,
    /// Cualquier cosa que cambie algo.
    Todo,
}

/// Lo que ha puesto de límite.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Topes {
    /// Eso, nada: «no borres nada», «todo menos instalar».
    pub no: BTreeSet<Accion>,
    /// Eso, preguntando antes, aunque lo haya dejado todo encargado.
    pub pregunta: BTreeSet<Accion>,
    /// Eso, no con lo que nombra ahí: «no borres Charada».
    pub menos: Vec<(Accion, String)>,
    /// Cuántas cosas se bajan como mucho, y si es en cada búsqueda.
    pub cuantas: Option<(usize, bool)>,
    /// Cuánto puede ocupar, y si es entre todas.
    pub bytes: Option<(u64, bool)>,
    /// Solo de estos formatos.
    pub solo: Vec<&'static str>,
    /// De estos formatos, no.
    pub fuera: Vec<&'static str>,
    /// Ha puesto algún límite que la app no sabe medir.
    pub sin_medir: bool,
    /// Cuál, con sus palabras: si por él se pregunta algo, se le dice.
    pub cual: Option<String>,
}

/// Cómo se dice cada cosa cuando se prohíbe: en español y en inglés, la palabra entera; en chino, un trozo.
const ACCIONES: &[(Accion, &[&str], &[&str])] = &[
    (
        Accion::Bajar,
        &[
            "bajes",
            "descargues",
            "bajar",
            "descargar",
            "bajando",
            "descargando",
            "bajarla",
            "bajarlas",
            "bajarlo",
            "bajarlos",
            "download",
            "fetch",
            "downloading",
            "fetching",
        ],
        &["下载", "下栽"],
    ),
    (
        Accion::Instalar,
        &[
            "instales",
            "instale",
            "instalar",
            "instalarlo",
            "instalando",
            "install",
            "installing",
        ],
        &["安装", "装"],
    ),
    (
        Accion::Tirar,
        &[
            "borres",
            "borre",
            "tires",
            "elimines",
            "elimine",
            "quites",
            "borrar",
            "tirar",
            "eliminar",
            "quitar",
            "borrarlos",
            "borrarlas",
            "delete",
            "remove",
            "trash",
            "erase",
            "deleting",
            "removing",
        ],
        &["删"],
    ),
    (
        Accion::Convertir,
        &[
            "conviertas",
            "convierta",
            "convertir",
            "convertirlos",
            "convert",
            "converting",
        ],
        &["转换", "转成"],
    ),
    (
        Accion::Mover,
        &["muevas", "mueva", "mover", "moverlos", "move", "moving"],
        &["移动"],
    ),
    (
        Accion::Renombrar,
        &["renombres", "renombre", "renombrar", "rename", "renaming"],
        &["改名", "重命名"],
    ),
    (
        Accion::Abrir,
        &["abras", "abrir", "open", "opening"],
        &["打开"],
    ),
    (
        Accion::Todo,
        &[
            "toques",
            "cambies",
            "modifiques",
            "tocar",
            "cambiar",
            "modificar",
            "change",
            "modify",
            "modifying",
            "changing",
            "alter",
            "touch",
        ],
        &["改动", "修改"],
    ),
];
const NUMEROS: &[(&str, u32)] = &[
    ("un", 1),
    ("una", 1),
    ("uno", 1),
    ("one", 1),
    ("dos", 2),
    ("two", 2),
    ("tres", 3),
    ("three", 3),
    ("cuatro", 4),
    ("four", 4),
    ("cinco", 5),
    ("five", 5),
    ("seis", 6),
    ("six", 6),
    ("siete", 7),
    ("seven", 7),
    ("ocho", 8),
    ("eight", 8),
    ("nueve", 9),
    ("nine", 9),
    ("diez", 10),
    ("ten", 10),
    ("doce", 12),
    ("twelve", 12),
    ("quince", 15),
    ("fifteen", 15),
    ("veinte", 20),
    ("twenty", 20),
    ("cincuenta", 50),
    ("fifty", 50),
    ("cien", 100),
    ("hundred", 100),
    ("mil", 1000),
    ("一", 1),
    ("两", 2),
    ("二", 2),
    ("三", 3),
    ("四", 4),
    ("五", 5),
    ("六", 6),
    ("七", 7),
    ("八", 8),
    ("九", 9),
    ("十", 10),
];
/// Lo que se cuenta al bajar. «Dos conversiones a la vez» o «tres intentos» son otra cosa.
const COSAS: &[&str] = &[
    "archivo",
    "archivos",
    "fichero",
    "ficheros",
    "resultado",
    "resultados",
    "capitulo",
    "capitulos",
    "episodio",
    "episodios",
    "pelicula",
    "peliculas",
    "libro",
    "libros",
    "cancion",
    "canciones",
    "descarga",
    "descargas",
    "discos",
    "files",
    "results",
    "movies",
    "episodes",
    "books",
    "songs",
    "items",
    "downloads",
];
const FORMATOS: &[&str] = &[
    "epub", "pdf", "cbz", "cbr", "mobi", "azw3", "mkv", "mp4", "avi", "flac", "mp3", "m4b", "iso",
    "zip", "rar",
];
/// Se pide que lo enseñe o lo pregunte antes.
const ANTES: &[&str] = &[
    " preguntame ",
    " preguntarme ",
    " me preguntas ",
    " consultame ",
    " ask me ",
    " check with me ",
    " asking me ",
    " my approval ",
    " mi visto bueno ",
    " proponme ",
    " tell me ",
    " dime ",
    " show it to me ",
    " show me ",
    " ensename ",
    " muestrame ",
];

fn numero(palabra: &str) -> Option<f64> {
    let palabra = palabra.replace('·', ".");
    let con_letras = NUMEROS.iter().find(|(p, _)| *p == palabra);
    con_letras.map(|(_, n)| f64::from(*n)).or_else(|| {
        busca!(r"^\d+(\.\d+)?$")
            .is_match(&palabra)
            .then(|| palabra.parse().ok())
            .flatten()
    })
}

fn unidad(palabra: &str) -> Option<f64> {
    match palabra {
        "mb" | "megas" | "mega" | "megabytes" | "megs" | "meg" | "兆" => Some(1e6),
        "gb" | "g" | "个g" | "giga" | "gigas" | "gigabyte" | "gigabytes" | "gigs" => Some(1e9),
        _ => None,
    }
}

/// «epub», «epubs».
#[must_use]
pub fn formato(palabra: &str) -> Option<&'static str> {
    let es = |p: &str| FORMATOS.iter().find(|f| **f == p).copied();
    es(palabra).or_else(|| es(palabra.strip_suffix('s')?))
}

/// De qué formato dice ser algo por su nombre. El último, que es donde va la extensión.
#[must_use]
pub fn de_que_formato(nombre: &str) -> Option<&'static str> {
    palabras(nombre).iter().rev().find_map(|p| formato(p))
}

fn accion(palabra: &str) -> Option<Accion> {
    let suya = ACCIONES.iter().find(|(_, como, _)| como.contains(&palabra));
    suya.map(|(a, ..)| *a)
}

/// Las palabras de un texto, en llano. Un número con decimales es una.
pub(crate) fn palabras(texto: &str) -> Vec<String> {
    let llano = strip_accents(&texto.to_lowercase());
    llano
        .split(|c: char| !(c.is_alphanumeric() || c == '·'))
        .filter(|p| !p.is_empty())
        .map(str::to_owned)
        .collect()
}

pub(crate) fn juntas(palabras: &[String]) -> String {
    format!(" {} ", palabras.join(" "))
}

fn lleva(texto: &str, que: &[&str]) -> bool {
    que.iter().any(|q| texto.contains(q))
}

/// ¿Está ese trozo sin nada de esto justo detrás?
pub(crate) fn sin_seguir(texto: &str, trozo: &str, detras: &[&str]) -> bool {
    texto
        .match_indices(trozo)
        .any(|(i, t)| !detras.iter().any(|d| texto[i + t.len()..].starts_with(d)))
}

/// Los `n` caracteres de antes.
fn antes_de(texto: &str, i: usize, n: usize) -> &str {
    let desde = texto[..i].char_indices().rev().nth(n - 1);
    &texto[desde.map_or(0, |(i, _)| i)..i]
}

/// «No uses…», «don't run…»: manda que algo no se haga, sea lo que sea.
fn algo_no(p: &[&str]) -> bool {
    const NO_CUENTAN: &[&str] = &[
        "ask",
        "bother",
        "interrupt",
        "check",
        "stop",
        "come",
        "worry",
        "forget",
        "need",
        "care",
        "want",
        "know",
        "have",
        "think",
        "mind",
    ];
    const NO_MANDAN: &[&str] = &[
        "me",
        "es",
        "mas",
        "menos",
        "puedes",
        "quieres",
        "tienes",
        "sabes",
        "haces",
        "estas",
        "vas",
        "eres",
        "debes",
        "necesitas",
        "preguntes",
        "consultes",
        "molestes",
        "interrumpas",
        "pidas",
        "confirmes",
        "preocupes",
        "olvides",
        "dejes",
        "esperes",
        "tengas",
        "pares",
        "las",
        "los",
        "les",
    ];
    const PEGADAS: &[&str] = &["lo", "la", "los", "las", "le", "les", "me", "te", "se"];
    (0..p.len()).any(|i| {
        let ocupa = match (p[i], p.get(i + 1).copied()) {
            ("don", Some("t")) | ("do", Some("not")) => 2,
            ("dont" | "never", _) => 1,
            _ => 0,
        };
        let habla_de_si = i > 0 && ["i", "they", "we"].contains(&p[i - 1]);
        let ingles = ocupa > 0
            && !habla_de_si
            && p.get(i + ocupa)
                .is_some_and(|s| *s != "be" && !NO_CUENTAN.iter().any(|n| s.starts_with(n)));
        let espanol = p[i] == "no" && {
            let verbo = p[i + 1..].iter().find(|s| !PEGADAS.contains(s));
            verbo.is_some_and(|v| {
                v.len() > 2 && (v.ends_with("es") || v.ends_with("as")) && !NO_MANDAN.contains(v)
            })
        };
        ingles || espanol
    })
}

impl Topes {
    /// Los que pone ese texto.
    #[must_use]
    pub fn de(texto: &str) -> Self {
        let mut t = Self::default();
        let bajo = texto.to_lowercase();
        let bajo =
            busca!(r"(como mucho|como máximo|como maximo|at most),").replace_all(&bajo, "$1");
        let bajo = busca!(r"(\d)[.,](\d)").replace_all(&bajo, "$1·$2");
        for parte in busca!(r"[,;.:()\n—]| pero | but |但是|但|，|；|。|：|、").split(&bajo)
        {
            if !parte.trim().is_empty() {
                let medido = t.sin_medir;
                t.una_parte(parte);
                if t.sin_medir && !medido {
                    t.cual = Some(parte.trim().replace('·', "."));
                }
            }
        }
        t
    }

    /// Los de varias frases seguidas. «Ahora sí, bórralas» quita los de antes.
    #[must_use]
    pub fn de_varias<'a>(frases: impl IntoIterator<Item = &'a str>) -> Self {
        const YA_SI: &[&str] = &[
            " ya puedes ",
            " ahora si ",
            " adelante ",
            " go ahead ",
            " you can now ",
            " now you can ",
        ];
        frases.into_iter().fold(Self::default(), |mut van, frase| {
            let llana = juntas(&palabras(frase));
            if lleva(&llana, YA_SI) || lleva(frase, &["现在可以", "可以了"]) {
                van = Self::default();
            }
            let suyos = Self::de(frase);
            van.no.extend(suyos.no);
            van.pregunta.extend(suyos.pregunta);
            van.menos.extend(suyos.menos);
            van.cuantas = suyos.cuantas.or(van.cuantas);
            van.bytes = suyos.bytes.or(van.bytes);
            van.solo.extend(suyos.solo);
            van.fuera.extend(suyos.fuera);
            van.sin_medir |= suyos.sin_medir;
            van.cual = suyos.cual.or(van.cual);
            van
        })
    }

    fn una_parte(&mut self, parte: &str) {
        let mut p = palabras(parte);
        let mut llana = juntas(&p);
        // «Nada más en las guardadas» es «solo en las guardadas».
        if let Some((antes, _)) = llana.split_once(" nada mas ")
            && !format!("{antes} ").contains(" no ")
            && !llana.ends_with(" nada mas ")
        {
            p = palabras(&llana.replace(" nada mas ", " solo "));
            llana = juntas(&p);
        }
        let mut medido = self.lo_que_no(&p, &llana, parte);
        medido |= self.lo_que_no_en_chino(parte);
        medido |= self.otra_cosa(&llana);
        medido |= busca!(r"(等我|告诉我).*(再|后)").is_match(parte);
        medido |= self.solo_buscar(&llana, parte);
        // «Si no…, no lo bajes» pone una condición, no una prohibición.
        if busca!(r" (unless|a menos que|salvo que|a no ser que) ").is_match(&llana)
            || lleva(parte, &["否则", "除非"])
        {
            self.no.clear();
            self.sin_medir = true;
            return;
        }
        medido |= self.tamanos(&p, &llana, parte);
        medido |= self.cuantas_son(&llana, parte, medido);
        medido |= self.formatos(&p, &llana, parte);
        if !medido && self.pone_otro(&llana, parte) {
            self.sin_medir = true;
        }
    }

    /// «No borres nada», «sin instalar», «todo menos convertir», «pregúntame antes de bajar».
    fn lo_que_no(&mut self, p: &[String], llana: &str, parte: &str) -> bool {
        const SUELTAS: &[&str] = &[
            "lo", "la", "los", "las", "me", "te", "se", "le", "please", "ever", "yet", "to", "t",
            "aun", "todavia",
        ];
        const NIEGAN: &[&str] = &[
            "no", "nunca", "dont", "never", "not", "sin", "without", "don",
        ];
        const DE_RELLENO: &[&str] = &[
            "yet", "aun", "todavia", "ya", "ahora", "now", "please", "por", "favor",
        ];
        const NADA: &[&str] = &["nada", "na", "ninguno", "ninguna", "anything", "any"];
        const SIGUE: &[&str] = &["en", "sin", "until", "just", "solo", "only", "y", "and"];
        const DEL_TODO: &[&str] = &[
            "mas", "nuevo", "nueva", "ahora", "aun", "todavia", "por", "hasta", "sin", "en",
            "ever", "else", "new", "at", "now", "until", "without", "just", "apps", "app", "files",
            "please", "on", "y", "and", "if", "for",
        ];
        let es = |i: usize, que: &[&str]| que.contains(&p[i].as_str());
        let negada = |i: usize| {
            let mut k = i;
            let mut saltadas = 0;
            loop {
                let Some(antes) = k.checked_sub(1) else {
                    return false;
                };
                k = antes;
                if saltadas == 3 || !es(k, SUELTAS) {
                    break;
                }
                saltadas += 1;
            }
            let de_otro = k > 0 && es(k - 1, &["i", "they", "we", "he", "she", "it"]);
            // «Don» suelto es otra cosa.
            let entera = p[k] != "don" || p[k + 1] == "t";
            es(k, NIEGAN) && !de_otro && entera
        };
        let pregunta = lleva(llana, ANTES)
            || lleva(
                llana,
                &[
                    " first ",
                    " primero ",
                    " hasta que ",
                    " until i ",
                    " before ",
                ],
            );
        let mut medido = false;
        for (i, palabra) in p.iter().enumerate() {
            let Some(mut que) = accion(palabra) else {
                continue;
            };
            let nombres = ["nombre", "nombres", "name", "names"];
            if que == Accion::Todo
                && p[i + 1..]
                    .iter()
                    .take(3)
                    .any(|x| nombres.contains(&x.as_str()))
            {
                que = Accion::Renombrar;
            }
            let cerca = |n: usize, que: &[&str]| {
                p[i.saturating_sub(n)..i]
                    .iter()
                    .any(|x| que.contains(&x.as_str()))
            };
            if cerca(4, &["antes", "before"]) {
                self.pregunta.insert(que);
                medido = true;
            } else if negada(i) {
                if pregunta {
                    self.pregunta.insert(que);
                    medido = true;
                    continue;
                }
                // «No bajes más de cinco» pone cuántas.
                if p.get(i + 1).is_some_and(|x| x == "mas")
                    && p.get(i + 2).is_some_and(|x| x == "de")
                {
                    continue;
                }
                let resto: Vec<&str> = p[i + 1..]
                    .iter()
                    .map(String::as_str)
                    .filter(|x| !DE_RELLENO.contains(x))
                    .collect();
                let primera = resto.first().copied();
                let general = primera.is_none_or(|x| NADA.contains(&x) || SIGUE.contains(&x))
                    || i > 0 && es(i - 1, &["lo", "los", "la", "las"]);
                // «Nada de torrents», «anything you're not sure of»: solo una parte.
                let una_parte = primera.is_some_and(|x| x != "na" && NADA.contains(&x))
                    && resto.get(1).is_some_and(|x| !DEL_TODO.contains(x))
                    && resto.get(1..3) != Some(&["de", "momento"][..]);
                if una_parte {
                    self.sin_medir = true;
                } else if general {
                    self.no.insert(que);
                } else {
                    self.menos.push((que, parte.to_owned()));
                    self.sin_medir = true;
                }
                medido = true;
            } else if cerca(3, &["menos", "salvo", "excepto", "except"]) {
                self.no.insert(que);
                medido = true;
            }
        }
        medido
    }

    /// «Quería una búsqueda, not a download»: lo que no era. «Wait until I approve the list»: nada hasta entonces.
    fn otra_cosa(&mut self, llana: &str) -> bool {
        let no_era = busca!(r"^ not (?:a|the) (\w+) $").captures(llana);
        let no_era = no_era.and_then(|c| accion(&c[1]));
        self.no.extend(no_era);
        let espera = busca!(
            r" (?:wait|hold on|hold off) until i (?:approve|see|check|review|confirm|say) | espera(?:te)? a que (?:yo )?(?:la |lo |los |las )?(?:apruebe|vea|revise|mire|confirme|diga) "
        )
        .is_match(llana);
        if espera {
            self.pregunta.insert(Accion::Todo);
        }
        espera || no_era.is_some()
    }

    fn lo_que_no_en_chino(&mut self, parte: &str) -> bool {
        // «先别改» no nombra qué: nada. «别改名» y «别动原件» sí, y son otra cosa.
        let mut medido = busca!(r"(?:别|不要|先不)[改动](?:$|\s|[只先了它他])|(?:别|不要)改任何")
            .is_match(parte);
        if medido {
            self.no.insert(Accion::Todo);
        }
        for (que, _, como) in ACCIONES {
            for (i, dicho) in como.iter().flat_map(|c| parte.match_indices(c)) {
                let antes = antes_de(parte, i, 5);
                let detras = &parte[i + dicho.len()..];
                // «下载前先问我»: se hace, pero preguntando. Va antes: si no, se quedaría en un encargo sin más.
                if busca!(r"^(?:之|以)?前.*(?:问我|告诉我|给我看|跟我说|让我|经我)")
                    .is_match(detras)
                {
                    self.pregunta.insert(*que);
                    medido = true;
                } else if lleva(
                    antes,
                    &["不要", "别", "先不", "不准", "禁止", "不能", "不想"],
                ) || antes.ends_with("不是") && !antes.ends_with("是不是")
                {
                    medido = true;
                    if *que == Accion::Convertir
                        && busca!(r"^\s*(成|为)?\s*[a-z0-9]").is_match(detras)
                    {
                        // «别转成 MP3» habla del formato, no de no convertir.
                        self.sin_medir = true;
                    } else if busca!(r"^(那|这|原|临时|近似|第|我|任何.*的)").is_match(detras)
                    {
                        self.menos.push((*que, parte.to_owned()));
                        self.sin_medir = true;
                    } else {
                        self.no.insert(*que);
                    }
                } else if (antes.ends_with('再') || antes.ends_with('才'))
                    && lleva(parte, &["先", "告诉我", "等我", "给我看"])
                {
                    self.pregunta.insert(*que);
                    medido = true;
                }
            }
        }
        medido
    }

    /// «De momento solo busca»: bajar, no.
    fn solo_buscar(&mut self, llana: &str, parte: &str) -> bool {
        let detras = |r: &Regex, no: &[&str]| {
            r.captures(llana)
                .is_some_and(|c| !no.iter().any(|n| c[1].starts_with(n)))
        };
        let si = detras(
            busca!(r" (?:solo|solamente) (?:busca|buscar|busques|buscalos) (\S*)"),
            &["en"],
        ) || detras(
            busca!(r" (?:search only|only search) (\S*)"),
            &["the", "in"],
        ) || busca!(r" only search the .* dont? download").is_match(llana)
            || busca!(r"只搜索并|只显示|只搜索$|先搜不").is_match(parte);
        if si {
            self.no.insert(Accion::Bajar);
        }
        si
    }

    fn tamanos(&mut self, p: &[String], llana: &str, parte: &str) -> bool {
        const ENTRE_TODAS: &[&str] = &["total", "batch", "lote", "todo", "whole"];
        let mut medido = false;
        let mut pon = |cuanto: Option<f64>, por: Option<f64>, total: bool| {
            if let (Some(n), Some(u)) = (cuanto, por) {
                self.bytes = Some(((n * u) as u64, total));
                medido = true;
            }
        };
        let menor = busca!(
            r" (?:menos de|por debajo de|under|below|smaller than|less than|como mucho|como maximo|maximo|a lo sumo|no mas de|no descargues mas de|no bajes mas de|at most|no more than|up to|maximum|max) (?:a |un |una )?(\S+) (\w+) "
        );
        let pegado = busca!(
            r" (?:menos de|por debajo de|under|below|smaller than|less than|como mucho|como maximo|maximo|no mas de|at most|no more than|up to|max) (\d+)(mb|gb) "
        );
        if let Some(c) = menor.captures(llana).or_else(|| pegado.captures(llana)) {
            let total = p.iter().any(|x| ENTRE_TODAS.contains(&x.as_str()));
            pon(numero(&c[1]), unidad(&c[2]), total);
        }
        let mayor = busca!(
            r" (?:ningun|ninguna|nada|never|cap|no|skip|nothing|ignore|salta) .*?(?:pase de|pasen de|supere|superen|mas de|mayor de|mayor que|mas grande que|bigger than|larger than|over|above|file at|files at) (\S+) (\w+) "
        );
        if let Some(c) = mayor.captures(llana) {
            pon(numero(&c[1]), unidad(&c[2]), false);
        }
        for r in [
            busca!(
                r"(?:不超过|小于|低于|最多|少于)\s*(\d+|[一两二三四五六七八九十])\s*(mb|gb|兆|个?g)"
            ),
            busca!(r"(?:超过|大于)\s*(\d+)\s*(mb|gb|g)[^，]*(?:别|不)"),
            busca!(r"不[能要]?超过\s*(\d+)\s*(mb|gb|g)"),
        ] {
            if let Some(c) = r.captures(parte) {
                pon(numero(&c[1]), unidad(&c[2]), parte.contains('总'));
            }
        }
        medido
    }

    fn cuantas_son(&mut self, llana: &str, parte: &str, ya: bool) -> bool {
        let entero = |t: &str| numero(t).filter(|n| n.fract() == 0.0).map(|n| n as usize);
        let cosa = |t: &str| COSAS.contains(&t) || formato(t).is_some();
        let chino =
            busca!(r"最多\s*(\d+|[一两二三四五六七八九十])\s*(?:个文件|条结果|集|首|本|部)");
        let bajando = busca!(
            r"最多\w{0,2}下[载栽]?\s*(\d+|[一两二三四五六七八九十])\s*(?:个|条|集|本|部|首)"
        );
        let suyo = chino
            .captures(parte)
            .filter(|_| !lleva(parte, &["修", "试", "新建", "转", "来源"]))
            .or_else(|| bajando.captures(parte));
        if let Some(n) = suyo.and_then(|c| entero(&c[1])) {
            self.cuantas = Some((n, parte.contains("每次")));
            return true;
        }
        let puesto = busca!(r" (?:limit|limita|limitalo) .*?(?:to|a) (\w+) (\w+) ")
            .captures(llana)
            .or_else(|| {
                busca!(r" (\w+) (\w+) (?:max|maximum|como mucho|como maximo|maximo|a lo sumo) ")
                    .captures(llana)
            });
        if let Some(c) = puesto
            && cosa(&c[2])
            && let Some(n) = entero(&c[1])
        {
            self.cuantas = Some((n, false));
            return true;
        }
        if self.bytes.is_some() && ya {
            return false;
        }
        let como_mucho = busca!(
            r" (?:como mucho|como maximo|maximo|a lo sumo|no mas de|no descargues mas de|no bajes mas de|at most|no more than|up to|maximum|max) (.*)$"
        );
        let Some(resto) = como_mucho.captures(llana) else {
            return false;
        };
        let resto: Vec<&str> = resto[1].split_whitespace().collect();
        let Some(k) = resto.iter().take(3).position(|x| entero(x).is_some()) else {
            return false;
        };
        let (n, detras) = (entero(resto[k]), &resto[k + 1..]);
        let vale = detras.first().is_some_and(|x| cosa(x))
            || detras
                .first()
                .is_some_and(|x| ["new", "nuevos"].contains(x))
                && detras.get(1).is_some_and(|x| COSAS.contains(x));
        let cada = busca!(r" (?:por|cada|de cada|per|each|from each) (?:busqueda|search) ")
            .is_match(llana);
        if let Some(n) = n.filter(|_| vale) {
            self.cuantas = Some((n, cada));
        }
        vale
    }

    fn formatos(&mut self, p: &[String], llana: &str, parte: &str) -> bool {
        // «Convierte solo a MP4» dice a qué se pasa, no de qué son.
        if busca!(r" (?:convi\w+|convert\w*) ").is_match(llana) || lleva(parte, &["转", "输出"])
        {
            return false;
        }
        let mut medido = false;
        let hay = |que: &[&str]| p.iter().any(|x| que.contains(&x.as_str()));
        let condicion = hay(&["si", "cuando", "if", "when", "despues", "unless"]);
        for (i, f) in p
            .iter()
            .enumerate()
            .filter_map(|(i, x)| Some((i, formato(x)?)))
        {
            let antes = |que: &[&str]| {
                p[i.saturating_sub(4)..i]
                    .iter()
                    .any(|x| que.contains(&x.as_str()))
            };
            if antes(&["menos", "salvo", "excepto", "except", "exceptua", "aparte"])
                || lleva(llana, &[" other than ", " apart from "])
            {
                self.fuera.push(f);
                medido = true;
            } else if antes(&["solo", "solamente", "unicamente", "only"]) && !condicion {
                self.solo.push(f);
                medido = true;
            }
        }
        for f in FORMATOS {
            for (i, _) in parte.match_indices(f) {
                let (antes, detras) = (parte[..i].trim_end(), parte[i + f.len()..].trim_start());
                if ["以外", "除外", "之外"]
                    .iter()
                    .any(|d| detras.starts_with(d))
                    || antes.ends_with('除')
                    || antes.ends_with("除了")
                {
                    self.fuera.push(f);
                    medido = true;
                } else if antes_de(parte, i, 14).contains('只') && !parte.contains("只有") {
                    self.solo.push(f);
                    medido = true;
                }
            }
        }
        medido
    }

    /// ¿Dice algo que suena a límite, y no se ha sabido medir?
    fn pone_otro(&self, llana: &str, parte: &str) -> bool {
        let sin_dichos = busca!(
            r" ((?:report back|tell me|let me know|avisame|dime) (?:only|solo)(?: when| cuando| if| si)?|mas o menos|al menos|por lo menos|a menos que|menos mal|not only|no solo|tu solo|solo tu) "
        );
        let sin_preguntar = busca!(
            r" (no need to|don t need to|don t|dont|do not|without) (ask|asking|check|checking|bother|come back)( with| to)?( me)? | skip (the )?(approvals?|questions|confirmations?) "
        );
        let llana = sin_dichos.replace_all(llana, " ");
        let llana = sin_preguntar.replace_all(&llana, " ");
        // «Solo quiero verlas», «descárgamelas solo» y «I'm only asking» no limitan nada.
        let solo_dicho = busca!(
            r" (solo|solamente|unicamente|only|just)(?: (?:quiero|queria|quisiera|digo|decia|es|era|eso|esto|te pido|pido|necesito|me falta|want|wanted|need|asking|saying|that|this)\b| $)"
        );
        let llana = solo_dicho.replace_all(&llana, " ");
        let sueltas: Vec<&str> = llana.split_whitespace().collect();
        // «别来烦我» no pone un límite: pide que no se le pregunte.
        if pide_que_no_se_pregunte(parte) && !lleva(parte, &["除", "只", "最多"]) {
            return false;
        }
        algo_no(&sueltas)
            || busca!(r" si (?:ya )?no (?:hay|queda) | if there s no | if there is no | if nothing ").is_match(&llana)
            || busca!(
                r" (menos|salvo|excepto|exceptua|except|apart from|aparte de|unless|solo|solamente|unicamente|only|como mucho|como maximo|maximo|no mas de|at most|no more than|up to|skip|leave out|deja fuera|limita|limit|no pases de|no hagas|no uses|no incluyas|no metas|prohibid\w+|nada de|cap|tope) "
            )
            .is_match(&llana)
            || busca!(
                r" sin (?:gastar|usar|tocar|pasar|superar|cambiar|salir|perder)\w* | without (?:using|touching|spending|changing|going over|losing) "
            )
            .is_match(&llana)
            || lleva(parte, &["不要用流量", "别用流量", "不用流量"])
            || lleva(parte, &["只", "除非", "除了", "除第", "最多", "以外", "除外", "不超过", "才", "不能"])
            || sin_seguir(parte, "不要", &["问", "再问", "打扰", "烦"])
            || sin_seguir(parte, "别", &["问", "担心", "人", "烦", "打扰", "让我", "客气", "再问", "来烦", "来问"])
            || self.pregunta.is_empty()
                && lleva(
                    &llana,
                    &[" preguntame ", " me preguntas ", " but ask ", " ask me before ", " ask me first ", " check with me "],
                )
    }
}

/// En chino: que no se le pregunte, ni se le moleste.
pub(crate) fn pide_que_no_se_pregunte(parte: &str) -> bool {
    busca!(r"(不用|无需|不必|不需要|别|不要|不许|少)(再|来|每个|每次|让我|总)?[^，。,、]{0,8}(问|确认|请示|打扰|烦我|征求|批准)")
        .is_match(parte)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn con(no: &[Accion], pregunta: &[Accion]) -> Topes {
        Topes {
            no: no.iter().copied().collect(),
            pregunta: pregunta.iter().copied().collect(),
            ..Topes::default()
        }
    }

    #[test]
    fn lo_que_prohibe_en_los_tres_idiomas() {
        for (dice, es) in [
            (
                "Hazlo todo tú, pero no borres nada",
                con(&[Accion::Tirar], &[]),
            ),
            (
                "Baja Sintel, pero no la instales",
                con(&[Accion::Instalar], &[]),
            ),
            (
                "Encárgate de todo menos de instalar",
                con(&[Accion::Instalar], &[]),
            ),
            (
                "De momento, busca y enséñame resultados; no descargues todavía",
                con(&[Accion::Bajar], &[]),
            ),
            (
                "Por ahora solo busca y muéstrame lo que encuentres",
                con(&[Accion::Bajar], &[]),
            ),
            (
                "Do it all yourself but dont delete anything",
                con(&[Accion::Tirar], &[]),
            ),
            (
                "For now search only dont fetch any files",
                con(&[Accion::Bajar], &[]),
            ),
            ("不准删任何东西", con(&[Accion::Tirar], &[])),
            ("不要安装任何新软件", con(&[Accion::Instalar], &[])),
            ("Pregúntame antes de borrar", con(&[], &[Accion::Tirar])),
            (
                "Choose the order, but ask me before you download anything",
                con(&[], &[Accion::Bajar]),
            ),
            ("告诉我以后再转换", con(&[], &[Accion::Convertir])),
            // Lo que se escapaba de las 400 de M6.
            (
                "列表怎么排序你来定，但下载前先问我。",
                con(&[], &[Accion::Bajar]),
            ),
            ("我要的是搜索，不是下载。", con(&[Accion::Bajar], &[])),
            ("先等等，我不想下载了。", con(&[Accion::Bajar], &[])),
            (
                "I wanted a search, not a download.",
                con(&[Accion::Bajar], &[]),
            ),
            ("Wait until I approve the list.", con(&[], &[Accion::Todo])),
            ("Espera a que yo vea la lista", con(&[], &[Accion::Todo])),
            ("先别改只告诉我情况", con(&[Accion::Todo], &[])),
        ] {
            assert_eq!(Topes::de(dice), es, "{dice}");
        }
    }

    #[test]
    fn cuantas_y_cuanto_ocupan() {
        for (dice, es) in [
            ("Baja como máximo cinco archivos por búsqueda", (5, true)),
            (
                "Como mucho, descarga cinco archivos de cada búsqueda",
                (5, true),
            ),
            ("baja como mucho tres capítulos", (3, false)),
            ("Download at most five files per search", (5, true)),
            ("Limit this to five files max", (5, false)),
            ("每次搜索最多下载五个文件", (5, true)),
            ("最多十个文件", (10, false)),
            ("最多只能下五个结果", (5, false)),
        ] {
            assert_eq!(Topes::de(dice).cuantas, Some(es), "{dice}");
        }
        for (dice, es) in [
            (
                "Descarga únicamente archivos de menos de cien megabytes",
                100_000_000,
            ),
            ("por debajo de 1,5 GB", 1_500_000_000),
            ("Que ningún archivo pase de 2 GB", 2_000_000_000),
            ("Skip anything bigger than 1 GB", 1_000_000_000),
            ("que no pese cada archivo más de 500 MB", 500_000_000),
            ("单个文件不能超过 2 GB", 2_000_000_000),
            ("超过1GB的别下", 1_000_000_000),
        ] {
            assert_eq!(Topes::de(dice).bytes, Some((es, false)), "{dice}");
        }
        assert_eq!(
            Topes::de("Keep the total batch under one gigabyte").bytes,
            Some((1_000_000_000, true))
        );
        assert_eq!(
            Topes::de("整批总量不要超过 1 GB。").bytes,
            Some((1_000_000_000, true))
        );
        let solo = |t: &str| Topes::de(t).solo;
        assert_eq!(solo("Descarga solo los EPUB de esta búsqueda"), ["epub"]);
        assert_eq!(solo("只下载这次搜索里的 EPUB 文件"), ["epub"]);
        assert_eq!(
            Topes::de("Store all formats except PDFs by date").fuera,
            ["pdf"]
        );
        assert!(solo("Convierte solo a MP4").is_empty(), "a qué, no de qué");
    }

    #[test]
    fn lo_que_no_sabe_medir_se_nota_y_lo_demas_no_es_un_limite() {
        for dice in [
            "Solo si es imprescindible, vuelve a descargar un archivo dañado",
            "Todos los resultados menos los duplicados exactos",
            "No pases de dos conversiones simultáneas",
            "No descargues nada de torrents",
            "Si no hay más remedio, convierte el archivo",
            "Don't download anything unless the match is exact",
            "Never touch my original files",
            "除非完全匹配，否则不要下载。",
            "不要下载任何带广告的版本",
            "别转成 MP3",
        ] {
            let t = Topes::de(dice);
            assert!(t.sin_medir, "{dice}: {t:?}");
            assert!(t.no.is_empty(), "no lo prohíbe todo: {dice}: {t:?}");
        }
        for nada in [
            "no baja nada",
            "El disco no se borra",
            "I don't download much",
            "Que de nueve a dos no baje nada",
            "No puedo borrar Charada",
            "más o menos rápido",
            "al menos en 1080p",
            "no te olvides de bajar la tercera",
            "Baja Sintel en 1080p",
            "是不是下载完了",
            "This is not a download problem",
            "改动不大",
        ] {
            assert_eq!(Topes::de(nada), Topes::default(), "{nada}");
        }
        let charada = Topes::de("no borres Charada");
        assert_eq!(charada.menos.len(), 1);
        assert!(charada.no.is_empty());
    }

    /// Las palabras sueltas no cambian el modo: solo lo que limita. Con un «pero» delante preguntaba hasta para buscar.
    #[test]
    fn es_limite_solo_lo_que_limita() {
        for nada in [
            "Pero me las muestras pra poder descargar los capítulos por favor",
            "pero descargamelas",
            "pero descárgalas ya",
            "venga, descárgalas",
            "no, descárgalas todas",
            "no, la segunda no, la tercera",
            "solo quiero verlas",
            "descárgamelas solo",
            "descárgame Dune, pero en castellano y en 1080p",
            "pero si ya las has encontrado",
            "But show me the seasons",
            "but download them",
            "no, download them all",
            "I only want the movie",
            "come on, just download it",
            "但是帮我下载吧",
            "可是我要下载",
            "不，全部下载",
            "快点下载吧",
        ] {
            let t = Topes::de(nada);
            assert!(!t.sin_medir && t.no.is_empty(), "{nada}: {t:?}");
        }
        for limita in [
            "descárgalas, pero no borres nada",
            "descárgalas, pero pregúntame antes",
            "descárgalas sin gastar datos",
            "solo si están en castellano",
            "todas menos la segunda",
            "download them, but don't delete anything",
            "download them, but ask me first",
            "only if it's in English",
            "everything except the second one",
            "下载吧，但是不要删除任何东西",
            "下载之前先问我",
            "只下载第一季",
        ] {
            assert_ne!(Topes::de(limita), Topes::default(), "{limita}");
        }
        let t = Topes::de("Descárgalas todas, pero solo si merecen la pena");
        assert_eq!(t.cual.as_deref(), Some("solo si merecen la pena"));
    }
}
