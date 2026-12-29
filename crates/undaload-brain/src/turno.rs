//! Lo que se dice de lo que ya se tiene o se está haciendo: «¿dónde está?», «cuánto ocupa y dónde la has metido», «páralo», «pues
//! bórralo». Lo sabe la app, y lo hace al momento y sin modelo. Aquí solo se entiende la frase; sobre qué va lo pone quien sabe de
//! qué se estaba hablando.
//!
//! Con una palabra de más se pide otra cosa: esas palabras se devuelven aparte, y solo valen si son el nombre de algo suyo.

use crate::assistant::{Category, strip_accents};
use crate::piezas_de_frase::{no_encarga_nada, sueltas};

/// Qué se quiere saber o hacer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Acto {
    /// Dónde está guardado.
    Donde,
    /// Cuánto ocupa.
    Cuanto,
    /// Si es de fiar.
    Seguro,
    /// Si ha terminado, o cuánto le queda.
    ComoVa,
    /// Si está instalado.
    Instalado,
    /// Abrirlo, verlo o leerlo.
    Abrir,
    /// Enseñarlo en el Finder.
    Finder,
    /// Pararlo.
    Parar,
    /// Continuarlo.
    Seguir,
    /// Mandarlo a la Papelera.
    Borrar,
    /// Vaciar la Papelera.
    Vaciar,
    /// Instalarlo.
    Instalar,
}

impl Acto {
    /// ¿Cambia algo? Lo demás solo contesta o enseña.
    #[must_use]
    pub fn cambia(self) -> bool {
        matches!(
            self,
            Self::Parar | Self::Seguir | Self::Borrar | Self::Vaciar | Self::Instalar
        )
    }
}

/// De cuál se habla.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum De {
    /// De eso de lo que se venía hablando.
    #[default]
    Eso,
    /// De todo.
    Todo,
    /// Del que va en ese puesto, desde cero.
    Una(usize),
    /// Del último.
    Ultima,
    /// Del que lleva esas palabras en el nombre, si hay alguno.
    Llamada(Vec<String>),
}

/// Una frase de esas, entendida.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Turno {
    /// Todo lo que se pide, en su orden y sin repetir.
    pub actos: Vec<Acto>,
    /// De cuál.
    pub de: De,
}

/// Lo que se dice, si va de lo que ya se tiene o se está haciendo.
#[must_use]
pub fn leer(dicho: &str) -> Option<Turno> {
    if pregunta_si_la_ha_quitado(dicho) {
        return Some(Turno {
            actos: vec![Acto::ComoVa],
            de: De::Eso,
        });
    }
    let mut turno = leer_entera(&sueltas(dicho)).or_else(|| de_un_trozo(dicho))?;
    // «Si la borras, avísame», «cuando acabe, bórrala»: aún no.
    if pone_condiciones(dicho) {
        turno.actos.retain(|a| !a.cambia());
        if turno.actos.is_empty() {
            return None;
        }
    }
    // Preguntar por borrar no es borrar.
    let cambia = turno.actos.iter().any(|a| a.cambia());
    (!cambia || !no_encarga_nada(dicho)).then_some(turno)
}

/// «¿Me la has quitado?», «did you delete it?», «你删了吗？»: pregunta si sigue ahí. No pide quitarla.
fn pregunta_si_la_ha_quitado(dicho: &str) -> bool {
    const QUITADA: &[&str] = &[
        "quitado",
        "borrado",
        "eliminado",
        "tirado",
        "quitaste",
        "borraste",
        "delete",
        "deleted",
        "remove",
        "removed",
    ];
    if ["删了吗", "删掉了吗", "删除了吗"]
        .iter()
        .any(|p| dicho.contains(p))
    {
        return true;
    }
    let llano = strip_accents(&dicho.to_lowercase());
    let p: Vec<&str> = llano
        .split(|c: char| !c.is_alphanumeric())
        .filter(|p| !p.is_empty())
        .collect();
    let hay = |x: &str| p.contains(&x);
    let suya = hay("la") || hay("lo") || hay("it") || hay("me");
    let ha = hay("has")
        || hay("quitaste")
        || hay("borraste")
        || hay("did") && hay("you")
        || hay("have") && hay("you");
    p.len() <= 7 && dicho.contains(['?', '¿']) && ha && suya && p.iter().any(|x| en(QUITADA, x))
}

fn trozos(dicho: &str) -> impl Iterator<Item = &str> {
    let suyos = dicho.split([',', '，', '.', '。', ';', '；', '!', '！']);
    suyos.map(str::trim).filter(|t| !t.is_empty())
}

/// «Al final no la quiero, quítala»: lo que se manda va en un trozo, y lo demás es por qué. Solo si es uno, y no nombra ninguna.
#[must_use]
pub fn de_un_trozo(dicho: &str) -> Option<Turno> {
    if pone_condiciones(dicho) || trozos(dicho).count() < 2 {
        return None;
    }
    let mut leidos = trozos(dicho).filter_map(|t| leer_entera(&sueltas(t)));
    let uno = leidos.next()?;
    let solo = leidos.next().is_none() && !matches!(uno.de, De::Llamada(_));
    (solo && !no_encarga_nada(dicho)).then_some(uno)
}

/// «Quítala», «al final no la quiero, quítala de ahí», «take it off». A secas puede ser de cualquier cosa: es borrarla si se está
/// hablando de una descarga, y eso lo sabe quien pregunta.
#[must_use]
pub fn quita_eso(dicho: &str) -> bool {
    const QUITA: &[&str] = &[
        "quita",
        "quitala",
        "quitalo",
        "quitalas",
        "quitalos",
        "quitamela",
        "quitamelo",
        "quitar",
        "quitarla",
        "quitarlo",
    ];
    const RELLENO: &[&str] = &[
        "la",
        "lo",
        "las",
        "los",
        "me",
        "de",
        "ahi",
        "aqui",
        "en",
        "medio",
        "ya",
        "mejor",
        "anda",
        "por",
        "favor",
        "porfa",
        "eso",
        "esa",
        "ese",
        "lista",
        "descargas",
        "entonces",
        "pues",
        "vale",
        "bueno",
        "va",
        "venga",
        "no",
        "bah",
        "quiero",
        "puedes",
        "ahora",
        "dejalo",
        "y",
    ];
    const DICHAS: &[&str] = &[
        "take it off",
        "take it out",
        "get rid of it",
        "去掉它",
        "拿掉它",
        "去掉吧",
        "不要它了",
    ];
    if pone_condiciones(dicho) || no_encarga_nada(dicho) {
        return false;
    }
    trozos(dicho).any(|t| {
        let llano = strip_accents(&t.to_lowercase());
        let mut p = llano
            .split(|c: char| !c.is_alphanumeric())
            .filter(|p| !p.is_empty());
        let quita = llano
            .split_whitespace()
            .any(|x| en(QUITA, x.trim_matches(|c: char| !c.is_alphanumeric())));
        quita && p.all(|x| en(QUITA, x) || en(RELLENO, x))
            || DICHAS.iter().any(|d| llano.contains(d))
    })
}

/// Lo deja para otro momento, o depende de algo. «Si puedes» y «si quieres» son maneras de pedirlo.
fn pone_condiciones(dicho: &str) -> bool {
    const CUANDO: &[&str] = &[
        "si", "cuando", "if", "when", "once", "after", "before", "hasta", "until", "antes",
        "despues", "unless",
    ];
    const CORTESIA: &[&str] = &[
        "puedes", "quieres", "te", "no", "por", "claro", "vale", "you", "possible",
    ];
    if ["如果", "要是", "等它", "等下载", "之后", "以后再"]
        .iter()
        .any(|c| dicho.contains(c))
    {
        return true;
    }
    trozos(dicho).any(|t| {
        let llano = strip_accents(&t.to_lowercase());
        // «Sí, bórrala» lleva tilde o va sola: no es «si…».
        let con_tilde = t.to_lowercase().starts_with("sí");
        let mut p = llano.split_whitespace();
        let (primera, segunda) = (p.next().unwrap_or(""), p.next());
        // «Si no, bórrala» es lo contrario de lo de antes; «si no va», una condición.
        let si_no = segunda == Some("no") && p.next().is_some();
        let depende = segunda.is_some_and(|s| !CORTESIA.contains(&s)) || si_no;
        !con_tilde && CUANDO.contains(&primera) && depende
    })
}

fn leer_entera(dicho: &str) -> Option<Turno> {
    if dicho
        .chars()
        .any(|c| ('\u{4e00}'..='\u{9fff}').contains(&c))
    {
        return en_chino(dicho);
    }
    en_letras(dicho)
}

fn en(lista: &[&str], p: &str) -> bool {
    lista.contains(&p)
}

/// De qué dice que es aquello de lo que habla: «para el disco ese» no puede ser un programa.
#[must_use]
pub fn de_que_dice_que_es(dicho: &str) -> Option<Category> {
    const COSAS: &[(&[&str], &[&str], Category)] = &[
        (
            &[
                "disco",
                "discos",
                "album",
                "cancion",
                "canciones",
                "musica",
                "song",
                "songs",
                "record",
                "music",
            ],
            &["专辑", "唱片", "歌", "音乐"],
            Category::Music,
        ),
        (
            &[
                "peli",
                "pelis",
                "pelicula",
                "peliculas",
                "movie",
                "movies",
                "film",
                "films",
            ],
            &["电影", "片子"],
            Category::Movies,
        ),
        (
            &["serie", "series", "temporada", "show"],
            &["剧", "动漫"],
            Category::Tv,
        ),
        (
            &["libro", "libros", "comic", "book", "books", "novela"],
            &["书", "漫画"],
            Category::Books,
        ),
        (
            &["juego", "juegos", "game", "games"],
            &["游戏"],
            Category::Games,
        ),
        (
            &["programa", "programas", "app", "aplicacion", "program"],
            &["软件", "应用"],
            Category::Software,
        ),
    ];
    let llano = strip_accents(&dicho.to_lowercase());
    let palabras: Vec<&str> = llano.split(|c: char| !c.is_alphanumeric()).collect();
    let es = |(letras, chino, _): &&(&[&str], &[&str], Category)| {
        letras.iter().any(|x| palabras.contains(x)) || chino.iter().any(|x| dicho.contains(x))
    };
    COSAS.iter().find(es).map(|(.., c)| *c)
}

/// ¿Manda hacer eso, lo diga como lo diga? «Borra el OpenTTD, que no era eso», «dale al de Brubeck». Es el permiso para que lo haga quien ha
/// entendido de cuál habla.
#[must_use]
pub fn manda(dicho: &str, acto: Acto) -> bool {
    const VERBOS: &[(Acto, &[&str], &[&str])] = &[
        (
            Acto::Parar,
            &[
                "para", "paralo", "parala", "paralos", "paralas", "pausa", "pausalo", "pausala",
                "parar", "pausar", "deten", "detenlo", "detenla", "stop", "pause",
            ],
            &["暂停", "停"],
        ),
        (
            Acto::Seguir,
            &[
                "sigue",
                "siguelo",
                "siguela",
                "continua",
                "continualo",
                "continuala",
                "reanuda",
                "reanudalo",
                "reanudala",
                "dale",
                "resume",
                "continue",
            ],
            &["继续", "恢复"],
        ),
        (
            Acto::Borrar,
            &[
                "borra",
                "borralo",
                "borrala",
                "borralos",
                "borralas",
                "borrar",
                "borrame",
                "elimina",
                "eliminalo",
                "eliminala",
                "eliminar",
                "tira",
                "tiralo",
                "tirala",
                "quita",
                "quitalo",
                "quitala",
                "quitalos",
                "quitalas",
                "quitame",
                "quitar",
                "cancela",
                "cancelalo",
                "cancelala",
                "delete",
                "remove",
                "cancel",
            ],
            &["删", "取消", "移除", "扔掉"],
        ),
        (
            Acto::Abrir,
            &[
                "abre",
                "abrelo",
                "abrela",
                "abreme",
                "abrir",
                "pon",
                "ponme",
                "ponlo",
                "ponla",
                "reproduce",
                "open",
                "play",
                "launch",
            ],
            &["打开", "播放"],
        ),
    ];
    if leer(dicho).is_some_and(|t| t.actos.contains(&acto)) {
        return true;
    }
    if acto.cambia() && (no_encarga_nada(dicho) || pone_condiciones(dicho)) {
        return false;
    }
    let llano = strip_accents(&dicho.to_lowercase());
    let palabras: Vec<&str> = llano.split(|c: char| !c.is_alphanumeric()).collect();
    // «Algo para editar fotos»: ese «para» no manda nada, y el que manda va delante.
    let primera = palabras
        .iter()
        .find(|p| !p.is_empty() && !en(&["vale", "ok", "venga", "oye", "y", "no", "please"], p));
    VERBOS.iter().any(|(suyo, letras, chino)| {
        *suyo == acto
            && (letras.iter().any(|x| {
                if *x == "para" {
                    primera == Some(&"para")
                } else {
                    palabras.contains(x)
                }
            }) || chino.iter().any(|x| dicho.contains(x)))
    })
}

/// «Cancélala», «cancela la descarga», «cancel it»: que no siga, y fuera de la lista. «Cancela», a secas, puede ser de cualquier cosa.
fn de_cancelar(palabra: &str, cuantas: usize) -> bool {
    en(
        &[
            "cancelala",
            "cancelalo",
            "cancelalas",
            "cancelalos",
            "anulala",
            "anulalo",
        ],
        palabra,
    ) || cuantas > 1
        && en(
            &["cancela", "cancelar", "cancelas", "cancel", "anula"],
            palabra,
        )
}

/// ¿Pide que se cancele?
#[must_use]
pub fn cancela(dicho: &str) -> bool {
    let llano = strip_accents(&dicho.to_lowercase());
    let p: Vec<&str> = llano
        .split(|c: char| !c.is_alphanumeric())
        .filter(|p| !p.is_empty())
        .collect();
    dicho.contains("取消") || p.iter().any(|x| de_cancelar(x, p.len()))
}

const RELLENO: &[&str] = &[
    "momento",
    "rato",
    "moment",
    "while",
    "second",
    "luego",
    "despues",
    "later",
    "cosa",
    "downloaded",
    "es",
    "son",
    "tiene",
    "tienen",
    "estan",
    "sera",
    "cual",
    "mia",
    "mio",
    "poco",
    "mucho",
    "hasta",
    "esten",
    "am",
    "me",
    "te",
    "se",
    "la",
    "las",
    "lo",
    "los",
    "el",
    "le",
    "un",
    "una",
    "y",
    "e",
    "o",
    "u",
    "pero",
    "pues",
    "vale",
    "ok",
    "venga",
    "va",
    "anda",
    "oye",
    "oiga",
    "hombre",
    "mujer",
    "tio",
    "tia",
    "porfa",
    "por",
    "favor",
    "ya",
    "ahora",
    "entonces",
    "eso",
    "esa",
    "ese",
    "esas",
    "ella",
    "ellas",
    "ello",
    "ellos",
    "esos",
    "esto",
    "esta",
    "este",
    "estas",
    "estos",
    "que",
    "has",
    "hay",
    "ha",
    "han",
    "he",
    "si",
    "no",
    "de",
    "del",
    "al",
    "a",
    "en",
    "con",
    "mi",
    "mis",
    "tu",
    "puedes",
    "podrias",
    "quiero",
    "saber",
    "dime",
    "dimelo",
    "gracias",
    "hola",
    "mejor",
    "archivo",
    "archivos",
    "descarga",
    "descargas",
    "pelicula",
    "peli",
    "serie",
    "libro",
    "disco",
    "cancion",
    "juego",
    "programa",
    "video",
    "todavia",
    "aun",
    "al",
    "final",
    "guardado",
    "guardada",
    "metido",
    "metida",
    "puesto",
    "puesta",
    "dejado",
    "dejada",
    "quedado",
    "queda",
    "tienes",
    "bajado",
    "bajada",
    "descargado",
    "descargada",
    "it",
    "is",
    "the",
    "this",
    "that",
    "them",
    "they",
    "are",
    "did",
    "you",
    "do",
    "does",
    "please",
    "can",
    "could",
    "file",
    "files",
    "download",
    "downloads",
    "movie",
    "book",
    "album",
    "song",
    "game",
    "program",
    "app",
    "now",
    "then",
    "and",
    "or",
    "so",
    "well",
    "hey",
    "put",
    "save",
    "saved",
    "keep",
    "to",
    "for",
    "of",
    "i",
    "want",
    "just",
    "tell",
    "dices",
    "dime",
    "tell",
    "cual",
    "cuales",
    "es",
    "tiene",
    "tienen",
    "poco",
    "momento",
    "rato",
    "bit",
    "minute",
];

fn en_letras(dicho: &str) -> Option<Turno> {
    const DONDE: &[&str] = &[
        "donde", "adonde", "where", "ruta", "path", "location", "located",
    ];
    const OCUPA: &[&str] = &[
        "ocupa", "ocupan", "pesa", "pesan", "peso", "mide", "tamano", "size", "big", "large",
        "megas", "gigas", "espacio", "space",
    ];
    const SEGURO: &[&str] = &[
        "seguro",
        "segura",
        "seguros",
        "virus",
        "malware",
        "fiar",
        "limpio",
        "limpia",
        "peligroso",
        "peligrosa",
        "safe",
        "clean",
        "dangerous",
    ];
    const ACABA: &[&str] = &[
        "terminado",
        "terminada",
        "acabado",
        "acabada",
        "termino",
        "termina",
        "acabo",
        "falta",
        "listo",
        "lista",
        "done",
        "finished",
        "ready",
        "left",
    ];
    const INSTALADO: &[&str] = &["instalado", "instalada", "instalaste", "installed"];
    const ABRE: &[&str] = &[
        "abre", "abrelo", "abrela", "abrir", "abrirlo", "abrirla", "abremelo", "abremela", "open",
    ];
    const INSTALA: &[&str] = &[
        "instala",
        "instalalo",
        "instalala",
        "instalame",
        "instalamelo",
        "instalar",
        "install",
    ];
    const FINDER: &[&str] = &["finder", "carpeta", "folder"];
    const PARA: &[&str] = &[
        "paralo", "parala", "paralos", "paralas", "pausa", "pausalo", "pausala", "pausalas",
        "pausar", "parar", "parad", "detenlo", "detenla", "deten", "stop", "pause",
    ];
    const SIGUE: &[&str] = &[
        "sigue",
        "siguelo",
        "siguela",
        "siguelas",
        "continua",
        "continualo",
        "continuala",
        "reanuda",
        "reanudalo",
        "reanudala",
        "reanudalas",
        "resume",
        "continue",
    ];
    const BORRA: &[&str] = &[
        "borra",
        "borralo",
        "borrala",
        "borralos",
        "borralas",
        "borrar",
        "borrarlo",
        "borrarla",
        "borrarlas",
        "elimina",
        "eliminalo",
        "eliminala",
        "eliminalas",
        "eliminar",
        "tiralo",
        "tirala",
        "tiralas",
        "delete",
        "remove",
        "trash",
    ];
    const VACIA: &[&str] = &["vacia", "vaciala", "vaciar", "empty"];
    const TODO: &[&str] = &["todo", "todas", "todos", "all", "everything"];
    const ORDEN: &[&[&str]] = &[
        &["primera", "primero", "primer", "first"],
        &["segunda", "segundo", "second"],
        &["tercera", "tercero", "third"],
        &["cuarta", "cuarto", "fourth"],
        &["quinta", "quinto", "fifth"],
    ];
    /// Con más palabras se cuenta algo.
    const CORTA: usize = 18;
    /// Las que caben en un nombre.
    const DE_NOMBRE: usize = 7;
    let llano = strip_accents(&dicho.to_lowercase());
    let p: Vec<&str> = llano
        .split(|c: char| !c.is_alphanumeric())
        .filter(|p| !p.is_empty())
        .collect();
    if p.is_empty() || p.len() > CORTA {
        return None;
    }
    let hay = |lista: &[&str]| p.iter().any(|x| en(lista, x));
    let mut actos: Vec<Acto> = Vec::new();
    let pon = |actos: &mut Vec<Acto>, a: Acto| {
        if !actos.contains(&a) {
            actos.push(a);
        }
    };
    let (mut de, mut llamada) = (De::Eso, Vec::new());
    // «Quita Dune» es borrarla; «quítalo», a secas, puede ser cualquier cosa.
    let quita = hay(&["quita", "quitar", "quitame"]);
    let papelera = hay(&["papelera", "trash", "bin"]);
    let vacia = hay(VACIA) && papelera;
    for (i, x) in p.iter().enumerate() {
        let antes = i.checked_sub(1).map_or("", |n| p[n]);
        let detras = p.get(i + 1).copied().unwrap_or("");
        if en(DONDE, x) {
            pon(&mut actos, Acto::Donde);
        } else if en(OCUPA, x) {
            pon(&mut actos, Acto::Cuanto);
        } else if en(&["cuanto", "cuanta", "how", "much", "long"], x) {
            // «Cuánto le falta», «cuánto queda»: qué, lo dice lo que va con ello.
            // «How long is it?» es lo que dura.
            let lo_que_dura =
                hay(&["long"]) && hay(&["is"]) && !hay(&["left", "take", "until", "going", "more"]);
            if hay(&["queda", "falta", "tarda", "left", "long"]) && !lo_que_dura {
                pon(&mut actos, Acto::ComoVa);
            }
        } else if en(SEGURO, x) {
            pon(&mut actos, Acto::Seguro);
        } else if en(ACABA, x) || *x == "como" && ["va", "van"].contains(&detras) {
            pon(&mut actos, Acto::ComoVa);
        } else if en(&["van", "tarda", "sitio", "que"], x) {
        } else if en(INSTALADO, x) {
            pon(&mut actos, Acto::Instalado);
        } else if en(INSTALA, x) {
            pon(&mut actos, Acto::Instalar);
        } else if en(FINDER, x) {
            // «¿En qué carpeta está?» pregunta; «ábreme la carpeta», no.
            pon(
                &mut actos,
                if !hay(ABRE)
                    && (hay(&["que", "which", "what", "dime", "dices", "tell"])
                        || crate::parar::pregunta(dicho))
                {
                    Acto::Donde
                } else {
                    Acto::Finder
                },
            );
        } else if en(ABRE, x) {
            if !hay(FINDER) {
                pon(&mut actos, Acto::Abrir);
            }
        } else if en(PARA, x) {
            pon(&mut actos, Acto::Parar);
        } else if en(SIGUE, x) {
            pon(&mut actos, Acto::Seguir);
        } else if en(BORRA, x) || en(&["quita", "quitar", "quitame"], x) || de_cancelar(x, p.len())
        {
            if !vacia {
                pon(&mut actos, Acto::Borrar);
            }
        } else if en(VACIA, x) && papelera {
            pon(&mut actos, Acto::Vaciar);
        } else if papelera
            && en(
                &[
                    "tira", "tirar", "manda", "mandar", "envia", "enviar", "echa", "echar",
                    "mueve", "mover", "lleva", "llevar", "pasa", "pasar", "mete", "meter", "pon",
                    "poner", "move", "send", "put", "throw", "to", "into",
                ],
                x,
            )
        {
        } else if en(&["papelera", "bin"], x) {
            // «A la papelera» es tirarlo.
            if !vacia {
                pon(&mut actos, Acto::Borrar);
            }
        } else if en(&["espera", "wait", "quieto"], x) {
        } else if *x == "para" {
            // «Para» solo para algo si abre la frase o va suelto: «para la descarga», «espera, para».
            let suelta = i == 0 || en(&["espera", "vale", "no", "pues", "venga"], antes);
            if suelta {
                pon(&mut actos, Acto::Parar);
            }
        } else if en(TODO, x) {
            de = De::Todo;
        } else if let Some(n) = ORDEN.iter().position(|o| en(o, x)) {
            de = De::Una(n);
        } else if en(&["ultima", "ultimo", "last"], x) {
            de = De::Ultima;
        } else if !en(RELLENO, x) {
            llamada.push((*x).to_owned());
        }
    }
    // «¿Sigue por ahí?», «is it still there?»: pregunta si está, y no pide que siga.
    let sigue_ahi = p.contains(&"still") && p.contains(&"there")
        || p.contains(&"sigue") && (p.contains(&"ahi") || p.contains(&"alli"));
    if sigue_ahi && no_encarga_nada(dicho) {
        return Some(Turno {
            actos: vec![Acto::ComoVa],
            de: De::Eso,
        });
    }
    // «Go on», «keep going».
    if p.windows(2)
        .any(|x| [["go", "on"], ["keep", "going"], ["carry", "on"]].contains(&[x[0], x[1]]))
        && actos.is_empty()
    {
        actos.push(Acto::Seguir);
        llamada.retain(|x| !["go", "on", "keep", "going", "carry"].contains(&x.as_str()));
    }
    // «Déjala en pausa», «leave it paused», «no, mejor que siga», «let it continue».
    let seguidas = |x: &[&str]| p.windows(x.len()).any(|w| w == x);
    if seguidas(&["en", "pausa"]) || hay(&["paused"]) {
        let deja = [
            "deja", "dejala", "dejalo", "dejalas", "ponla", "ponlo", "leave", "keep",
        ];
        if hay(&deja) {
            actos = vec![Acto::Parar];
            llamada.retain(|x| {
                !deja.contains(&x.as_str()) && !["paused", "pausa"].contains(&x.as_str())
            });
        }
    }
    let que_siga: [&[&str]; 4] = [
        &["que", "siga"],
        &["dejala", "seguir"],
        &["let", "it", "continue"],
        &["let", "it", "go", "on"],
    ];
    if que_siga.iter().any(|x| seguidas(x)) && !actos.contains(&Acto::Parar) {
        actos = vec![Acto::Seguir];
        llamada.clear();
    }
    // «¿La has descargado?», «is it downloaded?»: es cómo va.
    let ya = hay(&["descargado", "descargada", "bajado", "bajada", "downloaded"]);
    let ya = ya || llano.contains("did you download") || llano.contains("have you downloaded");
    if ya && actos.iter().all(|a| *a == Acto::ComoVa) {
        llamada.retain(|p| !["did", "you", "download", "have"].contains(&p.as_str()));
    }
    if actos.is_empty() && ya {
        actos.push(Acto::ComoVa);
    }
    if actos.is_empty() || llamada.len() > DE_NOMBRE {
        return None;
    }
    if !llamada.is_empty() {
        de = De::Llamada(llamada);
    }
    if quita && de == De::Eso {
        return None;
    }
    // «No lo borres», «no pares»: pide lo contrario.
    let niega = p.iter().enumerate().any(|(i, x)| {
        en(&["no", "nunca", "don", "sin"], x)
            && p[i + 1..].iter().take(3).any(|y| {
                [
                    "borr", "par", "paus", "elimin", "tir", "delet", "remov", "stop", "abr", "vaci",
                ]
                .iter()
                .any(|r| y.starts_with(r))
            })
            && !en(&["no"], p[0])
    });
    let manda_que_no = p[0] == "no"
        && p.get(1).is_some_and(|y| {
            [
                "lo", "la", "las", "los", "me", "pares", "borres", "elimines", "tires", "abras",
            ]
            .contains(y)
        });
    // «¿Se puede borrar?» pregunta; «¿puedes borrarla?» lo encarga.
    let si_se_puede = p
        .windows(2)
        .any(|v| v == ["se", "puede"] || v == ["se", "pueden"]);
    if niega || manda_que_no || si_se_puede && actos.iter().any(|a| a.cambia()) {
        return None;
    }
    Some(Turno { actos, de })
}

fn en_chino(dicho: &str) -> Option<Turno> {
    const ACTOS: &[(&str, Acto)] = &[
        ("清空废纸篓", Acto::Vaciar),
        ("清空回收站", Acto::Vaciar),
        ("倒空废纸篓", Acto::Vaciar),
        ("在哪个文件夹", Acto::Donde),
        ("在哪里", Acto::Donde),
        ("在哪儿", Acto::Donde),
        ("在哪", Acto::Donde),
        ("放哪了", Acto::Donde),
        ("放哪儿了", Acto::Donde),
        ("放哪里了", Acto::Donde),
        ("存在什么地方", Acto::Donde),
        ("占多少空间", Acto::Cuanto),
        ("占多大", Acto::Cuanto),
        ("占多少", Acto::Cuanto),
        ("多少G", Acto::Cuanto),
        ("大小", Acto::Cuanto),
        ("哪个文件夹", Acto::Donde),
        ("有多大", Acto::Cuanto),
        ("多大", Acto::Cuanto),
        ("安全吗", Acto::Seguro),
        ("有病毒吗", Acto::Seguro),
        ("有没有病毒", Acto::Seguro),
        ("下载完了吗", Acto::ComoVa),
        ("下载了吗", Acto::ComoVa),
        ("还在吗", Acto::ComoVa),
        ("让它继续", Acto::Seguir),
        ("保持暂停", Acto::Parar),
        ("下完了吗", Acto::ComoVa),
        ("好了吗", Acto::ComoVa),
        ("还要多久", Acto::ComoVa),
        ("还剩多少", Acto::ComoVa),
        ("到哪了", Acto::ComoVa),
        ("怎么样了", Acto::ComoVa),
        ("装好了吗", Acto::Instalado),
        ("安装了吗", Acto::Instalado),
        ("装了没有", Acto::Instalado),
        ("在访达中显示", Acto::Finder),
        ("打开文件夹", Acto::Finder),
        ("打开", Acto::Abrir),
        ("安装", Acto::Instalar),
        ("暂停", Acto::Parar),
        ("停下", Acto::Parar),
        ("停止", Acto::Parar),
        ("继续", Acto::Seguir),
        ("恢复", Acto::Seguir),
        ("取消", Acto::Borrar),
        ("删除", Acto::Borrar),
        ("删掉", Acto::Borrar),
        ("删了", Acto::Borrar),
        ("扔掉", Acto::Borrar),
        ("移到废纸篓", Acto::Borrar),
    ];
    const RELLENO: &[&str] = &[
        "请",
        "麻烦",
        "帮我",
        "给我",
        "把",
        "它们",
        "它",
        "这个",
        "那个",
        "这些",
        "那些",
        "一下",
        "吧",
        "呢",
        "了",
        "的",
        "现在",
        "那就",
        "那",
        "就",
        "好的",
        "好",
        "等等",
        "等一下",
        "你",
        "我",
        "能",
        "可以",
        "吗",
        "下载",
        "文件",
        "电影",
        "都",
        "先",
        "到底",
        "啊",
        "，",
        "。",
        "？",
        "！",
        "?",
        "!",
        ",",
        " ",
        "和",
        "也",
        "放在",
        "存",
    ];
    const TODO: &[&str] = &["全部", "所有", "全都"];
    let mut resto = dicho.trim().to_owned();
    if ["别", "不要", "不用"].iter().any(|n| resto.contains(n)) {
        return None;
    }
    let mut actos: Vec<(usize, Acto)> = Vec::new();
    for (como, acto) in ACTOS {
        if let Some(n) = resto.find(como) {
            if !actos.iter().any(|(_, a)| a == acto) {
                actos.push((n, *acto));
            }
            // Los sitios de los demás no se mueven.
            resto = resto.replacen(como, &"\u{1}".repeat(como.len()), 1);
        }
    }
    if actos.is_empty() {
        return None;
    }
    actos.sort_by_key(|(n, _)| *n);
    resto = resto.replace('\u{1}', "");
    let mut de = De::Eso;
    for t in TODO {
        if resto.contains(t) {
            (resto, de) = (resto.replace(t, ""), De::Todo);
        }
    }
    for (n, c) in ["第一个", "第二个", "第三个", "第四个", "第五个"]
        .iter()
        .enumerate()
    {
        if resto.contains(c) {
            (resto, de) = (resto.replace(c, ""), De::Una(n));
        }
    }
    // «删除 Alba 和 Brisa»: son dos nombres.
    resto = resto.replace(['和', '、'], " ");
    for r in RELLENO.iter().filter(|r| **r != " ") {
        resto = resto.replace(r, "");
    }
    let nombre = resto.trim_matches(['《', '》', '“', '”']).trim();
    if !nombre.is_empty() {
        if nombre.chars().count() > 40 {
            return None;
        }
        let palabras = nombre.split_whitespace().map(str::to_lowercase);
        de = De::Llamada(palabras.collect());
    }
    let actos = actos.into_iter().map(|(_, a)| a).collect();
    Some(Turno { actos, de })
}

/// Lo que sobra de una frase no nombra ninguna: «anda, q no la voy a ver». Si pone condiciones, no se sabe.
#[must_use]
pub fn es_de_eso(sobra: &[String]) -> bool {
    const CONDICION: &[&str] = &[
        "cuando", "despues", "antes", "excepto", "menos", "salvo", "when", "after", "before",
        "except", "until", "hasta",
    ];
    const DE_HABLAR: &[&str] = &[
        "estabas",
        "estaba",
        "estas",
        "bajando",
        "descargando",
        "downloading",
        "were",
        "q",
        "voy",
        "va",
        "vamos",
        "quiero",
        "interesa",
        "gusta",
        "sirve",
        "necesito",
        "falta",
        "hace",
        "importa",
        "pues",
        "total",
        "nada",
        "mas",
        "asi",
        "porque",
        "pq",
        "xq",
        "aburre",
        "vale",
        "want",
        "need",
        "watch",
        "because",
        "going",
        "gonna",
        "anymore",
        "don",
        "t",
        "won",
        "am",
        "m",
        "after",
        "all",
        "just",
        "like",
        "i",
        "ver",
        "verla",
        "verlo",
        "vi",
        "visto",
        "vista",
        "equivocada",
        "equivocado",
        "wrong",
        "mala",
        "malo",
        "bien",
        "mal",
        "tarda",
        "mucho",
        "rato",
        "luego",
        "favor",
    ];
    !sobra.iter().any(|p| CONDICION.contains(&p.as_str()))
        && sobra.iter().any(|p| DE_HABLAR.contains(&p.as_str()))
}

/// ¿Solo pregunta? «¿En qué carpeta está?», «dime cuánto ocupa». «¿Puedes borrarla?» y «¿me la abres?» lo encargan.
#[must_use]
pub fn solo_pregunta(dicho: &str) -> bool {
    const DELANTE: &[&str] = &[
        "y", "oye", "pero", "entonces", "en", "a", "de", "por", "con", "para", "hasta", "desde",
        "sabes", "dime", "dices", "dirias", "me", "podrias", "puedes", "decir", "decirme", "saber",
        "quiero", "and", "so", "but", "tell", "can", "could", "you", "to", "know", "i", "want",
        "do", "in", "hola", "hey",
    ];
    const PREGUNTA: &[&str] = &[
        "que", "donde", "adonde", "cuanto", "cuanta", "cuantos", "cuantas", "cual", "cuales",
        "quien", "quienes", "cuando", "como", "where", "how", "what", "which", "who", "when",
        "why", "whats", "wheres",
    ];
    if dicho
        .chars()
        .any(|c| ('\u{4e00}'..='\u{9fff}').contains(&c))
    {
        let encarga = ["帮我", "给我", "你能", "能不能", "请"]
            .iter()
            .any(|p| dicho.contains(p));
        return !encarga
            && ["哪", "多少", "多大", "什么", "怎么", "吗", "谁", "几"]
                .iter()
                .any(|p| dicho.contains(p));
    }
    let llana = strip_accents(&dicho.to_lowercase());
    let mut palabras = llana
        .split(|c: char| !c.is_alphanumeric())
        .filter(|p| !p.is_empty());
    let Some(primera) = palabras.by_ref().find(|p| !DELANTE.contains(p)) else {
        return false;
    };
    // «¿Me dices la carpeta de Zeta?».
    let dime = llana.contains("me dices") || llana.contains("dime ") || llana.contains("tell me");
    PREGUNTA.contains(&primera) || dime
}

/// Qué se pregunta de algo que se tiene, diga lo que diga alrededor: con el nombre de una descarga dentro, basta. Vacío si no
/// pregunta nada de eso.
#[must_use]
pub fn pregunta_por(dicho: &str) -> Vec<Acto> {
    const DE_QUE: &[(Acto, &[&str])] = &[
        (
            Acto::Donde,
            &[
                "carpeta",
                "directorio",
                "sitio",
                "lugar",
                "ruta",
                "donde",
                "adonde",
                "folder",
                "directory",
                "place",
                "path",
                "where",
                "location",
                "文件夹",
                "哪里",
                "哪儿",
                "目录",
                "位置",
            ],
        ),
        (
            Acto::Cuanto,
            &[
                "ocupa", "ocupan", "pesa", "pesan", "peso", "tamano", "espacio", "megas", "gigas",
                "size", "big", "large", "space", "多大", "大小", "空间", "多少G",
            ],
        ),
        (
            Acto::Seguro,
            &[
                "seguro",
                "segura",
                "virus",
                "malware",
                "peligroso",
                "peligrosa",
                "safe",
                "安全",
                "病毒",
            ],
        ),
        (
            Acto::ComoVa,
            &[
                "falta",
                "queda",
                "tarda",
                "porcentaje",
                "acabado",
                "terminado",
                "left",
                "finished",
                "progress",
                "还剩",
                "多久",
                "进度",
            ],
        ),
    ];
    if !solo_pregunta(dicho) && !crate::parar::pregunta(dicho) {
        return Vec::new();
    }
    let llana = strip_accents(&dicho.to_lowercase());
    let palabras: Vec<&str> = llana.split(|c: char| !c.is_alphanumeric()).collect();
    let dice = |p: &&str| {
        if p.is_ascii() {
            palabras.contains(p)
        } else {
            dicho.contains(*p)
        }
    };
    DE_QUE
        .iter()
        .filter(|(_, como)| como.iter().any(dice))
        .map(|(a, _)| *a)
        .collect()
}

/// Un dato de lo que se tiene delante.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dato {
    /// De qué año es.
    Año,
    /// En qué idioma está, o si está en ese.
    Idioma(Option<&'static str>),
    /// Cómo se ve, o si la hay con esas líneas.
    Calidad(Option<u32>),
    /// Si se pierde al borrarla.
    Perder,
}

/// Lo que se pregunta o se comenta de algo que ya se ve. Vacío es un comentario: no pide nada.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeLoVisto {
    pub de: De,
    pub datos: Vec<Dato>,
}

/// «¿Cómo se llama la peli del payaso?», «what's that movie called», «那本书叫什么»: quiere un nombre.
#[must_use]
pub fn pregunta_el_nombre(dicho: &str) -> bool {
    let llano = strip_accents(&dicho.to_lowercase());
    let palabras = llano.split(|c: char| !c.is_alphanumeric());
    let llano: Vec<&str> = palabras.filter(|p| !p.is_empty()).collect();
    let llano = llano.join(" ");
    [
        "como se llama",
        "como se llamaba",
        "como se titula",
        "que peli es",
        "que pelicula es",
        "que serie es",
        "que libro es",
        "que juego es",
        "cual es la peli",
        "cual es la pelicula",
        "cual es el libro",
        "what s that",
        "what is that",
        "what s the name",
        "what is the name",
        "what was that",
        "called",
        "which movie",
        "which film",
        "which book",
    ]
    .iter()
    .any(|p| llano.contains(p))
        || ["叫什么", "什么名字", "片名", "书名"]
            .iter()
            .any(|p| dicho.contains(p))
}

/// ¿Pregunta o comenta algo de lo que tiene delante? «¿La primera está en español?», «qué buena pinta tiene»: no pide nada, y la
/// app sabe lo que consta. Con un nombre que no sea de lo que se ve, no se sabe de qué habla.
#[must_use]
pub fn de_lo_visto(dicho: &str) -> Option<DeLoVisto> {
    let dicho = &sueltas(dicho);
    const ORDEN: &[&[&str]] = &[
        &["primera", "primero", "first"],
        &["segunda", "segundo", "second"],
        &["tercera", "tercero", "third"],
        &["cuarta", "cuarto", "fourth"],
    ];
    const IDIOMAS: &[(&str, &str)] = &[
        ("espanol", "es"),
        ("castellano", "es"),
        ("spanish", "es"),
        ("ingles", "en"),
        ("english", "en"),
    ];
    const LINEAS: &[(&str, u32)] = &[
        ("2160p", 2160),
        ("4k", 2160),
        ("1080p", 1080),
        ("1080", 1080),
        ("720p", 720),
        ("720", 720),
    ];
    const ENLAZA: &[&str] = &[
        "la",
        "el",
        "lo",
        "las",
        "los",
        "en",
        "de",
        "que",
        "es",
        "esta",
        "este",
        "esa",
        "ese",
        "se",
        "puede",
        "pueden",
        "hay",
        "salio",
        "tiene",
        "tienen",
        "ano",
        "idioma",
        "calidad",
        "descargar",
        "ver",
        "tambien",
        "y",
        "o",
        "a",
        "the",
        "one",
        "is",
        "it",
        "in",
        "of",
        "what",
        "which",
        "year",
        "did",
        "come",
        "out",
        "does",
        "do",
        "has",
        "have",
        "language",
        "quality",
        "can",
        "be",
        "downloaded",
        "are",
        "they",
        "there",
        "this",
        "that",
        "released",
        "was",
        "sin",
        "perder",
        "nada",
        "puedo",
        "borrar",
        "borro",
        "si",
        "algo",
        "pierdo",
        "i",
        "delete",
        "without",
        "losing",
        "anything",
        "lose",
        "if",
        "remove",
        "eliminar",
        "algun",
        "alguna",
        "copia",
        "version",
        "audio",
        "con",
        "subtitulos",
        "with",
        "for",
        "pierde",
        "pierden",
        "quito",
        "quitar",
        "elimino",
        "tiro",
        "tirar",
        "lost",
        "will",
        "would",
        "my",
        "merece",
        "vale",
        "pena",
        "conviene",
        "compensa",
        "mejor",
        "buena",
        "idea",
        "deberia",
        "bajar",
        "bajarla",
        "bajarlo",
        "bajo",
        "descargarla",
        "descargarlo",
        "descargo",
        "worth",
        "should",
        "download",
        "downloading",
        "better",
        "get",
        "getting",
        "mucho",
        "pesa",
        "ocupa",
        "tu",
        "crees",
        "dices",
    ];
    /// Lo que va detrás de «la primera» cuando se habla de ella, y no de «la primera película de…».
    const DETRAS: &[&str] = &[
        "", "es", "esta", "tiene", "parece", "me", "se", "no", "one", "is", "looks", "seems",
        "sounds", "suena", "pinta",
    ];
    if crate::descargar::pide_descargar(dicho) {
        return None;
    }
    if dicho
        .chars()
        .any(|c| ('\u{4e00}'..='\u{9fff}').contains(&c))
    {
        return visto_en_chino(dicho);
    }
    let llano = strip_accents(&dicho.to_lowercase());
    let p: Vec<&str> = llano
        .split(|c: char| !c.is_alphanumeric())
        .filter(|p| !p.is_empty())
        .collect();
    if p.is_empty() || p.len() > 14 {
        return None;
    }
    let hay = |lista: &[&str]| p.iter().any(|x| lista.contains(x));
    let mut datos = Vec::new();
    if hay(&["ano", "year"]) {
        datos.push(Dato::Año);
    }
    let idioma = p
        .iter()
        .find_map(|x| IDIOMAS.iter().find(|(i, _)| i == x))
        .map(|(_, i)| *i);
    if idioma.is_some() || hay(&["idioma", "idiomas", "language", "languages"]) {
        datos.push(Dato::Idioma(idioma));
    }
    let lineas = p
        .iter()
        .find_map(|x| LINEAS.iter().find(|(l, _)| l == x))
        .map(|(_, n)| *n);
    if lineas.is_some() || hay(&["calidad", "quality"]) {
        datos.push(Dato::Calidad(lineas));
    }
    if hay(&[
        "perder", "pierdo", "pierde", "pierden", "losing", "lose", "lost",
    ]) && hay(&[
        "borrar", "borro", "eliminar", "elimino", "quito", "quitar", "tiro", "tirar", "delete",
        "remove",
    ]) {
        datos = vec![Dato::Perder];
    }
    let puesto = p.iter().enumerate().find_map(|(i, x)| {
        let n = ORDEN.iter().position(|o| o.contains(x))?;
        DETRAS
            .contains(&p.get(i + 1).copied().unwrap_or(""))
            .then_some(De::Una(n))
    });
    let pregunta = crate::parar::pregunta(dicho) || dicho.contains('¿');
    if datos.is_empty() {
        // Un comentario de la que señala. Una pregunta de otra cosa la entiende el modelo.
        let manda =
            p.iter().any(|x| crate::lista::es_orden(x)) || pregunta || leer(dicho).is_some();
        return puesto.filter(|_| !manda).map(|de| DeLoVisto { de, datos });
    }
    if !pregunta {
        return None;
    }
    let mut resto: Vec<String> = p.iter().map(|x| (*x).to_owned()).collect();
    resto.retain(|x| {
        let x = x.as_str();
        !ENLAZA.contains(&x)
            && !ORDEN.iter().any(|o| o.contains(&x))
            && !IDIOMAS.iter().any(|(i, _)| *i == x)
            && !LINEAS.iter().any(|(l, _)| *l == x)
    });
    let de = match puesto {
        Some(de) if resto.is_empty() => de,
        _ if resto.is_empty() => De::Eso,
        _ => De::Llamada(resto),
    };
    Some(DeLoVisto { de, datos })
}

fn visto_en_chino(dicho: &str) -> Option<DeLoVisto> {
    const CIFRAS: [&str; 4] = ["第一", "第二", "第三", "第四"];
    let puesto = CIFRAS.iter().position(|c| dicho.contains(c)).map(De::Una);
    let pregunta = dicho.contains(['吗', '？', '?', '哪']);
    let mut datos = Vec::new();
    if ["哪一年", "哪年", "年份"].iter().any(|p| dicho.contains(p)) {
        datos.push(Dato::Año);
    }
    let idioma = [
        ("西班牙语", "es"),
        ("西语", "es"),
        ("英语", "en"),
        ("英文", "en"),
    ];
    let idioma = idioma
        .iter()
        .find(|(p, _)| dicho.contains(p))
        .map(|(_, i)| *i);
    if idioma.is_some() || dicho.contains("什么语言") {
        datos.push(Dato::Idioma(idioma));
    }
    let lineas = [
        ("2160p", 2160),
        ("4k", 2160),
        ("4K", 2160),
        ("1080", 1080),
        ("720", 720),
    ];
    let lineas = lineas
        .iter()
        .find(|(p, _)| dicho.contains(p))
        .map(|(_, n)| *n);
    if lineas.is_some() || dicho.contains("清晰度") || dicho.contains("画质") {
        datos.push(Dato::Calidad(lineas));
    }
    if dicho.contains("丢失") || dicho.contains("丢掉什么") {
        // De cuál, en letras: «删除 Zeta 会丢失什么吗？».
        let suya = dicho
            .split(|c: char| !c.is_ascii_alphanumeric())
            .filter(|p| !p.is_empty());
        let suya: Vec<String> = suya.map(str::to_lowercase).collect();
        let de = if suya.is_empty() {
            De::Eso
        } else {
            De::Llamada(suya)
        };
        return Some(DeLoVisto {
            de,
            datos: vec![Dato::Perder],
        });
    }
    if datos.is_empty() {
        const PIDE: [&str; 9] = ["下", "找", "搜", "打开", "删", "安装", "播放", "停", "看看"];
        let manda = pregunta || leer(dicho).is_some() || PIDE.iter().any(|p| dicho.contains(p));
        return puesto.filter(|_| !manda).map(|de| DeLoVisto { de, datos });
    }
    let corta = dicho.chars().count() <= 20 && !dicho.contains(['《', '“']);
    (pregunta && corta).then(|| DeLoVisto {
        de: puesto.unwrap_or(De::Eso),
        datos,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use Acto::{
        Abrir, Borrar, ComoVa, Cuanto, Donde, Finder, Instalado, Instalar, Parar, Seguir, Seguro,
        Vaciar,
    };

    /// «Cancélala» la quita, como «bórrala». A secas puede ser de cualquier cosa.
    #[test]
    fn cancelarla_es_quitarla() {
        for dicho in ["cancelala", "cancela la descarga", "cancel it", "取消下载"] {
            let t = leer(dicho).unwrap_or_else(|| panic!("{dicho}"));
            assert_eq!(t.actos, [Borrar], "{dicho}");
            assert!(cancela(dicho), "{dicho}");
        }
        assert!(!cancela("cancela") && !cancela("borra Zeta"));
    }

    /// Lo que han escrito quienes la han probado sin conocer el código, y lo mismo en los otros dos idiomas.
    #[test]
    fn lo_que_se_dice_de_lo_que_ya_se_tiene() {
        for (dicho, actos) in [
            ("donde esta?", &[Donde][..]),
            ("¿Dónde lo has guardado?", &[Donde]),
            ("cuanto ocupa y donde la has metido", &[Cuanto, Donde]),
            ("¿en qué carpeta está?", &[Donde]),
            ("¿es seguro?", &[Seguro]),
            ("¿tiene virus?", &[Seguro]),
            ("¿ha terminado ya?", &[ComoVa]),
            ("¿la has descargado?", &[ComoVa]),
            ("is it downloaded?", &[ComoVa]),
            ("cuánto le falta", &[ComoVa]),
            ("¿cómo va?", &[ComoVa]),
            ("pero está instalado o no?", &[Instalado]),
            ("ábrelo", &[Abrir]),
            ("abre la carpeta", &[Finder]),
            ("espera, páralo", &[Parar]),
            ("para", &[Parar]),
            ("para la descarga", &[Parar]),
            ("paralo un momento", &[Parar]),
            ("venga sigue", &[Seguir]),
            ("donde la has metido y cuanto le queda", &[Donde, ComoVa]),
            ("síguelo", &[Seguir]),
            ("vale pues borralo", &[Borrar]),
            ("bórralo todo", &[Borrar]),
            ("¿puedes borrarla?", &[Borrar]),
            ("a la papelera", &[Borrar]),
            ("vacia la papelera", &[Vaciar]),
            ("where is it?", &[Donde]),
            ("how big is it and where did you put it", &[Cuanto, Donde]),
            ("is it safe?", &[Seguro]),
            ("is it done?", &[ComoVa]),
            ("stop it", &[Parar]),
            ("delete it", &[Borrar]),
            ("open it please", &[Abrir]),
            ("empty the trash", &[Vaciar]),
            ("它在哪里？", &[Donde]),
            ("有多大？在哪里？", &[Cuanto, Donde]),
            ("安全吗？", &[Seguro]),
            ("下载完了吗？", &[ComoVa]),
            ("你下载了吗？", &[ComoVa]),
            ("sigue con ella", &[Seguir]),
            ("暂停", &[Parar]),
            ("删掉它", &[Borrar]),
            ("清空废纸篓", &[Vaciar]),
        ] {
            let t = leer(dicho).unwrap_or_else(|| panic!("{dicho}"));
            assert_eq!(t.actos, actos, "{dicho}");
            assert!(!matches!(t.de, De::Llamada(_)), "{dicho}: {t:?}");
        }
        let de = |t: &str| leer(t).map(|t| t.de);
        assert_eq!(leer("instala Zeta").map(|t| t.actos), Some(vec![Instalar]));
        assert_eq!(leer("安装 Zeta").map(|t| t.actos), Some(vec![Instalar]));
        let dos = De::Llamada(vec!["alba".into(), "brisa".into()]);
        assert_eq!(de("删除 Alba 和 Brisa"), Some(dos));
        assert_eq!(
            de("能删除 Faro2 吗？"),
            Some(De::Llamada(vec!["faro2".into()]))
        );
        assert_eq!(de("bórralo todo"), Some(De::Todo));
        assert_eq!(de("para la segunda"), Some(De::Una(1)));
        assert_eq!(
            de("¿dónde está el Quijote?"),
            Some(De::Llamada(vec!["quijote".into()]))
        );
        assert_eq!(
            de("诺斯费拉图在哪里？"),
            Some(De::Llamada(vec!["诺斯费拉图".into()]))
        );
    }

    #[test]
    fn lo_que_pide_otra_cosa_no_es_de_esto() {
        for otra in [
            "descárgame Dune",
            "Nosferatu",
            "no lo borres",
            "no pares",
            "¿se puede borrar?",
            "¿qué tiempo hace?",
            "gracias",
            "sí",
            "una película para ver esta noche",
            "这部电影讲什么？",
            "别删除",
        ] {
            assert_eq!(leer(otra), None, "{otra}");
        }
    }

    /// Preguntar o comentar no pide nada: la app contesta con lo que consta.
    #[test]
    fn lo_que_se_pregunta_o_se_comenta_de_lo_que_se_ve() {
        use Dato::{Año, Calidad, Idioma, Perder};
        let una = |d: Vec<Dato>| DeLoVisto {
            de: De::Una(0),
            datos: d,
        };
        let eso = |d: Vec<Dato>| DeLoVisto {
            de: De::Eso,
            datos: d,
        };
        for (dicho, sale) in [
            ("¿en qué año salió la primera?", una(vec![Año])),
            ("What year did the first one come out?", una(vec![Año])),
            ("第一个是哪一年的？", una(vec![Año])),
            (
                "¿la primera está en español?",
                una(vec![Idioma(Some("es"))]),
            ),
            (
                "Is the first one in Spanish?",
                una(vec![Idioma(Some("es"))]),
            ),
            ("第一个有西班牙语吗？", una(vec![Idioma(Some("es"))])),
            ("qué buena pinta tiene la primera", una(vec![])),
            ("The first one looks great", una(vec![])),
            ("第一个看起来真不错", una(vec![])),
            (
                "¿se puede descargar en 720p?",
                eso(vec![Calidad(Some(720))]),
            ),
            (
                "Can it be downloaded in 720p?",
                eso(vec![Calidad(Some(720))]),
            ),
            ("可以下载720p的吗？", eso(vec![Calidad(Some(720))])),
            (
                "¿puedo borrar Zeta sin perder nada?",
                DeLoVisto {
                    de: De::Llamada(vec!["zeta".into()]),
                    datos: vec![Perder],
                },
            ),
            (
                "can I delete Zeta without losing anything?",
                DeLoVisto {
                    de: De::Llamada(vec!["zeta".into()]),
                    datos: vec![Perder],
                },
            ),
            (
                "删除 Zeta 会丢失什么吗？",
                DeLoVisto {
                    de: De::Llamada(vec!["zeta".into()]),
                    datos: vec![Perder],
                },
            ),
        ] {
            assert_eq!(de_lo_visto(dicho), Some(sale), "{dicho}");
        }
        for otra in [
            "descarga la primera",
            "la primera película de Nolan",
            "¿me la descargas en 720p?",
            "busca una en español",
            "abre la primera",
            "¿de qué va la primera?",
            "你能帮我下载它吗？",
            "下载720p的那个",
        ] {
            assert_eq!(de_lo_visto(otra), None, "{otra}");
        }
    }

    /// Las mismas piezas, dichas de otra manera.
    #[test]
    fn otras_maneras_de_decir_lo_mismo() {
        for (dicho, actos, de) in [
            (
                "tira Zeta a la papelera",
                vec![Acto::Borrar],
                De::Llamada(vec!["zeta".into()]),
            ),
            (
                "move Zeta to the trash",
                vec![Acto::Borrar],
                De::Llamada(vec!["zeta".into()]),
            ),
            (
                "¿me borras Zeta?",
                vec![Acto::Borrar],
                De::Llamada(vec!["zeta".into()]),
            ),
            (
                "¿me dices en qué carpeta está Zeta?",
                vec![Acto::Donde],
                De::Llamada(vec!["zeta".into()]),
            ),
            ("¿qué tamaño tiene?", vec![Acto::Cuanto], De::Eso),
            (
                "quita Zeta",
                vec![Acto::Borrar],
                De::Llamada(vec!["zeta".into()]),
            ),
            ("¿puedes borrármela?", vec![Acto::Borrar], De::Eso),
            ("páramela un momento", vec![Acto::Parar], De::Eso),
            ("borra la número 2", vec![Acto::Borrar], De::Una(1)),
        ] {
            assert_eq!(leer(dicho), Some(Turno { actos, de }), "{dicho}");
        }
        assert_eq!(leer("quítalo"), None);
    }

    /// A una pregunta no se le contesta proponiendo cambiar nada, y con el nombre dentro basta para saber qué se pregunta.
    #[test]
    fn que_se_pregunta_y_si_solo_se_pregunta() {
        for (dicho, que) in [
            ("¿en qué carpeta me has guardado Zeta?", vec![Acto::Donde]),
            ("¿a qué carpeta ha ido a parar Zeta?", vec![Acto::Donde]),
            ("dime cuánto espacio se lleva Zeta", vec![Acto::Cuanto]),
            ("what folder did Zeta end up in?", vec![Acto::Donde]),
            ("Zeta 放到哪个文件夹了？", vec![Acto::Donde]),
        ] {
            assert!(solo_pregunta(dicho), "{dicho}");
            assert_eq!(pregunta_por(dicho), que, "{dicho}");
        }
        for encarga in [
            "¿puedes borrar Zeta?",
            "¿me abres la carpeta?",
            "can you delete Zeta?",
            "你能删除 Zeta 吗？",
            "borra Zeta",
            "ordena la carpeta",
        ] {
            assert!(!solo_pregunta(encarga), "{encarga}");
        }
    }

    #[test]
    fn preguntar_si_sigue_ahi_no_es_pedir_que_siga() {
        for dicho in ["¿sigue por ahí?", "is it still there?", "它还在吗？"] {
            let turno = leer(dicho).expect(dicho);
            assert_eq!(
                (turno.actos, turno.de),
                (vec![Acto::ComoVa], De::Eso),
                "{dicho}"
            );
        }
        let donde = leer("你把它放哪儿了，还要多久").expect("lo entiende");
        assert!(
            donde.actos.contains(&Acto::Donde) && donde.de == De::Eso,
            "{donde:?}"
        );
        // «Para esa» la para. Con la lista delante no es pedir que se descargue.
        for dicho in ["para esa", "vale pues para esa"] {
            assert_eq!(leer(dicho).expect(dicho).actos, [Acto::Parar], "{dicho}");
            assert_eq!(
                crate::descargar::de_lo_hallado(dicho, &["Faro".to_owned()]),
                None,
                "{dicho}"
            );
        }
        for dicho in [
            "¿me la has quitado?",
            "¿la has borrado?",
            "did you delete it?",
            "你删了吗？",
        ] {
            assert_eq!(leer(dicho).expect(dicho).actos, [Acto::ComoVa], "{dicho}");
        }
        for dicho in ["ok, go on", "venga sigue", "继续吧"] {
            assert_eq!(leer(dicho).expect(dicho).actos, [Acto::Seguir], "{dicho}");
        }
    }

    /// Por qué se manda no cambia lo que se manda, y lo que depende de algo no se hace ahora.
    #[test]
    fn el_porque_no_tapa_la_orden_y_una_condicion_la_deja_para_luego() {
        for dicho in [
            "al final no la quiero, bórrala",
            "mejor no, bórrala",
            "bueno no, borrala",
            "no, espera, borrala",
            "mejor bórrala",
            "sí, bórrala",
            "si puedes, bórrala",
        ] {
            let turno = leer(dicho).expect(dicho);
            assert_eq!((turno.actos, turno.de), (vec![Borrar], De::Eso), "{dicho}");
        }
        for dicho in [
            "quítala",
            "mejor quitala",
            "al final no la quiero, quítala",
            "no me interesa, quítala de ahí",
            "me he cansado, quítala",
            "déjalo, quítala",
            "I don't like it, take it off",
        ] {
            assert!(quita_eso(dicho), "{dicho}");
        }
        for dicho in [
            "quita el filtro de 4K",
            "¿la quito?",
            "si no va, quítala",
            "no la quites",
        ] {
            assert!(!quita_eso(dicho), "{dicho}");
        }
        for dicho in [
            "actually I don't want it, delete it",
            "bah, bórrala",
            "我不想要了，删掉吧",
        ] {
            assert_eq!(de_un_trozo(dicho).expect(dicho).actos, [Borrar], "{dicho}");
        }
        for (dicho, acto) in [
            ("déjala en pausa", Parar),
            ("leave it paused", Parar),
            ("no, mejor que siga", Seguir),
            ("let it continue", Seguir),
            ("让它继续吧", Seguir),
        ] {
            let turno = leer(dicho).expect(dicho);
            assert_eq!((turno.actos, turno.de), (vec![acto], De::Eso), "{dicho}");
        }
        for dicho in [
            "还是不要了，删了吧",
            "算了不要了，删掉它",
            "我改主意了，删除吧",
        ] {
            assert_eq!(
                de_un_trozo(dicho).map(|t| (t.actos, t.de)),
                Some((vec![Borrar], De::Eso)),
                "{dicho}"
            );
        }
        assert_eq!(
            leer("no la borres, párala").expect("lo entiende").actos,
            [Parar]
        );
        for dicho in [
            "si la borras, avísame",
            "cuando acabe, bórrala",
            "if it fails, delete it",
            "如果不好看，删掉吧",
            "no quiero que la borres",
            "no la quites, por favor",
        ] {
            assert!(
                leer(dicho).is_none_or(|t| !t.actos.iter().any(|a| a.cambia())),
                "{dicho}"
            );
        }
    }

    /// «Para el disco ese»: es música, y manda pararlo. «Algo para editar fotos» no manda nada.
    #[test]
    fn se_sabe_que_manda_y_de_que_dice_que_es() {
        assert_eq!(
            de_que_dice_que_es("para el disco ese"),
            Some(Category::Music)
        );
        assert_eq!(de_que_dice_que_es("borra la peli"), Some(Category::Movies));
        assert_eq!(de_que_dice_que_es("para el de brubeck"), None);
        for (dicho, acto) in [
            ("para el disco ese", Acto::Parar),
            ("borra el openttd que no era eso", Acto::Borrar),
            ("sigue con el", Acto::Seguir),
            ("abre el gimp", Acto::Abrir),
            ("把那张专辑暂停", Acto::Parar),
        ] {
            assert!(manda(dicho, acto), "{dicho}");
        }
        for dicho in [
            "algo para editar fotos",
            "no borres nada",
            "¿qué hay?",
            "si lo borras, avísame",
        ] {
            assert!(
                !manda(dicho, Acto::Parar) && !manda(dicho, Acto::Borrar),
                "{dicho}"
            );
        }
    }
}
