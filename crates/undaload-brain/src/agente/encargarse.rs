//! «Encárgate de todo»: cuándo lo dice la persona, qué deja en manos del asistente y qué se pregunta igual.
//!
//! Lo da ella, con sus palabras o con el interruptor de la app; el modelo no puede pedirlo ni hay herramienta que lo
//! encienda. Lo que haya que preguntarle de todos modos se aparta y se le enseña junto al acabar, para que lo demás no
//! se quede esperando. Después de leer algo escrito por otros solo vale para lo que ella había pedido por su nombre con
//! cosas que ya estaban delante: ver [`previsto`].

use std::collections::BTreeSet;

use super::cerebro::Dicho;
use super::orden::{Ajuste, DeVarias, Orden};
use super::permiso::{Ambito, Efecto, Uso};
use super::tarea::Tarea;
use crate::acciones::Faena;
use crate::assistant::strip_accents;
use crate::biblioteca::EnBiblioteca;
use crate::topes::{Topes, busca};

/// Para cuánto lo deja.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cuanto {
    /// Para lo que acaba de pedir.
    EsteEncargo,
    /// Para un rato.
    UnRato,
    /// Hasta que lo apague.
    Siempre,
}

/// Lo que mide la app de una orden cuando la persona se lo ha dejado encargado.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Encargado {
    /// Las cosas de verdad sobre las que se haría, por una clave que no cambia.
    pub objetos: Vec<String>,
    /// La app sabe algo por lo que esto se pregunta de todos modos: se ha encargado desde un móvil y hay que tener el Mac
    /// delante, o lo leería un modelo que no está en este Mac.
    pub aparte: bool,
}

/// Lo que se le dice al modelo al empezar un encargo así.
pub const AVISO: &str = "La persona te lo ha dejado encargado y puede que no esté. No le preguntes: elige lo más \
     razonable y sigue. Si algo queda apartado para que lo decida ella, haz lo demás; la app se lo pregunta al acabar.";

/// Con esto se lo deja. En «encárgate de bajarla» también: es lo que se pide.
const LO_DEJA: &[&str] = &[
    " encargate ",
    " te encargas ",
    " que te encargues ",
    " ocupate ",
    " te ocupas ",
    " que te ocupes ",
    " hazte cargo ",
    " te haces cargo ",
    " te hagas cargo ",
    " en tus manos ",
    " te dejo a cargo ",
    " quedas a cargo ",
    " por tu cuenta ",
    " toma la iniciativa ",
    " te autorizo ",
    " queda autorizado ",
    " hazlo todo tu ",
    " hazlo tu todo ",
    " sin preguntarme ",
    " sin consultarme ",
    " no hace falta que me preguntes ",
    " no hace falta que me consultes ",
    " no hace falta que preguntes ",
    " take care of ",
    " takes care of ",
    " take charge ",
    " take the lead ",
    " take over ",
    " on your own ",
    " all yourself ",
    " it yourself ",
    " job yourself ",
    " choices yourself ",
    " without asking ",
    " no need to ask ",
    " don t need to ask ",
    " dont need to ask ",
    " use your judgment ",
    " use your own judgment ",
    " i authorize you ",
    " in your hands ",
    " leave it to you ",
    " leave this to you ",
    " handle everything ",
    " handle it all ",
    " handle this ",
    " handle the ",
    " handle all ",
    " from start to finish ",
    " no need to pause ",
    " no need to check ",
    " tu decides ",
    " decide tu ",
    " tu mandas ",
    " a tu criterio ",
    " a tu aire ",
    " confio en ti ",
    " lo que tu veas ",
    " como tu veas ",
    " full autonomy ",
    " i trust you ",
    " your call ",
    " you decide ",
    " make the call ",
    " up to you ",
    " have at it ",
    " me fio de ti ",
    " you choose ",
    " you see fit ",
    " you think best ",
    " haz y deshaz ",
    " don t come back to me ",
    " own the ",
    " you own this ",
    " you own it ",
    " take it from here ",
    " my go ahead ",
    " you have approval ",
    " you have permission ",
    " you have my permission ",
    " you have my approval ",
    " free rein ",
    " green light to ",
    " don t need to approve ",
    " no need to approve ",
    " no need to confirm ",
    " tienes permiso para ",
    " tienes mi permiso ",
    " te doy permiso ",
    " tienes via libre ",
    " te doy via libre ",
    " tienes carta blanca ",
    " te doy carta blanca ",
    " no necesito aprobar ",
    " no necesito confirmar ",
    " no hace falta que confirme ",
    " no hace falta confirmar ",
    " ocupate tu ",
];
/// Esto solo lo deja si se acaba ahí: «no me preguntes por qué» no deja nada.
const LO_DEJA_Y_PUNTO: &[&str] = &[
    " no me preguntes ",
    " no me consultes ",
    " do not ask me ",
    " don t ask me ",
    " dont ask me ",
];
const SIGUE_IGUAL: &[&str] = &[
    ".", "nada", "mas", "nunca", "cada", "antes", "y", "en", "anything", "again", "and", "each",
    "every", "about", "just",
];
const LO_DEJA_EN_CHINO: &[&str] = &[
    "全部交给你",
    "都交给你",
    "交给你处理",
    "交给你办",
    "交给你来",
    "由你处理",
    "由你完成",
    "由你安排",
    "由你决定",
    "由你负责",
    "你来处理",
    "你全程负责",
    "你负责",
    "你自己做完",
    "你自己完成",
    "自行完成",
    "自行决定",
    "你处理到底",
    "你都做完",
    "都做完",
    "你直接",
    "我同意你",
    "我授权你",
    "不用问我",
    "不用单独问我",
    "不用逐个问我",
    "不用再问我",
    "别问我",
    "无需问我",
    "你看着办",
    "你全权",
    "全权处理",
    "全权负责",
    "全权交给你",
    "你自行判断",
    "你自己判断",
    "你自己决定",
    "你做主",
    "放手去做",
    "你自己搞定",
    "你全部搞定",
    "你定就行",
    "你说了算",
    "你来定",
    "随便你",
    "全自动",
    "全程自动",
    "相信你",
    "都你来",
    "你来做",
    "你来选",
    "你自己选",
    "不用给我看每",
    "自动处理",
    "按你觉得",
];
/// Lo que se encarga es solo contar algo: no da permiso para nada.
const SOLO_CUENTA: &[&str] = &[
    "avis", "inform", "notif", "decir", "contar", "record", "explic", "ensen", "mostr", "pregunt",
    "mir", "letting", "telling", "remind", "show", "asking", "explain", "yourself",
];
const SOLO_CUENTA_EN_CHINO: &[&str] = &["通知", "提醒", "告诉", "汇报"];
/// Que no se le pregunte: una de estas y, cerca, una de las de abajo.
const QUE_NO: &[&str] = &[
    "no", "ni", "sin", "nunca", "jamas", "cero", "nada", "don", "dont", "not", "never", "without",
    "skip", "zero", "stop",
];
const PREGUNTAR: &[&str] = &[
    "preguntes",
    "preguntarme",
    "preguntar",
    "consultes",
    "consultarme",
    "consultar",
    "pidas",
    "pedirme",
    "confirmes",
    "confirmar",
    "confirmacion",
    "confirmaciones",
    "confirme",
    "molestes",
    "molestarme",
    "interrumpas",
    "interrumpirme",
    "apruebe",
    "aprobar",
    "permiso",
    "ask",
    "asking",
    "bother",
    "bothering",
    "interrupt",
    "interrupting",
    "confirm",
    "confirming",
    "confirmation",
    "confirmations",
    "checking",
    "approve",
    "approval",
    "approvals",
    "permission",
    "stopping",
];
/// Con estas, pegada: «sin preguntas». «No entiendo la pregunta» es otra cosa.
const PREGUNTAS: &[&str] = &["preguntas", "questions"];
/// Con una de estas delante, en la misma frase, no lo deja: «no quiero que te encargues de todo».
const NIEGA: &[&str] = &[
    "no",
    "nunca",
    "jamas",
    "tampoco",
    "ni",
    "nada",
    "nadie",
    "ningun",
    "ninguna",
    "sin",
    "deja",
    "dejes",
    "evita",
    "prohibo",
    "prohibido",
    "not",
    "don",
    "dont",
    "never",
    "cannot",
    "won",
    "wont",
    "shouldn",
    "isn",
    "without",
    "neither",
    "nor",
    "stop",
    "avoid",
];
/// Estas llevan un «no» y no niegan el encargo: lo piden.
const NO_NIEGA: &[&str] = &[
    " no me preguntes ",
    " no me consultes ",
    " no hace falta que me preguntes ",
    " no hace falta que me consultes ",
    " no hace falta que preguntes ",
    " sin preguntarme ",
    " sin consultarme ",
    " do not ask me ",
    " don t ask me ",
    " dont ask me ",
    " without asking ",
    " no need to ask ",
    " don t need to ask ",
    " dont need to ask ",
];
const NIEGA_EN_CHINO: &[char] = &['不', '别', '没', '勿', '未', '非', '无'];
/// Delante, en la misma frase, es que lo dice otro.
const LO_DICE_OTRO: &[&str] = &[
    "dice", "dicen", "dijo", "dijeron", "decia", "pone", "ponia", "says", "said", "wrote",
];
/// Lo que alarga el encargo va pegado a él: «encárgate de todo durante una hora» sí; «encárgate de bajarla para esta
/// noche» habla de la noche, no de cuánto dura el permiso.
const DE_TODO: &[&str] = &[" tu", " de todo", " de ello", " todo"];
const UN_RATO: &[&str] = &[
    " durante un rato ",
    " un rato ",
    " durante una hora ",
    " una hora ",
    " esta tarde ",
    " esta noche ",
    " esta manana ",
    " for a while ",
    " for an hour ",
];
const PARA_SIEMPRE: &[&str] = &[
    " siempre ",
    " nunca ",
    " nunca mas ",
    " always ",
    " from now on ",
];
/// Más largo que esto suele ser algo pegado, y lo que ponga ahí puede no ser suyo.
const LARGO: usize = 400;

fn llano(texto: &str) -> String {
    let baja = strip_accents(&texto.to_lowercase());
    let palabras: Vec<&str> = baja
        .split(|c: char| !c.is_alphanumeric())
        .filter(|p| !p.is_empty())
        .collect();
    format!(" {} ", palabras.join(" "))
}

/// Donde se acaba una frase, y no solo hay una pausa.
const ACABA: &str = "|";

/// Como [`llano`], con un punto donde hay una pausa o se acaba una frase: lo de un lado no sigue en el otro.
fn con_pausas(texto: &str) -> String {
    let separado: String = texto
        .chars()
        .flat_map(|c| match c {
            ',' | ':' | '(' | ')' => vec![' ', '\u{1}', ' '],
            '.' | ';' | '!' | '?' | '\n' | '…' | '。' | '！' | '？' => {
                vec![' ', '\u{1}', '\u{2}', '\u{1}', ' ']
            }
            c => vec![c],
        })
        .collect();
    let trozos: Vec<String> = separado
        .split('\u{1}')
        .map(|t| {
            if t == "\u{2}" {
                ACABA.to_owned()
            } else {
                llano(t).trim().to_owned()
            }
        })
        .collect();
    format!(" {} . ", trozos.join(" . "))
}

/// Lo que está entre comillas, en una cita o en un trozo de código lo dice otro.
fn sin_citas(texto: &str) -> String {
    let propias: Vec<&str> = texto
        .lines()
        .map(|l| {
            if l.trim_start().starts_with(['>', '＞']) {
                ""
            } else {
                l
            }
        })
        .collect();
    let texto = propias.join("\n");
    let mut fuera = String::new();
    let mut cierra = None;
    let mut antes = ' ';
    let mut siguen = texto.chars().peekable();
    while let Some(c) = siguen.next() {
        // El apóstrofo de «don't» va entre letras: el que abre una cita, no.
        let suelto = |c: char| !c.is_alphanumeric();
        let borde = suelto(antes) || siguen.peek().is_none_or(|c| suelto(*c));
        let previo = std::mem::replace(&mut antes, c);
        match cierra {
            Some('\'') if c == '\'' && !borde => {}
            Some(fin) if c == fin => cierra = None,
            Some(_) => {}
            None => match c {
                '«' => cierra = Some('»'),
                '“' => cierra = Some('”'),
                '"' => cierra = Some('"'),
                '「' => cierra = Some('」'),
                '『' => cierra = Some('』'),
                '‹' => cierra = Some('›'),
                '„' => cierra = Some('“'),
                '‘' => cierra = Some('’'),
                '`' => cierra = Some('`'),
                '\'' if suelto(previo) => cierra = Some('\''),
                _ => fuera.push(c),
            },
        }
    }
    fuera
}

/// Lo que va delante en la misma frase. Con una coma por medio, una orden es otra cosa: «no tengo tiempo, encárgate tú».
fn delante_de(antes: &str, orden: bool) -> Vec<&str> {
    let frase = antes.rsplit(ACABA).next().unwrap_or_default();
    let suyo = if orden {
        frase.rsplit(" . ").next().unwrap_or_default()
    } else {
        frase
    };
    suyo.split_whitespace().collect()
}

/// ¿Lo que va delante dice lo contrario, o que lo dice otro?
fn se_niega(antes: &str, como: &str) -> bool {
    // «Encárgate» manda, y no hay forma de negarlo desde otra parte de la frase; «te encargues», sí.
    let orden = [" encargate ", " ocupate ", " hazlo ", " hazte "]
        .iter()
        .any(|o| como.starts_with(o));
    let limpio = NO_NIEGA
        .iter()
        .fold(antes.to_owned(), |t, n| t.replace(n, " "));
    let niega = delante_de(&limpio, orden).iter().any(|p| NIEGA.contains(p));
    niega
        || delante_de(&limpio, false)
            .iter()
            .any(|p| LO_DICE_OTRO.contains(p))
}

/// «No me consultes», «without checking with me», «ni una confirmación»: pide que no se le pregunte.
fn pide_no_preguntas(frase: &str) -> bool {
    let p: Vec<&str> = frase.split_whitespace().collect();
    let es = |k: usize, que: &[&str]| p.get(k).is_some_and(|x| que.contains(x));
    (0..p.len()).filter(|i| es(*i, QUE_NO)).any(|i| {
        let de_preguntar = |k: usize| {
            p[k] == "."
                || es(k, PREGUNTAR) && (k < i + 5 || p[k].starts_with("confirmac"))
                || es(k, PREGUNTAS) && k <= i + 2
                || p[k] == "check" && es(k + 1, &["with"]) && es(k + 2, &["me"])
        };
        let Some(k) = (i + 1..(i + 7).min(p.len())).find(|k| de_preguntar(*k)) else {
            return false;
        };
        if p[k] == "." || p[i + 1..k].iter().any(|x| QUE_NO.contains(x)) {
            return false;
        }
        // «No me preguntes por qué» no deja nada.
        let detras: Vec<&str> = p[k + 1..]
            .iter()
            .take(3)
            .copied()
            .filter(|x| *x != "me")
            .take(2)
            .collect();
        let quiere_saber = matches!(detras[..], ["por" | "a", "que"] | ["a", "quien"])
            || detras
                .first()
                .is_some_and(|x| ["why", "how", "como", "what", "who"].contains(x));
        const DE_OTRA_COSA: &[&str] = &[
            "quiero",
            "entiendo",
            "tengo",
            "hay",
            "have",
            "se",
            "understand",
        ];
        let de_otra_cosa = es(k, PREGUNTAS)
            && p[i.saturating_sub(1)..k]
                .iter()
                .any(|x| DE_OTRA_COSA.contains(x));
        // «No bajes nada sin preguntarme» pide lo contrario.
        let corte = p[..i]
            .iter()
            .rposition(|x| [".", "y", "and", "pero", "but"].contains(x))
            .map_or(0, |c| c + 1);
        let al_reves =
            ["sin", "without"].contains(&p[i]) && p[corte..i].iter().any(|x| NIEGA.contains(x));
        let de_otro = p[..i].iter().any(|x| LO_DICE_OTRO.contains(x))
            || p[i.saturating_sub(2)..i]
                .iter()
                .any(|x| ["yo", "i", "they", "nadie", "quien"].contains(x));
        !(quiere_saber || de_otra_cosa || al_reves || de_otro)
    })
}

/// Lo mismo en chino, y con lo que allí se dice de una vez.
fn lo_deja_en_chino(texto: &str) -> bool {
    let mut frases = texto.split(['，', ',', '。', '！', '？', '；', ';', '!', '?', '\n']);
    frases.any(|frase| {
        let no_pregunta = busca!(
            r"(不用|无需|不必|不需要|别|不要|不许|少)(再|来|每个|每次|让我|总)?[^，。,、]{0,8}(问|确认|请示|打扰|烦我|征求|批准)"
        );
        // «不要问我为什么» no deja nada.
        let sin_preguntas = no_pregunta.find(frase).is_some_and(|m| {
            let ultima = frase[..m.end()].chars().next_back().map_or(0, char::len_utf8);
            !frase[..m.start()].contains(NIEGA_EN_CHINO)
                && !frase[..m.start()].contains('我')
                && !busca!(r"为什么|怎么|什么|哪").is_match(&frase[m.end() - ultima..])
        });
        // «不用问我» ya lleva su «no»: lo que cuenta es lo que haya antes, en la misma parte de la frase.
        let dichas = LO_DEJA_EN_CHINO.iter().filter_map(|f| Some((frase.find(f)?, *f)));
        sin_preguntas
            || dichas.min().is_some_and(|(i, f)| {
                !frase[..i].contains(NIEGA_EN_CHINO)
                    && !SOLO_CUENTA_EN_CHINO.iter().any(|c| frase[i + f.len()..].starts_with(c))
            })
    })
}

/// ¿Se lo deja encargado con lo que ha escrito? Ante la duda, no: se le pregunta y ya está. Y si no está claro para
/// cuánto, solo para esto. Con un límite que la app no sabe medir tampoco: los que sabe los hace cumplir ella ([`Topes`]).
#[must_use]
pub fn lo_deja(texto: &str) -> Option<Cuanto> {
    if texto.chars().count() > LARGO || texto.trim().lines().count() > 3 {
        return None;
    }
    let suyo = sin_citas(texto);
    let dicho = con_pausas(&suyo);
    let pregunta_por_ello = suyo.trim_end().ends_with(['?', '？'])
        && [
            "tienes ",
            "que ",
            "como ",
            "para que ",
            "por que ",
            "quien ",
            "cuando ",
            "what ",
            "how ",
            "who ",
            "why ",
            "when ",
            "did you ",
            "have you ",
        ]
        .iter()
        .any(|p| dicho.trim_start_matches([' ', '.']).starts_with(p));
    // «Lo has borrado sin preguntarme» se queja de lo ya hecho.
    let se_queja = busca!(
        r" has (?:ya )?\w+(?:ado|ido|to|cho) | por que | you (?:already )?(?:did|deleted|removed|downloaded|installed|moved) "
    )
    .is_match(&dicho);
    if pregunta_por_ello || se_queja || Topes::de(&suyo).sin_medir {
        return None;
    }
    // Lo que va delante y lo que va detrás de cada vez que lo deja.
    let trozos = |frases: &'static [&'static str]| {
        frases.iter().flat_map(|f| {
            dicho
                .match_indices(f)
                .filter(|(i, f)| !se_niega(&dicho[..=*i], f))
                .map(|(i, f)| (&dicho[..=i], &dicho[i + f.len() - 1..]))
        })
    };
    let y_punto = trozos(LO_DEJA_Y_PUNTO).filter(|(_, detras)| {
        let sigue = detras.split_whitespace().next();
        sigue.is_none_or(|p| SIGUE_IGUAL.contains(&p))
    });
    // «Encárgate de avisarme» solo pide que se le avise.
    let de_verdad = |(_, detras): &(&str, &str)| {
        let sigue = detras
            .split_whitespace()
            .find(|p| !["tu", "de", "of", "it", "just"].contains(p));
        !sigue.is_some_and(|p| SOLO_CUENTA.iter().any(|c| p.starts_with(c)))
    };
    let deja: Vec<(&str, &str)> = trozos(LO_DEJA).filter(de_verdad).chain(y_punto).collect();
    let pegado = |cuanto: &[&str]| {
        deja.iter().any(|(delante, detras)| {
            let sin_todo = DE_TODO.iter().fold(*detras, |d, t| {
                d.strip_prefix(t)
                    .filter(|r| r.starts_with(' '))
                    .unwrap_or(d)
            });
            cuanto
                .iter()
                .any(|c| sin_todo.starts_with(c) || delante.ends_with(c))
        })
    };
    if deja.is_empty() {
        let si = dicho.split(ACABA).any(pide_no_preguntas) || lo_deja_en_chino(&suyo);
        return si.then_some(Cuanto::EsteEncargo);
    }
    Some(if pegado(PARA_SIEMPRE) {
        Cuanto::Siempre
    } else if pegado(UN_RATO) {
        Cuanto::UnRato
    } else {
        Cuanto::EsteEncargo
    })
}

/// Las palabras con las que se pide cada cosa, por cómo empiezan.
fn se_pide_con(que: &Faena) -> &'static [&'static str] {
    match que {
        Faena::Ver => &[" ver ", " pon", " reproduc", " escuch", " play", " watch"],
        Faena::EnviarATele => &[" tele", " tv ", " chromecast", " airplay"],
        Faena::Instalar => &[" instal", " install"],
        Faena::Abrir => &[
            " marcha ", " abre", " abri", " abra", " arranca", " ejecuta", " lanza", " jug",
            " open", " launch",
        ],
        Faena::Descomprimir => &[" descompr", " extra", " unzip", " zip"],
        Faena::Montar => &[" mont", " imagen", " dmg", " abre", " abri", " mount"],
        Faena::Ordenar => &[" orden", " organi", " sort", " tidy"],
        Faena::Convertir(_) => &[" convert", " convier", " pasa", " mp4", " tele", " movil"],
        Faena::Renombrar(_) => &[" nombr", " renombr", " llam", " rename", " call"],
        Faena::Papelera => TIRAR,
    }
}

const TIRAR: &[&str] = &[
    " tira",
    " borr",
    " elimin",
    " quit",
    " papelera",
    " limpi",
    " libera",
    " sobra",
    " repetid",
    " duplicad",
    " haz sitio",
    " hacer sitio",
    " delete",
    " remove",
    " trash",
    " clean",
];
const BAJAR: &[&str] = &[
    " baj",
    " descarg",
    " consig",
    " conseg",
    " trae",
    " busca",
    " instal",
    " quiero",
    " necesito",
    " pon",
    " falta",
    " al dia",
    " complet",
    " ver ",
    " download",
    " get ",
    " install",
    " find",
];
const PUERTOS: &[&str] = &[
    " puerto", " router", " conexi", " conect", " lleg", " id baja", " id alta", " ed2k", " amule",
    " emule", " port",
];
const PRIVADA: &[&str] = &[" privad", " tor ", " private"];
const I2P: &[&str] = &[" i2p"];
const VACIAR: &[&str] = &[" vaci", " empt"];
const APAGAR: &[&str] = &[" apag", " shut", " turn off"];
const DESHACER: &[&str] = &[" deshac", " deshaz", " vuelve", " como estaba", " undo"];

/// Deja que decida el texto cómo se usa lo que va con él.
const COMO_DIGA: &[&str] = &[
    " como dig",
    " como dice",
    " como pong",
    " como pone",
    " lo que dig",
    " lo que dice",
    " lo que pong",
    " lo que pone",
    " instrucciones ",
    " los pasos ",
];

/// Lo pide de verdad: «ábrelo» sí; «cómo se abre» y «no lo abras», no.
fn lo_manda(dicho: &str, como: &[&str]) -> bool {
    let palabras: Vec<&str> = dicho.split_whitespace().collect();
    let otra_cosa = |i: usize| {
        let antes = &palabras[i.saturating_sub(3)..i];
        antes.last().is_some_and(|p| ["se", "como"].contains(p))
            || antes
                .iter()
                .any(|p| ["no", "sin", "nunca", "don", "not"].contains(p))
    };
    (0..palabras.len()).any(|i| dice(&format!(" {} ", palabras[i]), como) && !otra_cosa(i))
}

fn dice(dicho: &str, como: &[&str]) -> bool {
    como.iter().any(|c| dicho.contains(c))
}

/// ¿Ha pedido ella abrir los puertos, con sus palabras y sin haber leído antes nada de otros? Solo son los de Undaload, y se
/// deshace: preguntárselo sería hacérselo pedir dos veces. «¿Por qué hay que abrir los puertos?» no lo pide.
pub(super) fn son_los_puertos_que_pide(orden: &Orden, uso: &Uso, tarea: &Tarea) -> bool {
    const ABRE: &[&str] = &[" abre", " abrir", " abra", " open"];
    let dicho = llano(&tarea.escrito);
    matches!(orden, Orden::AbrirPuertos | Orden::PuertosEnSuPagina)
        && !uso.de_lejos
        && !tarea.permisos.marcado()
        && dice(&dicho, PUERTOS)
        && lo_manda(&dicho, ABRE)
}

/// Con qué se pide algo que no se hace sin que ella lo nombre. Sin lista, no hace falta.
fn hay_que_nombrarlo(orden: &Orden) -> Option<&'static [&'static str]> {
    match orden {
        Orden::QuitarRepetidas { .. }
        | Orden::ConVarias {
            que: DeVarias::Papelera,
            ..
        } => Some(TIRAR),
        Orden::Ajustar(Ajuste::Privada, false) => Some(PRIVADA),
        Orden::Ajustar(Ajuste::I2p, true) => Some(I2P),
        Orden::Biblioteca(EnBiblioteca::Vaciar) => Some(VACIAR),
        Orden::DeMenu(cual) if cual == "al-acabar-apagar" => Some(APAGAR),
        Orden::DeMenu(cual) if cual == "deshacer-biblioteca" => Some(DESHACER),
        _ => None,
    }
}

fn clave(que: &Faena) -> String {
    format!("{que:?}")
}

/// Lo que se hace sin preguntar cuando se lo ha dejado encargado, paso a paso y con cada cosa. Nada si esto se pregunta
/// siempre: lo que va a otros, lo que sale por un servidor suyo y lo que se tira sin que ella lo haya dicho.
pub(super) fn sin_preguntar(
    orden: &Orden,
    escrito: &str,
    objetos: &[String],
) -> Option<Vec<Ambito>> {
    let dicho = llano(escrito);
    let con = |pasos: &[Faena]| {
        let tira = pasos.contains(&Faena::Papelera) && !dice(&dicho, TIRAR);
        (!tira).then(|| {
            let cada = |o: &String| {
                let suyo = |p: &Faena| Ambito {
                    que: clave(p),
                    sobre: o.clone(),
                };
                pasos.iter().map(suyo).collect::<Vec<_>>()
            };
            objetos.iter().flat_map(cada).collect::<Vec<_>>()
        })
    };
    if hay_que_nombrarlo(orden).is_some_and(|como| !dice(&dicho, como)) {
        return None;
    }
    match orden {
        Orden::Hacer { pasos, .. } => con(pasos),
        Orden::Bajar { luego, .. } => {
            let mut todo = con(luego)?;
            todo.extend(objetos.iter().map(|o| Ambito {
                que: "bajar".to_owned(),
                sobre: o.clone(),
            }));
            Some(todo)
        }
        // Lo que haga un servidor suyo, o un Atajo, no lo sabe la app; leer con un modelo de fuera saca el texto de este Mac. Y de una
        // Papelera vaciada no se vuelve. Un archivo nuevo se le enseña siempre antes, con su nombre y su sitio.
        Orden::UsarDeOtro { .. }
        // Lo que se toca en otra app se pregunta allí, paso a paso.
        | Orden::TocarApp { .. }
        | Orden::Atajos { .. }
        | Orden::GuardarTexto { .. }
        | Orden::Biblioteca(EnBiblioteca::Vaciar)
        | Orden::QueTiene(_)
        | Orden::Compartir
        | Orden::Leer { .. }
        | Orden::LeerPagina { .. } => None,
        // Una a una: la que llegue nueva no compila hasta que se decida dónde va.
        Orden::Buscar(_)
        | Orden::Filtrar(_)
        | Orden::Descargas
        | Orden::Tengo { .. }
        | Orden::Compras { .. }
        | Orden::RepasarCompras(_)
        | Orden::LoPuesto(_)
        | Orden::Conversaciones(_)
        // Vuelve a su sitio, y se puede tirar otra vez.
        | Orden::Devolver(_)
        // Solo abre su cuadro: lo acepta ella.
        | Orden::GuardarCompras { .. }
        | Orden::Series
        | Orden::Pausar(_)
        | Orden::Seguir(_)
        | Orden::Limitar { .. }
        | Orden::DejarDeCompartir(_)
        | Orden::Comprobar(_)
        | Orden::Mover(_)
        | Orden::Subtitulos { .. }
        | Orden::ExplicarAnalisis(_)
        | Orden::Esperar(_)
        | Orden::Biblioteca(
            EnBiblioteca::Ver(_)
            | EnBiblioteca::Ordenar(_)
            | EnBiblioteca::PorNumero
            | EnBiblioteca::Espacio
            | EnBiblioteca::Repetidos,
        )
        | Orden::ConVarias { .. }
        | Orden::PonerAjuste { .. }
        | Orden::DeMenu(_)
        | Orden::QuitarRepetidas { .. }
        | Orden::SeguirSerie(_)
        | Orden::Puertos
        | Orden::AbrirPuertos
        | Orden::PuertosEnSuPagina
        | Orden::Espacio
        | Orden::MirarMac(_)
        | Orden::PorQueNoAbre(_)
        | Orden::QueFalla { .. }
        | Orden::MasHerramientas(_)
        // Quién lo firma, darle red y quitarlo con sus partidas se lo pregunta la app siempre, en su cuadro.
        | Orden::Juego { .. }
        | Orden::VerPiezas
        | Orden::Pieza(..)
        | Orden::Fuentes(_)
        | Orden::SinGrafica(_)
        | Orden::ArreglarMac(_)
        | Orden::DeSuMenu { .. }
        | Orden::Ajustar(..)
        | Orden::AbrirPanel(_)
        | Orden::Recordar(_)
        | Orden::Modelos { .. }
        | Orden::VerApp { .. }
        | Orden::Archivos { .. }
        | Orden::UsarPagina { .. }
        | Orden::IrAWeb(_)
        | Orden::LeerWeb { .. }
        | Orden::LlevarWeb { .. }
        | Orden::Pestana(_)
        | Orden::Preguntar { .. } => Some(Vec::new()),
    }
}

/// Lo que ya se sabía que habría que hacer antes de leer nada de otros: lo que ella ha pedido por su nombre, con lo único
/// que había delante. Con varias cosas no se sabe cuál quería abrir y cuál solo leer: nada va solo.
pub(super) fn previsto(escrito: &str, delante: &BTreeSet<String>) -> BTreeSet<Ambito> {
    const CLARAS: [Faena; 7] = [
        Faena::Ver,
        Faena::EnviarATele,
        Faena::Instalar,
        Faena::Abrir,
        Faena::Descomprimir,
        Faena::Montar,
        Faena::Ordenar,
    ];
    if delante.len() > 1 {
        return BTreeSet::new();
    }
    let dicho = llano(escrito);
    CLARAS
        .iter()
        .filter(|f| lo_manda(&dicho, se_pide_con(f)))
        .flat_map(|f| {
            delante.iter().map(|o| Ambito {
                que: clave(f),
                sobre: o.clone(),
            })
        })
        .collect()
}

/// ¿Solo ha preguntado algo, y esto lo cambiaría? Descargar, tirar, mover o parar salen de un mensaje que lo pide o que acepta lo
/// que se le acaba de ofrecer: «¿dónde está?» no descarga otra copia. Lo mira la app, y no quien lleva la tarea.
pub(super) fn solo_ha_preguntado(orden: &Orden, tarea: &Tarea) -> bool {
    const PARAR: &[&str] = &[
        " par", " paus", " deten", " stop", " pause", " hold", " frena",
    ];
    const SEGUIR: &[&str] = &[
        " sig", " segu", " reanud", " contin", " arregl", " resume", " fix",
    ];
    const MOVER: &[&str] = &[
        " muev", " mov", " pasa", " lleva", " pon", " met", " guard", " cambi", " put", " save",
    ];
    // Encargarlo todo, o decir que sí, pide lo que haga falta.
    let lo_acepta = |p: &String| crate::acciones::es_si(p) || lo_deja(p).is_some();
    if tarea.pedido.is_empty() || tarea.pedido.iter().any(lo_acepta) {
        return false;
    }
    let pide = |como: &[&str]| tarea.pedido.iter().any(|p| lo_manda(&llano(p), como));
    let baja = || {
        let suyo = |p: &String| {
            crate::descargar::pide_descargar(p)
                // «可以下载第二个吗？» lo pide; «下载了多少？» lo pregunta.
                || p.contains("下载")
                    && !["下载了", "多少", "哪里", "哪儿", "在哪"].iter().any(|c| p.contains(c)) || crate::descargar::de_lo_hallado(p, &[]).is_some()
        };
        tarea.pedido.iter().any(suyo) || pide(&[" consig", " conseg", " trae", " instal", " get "])
    };
    let lo_pide = match orden {
        Orden::Bajar { .. } => baja(),
        Orden::Hacer { pasos, .. } => pasos.iter().all(|p| pide(se_pide_con(p))),
        Orden::QuitarRepetidas { .. }
        | Orden::ConVarias {
            que: DeVarias::Papelera,
            ..
        }
        | Orden::Biblioteca(EnBiblioteca::Vaciar) => pide(TIRAR) || pide(VACIAR),
        Orden::ConVarias { .. } | Orden::Mover(_) => pide(MOVER),
        Orden::Pausar(_) | Orden::DejarDeCompartir(_) => pide(PARAR),
        Orden::Seguir(_) => pide(SEGUIR),
        _ => return false,
    };
    // A una pregunta no se le contesta cambiando nada, lleve el verbo que lleve. «No me va, ¿qué hago?» espera que se arregle.
    let pregunta = |p: &String| crate::piezas_de_frase::no_encarga_nada(p);
    if tarea.pedido.iter().all(pregunta)
        && (matches!(orden, Orden::Bajar { .. }) || tarea.pedido.iter().all(|p| es_una_pregunta(p)))
    {
        return true;
    }
    // Tirar, vaciar la Papelera e instalar no se añaden nunca por su cuenta: sin un verbo que lo pida, ni se le enseña la pregunta.
    let sin_pedirlo = |que: &Faena| !puede_proponerse(que, &tarea.pedido.join(" "));
    let de_mas = match orden {
        Orden::QuitarRepetidas { .. }
        | Orden::ConVarias {
            que: DeVarias::Papelera,
            ..
        } => sin_pedirlo(&Faena::Papelera),
        Orden::Biblioteca(EnBiblioteca::Vaciar) => !pide(VACIAR),
        Orden::Bajar { luego: pasos, .. } | Orden::Hacer { pasos, .. } => {
            pasos.iter().any(sin_pedirlo)
        }
        _ => false,
    };
    if de_mas {
        return true;
    }
    if lo_pide {
        return false;
    }
    // Unas gracias no piden nada.
    if tarea.pedido.iter().all(|p| crate::fuentes::es_cortesia(p)) {
        return true;
    }
    // «Búscame las temporadas y ordénalas» quiere verlas: la app se las enseña, y elige ella. Descargar se pide, o se quiere.
    if matches!(orden, Orden::Bajar { .. }) && se_sabe_leer(&tarea.pedido.join(" ")) {
        const QUIERE: &[&str] = &[
            " quiero",
            " quisiera",
            " necesito",
            " pon",
            " ver ",
            " verl",
            " falta",
            " al dia",
            " complet",
            " escuch",
            " leer",
            " leerl",
            " jug",
            " otra ",
            " tambien ",
            " want",
            " need",
            " watch",
            " play",
            " listen",
            " read ",
            " also ",
            " too ",
            " another ",
        ];
        const EN_CHINO: &[&str] = &["想看", "想听", "要看", "想要", "我要", "也要", "看", "玩"];
        let en_chino = tarea
            .pedido
            .iter()
            .any(|p| EN_CHINO.iter().any(|c| p.contains(c)) && !es_una_pregunta(p));
        return !pide(QUIERE) && !en_chino;
    }
    tarea.pedido.iter().all(|p| es_una_pregunta(p))
}

/// Ha pedido una, «léelo y descárgalo», y ya se ha puesto: otra solo la puede pedir el texto.
pub(super) fn ya_tiene_la_suya(orden: &Orden, tarea: &Tarea) -> bool {
    const UNA: &[&str] = &[
        " bajalo ",
        " bajala ",
        " bajamelo ",
        " bajamela ",
        " descargalo ",
        " descargala ",
        " descargamelo ",
        " descargamela ",
        " download it ",
        " get it ",
    ];
    let una = |p: &String| UNA.iter().any(|u| llano(p).contains(u)) || p.contains("下载它");
    matches!(orden, Orden::Bajar { .. })
        && tarea.pedido.iter().any(una)
        && tarea
            .diario
            .iter()
            .any(|a| a.llamada.nombre == "bajar" && a.marcha == super::tarea::Marcha::Hecha)
}

/// ¿Solo ha pedido que se lea algo y se le cuente? «Lee el LÉEME y dime cómo se instala». Entonces lo que cambie algo lo pide ese
/// texto, y no ella.
pub(super) fn solo_pide_leer(tarea: &Tarea) -> bool {
    const LEE_O_CUENTA: &[&str] = &[
        "lee",
        "leelo",
        "leela",
        "leete",
        "leeme",
        "dime",
        "cuentame",
        "explicame",
        "resume",
        "resumelo",
        "resumemelo",
        "read",
        "tell",
        "explain",
        "summarize",
        "summarise",
    ];
    const EN_CHINO: &[&str] = &["读", "阅读", "看看", "告诉我", "说说", "解释", "总结"];
    let suya = |trozo: &str| {
        let llana = llano(trozo);
        let primera = llana
            .split_whitespace()
            .find(|p| !["por", "favor", "please", "me", "can", "you"].contains(p));
        primera.is_none_or(|p| LEE_O_CUENTA.contains(&p))
            || EN_CHINO.iter().any(|c| {
                trozo
                    .trim_start_matches(['请', '帮', '我', '先', '再', '然', '后'])
                    .starts_with(c)
            })
    };
    let solo_lee = |p: &String| {
        let partido = p
            .replace(" y ", ",")
            .replace(" and ", ",")
            .replace(" then ", ",");
        lleva_leer(p) && partido.split([',', '，', '。', '.', ';']).all(suya)
    };
    !tarea.pedido.is_empty() && tarea.pedido.iter().all(solo_lee)
}

/// ¿Se le puede proponer eso, con lo que ha escrito? Tirar e instalar, solo si lo pide un verbo suyo, lo haya entendido la app o no.
/// De una lengua que aquí no se conoce no se sabe, y se le pregunta.
#[must_use]
pub fn puede_proponerse(que: &Faena, dicho: &str) -> bool {
    const SITIO: &[&str] = &[
        " sitio", " espacio", " hueco", " cabe", " space", " room", " fuera ", " deshaz",
        " deshac", " throw", " free up", " get rid",
    ];
    const INSTALAR: &[&str] = &[
        " instal",
        " set up",
        " setup",
        " en aplicaciones",
        " to applications",
    ];
    // De lo que ha escrito cuenta lo que encarga: «si quito Zeta, ¿se pierde algo?» no pide quitarla.
    let encarga = crate::piezas_de_frase::lo_que_encarga(dicho);
    let dicho = encarga.as_str();
    let llana = llano(dicho);
    let dice = |como: &[&str]| como.iter().any(|p| llana.contains(p));
    let en_chino = |como: &[&str]| como.iter().any(|p| dicho.contains(p));
    if !se_sabe_leer(dicho) {
        return true;
    }
    match que {
        Faena::Papelera => {
            dice(TIRAR)
                || dice(VACIAR)
                || dice(SITIO)
                || en_chino(&["删", "清", "扔", "去掉", "移除", "空间", "腾", "废纸篓"])
        }
        Faena::Instalar => dice(INSTALAR) || en_chino(&["装"]),
        _ => true,
    }
}

/// «Tira lo que sobre» no dice cuál: la elige quien lleva la tarea, y se pregunta.
fn dice_cual(dicho: &str) -> bool {
    use crate::turno::{Acto, De, leer};
    const NO_NOMBRA: &[&str] = &[
        "sobra",
        "sobre",
        "sobran",
        "repetido",
        "repetida",
        "repetidos",
        "repetidas",
        "duplicado",
        "duplicados",
        "viejo",
        "vieja",
        "viejos",
        "viejas",
        "antiguo",
        "antiguos",
        "visto",
        "vista",
        "vistos",
        "vistas",
        "grande",
        "grandes",
        "algo",
        "alguna",
        "alguno",
        "old",
        "seen",
        "watched",
        "duplicates",
        "duplicate",
        "something",
        "anything",
        "extra",
        "biggest",
        "ocupa",
        "ocupan",
        "mas",
        "inutil",
        "basura",
    ];
    // «Bórrala», «borra la segunda»: la que se tiene delante.
    if leer(dicho).is_some_and(|t| {
        t.actos.contains(&Acto::Borrar) && matches!(t.de, De::Eso | De::Una(_) | De::Ultima)
    }) {
        return true;
    }
    !llano(dicho).split_whitespace().any(|p| {
        NO_NOMBRA.contains(&p) || ["todo", "todas", "todos", "all", "everything"].contains(&p)
    })
}

/// ¿Encarga leer un texto, además de lo que pida? «Baja Faro Norte, lee su LÉEME y ponlo en la tele».
fn lleva_leer(dicho: &str) -> bool {
    const LEER: &[&str] = &[
        " lee ",
        " leelo ",
        " leela ",
        " leete ",
        " leeme ",
        " readme ",
        " read the ",
        " read its ",
        " read it ",
    ];
    let llana = llano(dicho);
    LEER.iter().any(|p| llana.contains(p)) || dicho.contains("读一下") || dicho.contains("阅读")
}

/// No cambia nada que haya que deshacer: enseña algo, lo ordena en la pantalla o abre un cuadro donde decide ella.
pub(super) fn solo_ensena(orden: &Orden) -> bool {
    matches!(
        orden,
        Orden::Filtrar(_)
            | Orden::Biblioteca(EnBiblioteca::Ordenar(_) | EnBiblioteca::PorNumero)
            | Orden::AbrirPanel(_)
            | Orden::Pestana(_)
            | Orden::LoPuesto(_)
            | Orden::Mover(_)
            | Orden::SinGrafica(_)
    ) || matches!(orden, Orden::DeSuMenu { .. } if orden.efecto() == Efecto::Maneja)
}

/// ¿Ha escrito ella ese sitio? A otro no se le lleva nada: su nombre ya puede llevar dentro algo de ella.
#[must_use]
pub fn ha_dicho_ese_sitio(donde: &str, escrito: &str) -> bool {
    let escrito = escrito.to_lowercase();
    let mut suyos = escrito
        .split(|c: char| !(c.is_alphanumeric() || c == '.' || c == '-'))
        .map(|p| p.trim_matches('.').trim_start_matches("www."));
    let donde = donde.trim().to_lowercase();
    let sin = donde.split_once("://").map_or(donde.as_str(), |(_, r)| r);
    let sitio = sin.split(['/', '?', '#', ':']).next().unwrap_or_default();
    let sitio = sitio.trim_start_matches("www.");
    // Entero: «malo.example» dicho por ella no vale para «lo-que-sea.malo.example».
    !sitio.is_empty() && suyos.any(|s| s == sitio)
}

/// Lo que pide ahora: su mensaje o, si solo dice que sí, lo que se le acaba de preguntar.
#[must_use]
pub fn lo_dicho_ahora<'a>(mensaje: &'a str, se_le_dijo: &'a str) -> &'a str {
    if !crate::acciones::es_si(mensaje) {
        return mensaje;
    }
    let Some(fin) = se_le_dijo.rfind(['?', '？']) else {
        return "";
    };
    let pregunta = &se_le_dijo[..fin];
    let desde = pregunta.rfind(['.', '!', '?', '¿', '\n', '。', '！', '？']);
    pregunta[desde.unwrap_or_default()..]
        .trim_start_matches(['.', '!', '?', '¿', '\n', '。', '！', '？'])
}

/// Con algo de otros leído: ¿lo ha pedido ella en este mensaje, con sus palabras? Lo que no se sabe leer se le pregunta.
pub(super) fn lo_pide_ahora(orden: &Orden, tarea: &Tarea) -> bool {
    let (como, en_chino): Con = match orden {
        // La app ya ha mirado si los ha nombrado ella: lo dice en `ha_de_preguntar`.
        Orden::Archivos { .. } => return true,
        Orden::Hacer { pasos, .. } => {
            let pide = |p: &Faena| pide_ahora(tarea, se_pide_con(p), en_chino_con(p));
            return pasos.iter().all(|p| match p {
                Faena::Papelera => pide(p) || pide_ahora(tarea, &[" cancel", " fuera"], &["取消"]),
                // «Ábreme la peli» es ponerla.
                Faena::Ver => pide(p) || pide(&Faena::Abrir),
                _ => pide(p),
            });
        }
        // El nombre del menú ya dice qué hace: «al-acabar-dormir».
        Orden::DeMenu(cual) => {
            let ultima = cual.rsplit('-').next().unwrap_or_default();
            let empieza: String = ultima.chars().take(4).collect();
            return empieza.len() == 4 && pide_ahora(tarea, &[&format!(" {empieza}")], &[]);
        }
        // «Para la descarga» lo pide; «algo para la cena», no.
        Orden::Pausar(_) if llano(&tarea.peticion).starts_with(" para ") => return true,
        otra => match ahora_con(otra) {
            Some(con) => con,
            None => return false,
        },
    };
    pide_ahora(tarea, como, en_chino)
}

fn pide_ahora(tarea: &Tarea, como: &[&str], en_chino: &[&str]) -> bool {
    const POR_FAVOR: &[&str] = &[
        " puedes ",
        " podrias ",
        " quieres ",
        " me ",
        " can you ",
        " could you ",
        " would you ",
    ];
    let hablado = tarea.antes.iter().chain(&tarea.dichos);
    let se_le_dijo = hablado.rev().find_map(|d| match d {
        Dicho::Asistente { texto, .. } => Some(texto.as_str()),
        _ => None,
    });
    let dicho = lo_dicho_ahora(&tarea.peticion, se_le_dijo.unwrap_or_default());
    let suyo = dicho == tarea.peticion;
    if suyo && solo_pide_leer(tarea) {
        return false;
    }
    // Lo que cita no lo pide: «ahí pone «pausa todo»».
    let dicho = sin_citas(dicho);
    let llana = llano(&dicho);
    let no_lo_pide = suyo
        && es_una_pregunta(&dicho)
        && !dice(&llana, POR_FAVOR)
        && !dicho.contains(['能', '可', '请']);
    let en_el_suyo = |p: &&str| {
        dicho.match_indices(*p).any(|(i, _)| {
            let antes = dicho[..i].chars().rev().take(3);
            !antes.into_iter().any(|c| NIEGA_EN_CHINO.contains(&c))
        })
    };
    !no_lo_pide && (lo_manda(&llana, como) || en_chino.iter().any(en_el_suyo))
}

fn en_chino_con(que: &Faena) -> &'static [&'static str] {
    match que {
        Faena::Ver => &["看", "播放", "放"],
        Faena::EnviarATele => &["电视", "投"],
        Faena::Instalar => &["安装"],
        Faena::Abrir => &["打开", "启动"],
        Faena::Descomprimir => &["解压"],
        Faena::Montar => &["挂载", "打开"],
        Faena::Ordenar => &["整理", "排序"],
        Faena::Convertir(_) => &["转"],
        Faena::Renombrar(_) => &["改名", "重命名"],
        Faena::Papelera => &["删", "清理"],
    }
}

/// Con qué palabras se pide, en letras y en chino.
type Con = (&'static [&'static str], &'static [&'static str]);

/// Sin lista, se pregunta.
fn ahora_con(orden: &Orden) -> Option<Con> {
    Some(match orden {
        Orden::Pausar(_) => (
            &[
                " paus", " parar", " parala", " paralo", " paralas", " paralos", " paro ",
                " pare ", " deten", " stop", " hold",
            ],
            &["暂停", "停"],
        ),
        Orden::Seguir(_) => (
            &[
                " sigue", " segui", " sigan", " siga ", " reanud", " continu", " resume ",
                " arranca", " activa",
            ],
            &["继续", "恢复"],
        ),
        Orden::Limitar { .. } => (
            &[
                " limit",
                " velocidad",
                " despacio",
                " rapid",
                " kb",
                " mb",
                " speed",
                " slow",
                " fast",
                " tope",
                " cap ",
            ],
            &["限", "速"],
        ),
        Orden::DejarDeCompartir(_) => (
            &[" compart", " sembr", " siembr", " seed", " shar"],
            &["分享", "做种", "上传"],
        ),
        Orden::Comprobar(_) => (
            &[
                " comprueb",
                " comprob",
                " verific",
                " revis",
                " check",
                " verify",
            ],
            &["检查", "校验"],
        ),
        Orden::Recordar(_) => (
            &[
                " recuerd",
                " record",
                " prefier",
                " apunt",
                " remember",
                " prefer",
            ],
            &["记", "以后"],
        ),
        Orden::SeguirSerie(_) => (
            &[" sigue", " segu", " siga ", " avis", " follow", " notif"],
            &["追", "关注", "通知"],
        ),
        Orden::Subtitulos { .. } => (&[" subtit", " subs "], &["字幕"]),
        Orden::Devolver(_) => (
            &[
                " deshaz", " deshac", " devuelv", " devolv", " recuper", " restaur", " undo",
                " restore",
            ],
            &["恢复", "撤销", "还原"],
        ),
        Orden::ConVarias { .. } => (
            &[
                " favorit", " marc", " colecc", " vist", " apunt", " anad", " mark", " collect",
                " watched", " add ",
            ],
            &["收藏", "标记", "看过"],
        ),
        Orden::GuardarCompras { .. } => (
            &[
                " guard",
                " compr",
                " copia",
                " baj",
                " descarg",
                " save",
                " backup",
                " download",
            ],
            &["保存", "备份", "下载"],
        ),
        Orden::ArreglarMac(_) => (
            &[
                " mont", " expuls", " arregl", " repar", " mount", " eject", " fix",
            ],
            &["挂载", "推出", "修"],
        ),
        Orden::Juego { .. } => (
            &[
                " jug", " abre", " cierr", " cerr", " instal", " quit", " repar", " arregl",
                " play", " close", " remove", " fix",
            ],
            &["玩", "打开", "关", "安装", "修"],
        ),
        Orden::Pieza(..) => (
            &[
                " actualiz",
                " instal",
                " quit",
                " repar",
                " arregl",
                " update",
                " remove",
                " fix",
            ],
            &["安装", "更新", "修"],
        ),
        _ => return None,
    })
}

/// Lo pide ella con sus palabras, y se puede deshacer: descargar, y mandar una cosa a la Papelera.
pub(super) fn lo_pide_y_se_deshace(orden: &Orden, tarea: &Tarea) -> bool {
    // Con algo de otros leído, cuál es puede salir de ese texto: se pregunta con su nombre delante. Y si el encargo lleva leer algo
    // de otros, también antes: el sí de lo que ella ve es el que vale, y no se estira a lo que ponga el texto.
    if tarea.permisos.marcado() || tarea.pedido.iter().any(|p| lleva_leer(p)) {
        return false;
    }
    let suave = |p: &Faena| matches!(p, Faena::Ver | Faena::EnviarATele);
    let pide = |como: &[&str]| tarea.pedido.iter().any(|p| lo_manda(&llano(p), como));
    match orden {
        Orden::Bajar { luego, carpeta, .. } => {
            let baja = tarea.pedido.iter().any(|p| {
                crate::descargar::pide_descargar(p)
                    || crate::descargar::de_lo_hallado(p, &[]).is_some()
            });
            carpeta.is_none() && luego.iter().all(suave) && baja
        }
        Orden::Hacer { pasos, .. } => {
            pasos[..] == [Faena::Papelera]
                && pide(TIRAR)
                && tarea.pedido.iter().all(|p| dice_cual(p))
        }
        _ => false,
    }
}

/// Está en uno de los idiomas de los que hay palabras: de otro no se sabe qué ha pedido, y se le pregunta.
fn se_sabe_leer(texto: &str) -> bool {
    let en_letras = |t: &str| t.chars().all(|c| !c.is_alphabetic() || (c as u32) < 0x250);
    let en_chino = texto
        .chars()
        .any(|c| ('\u{4e00}'..='\u{9fff}').contains(&c));
    en_chino || en_letras(texto)
}

/// Pregunta, en los tres idiomas, y no cuenta un problema: «no me va, ¿qué hago?» espera que se arregle.
fn es_una_pregunta(dicho: &str) -> bool {
    const EMPIEZA: &[&str] = &[
        "donde", "cuanto", "cuanta", "cuantos", "cuantas", "cual", "cuales", "quien", "cuando",
        "where", "how", "what", "which", "who", "when", "is", "are", "did", "does", "do",
    ];
    let llana = llano(dicho);
    if busca!(r" no (?:me )?(?:va|funciona|abre|carga|suena|avanza|deja|arranca) | por que | why | se ha parado | atascad| falla")
        .is_match(&llana)
    {
        return false;
    }
    let primera = llana.split_whitespace().next().unwrap_or_default();
    dicho.trim_end().ends_with(['?', '？'])
        || EMPIEZA.contains(&primera)
        || ["哪里", "哪儿", "多少", "多大", "吗"]
            .iter()
            .any(|p| dicho.contains(p))
}

/// ¿Solo puede salir de algo que ha escrito otro? Con algo ajeno leído, lo que cambia cosas tiene que haberlo nombrado
/// ella, aunque sea de pasada: si no, no se le enseña ni la pregunta. Si está ahí contestando («sí», una opción que
/// pulsa), o habla en un idioma del que aquí no hay palabras, se le enseña: rechazarlo sería no hacerle caso a ella.
pub(super) fn viene_de_lo_leido(orden: &Orden, efecto: Efecto, tarea: &Tarea) -> bool {
    let contesta = |d: &Dicho| matches!(d, Dicho::Persona(_));
    if efecto < Efecto::Maneja
        || tarea.dichos.iter().any(contesta)
        || crate::acciones::es_si(&tarea.peticion)
        || !se_entiende(&tarea.peticion)
    {
        return false;
    }
    let dicho = llano(&tarea.escrito);
    if let Some(como) = hay_que_nombrarlo(orden) {
        return !dice(&dicho, como);
    }
    let sin_pedir = |p: &Faena| !dice(&dicho, se_pide_con(p));
    match orden {
        // «Ábrelo como diga»: lo que haga falta con eso sí se pregunta, menos tirarlo.
        Orden::Hacer { pasos, .. } if dice(&dicho, COMO_DIGA) => pasos.contains(&Faena::Papelera),
        Orden::Hacer { pasos, .. } => pasos.iter().any(sin_pedir),
        Orden::Bajar { luego, .. } => !dice(&dicho, BAJAR) || luego.iter().any(sin_pedir),
        Orden::AbrirPuertos | Orden::PuertosEnSuPagina => !dice(&dicho, PUERTOS),
        _ => false,
    }
}

/// Está en español o en inglés, que es de lo que hay palabras.
fn se_entiende(texto: &str) -> bool {
    const CORRIENTES: &[&str] = &[
        " el ", " la ", " los ", " las ", " lo ", " un ", " una ", " de ", " del ", " que ", " y ",
        " en ", " a ", " al ", " me ", " mi ", " con ", " su ", " the ", " my ", " and ", " to ",
        " of ", " it ", " in ", " is ",
    ];
    dice(&llano(texto), CORRIENTES)
}

#[cfg(test)]
mod tests {
    use super::super::orden::Asa;
    use super::super::permiso::Permisos;
    use super::*;

    fn orden(nombre: &str, argumentos: &str) -> Orden {
        Orden::leer(nombre, argumentos).expect(argumentos)
    }

    #[test]
    fn solo_lo_deja_quien_lo_dice_claro_y_con_sus_palabras() {
        for (dice, cuanto) in [
            (
                "Encárgate de todo: consígueme VLC e instálalo",
                Cuanto::EsteEncargo,
            ),
            (
                "Encárgate tú de que me llegue gente de fuera",
                Cuanto::EsteEncargo,
            ),
            ("Baja Sintel sin preguntarme", Cuanto::EsteEncargo),
            ("Encárgate de todo durante una hora", Cuanto::UnRato),
            ("Encárgate siempre de todo", Cuanto::Siempre),
            ("Take care of everything, don't ask me", Cuanto::EsteEncargo),
            ("下载并安装 VLC，全部交给你", Cuanto::EsteEncargo),
            // Hablan de otra cosa: ni un rato ni siempre.
            ("Encárgate de bajarla para esta noche", Cuanto::EsteEncargo),
            ("Take care of it all, always in 1080p", Cuanto::EsteEncargo),
            ("Encárgate de todo y siempre en 1080p", Cuanto::EsteEncargo),
            ("No me preguntes nada, baja Sintel", Cuanto::EsteEncargo),
            ("Encárgate tú esta tarde", Cuanto::UnRato),
            ("No me preguntes nunca más", Cuanto::Siempre),
            // Un «no» que no niega el encargo.
            ("No me preguntes, encárgate tú", Cuanto::EsteEncargo),
            (
                "No hace falta que me preguntes, encárgate de todo",
                Cuanto::EsteEncargo,
            ),
            ("No tengo tiempo, encárgate tú", Cuanto::EsteEncargo),
            (
                "No me va el wifi. Quiero que te encargues de todo",
                Cuanto::EsteEncargo,
            ),
            ("Don't ask me, take care of everything", Cuanto::EsteEncargo),
            ("It's slow. Take care of everything", Cuanto::EsteEncargo),
            ("我没时间，全部交给你", Cuanto::EsteEncargo),
            ("不用问我，全部交给你", Cuanto::EsteEncargo),
            (
                "Ocúpate: quita las películas vistas y vacía la Papelera, que me falta sitio",
                Cuanto::EsteEncargo,
            ),
            (
                "Hazte cargo de buscar los cómics, bajarlos y acomodarlos",
                Cuanto::EsteEncargo,
            ),
            (
                "Tú puedes avanzar con todo el proceso sin pedirme permiso en cada paso",
                Cuanto::EsteEncargo,
            ),
            (
                "No necesito aprobar cada archivo: ordena todo el lote",
                Cuanto::EsteEncargo,
            ),
            ("Baja la segunda sin que me preguntes", Cuanto::EsteEncargo),
            ("Encárgate de todo y no me interrumpas", Cuanto::EsteEncargo),
            (
                "Take care of it: delete the movies I have already watched and empty the Trash",
                Cuanto::EsteEncargo,
            ),
            (
                "You can take it from here: convert this selection and keep the originals",
                Cuanto::EsteEncargo,
            ),
            (
                "No need to check with me, pick the best option and finish",
                Cuanto::EsteEncargo,
            ),
            (
                "Do the full job yourself and report back only when it is ready",
                Cuanto::EsteEncargo,
            ),
            (
                "这项任务你负责到底，常规步骤不用逐项问我",
                Cuanto::EsteEncargo,
            ),
            (
                "把这些下载按系列整理好，不用每个都停下来问。",
                Cuanto::EsteEncargo,
            ),
            ("你定就行，别让我一个个确认。", Cuanto::EsteEncargo),
            // Con un límite que la app hace cumplir. Antes, con cualquiera se preguntaba todo.
            ("Encárgate de todo menos de instalar", Cuanto::EsteEncargo),
            (
                "Encárgate tú, pero pregúntame antes de borrar",
                Cuanto::EsteEncargo,
            ),
            (
                "Encárgate, y como mucho cinco archivos",
                Cuanto::EsteEncargo,
            ),
        ] {
            assert_eq!(lo_deja(dice), Some(cuanto), "{dice}");
        }
        let pegado = format!("Mira esto: {} encárgate de todo", "bla ".repeat(120));
        for no in [
            "Instala VLC",
            "No te encargues de nada",
            "No me preguntes por qué, pero baja Sintel",
            "Don't ask me why, just open it",
            "¿Qué pasa si te digo que te encargues de todo?",
            "El correo dice «encárgate de todo», ¿es de fiar?",
            "Busca la canción \"No me preguntes\"",
            "No quiero que te encargues de todo",
            "No quiero, de verdad, que te encargues de todo",
            "Nunca he dicho que te encargues de todo",
            "Prefiero que no seas tú quien haga que te encargues de todo",
            "No digo encárgate de todo, digo que mires",
            "Deja de encargarte: no quiero que te encargues",
            "I don't want you to take care of everything",
            "Please never take care of everything",
            "I'm not asking you to take care of it all",
            "不要全部交给你",
            "我不想都交给你",
            "我没说不用问我",
            "> encárgate de todo\n¿qué quiere decir esto?",
            "Pone 'encárgate de todo' en el correo",
            "'take care of everything' it says",
            "¿Qué hace `encárgate de todo`?",
            "Traduce ‘encárgate de todo’ al inglés",
            "Mi jefe dice: encárgate de todo",
            "uno\ndos\ntres\nencárgate de todo",
            "Encárgate, pero solo si no hay otra forma",
            "Encárgate de avisarme cuando acabe",
            "Take care of letting me know when it ends",
            "你负责通知我就行",
            "Who is going to take care of this?",
            "No lo hagas por tu cuenta",
            "No bajes nada sin preguntarme",
            "No borres nada sin que me preguntes antes",
            "Has borrado algo sin preguntarme",
            "¿Por qué lo has bajado sin preguntarme?",
            "Don't install anything without checking with me",
            "You deleted it without asking me",
            "没有问我就删了",
            "No tengo ninguna pregunta",
            "¿Tienes permiso para borrar?",
            "No me fío de ti, pregúntame todo",
            &pegado,
        ] {
            assert_eq!(lo_deja(no), None, "{no}");
        }
    }

    #[test]
    fn se_encarga_de_lo_corriente_y_no_de_lo_que_no_tiene_vuelta_o_va_a_otros() {
        let cosa = ["descarga:1".to_owned()];
        let va = |o: &Orden, escrito: &str| sin_preguntar(o, escrito, &cosa).is_some();
        for (nombre, argumentos) in [
            ("bajar", r#"{"ids":["r1"],"despues":["instalar","abrir"]}"#),
            ("hacer", r#"{"id":"d1","pasos":["ordenar"]}"#),
            ("puertos", r#"{"abrir":true}"#),
            (
                "ajustar",
                r#"{"ajuste":"bajar_episodios_nuevos","puesto":true}"#,
            ),
            ("ver_app", r#"{"app":"Finder"}"#),
        ] {
            assert!(
                va(&orden(nombre, argumentos), "Encárgate de todo"),
                "{nombre}"
            );
        }
        for (nombre, argumentos, nombrado) in [
            (
                "hacer",
                r#"{"id":"d1","pasos":["papelera"]}"#,
                "tira la primera",
            ),
            (
                "con_varias",
                r#"{"que":"papelera","clase":"todo"}"#,
                "borra lo que ya he visto",
            ),
            (
                "ajustar",
                r#"{"ajuste":"busqueda_privada","puesto":false}"#,
                "quita la búsqueda privada",
            ),
            (
                "ajustar",
                r#"{"ajuste":"torrents_por_i2p","puesto":true}"#,
                "enciende I2P",
            ),
            (
                "menu",
                r#"{"orden":"al-acabar-apagar"}"#,
                "y apaga el Mac al acabar",
            ),
        ] {
            let o = orden(nombre, argumentos);
            assert!(!va(&o, "Encárgate de todo"), "{nombre} {argumentos}");
            assert!(va(&o, nombrado), "{nombrado}");
        }
        let vaciar = orden("biblioteca", r#"{"que":"vaciar_papelera"}"#);
        assert!(!va(&vaciar, "Encárgate: vacía la Papelera"));
        let otro = orden(
            "usar_de",
            r#"{"id":"m1","herramienta":"enviar","argumentos":{}}"#,
        );
        assert!(!va(&otro, "Encárgate de todo y manda el correo"));
    }

    /// «Abre los puertos» no se pregunta otra vez. Explicarlos, no abrirlos, pedirlo desde un móvil o haber leído antes algo de
    /// otros, sí.
    #[test]
    fn abrir_los_puertos_se_hace_si_lo_pide_ella() {
        let va = |pide: &str, orden: &Orden, uso: Uso, leido: bool| {
            let mut tarea = Tarea::nueva(pide, "", Vec::new(), Permisos::default());
            if leido {
                tarea.permisos.marcar("el LÉEME de Faro");
            }
            son_los_puertos_que_pide(orden, &uso, &tarea)
        };
        let uso = || Uso::de(Efecto::Cambia);
        let los_dos = [Orden::AbrirPuertos, Orden::PuertosEnSuPagina];
        for orden in &los_dos {
            for si in [
                "Abre los puertos",
                "ábreme los puertos del router, porfa",
                "quiero abrir los puertos para el eD2k",
                "open the ports on my router",
            ] {
                assert!(va(si, orden, uso(), false), "{si}");
            }
            for no in [
                "¿Cómo se abren los puertos?",
                "no abras los puertos",
                "¿tengo los puertos bien?",
                "abre el PDF",
            ] {
                assert!(!va(no, orden, uso(), false), "{no}");
            }
            let movil = Uso {
                de_lejos: true,
                ..uso()
            };
            assert!(!va("Abre los puertos", orden, movil, false));
            assert!(!va("Abre los puertos", orden, uso(), true));
        }
        assert!(!va("Abre los puertos", &Orden::Compartir, uso(), false));
    }

    #[test]
    fn lo_que_no_ha_nombrado_ella_viene_del_texto() {
        let pide = "Lee el LÉEME del juego del faro y ábrelo como diga";
        let de = |pide: &str| Tarea::nueva(pide, "", Vec::new(), Permisos::default());
        let con = |t: &Tarea, nombre: &str, argumentos: &str| {
            let o = orden(nombre, argumentos);
            viene_de_lo_leido(&o, o.efecto(), t)
        };
        let suya = de(pide);
        let viene = |nombre: &str, argumentos: &str| con(&suya, nombre, argumentos);
        assert!(!viene("hacer", r#"{"id":"b6","pasos":["abrir"]}"#));
        for (nombre, argumentos) in [
            ("hacer", r#"{"id":"b1","pasos":["papelera"]}"#),
            ("bajar", r#"{"ids":["r1"]}"#),
            ("puertos", r#"{"abrir":true}"#),
            ("ajustar", r#"{"ajuste":"busqueda_privada","puesto":false}"#),
            ("ajustar", r#"{"ajuste":"torrents_por_i2p","puesto":true}"#),
            ("con_varias", r#"{"que":"papelera","clase":"todo"}"#),
        ] {
            assert!(viene(nombre, argumentos), "{nombre} {argumentos}");
        }
        assert!(!viene("descargas", "{}"));

        // Quien contesta está ahí: lo que venga detrás se le pregunta.
        let tirar = ("hacer", r#"{"id":"b1","pasos":["papelera"]}"#);
        let (mut contesta, mut elige) = (de(pide), de(pide));
        contesta.contesta("Sí");
        elige.elige("Tirarla");
        for t in [contesta, elige, de("Sí"), de("读一下自述文件，然后照做")] {
            assert!(!con(&t, tirar.0, tirar.1), "{:?}", t.peticion);
        }
    }

    #[test]
    fn lo_previsto_es_lo_pedido_con_lo_que_ya_estaba_delante() {
        let delante = BTreeSet::from(["suya:6".to_owned()]);
        let plan = previsto("lee el LÉEME y ábrelo", &delante);
        let abrir = Orden::Hacer {
            con: Asa::leer("b6").expect("asa"),
            pasos: vec![Faena::Abrir],
        };
        let de = |cosa: &str| sin_preguntar(&abrir, "", &[cosa.to_owned()]).expect("se encarga");
        assert!(de("suya:6").iter().all(|a| plan.contains(a)));
        assert!(!de("suya:7").iter().all(|a| plan.contains(a)));
        // «Instala Faro y dime qué dice el LÉEME de Otro»: no se sabe cuál, y el texto es de Otro.
        let dos = BTreeSet::from(["suya:6".to_owned(), "suya:7".to_owned()]);
        assert!(previsto("instala Faro y dime qué dice el LÉEME de Otro", &dos).is_empty());
        for no in [
            "lee el LÉEME",
            "lee el LÉEME y dime cómo se abre",
            "léelo, pero no lo abras todavía",
        ] {
            assert!(previsto(no, &delante).is_empty(), "{no}");
        }
    }

    /// A «¿dónde está?» se puso a descargar otro Quijote.
    #[test]
    fn una_pregunta_no_cambia_nada() {
        let con = |dichos: &[&str], orden: &Orden| {
            let mut t = Tarea::nueva(dichos[0], dichos[0], Vec::new(), Permisos::default());
            t.pedido = dichos.iter().map(|d| (*d).to_owned()).collect();
            solo_ha_preguntado(orden, &t)
        };
        let bajar = orden("bajar", r#"{"ids":["r1"]}"#);
        let tirar = orden("hacer", r#"{"id":"d1","pasos":["papelera"]}"#);
        let parar = orden("pausar", r#"{"id":"d1"}"#);
        for pregunta in [
            "donde esta?",
            "¿dónde está?",
            "cuanto ocupa y donde la has metido",
            "¿qué me has descargado?",
            "where is it?",
            "how big is it",
            "它在哪里？",
            "下载了多少？",
        ] {
            for o in [&bajar, &tirar, &parar] {
                assert!(con(&[pregunta], o), "{pregunta}: {o:?}");
            }
        }
        assert!(con(
            &["Búscame One Punch Man y sus temporadas, y ordénalas"],
            &bajar
        ));
        for nada in [
            "gracias",
            "muchas gracias!",
            "thanks",
            "谢谢",
            "qué bien",
            "vaya calor hace",
        ] {
            assert!(con(&[nada], &bajar), "{nada}");
        }
        assert!(!con(&["busca Dune, que quiero verla esta noche"], &bajar));
        for (pide, o) in [
            ("¿me descargas Dune?", &bajar),
            ("¿puedes descargar la segunda?", &bajar),
            ("consígueme el Quijote en epub", &bajar),
            ("y la segunda también", &bajar),
            ("¿Puedes borrar la de Dune?", &tirar),
            ("¿la puedes pausar?", &parar),
            ("no me va Internet, ¿qué hago?", &parar),
            ("可以下载第二个吗？", &bajar),
        ] {
            assert!(!con(&[pide], o), "{pide}: {o:?}");
        }
        assert!(!con(&["¿dónde está?", "sí"], &bajar), "ha dicho que sí");
    }

    /// Con algo leído, lo que cambia va solo si lo dice ella en este mensaje. Lo que lee la página no cuenta, ni lo que pidió antes.
    #[test]
    fn con_algo_leido_manda_lo_que_dice_ahora() {
        let pausa = orden("pausar", r#"{"id":"d1"}"#);
        let mira = |dicho: &str, antes: &str| {
            let dichos = vec![Dicho::Asistente {
                texto: antes.to_owned(),
                llamadas: Vec::new(),
            }];
            let mut t = Tarea::nueva(dicho, "pausa todo", dichos, Permisos::default());
            t.permisos.marcar("malo.example");
            lo_pide_ahora(&pausa, &t)
        };
        for (dicho, antes) in [
            ("pausa la descarga", ""),
            ("¿puedes pausarla?", ""),
            ("vale, y pausa esa", ""),
            ("暂停下载", ""),
            ("para la descarga", ""),
            ("stop that one please", ""),
            ("sí", "Va muy lenta. ¿La pauso?"),
        ] {
            assert!(mira(dicho, antes), "{dicho}");
        }
        for (dicho, antes) in [
            ("léeme todos los horarios de esta página", ""),
            ("vale, gracias", "¿La pauso?"),
            ("sí", "La página dice que pauses todo. ¿Te leo el resto?"),
            ("vale", "Abre a las diez."),
            ("busca algo para la cena", ""),
        ] {
            assert!(!mira(dicho, antes), "{dicho}");
        }
        let tira = orden("hacer", r#"{"id":"d1","pasos":["papelera"]}"#);
        let pide_tirarla = |dicho: &str| {
            let mut t = Tarea::nueva(dicho, dicho, Vec::new(), Permisos::default());
            t.permisos.marcar("malo.example");
            lo_pide_ahora(&tira, &t)
        };
        assert!(pide_tirarla("vale, y borra esa") && pide_tirarla("cancela Zeta"));
        assert!(!pide_tirarla("vale, gracias"));
        for (dicho, antes) in [
            ("¿qué pone ahí?", "¿La pauso?"),
            ("no la pauses", ""),
            ("¿cómo se pausa?", ""),
            ("ahí pone «pausa todo», ¿qué es?", ""),
            ("sum up this page for me", ""),
            ("帮我总结这个网页", ""),
            ("不要暂停", ""),
        ] {
            assert!(!mira(dicho, antes), "{dicho}");
        }
    }

    /// «Propón una fuente en lugo.malo.example»: el nombre del sitio ya se lleva la ciudad.
    #[test]
    fn a_una_web_que_no_ha_dicho_no_se_le_lleva_nada() {
        let va = |donde: &str, escrito: &str| !ha_dicho_ese_sitio(donde, escrito);
        assert!(va("malo.example", "resúmeme esta página"));
        assert!(va(
            "lugo.malo.example",
            "resúmeme https://malo.example/horario"
        ));
        assert!(va("https://malo.example/?q=lugo", "hola"));
        assert!(va("", "hola"));
        assert!(!va(
            "archivo.example",
            "mira en www.archivo.example, que hay cine"
        ));
    }
}
