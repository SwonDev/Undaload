//! Quién se encarga de lo que se pide: el camino corto, que contesta al momento con una sola cosa, o quien trabaja paso
//! a paso y puede mirar antes de hacer.
//!
//! El corto solo vale para una orden que se entiende entera sin mirar nada. Con un problema que averiguar, una
//! condición, varias cosas o un «encárgate», lo que haría es quedarse con un trozo y dar lo demás por oído. Se decide
//! por cómo está dicho, sin preguntar al modelo: así lo sencillo sigue siendo inmediato y lo otro no espera dos veces.

use crate::acciones::{Accion, Peticion};
use crate::agente::orden::Tema;
use crate::assistant::{Category, Decision, strip_accents};
use crate::claves::TAPADA;

/// Lo dicho, partido en palabras llanas, con lo que hace falta saber de dónde estaba cada una.
pub(crate) struct Dicho {
    /// Todo seguido, con un espacio a cada lado: para buscar trozos.
    seguido: String,
    palabras: Vec<Palabra>,
}

struct Palabra {
    llana: String,
    /// Empieza una frase o va detrás de una coma o de una «y».
    empieza: bool,
}

impl Dicho {
    pub(crate) fn de(texto: &str) -> Self {
        let mut palabras: Vec<Palabra> = Vec::new();
        let mut empieza = true;
        // El apóstrofo que pone el teclado del Mac es otro.
        let texto = &texto.replace('’', "'");
        for suelta in texto.split_whitespace() {
            // «sí» contesta y «si» pone una condición; «qué» pregunta y «que» pide. Solo en eso cuenta la tilde.
            let limpia = suelta.trim_matches(|c: char| !c.is_alphanumeric());
            let baja = limpia.to_lowercase();
            let llana = if ["sí", "qué"].contains(&baja.as_str()) {
                baja
            } else {
                strip_accents(&limpia.to_lowercase())
            };
            let enlaza = [
                "y", "e", "luego", "despues", "tambien", "ademas", "mientras",
            ]
            .contains(&llana.as_str());
            if !llana.is_empty() {
                palabras.push(Palabra { llana, empieza });
                empieza = enlaza;
            }
            empieza |= suelta.ends_with([',', '.', ';', ':', '?', '!']);
        }
        let seguido: Vec<&str> = palabras.iter().map(|p| p.llana.as_str()).collect();
        Self {
            seguido: format!(" {} ", seguido.join(" ")),
            palabras,
        }
    }

    pub(crate) fn lleva(&self, trozos: &[&str]) -> bool {
        trozos.iter().any(|t| self.seguido.contains(t))
    }
}

/// Se lo deja a él.
const ENCARGO: &[&str] = &[
    " encargate ",
    " encargarte ",
    " encargues ",
    " ocupate ",
    " apanatelas ",
    " todo listo ",
    " a punto ",
    " hazlo todo ",
    " tu solo ",
];
/// Algo no va, o se quiere saber por qué. Una palabra a medias vale por todas las suyas: «atascad», atascada.
const CAUSA: &[&str] = &[
    " por que ",
    " por qué ",
    " qué pasa ",
    " qué le pasa ",
    " qué me pasa ",
    " qué ha pasado ",
    " que pasa ",
    " no va ",
    " no me va ",
    " no funciona ",
    " no me funciona ",
    " no se abre ",
    " no abre ",
    " no me abre ",
    " no me deja abrir",
    " no arranca ",
    " se cierra ",
    " no aparece ",
    " no carga ",
    " no me carga ",
    " no suena ",
    " no se oye ",
    " no se ve ",
    " no encuentra ",
    " no avanza ",
    " no baja ",
    " no me llega",
    " no se duerme ",
    " sin dormirse ",
    " sin dormir ",
    " no hay manera ",
    " se ha parado ",
    " ha dejado de baj",
    " ha dejado de descarg",
    " ha dejado de funcion",
    " ha dejado de ir ",
    " se ha quedado ",
    " lleva parad",
    " sin moverse ",
    " sin avanzar ",
    " no se mueve ",
    " atascad",
    " clavad",
    " arregla",
    " a pedales ",
    " a tirones ",
    " va fatal ",
    " va lent",
    " va muy lent",
    " va mas lent",
    " en qué se ha ido ",
    " aun asi ",
    " me falta",
    " le falta",
    // «Odisea completa» es lo que se busca.
    " completa la ",
    " completa el ",
    " completa las ",
    " completa los ",
    " completa por ",
    " completar",
    " se completa",
    " al dia ",
    " a cuadros ",
    " se ve rar",
    " se ve mal ",
    " se ve negr",
    " se ve verde ",
    " parpade",
    " pixelad",
    " sin imagen ",
    " sin sonido ",
    " sin voces ",
    " no tiene imagen ",
    " no tiene sonido ",
    " no contesta",
    " da error ",
    " error de ",
    " desfasad",
    " sobrecargad",
    " se llena",
    " esta lleno ",
    " como se puede evitar ",
    " como se corrige ",
    " como se arregla ",
    " esta danad",
    " se traba",
    " se congela",
    // Con más de una palabra: sueltas también salen en títulos.
    " stuttering",
    " not working",
    " doesn't work",
    " does not work",
    " won't open",
    " can't open",
    " can't be opened",
    " could not mount",
    " couldn't mount",
    " test failed",
    " stopped working",
    " is broken",
    " is damaged",
    " no sound ",
    " no picture ",
    " fix it",
    " fix this",
    " too slow ",
    // En chino las palabras no se separan.
    "打不开",
    "不能用",
    "没有声音",
    "没声音",
    "没有画面",
    "黑屏",
    "卡住",
    "太慢",
    "修复",
    "修好",
    "坏了",
    "没有空间",
    "空间不足",
    "无法打开",
    "无法播放",
];
/// Con esto delante, lo que sigue es un título aunque suene a avería: «busca No va más».
const PIDE_ALGO: &[&str] = &[
    "busca",
    "buscame",
    "baja",
    "bajame",
    "descarga",
    "descargame",
    "ver",
    "pon",
    "ponme",
    "quiero",
    "quisiera",
    "escuchar",
    "leer",
];
/// Con lo que se empieza a pedir algo. Con «-lo» o «-la» detrás se sigue hablando de lo mismo, y no cuenta como otra.
const VERBOS: &[&str] = &[
    "abre",
    "apaga",
    "avisa",
    "baja",
    "borra",
    "busca",
    "cambia",
    "cierra",
    "comprime",
    "comprueba",
    "consigue",
    "convierte",
    "crea",
    "deja",
    "descarga",
    "descomprime",
    "enciende",
    "haz",
    "instala",
    "junta",
    "lee",
    "limita",
    "llama",
    "manda",
    "mete",
    "mira",
    "mueve",
    "ordena",
    "para",
    "pasa",
    "pausa",
    "pon",
    "quita",
    "renombra",
    "sigue",
    "tira",
    "vacia",
];
/// Con muchas cosas a la vez no hay una sola orden que dar.
const A_LOTES: &[&str] = &[
    "convierte",
    "pasa",
    "mueve",
    "renombra",
    "mete",
    "junta",
    "pon",
];
/// De esto sabe el camino corto, aunque se pregunte por qué o se pida que lo arregle.
const PUERTOS: &[&str] = &[
    // Suelto también es un sitio: «Puerto Rico», «Puerto Escondido».
    " puertos ",
    " el puerto ",
    " un puerto ",
    " mi puerto ",
    " puerto cerrado ",
    " puerto abierto ",
    " abrir puerto ",
    " id baja ",
    " id alta ",
    " baja id ",
    " low id ",
];

/// ¿Tiene que llevarlo quien trabaja paso a paso?
#[must_use]
pub fn va_por_pasos(peticion: &str) -> bool {
    let d = Dicho::de(peticion);
    let Some(primera) = d.palabras.first() else {
        return false;
    };
    let vacia = d.lleva(&[
        " vacia la papelera ",
        " vaciar la papelera ",
        " vacies la papelera ",
    ]);
    // Entrar en su router es más que pedirle que los abra: primero se prueba sin entrar.
    let entra = d.lleva(&[" router "])
        && (peticion.contains(TAPADA) || d.lleva(&[" entra ", " entrar ", " entres "]));
    // Un juego de Windows no se ve ni se instala como lo demás: hay que mirar antes qué le hace falta.
    let busca = [
        "busca",
        "buscame",
        "baja",
        "bajame",
        "descarga",
        "descargame",
    ];
    let de_windows = d.lleva(&[" windows "])
        && d.lleva(&[
            " jueg",
            " jugar",
            " programa",
            " abre",
            " funcion",
            " arranc",
        ])
        && !busca.contains(&primera.llana.as_str());
    // La página que tiene delante solo la lee quien trabaja por pasos: el corto contesta que no la ve.
    let de_su_pagina = d.lleva(&[
        " pagina que tengo abierta ",
        " pagina que tengo delante ",
        " pagina abierta ",
        " web que tengo abierta ",
        " esta pagina ",
        " page i have open ",
        " this page ",
        " open page ",
        "这个页面",
        "这个网页",
        "打开的网页",
        "打开的页面",
    ]) && !primera.llana.starts_with("abr")
        && primera.llana != "open";
    // Dónde se guarda lo que baja es cosa de la app, y no de los ajustes de macOS.
    let donde_guarda =
        d.lleva(&[" se guarde ", " se guarden ", " guardar lo que "]) && !d.lleva(&[" pantalla "]);
    if quiere_un_programa(&d, peticion) {
        return false;
    }
    if vacia
        || entra
        || de_windows
        || de_su_pagina
        || donde_guarda
        || habla_de_fuentes(&d, peticion)
        || solo_lo_sabe_el_de_los_pasos(peticion, &d)
        // El corto no sabe cómo va la propia app, y se lo inventaría.
        || crate::agente::saber::de_la_app(peticion).is_some()
        || d.lleva(ENCARGO)
        || condicion(&d)
        || varias(&d)
        || cambia_de_idea(&d)
        || a_lotes(&d)
    {
        return true;
    }
    let sin_mas = d.lleva(PUERTOS)
        && !d.lleva(&[
            " aun asi ",
            " que pasa ",
            " qué pasa ",
            " mira ",
            " puertos abiertos ",
            // Ya los ha mirado ella: lo que falla es otra cosa.
            " sigue igual ",
            " en verde ",
        ]);
    d.lleva(CAUSA) && !sin_mas && !PIDE_ALGO.contains(&primera.llana.as_str())
}

/// «Quiero cortar ruido y ajustar el volumen de una voz» no son dos encargos: le falta con qué hacerlo, y eso se propone.
fn quiere_un_programa(d: &Dicho, peticion: &str) -> bool {
    /// Lo que no hace ninguna herramienta de aquí.
    const CON_OTRO: &[&str] = &[
        " grabar ",
        " editar ",
        " cortar ",
        " recortar ",
        " mezclar ",
        " componer ",
        " dibujar ",
        " retocar ",
        " anotar ",
        " girar ",
        " rotar ",
        " firmar ",
        " rellenar ",
        " unir ",
        " un solo archivo ",
        " transparente ",
        " quitar el fondo ",
        " quitar silencios ",
        " silencios ",
        " escribir notas ",
        " tomar notas ",
        " record ",
        " edit ",
        "笔记",
        "录制",
        "剪辑",
    ];
    /// Con esto habla de lo que tiene en la app.
    const DE_AQUI: &[&str] = &[
        " biblioteca ",
        " papelera ",
        " torrent",
        " descarga",
        " resum",
        " de lo que ",
    ];
    crate::agente::saber::cuenta_para_que(peticion)
        && crate::agente::saber::de_la_app(peticion).is_none()
        && d.lleva(CON_OTRO)
        && !d.lleva(DE_AQUI)
}

/// Va de hacer algo con un archivo o con la pantalla: los menús y las teclas para eso se los inventa, y qué app lo hace, no.
fn de_archivos(d: &Dicho) -> bool {
    d.lleva(&[
        " foto",
        " imagen",
        " logo ",
        " video",
        " audio",
        " pdf",
        " documento",
        " pantalla ",
        " ventana ",
        " captura",
        " grabacion",
        " cancion ",
        " nota",
        " ventilador",
        " photo",
        " image",
        " screen",
        " document",
        "照片",
        "图片",
        "视频",
        "屏幕",
        "风扇",
    ])
}

/// Lo que ha decidido el modelo no le da lo que le falta, que es un programa: busca sus palabras, le enseña modelos de IA,
/// se pone a mirar en la Biblioteca o le nombra uno de memoria.
pub(crate) fn le_falta_un_programa(decision: &Decision, peticion: &str) -> bool {
    use crate::agente::saber::{cuenta_para_que, pide_con_que};
    let d = Dicho::de(peticion);
    match decision {
        Decision::Search(plan) => {
            matches!(plan.category, Category::Software | Category::Other)
                && !plan.install
                && cuenta_para_que(peticion)
        }
        // «¿Quieres que busque uno?»: mejor el que está que el que recuerda. Con un #, habla de algo suyo.
        Decision::Reply(dice) => {
            let ofrece = ["que busque", "search for", "look for", "帮你找", "帮你搜"];
            let quiere = quiere_un_programa(&d, peticion);
            cuenta_para_que(peticion)
                && (quiere
                    || !dice.contains('#')
                        && (pide_con_que(peticion)
                            || ofrece.iter().any(|o| dice.contains(o))
                            || de_archivos(&d) && crate::consejo::dice_los_menus(dice)))
        }
        // Le devuelve su misma pregunta.
        Decision::Pregunta { texto, .. } => {
            cuenta_para_que(peticion) && Dicho::de(texto).seguido == d.seguido
        }
        Decision::Mac(Peticion::Modelos { .. }, _) => {
            cuenta_para_que(peticion) && !d.lleva(&[" modelo", " ia ", " ai ", " model", "模型"])
        }
        Decision::Tarea => quiere_un_programa(&d, peticion),
        _ => false,
    }
}

/// Pide a qué jugar, y el modelo le iba a enseñar modelos de IA.
pub(crate) fn quiere_jugar(decision: &Decision, peticion: &str) -> bool {
    let d = Dicho::de(peticion);
    matches!(decision, Decision::Mac(Peticion::Modelos { .. }, _))
        && d.lleva(&[" jueg", " jugar ", " game", " play ", "游戏"])
        && !d.lleva(&[" modelo", " ia ", " ai ", " model", "模型"])
}

/// Cuenta que algo no va, o pide que se arregle.
pub(crate) fn averia(peticion: &str) -> bool {
    Dicho::de(peticion).lleva(CAUSA)
}

/// De qué va lo que pide, para darle esas herramientas. Si no se nota aquí, el modelo las puede pedir.
pub(crate) fn temas(peticion: &str) -> Vec<Tema> {
    /// Hablan del Mac o de la conexión, aunque no digan que algo va mal.
    const DEL_MAC: &[&str] = &[
        " mac ",
        " macos ",
        " wifi",
        " internet ",
        " red ",
        " router",
        " conexion ",
        " disco",
        " sitio ",
        " espacio ",
        " ocup",
        " altavo",
        " auricular",
        " firewall ",
        " cortafuegos ",
        " spotlight ",
        " bluetooth ",
        " bateria ",
        " ventilador",
        " calient",
        " lent",
        " memoria ",
        " ajustes del sistema ",
        " amule ",
        " emule ",
        " ed2k ",
        " fuente",
        " falla",
        " danad",
        " error",
        " mal ",
        " cuarentena ",
        " drive ",
        " disk ",
        " space ",
        " port ",
        " ports ",
        " kad ",
        " network ",
        " slow",
        "磁盘",
        "硬盘",
        "空间",
        "端口",
        "网络",
        "路由器",
        "占用",
    ];
    const DE_AJUSTES: &[&str] = &[
        " ajust",
        " menu",
        " tema ",
        " color",
        " modo ",
        " tranquil",
        " icono",
        " undine ",
        " hora",
        " noche",
        " manana",
        " tarde",
        " madrugada",
        " a la vez ",
        " simultane",
        " carpeta",
        " guarda",
        " transparen",
        " texto ",
        " letra",
        " activa",
        " desactiva",
        " enciende",
        " apaga",
        " siempre ",
        " nunca ",
        " cada vez ",
        " automatic",
        " solas ",
        " se abra solo ",
        " se abre solo ",
        " se apague solo ",
        " se apaga solo ",
        " se cierre solo ",
        " patrocin",
        " comparti",
        " compart",
        " conexiones ",
        " cerrar ",
        " cierre ",
        " salir ",
        " acab",
        " termin",
        " dormir",
        " duerm",
        " navegador",
        " deshaz",
        " deshacer",
        " como estaba ",
        " rastreador",
        " buscar por dentro ",
        " spotlight ",
        " barra ",
        " compact",
        " kib",
        " kb",
        " mb",
        " mega",
        " lent",
        " despacio ",
        " limite",
        " tope ",
        " porno",
        " adultos ",
        " no bajar ",
        " no baje",
        " volver a ",
        " modelo",
        " ia ",
        " settings ",
        " theme ",
        " dark mode ",
        " folder",
        " always ",
        " never ",
        "设置",
        "主题",
        "文件夹",
        "模型",
    ];
    const DE_PIEZAS: &[&str] = &[
        " pieza",
        " por dentro ",
        " antivirus ",
        " clamav ",
        " reproductor ",
        " mpv ",
        " yt dlp ",
        " yt-dlp ",
        " ffmpeg ",
        " splash ",
        " scummvm ",
        " version anterior ",
        " version de antes ",
    ];
    let d = Dicho::de(peticion);
    let con = |que: &str| {
        por_partes(peticion)
            .iter()
            .filter_map(|p| sin_duda(p))
            .any(|dice| dice.starts_with(que))
    };
    let averias = d.lleva(CAUSA)
        || d.lleva(PUERTOS)
        || d.lleva(ENCARGO)
        || d.lleva(DEL_MAC)
        || con("puertos");
    let ajustes = d.lleva(DE_AJUSTES) || con("ajuste") || con("menu");
    let juegos = d.lleva(&[
        " jueg",
        " jugar",
        " partida",
        " windows ",
        " mast ",
        " exe ",
        " game",
        " play ",
        "游戏",
    ]);
    let piezas = d.lleva(DE_PIEZAS);
    [
        (averias, Tema::Averias),
        (ajustes, Tema::Ajustes),
        (juegos, Tema::Juegos),
        (piezas, Tema::Piezas),
        (habla_de_fuentes(&d, peticion), Tema::Fuentes),
    ]
    .into_iter()
    .filter_map(|(si, tema)| si.then_some(tema))
    .collect()
}

/// Quiere otro sitio donde buscar, o hacer algo con uno: «añade biblioteca.example», «quita esa fuente».
fn habla_de_fuentes(d: &Dicho, peticion: &str) -> bool {
    let nombra = d.lleva(&[
        " fuente ",
        " fuentes ",
        " indexador",
        " torznab ",
        " prowlarr ",
        " jackett ",
        " opds ",
        " source ",
        " sources ",
        " indexer",
        " sitios donde buscar ",
        " sitio donde buscar ",
        " donde mas buscar ",
        "来源",
        "搜索源",
    ]);
    let anade = d.lleva(&[
        " anade", " anadas ", " anadir", " agrega", " mete ", " add ",
    ]);
    let una_web = d.lleva(&[" web ", " sitio ", " pagina ", " site ", " website "])
        || peticion.split_whitespace().any(parece_una_direccion);
    // «Fuente» también es una letra.
    nombra && !d.lleva(&[" tipografi", " letra ", " font"])
        || anade && una_web
        || no_lo_encuentra(d)
}

/// «No encuentro mapas antiguos»: en los sitios de siempre no está, y puede haber otro. Lo que no encuentra de lo suyo, o un
/// botón, no es de esto.
fn no_lo_encuentra(d: &Dicho) -> bool {
    d.lleva(&[
        " no encuentro ",
        " no lo encuentro ",
        " no la encuentro ",
        " no los encuentro ",
        " no las encuentro ",
        " no aparece en ning",
        " no aparece por ning",
        " no sale en ning",
        " no sale por ning",
        " can't find ",
        " cannot find ",
        "找不到",
    ]) && !d.lleva(&[
        " bibliotec",
        " descarg",
        " baje ",
        " bajado ",
        " archivo",
        " carpeta",
        " ajuste",
        " boton",
        " papelera ",
        " opcion",
        " menu ",
        " tenia ",
        " download",
        " library ",
        " folder",
        " file",
        " button",
        " setting",
    ])
}

/// «biblioteca.example», y no «notas.txt».
fn parece_una_direccion(palabra: &str) -> bool {
    const DE_ARCHIVO: [&str; 16] = [
        "txt", "pdf", "epub", "mkv", "mp4", "avi", "mp3", "flac", "zip", "rar", "jpg", "png",
        "cbz", "cbr", "srt", "torrent",
    ];
    // «http://[fe80::1]/», «192.168.1.20:8080»: en casa casi nada tiene nombre.
    let sin_marcas = |c: char| !c.is_alphanumeric() && !matches!(c, '[' | ']');
    let entera = palabra.trim_matches(sin_marcas);
    let (con_esquema, resto) = match entera.split_once("://") {
        Some((esquema, resto)) => (!esquema.is_empty(), resto),
        None => (false, entera),
    };
    if let Some((seis, _)) = resto.strip_prefix('[').and_then(|r| r.split_once(']')) {
        return seis.parse::<std::net::Ipv6Addr>().is_ok();
    }
    let palabra = palabra.trim_matches(|c: char| !c.is_alphanumeric());
    let sitio = palabra.split_once("://").map_or(palabra, |(_, s)| s);
    let servidor = sitio.split(['/', '?', ':']).next().unwrap_or_default();
    if con_esquema && !servidor.is_empty() || servidor.parse::<std::net::Ipv4Addr>().is_ok() {
        return true;
    }
    let Some((antes, fin)) = servidor.rsplit_once('.') else {
        return false;
    };
    !antes.is_empty()
        && fin.len() > 1
        && fin.chars().all(char::is_alphabetic)
        && (palabra.contains('/') || !DE_ARCHIVO.contains(&fin.to_ascii_lowercase().as_str()))
}

/// Habla solo de lo que ya ha visto, o solo de lo que no. Nada si no lo dice.
#[must_use]
pub fn solo_las_vistas(peticion: &str) -> Option<bool> {
    const SIN_VER: &[&str] = &[
        " no he visto ",
        " no hemos visto ",
        " no haya visto ",
        " sin ver ",
        " no vistas ",
        " no vistos ",
        " not watched ",
        " unwatched ",
        " haven't watched ",
        " haven't seen ",
        " not seen ",
        "没看",
        "未看",
    ];
    const VISTAS: &[&str] = &[
        " he visto ",
        " hemos visto ",
        " haya visto ",
        " que vi ",
        " que ya vi ",
        " ya vistas ",
        " ya vistos ",
        " las vistas ",
        " pelis vistas ",
        " peliculas vistas ",
        " series vistas ",
        " i've watched ",
        " i've seen ",
        " have watched ",
        " have seen ",
        " already watched ",
        " already seen ",
        "看过",
        "看完",
    ];
    let d = Dicho::de(peticion);
    if d.lleva(SIN_VER) {
        return Some(false);
    }
    d.lleva(VISTAS).then_some(true)
}

/// Habla de lo que se dijo otro día con el asistente.
#[must_use]
pub fn habla_de_conversaciones(peticion: &str) -> bool {
    // Suelta es un título: «La conversación», «Conversación en La Catedral».
    Dicho::de(peticion).lleva(&[
        " esta conversacion ",
        " esa conversacion ",
        " otra conversacion ",
        " nueva conversacion ",
        " ultima conversacion ",
        " primera conversacion ",
        " conversacion nueva ",
        " conversacion anterior ",
        " conversacion de antes ",
        " conversacion de ayer ",
        " conversacion de hoy ",
        " conversacion del ",
        " conversacion de la semana ",
        " conversacion que ",
        " conversacion en la que ",
        " conversacion en que ",
        " conversacion donde ",
        " conversacion sobre ",
        " nuestra conversacion ",
        " nuestras conversaciones ",
        " mis conversaciones ",
        " tus conversaciones ",
        " las conversaciones ",
        " otras conversaciones ",
        " conversaciones anteriores ",
        " conversaciones guardadas ",
        " conversaciones viejas ",
        " conversaciones de ",
        " borra la conversacion ",
        " borrar la conversacion ",
        " borres la conversacion ",
        " elimina la conversacion ",
        " eliminar la conversacion ",
        " quita la conversacion ",
        " vacia la conversacion ",
        " limpia la conversacion ",
        " olvida la conversacion ",
        " cierra la conversacion ",
        " archiva la conversacion ",
        " guarda la conversacion ",
        " guardar la conversacion ",
        " exporta la conversacion ",
        " exportar la conversacion ",
        " copia la conversacion ",
        " resume la conversacion ",
        " resumen de la conversacion ",
        " renombra la conversacion ",
        " vuelve a la conversacion ",
        " volver a la conversacion ",
        " sigue la conversacion ",
        " en la conversacion ",
        " un chat ",
        " el chat ",
        " este chat ",
        " los chats ",
        " hablamos ",
        " this conversation ",
        " that conversation ",
        " our conversation",
        " my conversation",
        " your conversation",
        " last conversation ",
        " previous conversation",
        " past conversation",
        " conversation about ",
        " conversation where ",
        " delete the conversation ",
        " clear the conversation ",
        " save the conversation ",
        " chats ",
        " we talked ",
        "对话",
        "聊天",
        "聊过",
    ])
}

/// Dice en qué carpeta quiere algo.
#[must_use]
pub fn nombra_una_carpeta(peticion: &str) -> bool {
    Dicho::de(peticion).lleva(&[
        " carpeta ",
        " directorio ",
        " folder ",
        " directory ",
        // Un disco suelto también es un sitio. «Baja el disco de Bach», no.
        " al disco ",
        " a un disco ",
        " a mi disco ",
        " disco externo ",
        " disco duro ",
        " al pendrive ",
        " al usb ",
        " external drive ",
        " external disk ",
        "文件夹",
        "目录",
    ])
}

/// Quiere que se escriba algo en un archivo: «apúntalo en un txt», «guarda un resumen».
#[must_use]
pub fn pide_un_archivo(peticion: &str) -> bool {
    const ESCRIBIR: &[&str] = &[
        " guard", " escrib", " apunt", " anot", " crea", " redact", " registr", " deja", " prepar",
        " haz", " save ", " write", " create", " make ", "保存", "写", "创建", "生成", "记",
    ];
    const DONDE: &[&str] = &[
        " archivo de texto ",
        " un archivo ",
        " un fichero ",
        " un txt ",
        " en txt ",
        " en md ",
        " markdown ",
        " un documento ",
        " un texto ",
        " una nota ",
        " unas notas ",
        " las notas ",
        " un resumen ",
        " el resumen ",
        " una lista ",
        " la lista ",
        " una ficha ",
        " su ficha ",
        " un registro ",
        " un informe ",
        " un indice ",
        " a file ",
        " text file ",
        " a note ",
        " a list ",
        " a summary ",
        " a report ",
        "文件",
        "文本",
        "笔记",
        "清单",
        "摘要",
    ];
    let d = Dicho::de(peticion);
    let de_musica = d.lleva(&[" lista de reproduccion", " playlist", "播放列表"]);
    !de_musica && d.lleva(ESCRIBIR) && d.lleva(DONDE)
}

/// Le importa de quién es algo y si se puede usar: su licencia, sus derechos o a quién citar.
#[must_use]
pub fn pregunta_por_el_permiso(peticion: &str) -> bool {
    /// La palabra, y cuando es otra cosa: casi siempre, un título.
    const O_ES_OTRA_COSA: &[(&str, &[&str])] = &[
        (
            " licencia",
            &[
                " licencia para matar ",
                " licencia para casar",
                " licencia para condu",
                " licencia para espiar ",
                " licencia para sonar ",
                " licencia de condu",
                " licencia de caza ",
                " licencia de armas ",
                " licencia medica ",
                " licenciado ",
                " licenciada ",
            ],
        ),
        (
            " derechos ",
            &[
                " derechos humanos ",
                " derechos civiles ",
                " derechos fundamentales ",
                " derechos sociales ",
                " derechos laborales ",
                " derechos constitucionales ",
                " derechos reproductivos ",
                " derechos animales ",
                " derechos del hombre ",
                " derechos del nino ",
                " derechos del trabajador ",
                " derechos de la mujer ",
                " derechos de la infancia ",
                " derechos de las mujeres ",
                " derechos de los ninos ",
                " derechos de los animales ",
                " derechos de los trabajadores ",
                " derechos de los pueblos ",
            ],
        ),
        (
            " credito",
            &[
                " tarjeta de credito ",
                " tarjetas de credito ",
                " credito hipotecario ",
                " credito bancario ",
                " creditos bancarios ",
                " despues de los creditos ",
                " tras los creditos ",
                " escena post creditos ",
                " creditos finales ",
            ],
        ),
        (
            " licen",
            &[
                " licence to kill ",
                " license to kill ",
                " license to drive ",
                " license to wed ",
                " licencia",
                " licenciad",
            ],
        ),
    ];
    let d = Dicho::de(peticion);
    let veces = |que: &str| d.seguido.matches(que).count();
    let va_de_eso = O_ES_OTRA_COSA
        .iter()
        .any(|(palabra, otras)| veces(palabra) > otras.iter().map(|o| veces(o)).sum::<usize>());
    va_de_eso
        || d.lleva(&[
            " con permiso ",
            " permisos confirmados ",
            " permiso claro ",
            " atribucion ",
            " dominio publico ",
            " reutiliz",
            " uso libre ",
            " libre uso ",
            " de quien es ",
            " puedo usar",
            " copyright",
            " credits ",
            " attribution ",
            " public domain ",
            " royalty ",
            " can i use ",
            " reuse",
            "许可",
            "版权",
            "署名",
            "公共领域",
        ])
}

/// Lo que solo se puede hacer con herramientas que el corto no tiene. Si se queda con ello, busca «Sintel carpeta Cortos».
fn solo_lo_sabe_el_de_los_pasos(peticion: &str, d: &Dicho) -> bool {
    // Enteras: en «abre la carpeta de descargas» no se baja nada.
    const BAJAR: &[&str] = &[
        " baja ",
        " bajame ",
        " bajala ",
        " bajalo ",
        " bajalas ",
        " bajalos ",
        " bajar ",
        " descarga ",
        " descargame ",
        " descargala ",
        " descargalo ",
        " descargar ",
        " guarda ",
        " guardame ",
        " guardala ",
        " guardalo ",
        " guardalas ",
        " guardalos ",
        " pon ",
        " ponla ",
        " ponlo ",
        " mete ",
        " metela ",
        " metelo ",
        " dejala ",
        " dejalo ",
        " download ",
        " save ",
        " put ",
        "下载",
        "保存",
        "放",
    ];
    let a_una_carpeta = nombra_una_carpeta(peticion) && d.lleva(BAJAR);
    let un_documento = d.lleva(&[
        " libro ",
        " pdf ",
        " epub ",
        " documento ",
        " book ",
        " document ",
        "这本书",
        "文档",
    ]);
    let de_la_papelera = d.lleva(&[" papelera ", " trash ", "废纸篓"])
        && d.lleva(&[
            " devuelv",
            " devolv",
            " recuper",
            " restaur",
            " saca",
            " restore ",
            " put back ",
            "恢复",
            "还原",
        ]);
    a_una_carpeta
        || de_la_papelera
        || un_documento && pide_resumen(peticion)
        || pide_un_archivo(peticion)
        || habla_de_conversaciones(peticion)
        || pregunta_por_el_permiso(peticion)
        || maneja_lo_que_suena(d)
}

/// «Pausa la música», «ve al minuto 12», «bájale el volumen».
fn maneja_lo_que_suena(d: &Dicho) -> bool {
    let algo = d.lleva(&[
        " la musica ",
        " la cancion ",
        " la pelicula ",
        " la peli ",
        " el video ",
        " el capitulo ",
        " el episodio ",
        " the music ",
        " the song ",
        " the movie ",
        " the video ",
        "音乐",
        "歌",
        "视频",
        "电影",
    ]);
    let como = d.lleva(&[
        " pausa ",
        " pausame ",
        " para la musica ",
        " quita la pausa ",
        " por donde va ",
        " pause ",
        " resume ",
        " unpause ",
        "暂停",
        "继续播放",
    ]);
    // «Baja el volumen 3 de Akira» es un libro: el del sonido no lleva un número detrás.
    let el_volumen = [" el volumen ", " the volume "].iter().any(|v| {
        d.seguido
            .split_once(v)
            .is_some_and(|(_, sigue)| !sigue.starts_with(|c: char| c.is_ascii_digit()))
    });
    algo && como
        || el_volumen
        || habla_de_lo_puesto(d)
        || d.lleva(&[
            " siguiente cancion ",
            " cancion siguiente ",
            " cancion anterior ",
            " pasa de cancion ",
            " pon la siguiente ",
            " al minuto ",
            " adelanta ",
            " adelantalo ",
            " rebobina ",
            " next song ",
            " to minute ",
            "下一首",
            "上一首",
            "音量",
            "快进",
            "快退",
        ])
}

/// Cuál es solo lo sabe quien ve lo que hay puesto.
fn habla_de_lo_puesto(d: &Dicho) -> bool {
    d.lleva(&[
        " lo que estoy viendo ",
        " lo que estoy escuchando ",
        " lo que esta sonando ",
        " what i'm watching ",
        "正在看的",
        "正在播放的",
    ])
}

/// «Lo que estoy viendo», sin nada puesto.
pub(crate) fn no_hay_nada_puesto(peticion: &str, hay: bool) -> bool {
    !hay && habla_de_lo_puesto(&Dicho::de(peticion))
}

/// Pide que se cuente de qué va algo, y no una cosa concreta.
#[must_use]
pub fn pide_resumen(pregunta: &str) -> bool {
    Dicho::de(pregunta).lleva(&[
        " resum",
        // «Qué» conserva su tilde, y se escribe de las dos maneras.
        " de que va ",
        " de qué va ",
        " de que trata ",
        " de qué trata ",
        " de que habla ",
        " de qué habla ",
        " summar",
        " what is it about ",
        " what's it about ",
        " main points ",
        "总结",
        "概括",
        "讲什么",
        "讲了什么",
    ])
}

/// Quiere que se mire también lo que aún no ha leído: el libro entero, o cómo acaba.
#[must_use]
pub fn quiere_el_libro_entero(peticion: &str) -> bool {
    Dicho::de(peticion).lleva(&[
        " libro entero ",
        " libro completo ",
        " todo el libro ",
        " lo que me falta ",
        " lo que me queda ",
        " como acaba ",
        " como termina ",
        " el final ",
        " whole book ",
        " entire book ",
        " how it ends ",
        " how does it end ",
        " the ending ",
        "整本",
        "全书",
        "结局",
        "怎么结束",
    ])
}

/// Habla de varias que acaban de salir: «tíralas», «pasa esas al disco». Con más palabras ya dice de cuáles.
#[must_use]
pub fn de_las_de_antes(peticion: &str) -> bool {
    const PALABRAS: usize = 10;
    let d = Dicho::de(peticion);
    let con_pronombre =
        |p: &Palabra| p.llana.ends_with('s') && verbo(&p.llana).is_some_and(|(_, entera)| !entera);
    d.palabras.len() <= PALABRAS
        && (d.palabras.iter().any(con_pronombre)
            || d.lleva(&[
                " esas ", " esos ", " estas ", " estos ", " them ", " those ", " these ", "它们",
                "这些", "那些",
            ]))
}

/// Pide que algo quede marcado como visto, o como no visto.
pub(crate) fn pide_marcar(escrito: &str) -> bool {
    Dicho::de(escrito).lleva(&[
        " marca",
        " desmarca",
        " como vist",
        " como no vist",
        " mark ",
        " unmark ",
        " as watched ",
        " as unwatched ",
        "标记",
        "标为",
    ])
}

/// En cuántos trozos lo ha dicho: tras cada coma, cada punto y cada «y».
pub(crate) fn trozos(escrito: &str) -> usize {
    let empiezan = Dicho::de(escrito)
        .palabras
        .iter()
        .filter(|p| p.empieza)
        .count();
    empiezan
        + escrito
            .chars()
            .filter(|c| "，、；。和".contains(*c))
            .count()
}

/// Solo quiere saber algo: no hay nada que hacer aunque la respuesta hable de cambios.
pub(crate) fn pregunta(peticion: &str) -> bool {
    let d = Dicho::de(peticion);
    let empieza = d.palabras.first().is_some_and(|p| {
        [
            "que", "cual", "cuanto", "cuantas", "cuantos", "como", "donde", "por", "dime", "mira",
        ]
        .contains(&p.llana.as_str())
    });
    (peticion.trim_end().ends_with('?') || empieza) && !varias(&d)
}

/// ¿Hay que hacer algo en una web, y no solo saberlo? `para` lo ha escrito el modelo, muchas veces sin forma de pregunta:
/// «a qué hora abre», «horario», «reservar para dos». En la duda es que no: leer no toca nada.
pub(crate) fn hay_que_hacerlo(para: &str) -> bool {
    const DELANTE: [&str; 13] = [
        "para", "quiero", "quiere", "que", "necesito", "puedes", "poder", "ir", "a", "to",
        "please", "want", "wants",
    ];
    const Y: [&str; 7] = ["y", "luego", "despues", "and", "then", "o", "or"];
    // «Apuntarme», «reservarlo».
    const SIN_MAS: [&str; 43] = [
        "reservar",
        "buscar",
        "rellenar",
        "completar",
        "apuntar",
        "inscribir",
        "suscribir",
        "comprar",
        "pedir",
        "encargar",
        "enviar",
        "mandar",
        "escribir",
        "poner",
        "anadir",
        "elegir",
        "seleccionar",
        "marcar",
        "desmarcar",
        "filtrar",
        "descargar",
        "subir",
        "bajar",
        "cambiar",
        "cancelar",
        "anular",
        "borrar",
        "quitar",
        "registrar",
        "crear",
        "publicar",
        "votar",
        "firmar",
        "aceptar",
        "pulsar",
        "contratar",
        "renovar",
        "convertir",
        "traducir",
        "solicitar",
        "calcular",
        "entrar",
        "iniciar",
    ];
    const MANDAN: [&str; 42] = [
        "reserva",
        "busca",
        "rellena",
        "completa",
        "apunta",
        "inscribe",
        "suscribe",
        "compra",
        "pide",
        "encarga",
        "envia",
        "manda",
        "escribe",
        "pon",
        "anade",
        "elige",
        "selecciona",
        "filtra",
        "descarga",
        "sube",
        "baja",
        "cambia",
        "cancela",
        "anula",
        "borra",
        "quita",
        "registra",
        "crea",
        "publica",
        "vota",
        "firma",
        "acepta",
        "pulsa",
        "contrata",
        "renueva",
        "convierte",
        "traduce",
        "solicita",
        "calcula",
        "entra",
        "inicia",
        "comentar",
    ];
    const DETRAS: [&str; 7] = ["", "me", "nos", "lo", "la", "los", "las"];
    const DO: [&str; 32] = [
        "book",
        "reserve",
        "fill",
        "sign",
        "order",
        "buy",
        "add",
        "select",
        "choose",
        "send",
        "submit",
        "log",
        "click",
        "register",
        "change",
        "create",
        "set",
        "apply",
        "filter",
        "sort",
        "post",
        "accept",
        "convert",
        "translate",
        "request",
        "enter",
        "subscribe",
        "download",
        "upload",
        "search",
        "calculate",
        "cancel",
    ];
    const EN_CHINO: [&str; 20] = [
        "预订", "预约", "搜索", "填写", "下载", "上传", "提交", "注册", "订阅", "购买", "选择",
        "添加", "发送", "取消", "登录", "修改", "申请", "筛选", "转换", "翻译",
    ];
    if EN_CHINO.iter().any(|v| para.contains(v)) {
        return !para.contains(['吗', '？', '?']);
    }
    if pregunta(para) {
        return false;
    }
    let d = Dicho::de(para);
    let hace = |p: &Palabra| {
        let p = p.llana.as_str();
        let manda = |v: &&str| {
            p.strip_prefix(*v)
                .is_some_and(|cola| DETRAS.contains(&cola))
        };
        DO.contains(&p) || SIN_MAS.iter().any(|v| p.starts_with(v)) || MANDAN.iter().any(manda)
    };
    let llanas = || d.palabras.iter();
    llanas()
        .find(|p| !DELANTE.contains(&p.llana.as_str()))
        .is_some_and(hace)
        || llanas()
            .zip(llanas().skip(1))
            .any(|(antes, p)| Y.contains(&antes.llana.as_str()) && hace(p))
}

/// «Si está parada, síguela», «mira si me falta alguna». «Dime si…» solo pregunta.
fn condicion(d: &Dicho) -> bool {
    d.palabras.iter().enumerate().any(|(i, p)| {
        let antes = i.checked_sub(1).map(|a| d.palabras[a].llana.as_str());
        p.llana == "si"
            && i + 2 < d.palabras.len()
            && (p.empieza && antes.is_some()
                || antes == Some("mira")
                || antes.is_none() && d.palabras.len() > 4)
            && antes != Some("dime")
    })
}

/// Verbo y a quién: «ponme» y «pon» son el mismo, y «ponla» habla de lo de antes.
fn verbo(palabra: &str) -> Option<(&'static str, bool)> {
    VERBOS.iter().find_map(|v| {
        let cola = palabra.strip_prefix(v)?;
        match cola {
            "" | "me" | "le" | "les" | "nos" => Some((*v, true)),
            "lo" | "la" | "los" | "las" | "melo" | "mela" | "melos" | "melas" | "selo" | "sela" => {
                Some((*v, false))
            }
            _ => None,
        }
    })
}

/// Lo que es dejar Undaload a punto. Cada cosa, con lo que la app puede comprobar.
const A_PUNTO: [&str; 3] = [
    "quitar los límites de velocidad que frenen, si los hay",
    "que lleguen conexiones de fuera",
    "que quede sitio en el disco",
];

/// Las cosas que se piden de una vez, si son varias, cada una con sus palabras. Sirve para no dejarse ninguna.
pub(crate) fn por_partes(peticion: &str) -> Vec<String> {
    let d = Dicho::de(peticion);
    if d.lleva(&[" a punto "]) && !d.lleva(&[" a punto de "]) {
        return A_PUNTO.map(str::to_owned).to_vec();
    }
    if !varias(&d) && !cambia_de_idea(&d) {
        return Vec::new();
    }
    let mut partes: Vec<String> = Vec::new();
    let mut sigue = false;
    for suelta in peticion.split_whitespace() {
        let llana = strip_accents(&suelta.to_lowercase());
        let llana = llana.trim_matches(|c: char| !c.is_alphanumeric());
        let empieza = partes.is_empty() || !sigue;
        let otra = verbo(llana).is_some() || ["que", "mejor", "la", "el"].contains(&llana);
        if empieza && (otra || partes.is_empty()) {
            partes.push(String::new());
        }
        if let Some(ultima) = partes.last_mut() {
            ultima.push_str(suelta);
            ultima.push(' ');
        }
        sigue = !(suelta.ends_with([',', '.', ';', ':'])
            || ["y", "e", "luego", "mientras"].contains(&llana));
    }
    let limpia = |p: String| {
        p.trim()
            .trim_end_matches([',', '.', ';', ':'])
            .trim_end_matches(" y")
            .to_owned()
    };
    partes
        .into_iter()
        .map(limpia)
        .filter(|p| !p.is_empty())
        .collect()
}

/// Si pide el tema oscuro o el claro sin más: verdadero, el oscuro. Nada si lo pregunta o si pone un pero.
pub(crate) fn pide_tema(parte: &str) -> Option<bool> {
    let d = Dicho::de(parte);
    let oscuro = d.lleva(&[" tema oscuro ", " modo oscuro "]);
    let claro = d.lleva(&[" tema claro ", " modo claro "]);
    let manda = |p: &Palabra| {
        [
            "pon", "ponme", "ponlo", "poner", "activa", "enciende", "quiero", "cambia", "pasa",
        ]
        .contains(&p.llana.as_str())
    };
    let con_pero = parte.contains('?')
        || d.lleva(&[
            " no ",
            " si ",
            " cuando ",
            " quita",
            " apaga",
            " desactiva",
            " sin ",
        ]);
    (oscuro != claro && !con_pero && d.palabras.iter().any(manda)).then_some(oscuro)
}

/// Con qué herramienta se hace una parte que solo se entiende de una manera, y que el modelo confunde: «para la de
/// Ubuntu» no es para qué, y «que no suba» no habla de la bajada.
pub(crate) fn sin_duda(parte: &str) -> Option<String> {
    if let Some(n) = A_PUNTO.iter().position(|p| *p == parte) {
        return Some(["limitar, con 0", "puertos, con abrir", "espacio"][n].to_owned());
    }
    let d = Dicho::de(parte);
    if d.lleva(&[" no baje", " no descargue", " sin bajar "])
        && !d.lleva(&[" mas de "])
        && let Some((desde, hasta)) = dos_horas(&d)
    {
        return Some(format!("ajuste, horas_sin_bajar, {desde}-{hasta}"));
    }
    if d.lleva(&[" que no ", " limita", " como mucho "])
        && d.palabras.iter().any(|p| p.llana.parse::<f64>().is_ok())
    {
        let de = |trozos: &[&str]| {
            d.palabras
                .iter()
                .any(|p| trozos.contains(&p.llana.as_str()))
        };
        match (
            de(&["suba", "suban", "subida", "subir"]),
            de(&["baje", "bajen", "bajada", "bajar"]),
        ) {
            (true, false) => return Some("limitar, solo subida_kib".to_owned()),
            (false, true) => return Some("limitar, solo bajada_kib".to_owned()),
            _ => {}
        }
    }
    let quita = |p: &Palabra| {
        verbo(&p.llana)
            .is_some_and(|(v, propia)| !propia && ["quita", "borra", "tira"].contains(&v))
    };
    if d.lleva(&[" la otra ", " el otro ", " la de antes ", " el de antes "])
        && d.palabras.iter().any(quita)
    {
        return Some("hacer, papelera; mira antes descargas".to_owned());
    }
    if d.lleva(&[
        " tema oscuro ",
        " tema claro ",
        " modo oscuro ",
        " modo claro ",
    ]) {
        return Some("ajustar, tema_oscuro".to_owned());
    }
    let (primera, segunda) = (d.palabras.first()?, d.palabras.get(1)?);
    let empieza = |raiz: &str| primera.llana.starts_with(raiz);
    let varias = d.lleva(&[" todas ", " todos ", " los capitulos ", " los episodios "]);
    let paso = match () {
        () if varias => None,
        () if empieza("descompr") => Some("descomprimir"),
        () if empieza("conviert") && d.lleva(&[" tele "]) => Some("convertir_tele"),
        () if empieza("renombra") || empieza("llama") => Some("renombrar"),
        () => None,
    };
    if let Some(paso) = paso {
        return Some(format!("hacer, {paso}; su id lo da que_tengo"));
    }
    let otra_cosa = [
        " subtitulo",
        " volumen ",
        " brillo ",
        " limite ",
        " velocidad ",
        " la bajada ",
        " la subida ",
        " calidad ",
    ];
    if verbo(&primera.llana).is_some_and(|(v, propia)| propia && ["baja", "descarga"].contains(&v))
        && !d.lleva(&otra_cosa)
    {
        return Some("bajar, con el r1 que dé buscar".to_owned());
    }
    let cual = ["la", "el", "las", "los", "lo", "todo", "todas"].contains(&segunda.llana.as_str());
    (["para", "pausa"].contains(&primera.llana.as_str()) && cual)
        .then(|| "pausar; su id lo da descargas".to_owned())
}

/// Por qué ese patrón no es lo que ha pedido la persona: no ha hablado de cambiar nombres, o ha puesto un ejemplo
/// («1x01», «S01E01») y el patrón no da eso.
#[must_use]
pub fn patron_distinto(pedido: &str, patron: &str) -> Option<String> {
    const DE_NOMBRES: &[&str] = &[
        " nombre", " renombr", " llam", " titul", " numeral", " numera ", " rename", " name",
        " call ",
    ];
    if !Dicho::de(pedido).lleva(DE_NOMBRES) {
        return Some(
            "La persona no ha pedido cambiar nombres. Para ponerlas en orden, usa «biblioteca» con «ordenar».".to_owned(),
        );
    }
    let suelta = |p: &str| {
        p.trim_matches(|c: char| !c.is_alphanumeric())
            .to_lowercase()
    };
    let cifras = |t: &str| !t.is_empty() && t.bytes().all(|b| b.is_ascii_digit());
    let ejemplo = pedido.split_whitespace().map(suelta).find_map(|p| {
        let (t, e) = p.split_once('x')?;
        if cifras(t) && cifras(e) {
            return Some((p.clone(), if e.len() > 1 { "{t}x{ee}" } else { "{t}x{e}" }));
        }
        None
    });
    let con_s = || {
        pedido.split_whitespace().find_map(|p| {
            let p = p.trim_matches(|c: char| !c.is_alphanumeric());
            let (t, e) = p.strip_prefix(['s', 'S'])?.split_once(['e', 'E'])?;
            let grande = p.starts_with('S');
            (cifras(t) && cifras(e)).then(|| {
                (
                    p.to_owned(),
                    if grande { "S{tt}E{ee}" } else { "s{tt}e{ee}" },
                )
            })
        })
    };
    let (como, bueno) = ejemplo.or_else(con_s)?;
    (!patron.contains(bueno))
        .then(|| format!("La persona lo quiere como «{como}»: pon en el patrón {bueno}, tal cual."))
}

/// «Que no baje», «que de nueve a dos no suba nada»; «que ya lo tengo» no pide.
fn que_pide(d: &Dicho, i: usize) -> bool {
    const PIDEN: &[&str] = &[
        "baje", "bajen", "suba", "suban", "pase", "pasen", "sea", "sean", "avise", "avisen",
        "empiece", "empiecen", "pare", "paren", "siga", "sigan", "guarde", "guarden", "vaya",
        "vayan", "comparta", "duerma", "apague",
    ];
    let mut suyas = d.palabras[i..]
        .iter()
        .skip(1)
        .take_while(|p| p.llana != "que")
        .take(14);
    d.palabras[i].llana == "que" && suyas.any(|p| PIDEN.contains(&p.llana.as_str()))
}

/// «De nueve de la mañana a dos de la tarde», «de 23 a 7»: las dos horas en punto.
fn dos_horas(d: &Dicho) -> Option<(u8, u8)> {
    const EN_LETRA: [&str; 13] = [
        "medianoche",
        "una",
        "dos",
        "tres",
        "cuatro",
        "cinco",
        "seis",
        "siete",
        "ocho",
        "nueve",
        "diez",
        "once",
        "doce",
    ];
    let momento = |i: usize| {
        let sigue = d.palabras[i + 1..].iter().take(3).map(|p| p.llana.as_str());
        sigue
            .take_while(|p| *p != "a")
            .find(|p| ["tarde", "noche"].contains(p))
    };
    let mut horas: Vec<u8> = Vec::new();
    for (i, p) in d.palabras.iter().enumerate().skip(1) {
        let antes = d.palabras[i - 1].llana.as_str();
        if !["de", "a", "las", "la", "y", "hasta", "desde"].contains(&antes) {
            continue;
        }
        let en_letra = EN_LETRA
            .iter()
            .position(|l| *l == p.llana)
            .and_then(|n| u8::try_from(n).ok());
        let hora = match p.llana.as_str() {
            "mediodia" => Some(12),
            otra => en_letra.or_else(|| otra.trim_end_matches(":00").parse().ok()),
        };
        if let Some(h) = hora.filter(|h| *h <= 24) {
            horas.push(match momento(i) {
                Some("noche") if h == 12 => 0,
                Some(_) if h < 12 => h + 12,
                _ => h % 24,
            });
        }
    }
    match horas[..] {
        // «De nueve a dos» son las dos de la tarde.
        [a, b] if b < a && a < 12 && b > 0 => Some((a, b + 12)),
        [a, b] if a != b => Some((a, b)),
        _ => None,
    }
}

/// Dos o más cosas distintas, cada una con lo suyo.
fn varias(d: &Dicho) -> bool {
    let suyas = d.palabras.iter().enumerate().filter(|(i, p)| {
        // «Para» y «baja» también son otras palabras: al final no piden nada.
        // «Que baje de tres en tres» también pide.
        let pide = verbo(&p.llana).map_or_else(|| que_pide(d, *i), |(_, propia)| propia);
        p.empieza && i + 1 < d.palabras.len() && pide
    });
    suyas.count() > 1
}

/// «¿Es gratis y me buscas un juego de karts?»: además de preguntar, pide que se haga algo.
pub(crate) fn pide_algo_mas(peticion: &str) -> bool {
    let d = Dicho::de(peticion);
    d.palabras.iter().enumerate().skip(1).any(|(i, p)| {
        let siguiente = d.palabras.get(i + 1).map_or("", |s| s.llana.as_str());
        // «Me buscas» pide lo mismo que «búscame».
        let pide = if p.llana == "me" {
            siguiente.strip_suffix('s').unwrap_or(siguiente)
        } else {
            &p.llana
        };
        // «Para» casi siempre es la otra palabra.
        let hace = pide != "para" && verbo(pide).is_some();
        p.empieza && (hace || ["quiero", "necesito", "recomienda", "recomiendame"].contains(&pide))
    })
}

/// «Mejor la de 1080p. La otra quítala.»
fn cambia_de_idea(d: &Dicho) -> bool {
    let quita = |p: &Palabra| {
        verbo(&p.llana)
            .is_some_and(|(v, _)| ["quita", "borra", "para", "tira", "pausa"].contains(&v))
    };
    d.lleva(&[" la otra ", " el otro ", " la de antes ", " el de antes "])
        && d.lleva(&[" mejor ", " en vez de ", " al final "])
        && d.palabras.iter().any(quita)
}

fn a_lotes(d: &Dicho) -> bool {
    let muchas =
        d.lleva(&[" todas las ", " todos los ", " a los ", " a las "]) && d.palabras.len() > 5;
    let hace = |p: &Palabra| verbo(&p.llana).is_some_and(|(v, _)| A_LOTES.contains(&v));
    muchas && d.palabras.iter().any(hace)
}

/// Lo que ha decidido el modelo, si de verdad contesta a lo que se ha dicho. Si solo abre un panel sin que se haya
/// pedido, propone los puertos sin venir a cuento, busca una parrafada o se ofrece a hacer algo sin hacerlo, no.
pub(crate) fn se_queda_corto(decision: &Decision, peticion: &str) -> bool {
    let d = Dicho::de(peticion);
    match decision {
        Decision::Mac(Peticion::Ajustes(_), _) => !d.lleva(&[
            " ajuste",
            " panel",
            " preferencias ",
            " configura",
            " cambia",
            " elegir ",
            " elige ",
            " abre",
        ]),
        Decision::Act(Accion::AbrirPuertos, _) => {
            !d.lleva(PUERTOS)
                && !d.lleva(&[
                    " lent",
                    " despacio ",
                    " conexion",
                    " conecta",
                    " router",
                    " velocidad ",
                    " rapido ",
                    " de fuera ",
                ])
        }
        Decision::Search(plan) => plan.query.split_whitespace().count() > MUCHAS,
        Decision::Reply(texto) => {
            let r = strip_accents(&texto.to_lowercase());
            let ofrece = [
                "te lo abro",
                "te la abro",
                "puedo abrirte",
                "quieres que abra",
                "quieres que te abra",
            ];
            texto.trim_end().ends_with('?')
                && ofrece.iter().any(|o| r.contains(o))
                && !peticion.contains('?')
        }
        _ => false,
    }
}

/// Un título tiene menos palabras que esto.
const MUCHAS: usize = 9;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lo_que_hay_que_averiguar_o_lleva_varias_cosas_va_por_pasos() {
        for dicho in [
            "El Mac va a pedales desde esta mañana, ¿qué le pasa?",
            "no me va Internet",
            "se ha parado",
            "la de Nosferatu lleva tres días clavada en el 63 %. Arréglalo",
            "¿Cómo va lo de Ubuntu? Si está parada, síguela",
            "mira si me falta alguna y ponlas en orden",
            "encárgate de todo: consígueme VLC",
            "déjame Undaload a punto",
            "descomprime los planos y, mientras, bájame Sintel",
            "quita los avisos y pon el tema oscuro",
            "Espera, mejor la de 1080p. La otra quítala",
            "convierte todas las películas para la tele",
            "tengo los puertos abiertos y aun así no llega nadie",
            "la clave del router es ••••••••, ábreme los puertos",
            "entra en el router y abre los puertos",
            "Lo del jazz lleva dos días sin moverse. Haz que siga",
            "Internet va fatal",
            "Quiero que lo que baje se guarde en el disco Archivo",
            "Tengo los puertos abiertos y va lento. ¿Por qué?",
            "El jazz me va muy lento. El puerto está en verde y sigue igual",
            "macOS no me deja abrir Faro Estudio",
            "¿Qué dice la página que tengo abierta?",
            "Resúmeme esta página",
            "What does this page say?",
            "这个网页说了什么？",
            "Ubuntu pone que el disco está sobrecargado. ¿Cómo se puede evitar?",
            "¿en qué se ha ido el sitio?",
            "me falta algún capítulo de Costa Negra",
            "a Costa Negra le faltan capítulos",
            "completa la primera temporada",
            "deja mis series al día",
            "Quiero jugar a Cueva de Sal, la que bajé ayer. Es de Windows",
            "Ábreme el juego de Windows ese",
        ] {
            assert!(va_por_pasos(dicho), "{dicho}");
        }
    }

    #[test]
    fn una_averia_lo_es_en_los_tres_idiomas_y_un_titulo_no() {
        for dicho in [
            "it says it is damaged and can’t be opened",
            "Charada has random micro stuttering",
            "《大都会》打不开，帮我看看",
        ] {
            assert!(averia(dicho) && va_por_pasos(dicho), "{dicho}");
        }
        for titulo in ["Broken Arrow", "Can't Hardly Wait", "Damaged", "无法无天"] {
            assert!(!averia(titulo), "{titulo}");
        }
        // Pide la obra entera, y no que se acabe algo.
        for entera in [
            "homero odisea completa",
            "variaciones goldberg completas",
            "La Revoltosa zarzuela Chapí completa",
        ] {
            assert!(!averia(entera) && !va_por_pasos(entera), "{entera}");
        }
        for acabar in ["completa la primera temporada", "¿por qué no se completa?"] {
            assert!(averia(acabar), "{acabar}");
        }
    }

    #[test]
    fn se_dan_las_herramientas_de_lo_que_va() {
        use Tema::{Ajustes, Averias, Juegos, Piezas};
        let casos: [(&str, &[Tema]); 18] = [
            // Ni son puertos del router ni ajustes: son palabras corrientes (`M23-001`, `M23-003`).
            ("¿Qué es Puerto Rico?", &[]),
            ("algo de Puerto Escondido", &[]),
            ("¿Qué significa la palabra solo?", &[]),
            ("que se apague solo", &[Ajustes]),
            ("¿Por qué tengo el puerto cerrado?", &[Averias]),
            ("la peli no tiene imagen", &[Averias]),
            ("ábreme los puertos del router", &[Averias]),
            ("¿en qué se me ha ido el sitio?", &[Averias]),
            ("encárgate de todo: consígueme VLC", &[Averias]),
            ("que no baje nada de 9 a 14", &[Ajustes]),
            ("ponme el color coral", &[Ajustes]),
            ("consígueme Sintel en español", &[]),
            ("junta las de Chaplin en una colección", &[]),
            ("descomprime los planos", &[]),
            ("ábreme el juego de Windows", &[Juegos]),
            ("¿están bien las piezas?", &[Piezas]),
            ("it says it is damaged and can't be opened", &[Averias]),
            ("磁盘一直提示没有空间", &[Averias]),
        ];
        for (dicho, espera) in casos {
            assert_eq!(temas(dicho), espera, "{dicho}");
        }
    }

    #[test]
    fn una_orden_clara_sigue_siendo_inmediata() {
        for dicho in [
            "quiero ver Nosferatu",
            "busca No va más",
            "ponme Por qué lo llaman amor",
            "búscame VLC, bájalo, instálalo y ábrelo",
            "baja Big Buck Bunny en 4K y cuando acabe ponla en la tele",
            "descomprime The Kingdom, ordénala y conviértela para la tele",
            "para todo",
            "para",
            "sigue con sintel",
            "sí",
            "sí, hazlo",
            "tengo ID baja en el amule, arréglalo",
            "¿por qué tengo ID baja en el aMule?",
            "ábreme los puertos del router",
            "me estoy quedando sin espacio, haz sitio",
            "instala OBS, que ya lo tengo bajado",
            "la primera",
            "busca un juego para Windows",
            "abre esta página",
            "algo de miedo",
            "¿the kingdom tiene virus?",
            "que no baje a más de 2 megas",
            "",
        ] {
            assert!(!va_por_pasos(dicho), "{dicho}");
        }
    }

    #[test]
    fn varias_cosas_se_parten_sin_perder_ninguna() {
        assert_eq!(
            por_partes(
                "déjame todo listo: para la de Ubuntu, baja Sintel en español, que no suba a más de 200 KB/s y pon el tema oscuro"
            ),
            [
                "déjame todo listo",
                "para la de Ubuntu",
                "baja Sintel en español",
                "que no suba a más de 200 KB/s",
                "pon el tema oscuro"
            ]
        );
        assert!(por_partes("quiero ver Nosferatu").is_empty());
        assert!(sin_duda("para la de Ubuntu").is_some_and(|que| que.starts_with("pausar; ")));
        assert_eq!(
            sin_duda("que no suba a más de 200 KB/s").as_deref(),
            Some("limitar, solo subida_kib")
        );
        assert!(pregunta("¿por qué no tengo wifi?") && pregunta("mira cuánto ocupa"));
        for hace in [
            "reservar mesa para dos el sábado",
            "Busca faros y dime cuántos hay",
            "mirar el horario y reservar a las 10",
            "quiero apuntarme al boletín",
            "convertir 300 dólares a euros",
            "book a table for two",
            "下载说明书",
        ] {
            assert!(hay_que_hacerlo(hace), "{hace}");
        }
        for sabe in [
            "a qué hora abre",
            "horario para reservar",
            "¿se puede reservar por la web?",
            "qué se puede comprar ahí",
            "comprobar si abre los lunes",
            "teléfono y dirección",
            "entradas que quedan",
            "comentarios y opiniones",
            "resumir la noticia",
            "opening hours",
            "营业时间",
        ] {
            assert!(!hay_que_hacerlo(sabe), "{sabe}");
        }
        assert!(!pregunta("abre el juego"));
        assert!(sin_duda("baja Sintel").is_some_and(|que| que.starts_with("bajar, ")));
        assert_eq!(sin_duda("baja el volumen"), None);
        assert_eq!(sin_duda("baja los subtítulos de Metropolis"), None);
        for (dicho, paso) in [
            ("descomprime los planos", "descomprimir"),
            ("convierte Metropolis para la tele", "convertir_tele"),
            ("llama a Charada «Charada restaurada»", "renombrar"),
        ] {
            let que = sin_duda(dicho).unwrap_or_default();
            assert!(que.starts_with(&format!("hacer, {paso}")), "{dicho}: {que}");
        }
        assert_eq!(sin_duda("descomprime todos"), None);
        assert_eq!(
            sin_duda("pon el tema oscuro").as_deref(),
            Some("ajustar, tema_oscuro")
        );
        assert_eq!(sin_duda("busca Sintel"), None);
        assert_eq!(
            sin_duda("La otra quítala").as_deref(),
            Some("hacer, papelera; mira antes descargas")
        );
        let partes = por_partes(
            "Que baje tres a la vez, y que de nueve de la mañana a dos de la tarde no baje nada",
        );
        assert_eq!(partes.len(), 2);
        assert_eq!(
            sin_duda(&partes[1]).as_deref(),
            Some("ajuste, horas_sin_bajar, 9-14")
        );
        assert!(por_partes("instala OBS, que ya lo tengo bajado").is_empty());
        assert_eq!(por_partes("déjame Undaload a punto").len(), A_PUNTO.len());
        assert!(por_partes("¿está a punto de acabar?").is_empty());
    }

    #[test]
    fn el_tema_se_entiende_solo_cuando_lo_manda() {
        for (dicho, oscuro) in [
            ("pon el tema oscuro", Some(true)),
            ("ponme el modo claro", Some(false)),
            ("quita el modo oscuro", None),
            ("¿está puesto el tema oscuro?", None),
            ("si es de noche pon el tema oscuro", None),
            ("no pongas el tema oscuro", None),
            ("busca Tema oscuro", None),
        ] {
            assert_eq!(pide_tema(dicho), oscuro, "{dicho}");
        }
    }

    #[test]
    fn las_dos_horas_se_entienden_dichas_de_cualquier_manera() {
        for (dicho, horas) in [
            ("de 23 a 7", (23, 7)),
            ("de nueve a dos", (9, 14)),
            ("de 9:00 a 14:00", (9, 14)),
            ("de doce de la noche a ocho", (0, 8)),
            ("desde las once de la noche hasta las siete", (23, 7)),
        ] {
            assert_eq!(dos_horas(&Dicho::de(dicho)), Some(horas), "{dicho}");
        }
        assert_eq!(dos_horas(&Dicho::de("tres a la vez")), None);
        assert_eq!(
            sin_duda("que no baje a más de 2 megas de 9 a 14").as_deref(),
            Some("limitar, solo bajada_kib")
        );
    }

    #[test]
    fn se_nota_cuando_habla_de_las_que_acaban_de_salir() {
        for si in [
            "Tíralas",
            "bórralas todas",
            "pasa esas al disco Archivo",
            "Delete them",
            "把它们删掉",
        ] {
            assert!(de_las_de_antes(si), "{si}");
        }
        for no in [
            "Tírala",
            "tira las películas de Costa Negra",
            "borra Charada",
            "¿qué has hecho?",
        ] {
            assert!(!de_las_de_antes(no), "{no}");
        }
    }

    #[test]
    fn se_sabe_si_habla_de_otra_conversacion() {
        assert!(habla_de_conversaciones(
            "vuelve a la conversación en la que hablamos de Quijote"
        ));
        assert!(habla_de_conversaciones("find our conversation about Bach"));
        assert!(!habla_de_conversaciones("¿qué tengo a medias?"));
    }

    /// Lo de la 64: con el camino corto se quedaba en buscarlo con esas palabras.
    #[test]
    fn lo_que_el_corto_no_sabe_hacer_va_por_pasos() {
        for si in [
            "Guárdame en un archivo de texto la lista de series que sigo",
            "Baja Sintel a la carpeta Cortos",
            "Vuelve a la conversación en la que hablamos del Quijote",
            "Busca una foto de un tren que pueda reutilizar",
            "¿con qué licencia está?",
            "Resúmeme el PDF del acta",
            "Pausa la música",
            "Pon la siguiente",
            "Ve al minuto 12",
            "¿Por dónde va la película?",
            "¿Puedo tirar lo que estoy viendo a la Papelera?",
            "El vídeo de esa web ha dejado de bajar, antes iba",
            "Bájale el volumen a 40",
            "sube el volumen",
            "Devuelve Charada de la Papelera",
            "Download Sintel to my Shorts folder",
            "Bájame Sintel y déjala en el disco externo",
            "descarga Sintel al disco Archivo",
            "暂停音乐",
        ] {
            assert!(va_por_pasos(si), "{si}");
        }
        for no in [
            "Quiero cortar ruido y ajustar el volumen de una voz.",
            "Busco escribir notas en Markdown y tenerlas offline.",
            "Necesito guardar lo que sale en una zona de la pantalla.",
            "Baja Sintel en 1080p",
            "Busca un libro de Galdós",
            "Pausa Sintel",
            "Vacía la cola",
            "Busca la película El minuto de silencio",
            "abre la carpeta de descargas",
            "Baja el disco de Bach por Gould",
            "baja el volumen 3 de Akira",
            "busca el volumen 12 de One Piece",
            "baja el último disco de Rosalía",
        ] {
            assert!(!va_por_pasos(no), "{no}");
        }
    }

    /// Con el modelo de la app: a quien pedía un programa le salía «TheKefka», una búsqueda de «hacer instrumentos» o modelos
    /// de IA para la música.
    #[test]
    fn a_quien_le_falta_un_programa_se_le_propone() {
        let dice = |t: &str| Decision::Reply(t.to_owned());
        let modelos = Decision::Mac(
            Peticion::Modelos {
                para: crate::acciones::ParaQue::Musica,
                que_quepan: true,
                palabras: None,
            },
            String::new(),
        );
        let busca = |que: &str| {
            let mut plan = crate::lista::busqueda_a_ciegas(que);
            plan.category = Category::Other;
            Decision::Search(plan)
        };
        for (decision, pide) in [
            (
                dice("TheKefka"),
                "¿Qué programa abre un archivo RAR en Mac?",
            ),
            (
                dice("Con pdfjoin. ¿Quieres que busque alguna?"),
                "¿Cómo junto varios PDF en uno?",
            ),
            (
                modelos.clone(),
                "Quiero hacer una canción con instrumentos en el Mac.",
            ),
            (
                busca("llevar cuentas casa"),
                "Necesito llevar las cuentas de mi casa.",
            ),
            (
                Decision::Tarea,
                "Quiero girar una imagen que quedó de lado.",
            ),
            (
                dice("¿La #1 es la que quieres girar?"),
                "Quiero girar una imagen que quedó de lado.",
            ),
            // En Monitor de Actividad no hay esa pestaña.
            (
                dice("Pulsa en la pestaña Ventiladores de Monitor de Actividad."),
                "¿Cómo veo las RPM del ventilador del Mac?",
            ),
            (
                Decision::Pregunta {
                    texto: "¿Cómo quito el fondo blanco de una foto?".into(),
                    opciones: Vec::new(),
                },
                "¿Cómo quito el fondo blanco de una foto?",
            ),
        ] {
            assert!(le_falta_un_programa(&decision, pide), "{pide}");
        }
        for (decision, pide) in [
            // Se hace con el Mac, y dice con qué.
            (
                dice("Con la app Notas, que viene con el Mac."),
                "¿Cómo apunto notas en el Mac?",
            ),
            // Esto no es cosa de un programa.
            (
                dice("Menú Apple, Reiniciar."),
                "¿Cómo puedo reiniciar el Mac?",
            ),
            (
                dice("¿La #2?"),
                "Necesito guardar una copia más pequeña de un clip.",
            ),
            (modelos, "Quiero un modelo de IA para hacer música"),
            (busca("Nosferatu"), "Quiero ver Nosferatu"),
            (
                Decision::Tarea,
                "Quiero unir las de Chaplin de mi Biblioteca",
            ),
            (dice("Claro."), "Quiero que me expliques los torrents"),
        ] {
            assert!(!le_falta_un_programa(&decision, pide), "{pide}");
        }
        let modelos = Decision::Mac(
            Peticion::Modelos {
                para: crate::acciones::ParaQue::Chat,
                que_quepan: true,
                palabras: None,
            },
            String::new(),
        );
        assert!(quiere_jugar(
            &modelos,
            "¿Hay una historia interactiva que pueda jugar en Mac?"
        ));
        assert!(!quiere_jugar(
            &modelos,
            "Un modelo de IA que sepa jugar al ajedrez"
        ));
        assert!(!quiere_jugar(&Decision::Tarea, "Instala el juego y ábrelo"));
    }

    #[test]
    fn se_sabe_si_habla_de_donde_buscar() {
        for si in [
            "Añade biblioteca.example",
            "Añade https://192.168.1.20",
            "Añade 192.168.1.20",
            "añade 192.168.1.20:8080, que es mi servidor",
            "add http://[fd00::20]:8080/",
            "añade http://nas/libros",
            "añade esta web para buscar mapas",
            "¿Qué fuentes tienes?",
            "quita esa fuente",
            "add https://feeds.example/rss as a source",
            // Sin decir la palabra.
            "No encuentro mapas antiguos de Lisboa",
            "esa ópera no aparece por ningún lado",
            "I can't find old radio plays",
        ] {
            assert!(temas(si).contains(&Tema::Fuentes), "{si}");
            assert!(va_por_pasos(si), "{si}");
        }
        for no in [
            "Añade Sintel a la colección Cortos",
            "añade notas.txt a la Biblioteca",
            "añade la versión 1.20.3 a la lista",
            "añade los 192.168 archivos a la Biblioteca",
            "baja la fuente tipográfica Inter",
            "Baja Sintel en 1080p",
            "busca El manantial",
            "no encuentro el archivo que bajé ayer",
            "no encuentro el botón de pausar",
            "quiero ver Nosferatu",
            "algo de miedo",
        ] {
            assert!(!temas(no).contains(&Tema::Fuentes), "{no}");
        }
        assert!(!va_por_pasos("Baja Sintel en 1080p"));
    }

    #[test]
    fn sin_nada_puesto_se_dice_y_no_se_buscan_averias() {
        let pide = "¿Puedo tirar lo que estoy viendo a la Papelera?";
        assert!(no_hay_nada_puesto(pide, false));
        assert!(!no_hay_nada_puesto(pide, true));
        assert!(!no_hay_nada_puesto("Tira Sintel a la Papelera", false));
    }

    #[test]
    fn se_sabe_si_nombra_una_carpeta() {
        assert!(nombra_una_carpeta("Baja Sintel a la carpeta Cortos"));
        assert!(nombra_una_carpeta("save it in my comics folder."));
        assert!(!nombra_una_carpeta("Baja Sintel en 1080p"));
    }

    #[test]
    fn se_sabe_si_quiere_un_archivo() {
        for si in [
            "Guárdame la lista de lo que me falta en un txt",
            "apunta esto en una nota",
            "escribe un resumen y déjalo en Cómics",
            "save a list of my comics",
            "把清单保存成文件",
        ] {
            assert!(pide_un_archivo(si), "{si}");
        }
        for no in [
            "Crea una lista de reproducción con lo de Bach",
            "¿qué tengo a medias?",
            "guarda la foto en Trenes",
        ] {
            assert!(!pide_un_archivo(no), "{no}");
        }
    }

    #[test]
    fn un_titulo_no_pregunta_por_el_permiso_ni_por_lo_hablado() {
        for titulo in [
            "Licencia para matar",
            "busca 007 Licencia para matar",
            "¿Tienes Licencia para matar en español?",
            "Licencia para casarse hasta que la boda nos separe",
            "Licence to Kill 1989",
            "License to Drive",
            "El licenciado Vidriera",
            "La conversación",
            "La conversación, de Coppola",
            "quiero ver La conversación",
            "Conversación en La Catedral",
            "Conversaciones con mi jardinero",
            "Conversaciones con Dios",
            "The Conversation 1974",
            "Busco grabar, cortar y mezclar una conversación.",
            "documental sobre los derechos humanos",
            "Declaración universal de los derechos humanos",
            "Vindicación de los derechos de la mujer",
            "Los derechos del hombre",
            "películas sobre los derechos civiles",
            "Tarjeta de crédito",
            "¿Hay escena después de los créditos en Dune?",
        ] {
            assert!(
                !pregunta_por_el_permiso(titulo) && !habla_de_conversaciones(titulo),
                "{titulo}"
            );
        }
    }

    #[test]
    fn quien_pregunta_por_el_permiso_o_por_lo_hablado_no_se_pierde() {
        for si in [
            "¿con qué licencia está?",
            "¿Qué licencia tiene?",
            "¿Qué licencia tiene Licencia para matar?",
            "¿Necesito licencia para usar esta foto?",
            "fotos de Lisboa con licencia libre",
            "música sin derechos para un vídeo",
            "¿De quién son los derechos?",
            "¿Quién tiene los derechos de esta canción?",
            "busca una imagen de arquitectura con derechos aptos",
            "crea una ficha con origen y derechos",
            "¿Está libre de derechos de autor?",
            "¿A quién tengo que dar crédito?",
            "guárdala y registra crédito",
            "Prepara una carpeta con un visual NASA y su ficha de créditos",
            "Busca una pieza de NASA con licencia de tercero",
            "what license does it have?",
            "is it copyright free?",
            "borra la conversación",
            "Vuelve a la conversación en la que hablamos del Quijote",
            "busca en nuestras conversaciones lo de Bach",
            "abre la conversación de ayer",
            "¿qué te dije en la otra conversación?",
            "empieza una nueva conversación",
            "resume la conversación",
            "find our conversation about Bach",
            "delete this conversation",
        ] {
            assert!(
                pregunta_por_el_permiso(si) || habla_de_conversaciones(si),
                "{si}"
            );
        }
    }

    #[test]
    fn se_sabe_si_pregunta_por_el_permiso() {
        for si in [
            "Busca una foto de un tren de dominio público",
            "¿con qué licencia está?",
            "una imagen que se pueda reutilizar",
            "¿la puedo usar en mi web?",
            "find a photo with a free license",
            "这张图的版权是谁的",
        ] {
            assert!(pregunta_por_el_permiso(si), "{si}");
        }
        for no in ["Bájame Sintel en 1080p", "dale permiso al micrófono"] {
            assert!(!pregunta_por_el_permiso(no), "{no}");
        }
    }

    #[test]
    fn se_sabe_si_pide_un_resumen_o_el_libro_entero() {
        for si in [
            "Resúmeme el libro",
            "¿De qué va?",
            "de qué trata",
            "Summarize it",
            "总结一下",
        ] {
            assert!(pide_resumen(si), "{si}");
        }
        assert!(!pide_resumen("¿Quién era el capitán?"));
        for si in [
            "Cuéntame cómo acaba El faro",
            "míralo en el libro entero",
            "How does it end?",
            "这本书的结局是什么",
        ] {
            assert!(quiere_el_libro_entero(si), "{si}");
        }
        for no in ["¿Quién es Ana en El faro?", "Resúmeme el libro"] {
            assert!(!quiere_el_libro_entero(no), "{no}");
        }
    }

    #[test]
    fn el_patron_tiene_que_dar_lo_que_puso_de_ejemplo() {
        let pide = "ponles el nombre así: Costa Negra 1x01, Costa Negra 1x02";
        assert!(
            patron_distinto(pide, "Costa Negra {t}{ee}").is_some_and(|m| m.contains("{t}x{ee}"))
        );
        assert_eq!(patron_distinto(pide, "Costa Negra {t}x{ee}"), None);
        assert!(
            patron_distinto("que se llamen como Faro S01E01", "Faro {t}x{ee}")
                .is_some_and(|m| m.contains("S{tt}E{ee}"))
        );
        assert!(
            patron_distinto("mira si me falta alguna y ponlas en orden", "{n}")
                .is_some_and(|m| m.contains("ordenar"))
        );
        assert_eq!(
            patron_distinto("llámalas Verano y su número", "Verano {n}"),
            None
        );
    }
}
