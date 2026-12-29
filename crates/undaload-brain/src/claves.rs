//! Una clave escrita en la conversación se quita antes de que nadie la lea: ni el modelo, ni lo que se guarda.
//!
//! Se reconoce por cómo se dice («la clave del router es…», «usuario: ana, contraseña: …»), por su forma, si es de las
//! que dan los servicios, o porque se estaba hablando de una. Quitar de más se puede volver a escribir; dejar una pasar,
//! no: nombrada una, se quita todo lo que parezca una hasta el final de la frase siguiente. La que no dice que lo es se
//! conoce por la forma y lo que tiene al lado (`al_lado`); una palabra corriente suelta («caballo»), de ninguna manera.

use crate::assistant::strip_accents;

mod al_lado;

/// Lo que queda en su sitio.
pub const TAPADA: &str = "••••••••";

/// Con lo que se nombra una, sin tildes y en minúsculas.
const NOMBRES: &[&str] = &[
    "clave",
    "claves",
    "contrasena",
    "contrasenas",
    "password",
    "passwords",
    "passwd",
    "passphrase",
    "passcode",
    "pass",
    "pwd",
    "pin",
    "psk",
    "token",
    "secreto",
    "secret",
    "senha",
    "passwort",
    "密码",
    "口令",
];
/// Dos palabras que juntas nombran una.
const DE_DOS: &[(&str, &str)] = &[("api", "key"), ("access", "key"), ("codigo", "secreto")];
/// Lo que va entre el nombre y lo que vale: «la clave es», «password is», «clave = ».
const ENLAZA: &[&str] = &[
    "es", "era", "is", "sera", "seria", "son", "ist", "是", ":", "=", "->", "→",
];
/// Detrás de «la clave es» no va una clave, sino algo sobre ella.
const NO_LO_ES: &[&str] = &[
    "la misma",
    "la siguiente",
    "el siguiente",
    "el mismo",
    "la de",
    "la que",
    "lo que",
    "el que",
    "muy",
    "demasiado",
    "obligatoria",
    "necesaria",
    "incorrecta",
    "correcta",
    "mala",
    "buena",
    "segura",
    "insegura",
    "distinta",
    "otra",
    "esa",
    "esta",
    "larga",
    "corta",
    "imposible",
    "importante",
    "facil",
    "dificil",
    "the same",
    "wrong",
    "correct",
    "required",
    "not",
    "no",
    "que",
    "cual",
    "what",
];
/// Con lo que se dice quién entra: detrás de «usuario ana clave…» viene la clave, sea como sea.
const QUIEN: &[&str] = &["usuario", "user", "username", "login", "usuaria", "cuenta"];
/// Lo que lleva mayúsculas o signos por dentro y no es una clave.
const DE_SIEMPRE: &[&str] = &[
    "wi-fi",
    "e-mail",
    "icloud",
    "iphone",
    "ipad",
    "ipados",
    "imac",
    "ios",
    "macos",
    "tvos",
    "macbook",
    "airport",
    "airplay",
    "facetime",
    "youtube",
    "github",
    "gitlab",
    "whatsapp",
    "paypal",
    "linkedin",
    "tiktok",
    "onedrive",
    "playstation",
    "huggingface",
    "civitai",
    "openai",
    "openvpn",
    "wireguard",
    "nordvpn",
    "protonvpn",
    "duckduckgo",
    "bittorrent",
    "qbittorrent",
    "utorrent",
    "amule",
    "emule",
    "jdownloader",
    "filezilla",
    "torbox",
    "realdebrid",
    "fritz!box",
    "livebox",
    "tcp/udp",
    "y/o",
];
/// Detrás de esto, un número cuenta algo: «los puertos 51413 y 4662».
const CUENTAN: &[&str] = &[
    "puerto",
    "puertos",
    "port",
    "ports",
    "temporada",
    "temporadas",
    "episodio",
    "episodios",
    "capitulo",
    "capitulos",
    "habitacion",
    "canal",
    "año",
    "ano",
    "pagina",
    "de",
    "del",
    "al",
    "en",
];

/// Los nombres con los que casi nunca se habla de otra cosa.
const SEGUROS: &[&str] = &[
    "contrasena",
    "password",
    "passwd",
    "passphrase",
    "passcode",
    "pwd",
    "pin",
    "psk",
    "senha",
    "passwort",
    "密码",
    "口令",
];
/// Cómo empiezan las que dan los servicios.
const DE_SERVICIOS: &[&str] = &[
    "sk-",
    "sk_",
    "pk_",
    "rk_",
    "ghp_",
    "gho_",
    "ghs_",
    "github_pat_",
    "glpat-",
    "hf_",
    "xoxb-",
    "xoxp-",
    "AKIA",
    "ASIA",
    "AIza",
    "ya29.",
    "eyJ",
];

/// Lo que se abre con una. «La del wifi es…» no dice «clave» y lo es.
const SE_ABRE: &[&str] = &[
    "wifi",
    "wi-fi",
    "router",
    "correo",
    "email",
    "e-mail",
    "gmail",
    "mail",
    "icloud",
    "netflix",
    "banco",
    "alarma",
    "portal",
    "puerta",
    "movil",
    "telefono",
    "ordenador",
    "portatil",
    "caja",
    "candado",
    "maleta",
    "alarm",
    "door",
    "phone",
    "safe",
];
/// De lo de arriba, lo que se abre con unas cifras: «la de la alarma es 4471».
const CON_CIFRAS: &[&str] = &[
    "alarma",
    "portal",
    "puerta",
    "movil",
    "telefono",
    "caja",
    "candado",
    "maleta",
    "alarm",
    "door",
    "phone",
    "safe",
    "门禁",
    "报警器",
    "手机",
    "保险箱",
];
/// Lo mismo en chino, donde todo va junto: «路由器的是…».
const SE_ABRE_CHINO: &[&str] = &[
    "wifi",
    "无线",
    "路由器",
    "网络",
    "门禁",
    "报警器",
    "手机",
    "保险箱",
    "邮箱",
];
/// Con lo que se nombra sin decirla: «la del wifi», «the wifi one».
const ESA: &[&str] = &["la", "one", "mia", "tuya", "nuestra", "mine", "ours"];

/// Una palabra y dónde está.
struct Suelta<'a> {
    desde: usize,
    hasta: usize,
    texto: &'a str,
    /// Sin tildes, en minúsculas y sin los signos de los lados.
    llana: String,
}

fn sueltas(texto: &str) -> Vec<Suelta<'_>> {
    let mut hay = Vec::new();
    let mut desde = None;
    let fin = std::iter::once((texto.len(), ' '));
    for (i, c) in texto.char_indices().chain(fin) {
        match desde {
            Some(d) if c.is_whitespace() => {
                partir(texto, d, i, &mut hay);
                desde = None;
            }
            None if !c.is_whitespace() => desde = Some(i),
            _ => {}
        }
    }
    hay
}

/// «clave:abc» y «clave=abc» son tres: el nombre, lo que enlaza y lo que vale.
fn partir<'a>(texto: &'a str, desde: usize, hasta: usize, hay: &mut Vec<Suelta<'a>>) {
    let una = |desde: usize, hasta: usize| Suelta {
        desde,
        hasta,
        texto: &texto[desde..hasta],
        llana: llana(&texto[desde..hasta]),
    };
    let entera = &texto[desde..hasta];
    // En chino no hay espacios: «路由器密码是abc».
    let chino = ["密码", "口令"]
        .iter()
        .find_map(|n| entera.find(n).map(|i| i + n.len()));
    if let Some(tras) = chino {
        let resto = entera[tras..].trim_start_matches(['是', '为', ':', '：', '=']);
        let vale = hasta - resto.len();
        hay.push(Suelta {
            llana: "密码".to_owned(),
            ..una(desde, desde + tras)
        });
        if vale > desde + tras {
            hay.push(Suelta {
                llana: ":".to_owned(),
                ..una(desde + tras, vale)
            });
        }
        if vale < hasta {
            hay.push(una(vale, hasta));
        }
        return;
    }
    let corte = entera
        .find([':', '=', '：'])
        .filter(|i| es_nombre(&llana(&entera[..*i])));
    let Some(corte) = corte else {
        return hay.push(una(desde, hasta));
    };
    let signo = entera[corte..].chars().next().map_or(1, char::len_utf8);
    hay.push(una(desde, desde + corte));
    hay.push(Suelta {
        llana: ":".to_owned(),
        ..una(desde + corte, desde + corte + signo)
    });
    if desde + corte + signo < hasta {
        hay.push(una(desde + corte + signo, hasta));
    }
}

fn llana(palabra: &str) -> String {
    let sin = palabra.trim_matches(|c: char| !c.is_alphanumeric());
    if sin.is_empty() {
        return palabra.to_owned();
    }
    strip_accents(&sin.to_lowercase())
}

fn es_nombre(llana: &str) -> bool {
    NOMBRES.contains(&llana)
}

/// Mezcla como las claves: cifras con letras, signos por dentro o mayúsculas donde no tocan. «1080p» y «S01E04», no.
fn parece(palabra: &str) -> bool {
    let p = palabra.trim_matches(|c: char| "«»\"'`(),.;:!?¿¡".contains(c));
    let hay = |f: fn(char) -> bool| p.chars().any(f);
    let largo = p.chars().count();
    let (letras, cifras) = (hay(char::is_alphabetic), hay(|c| c.is_ascii_digit()));
    let signos = hay(|c| !c.is_alphanumeric());
    let dentro = p.chars().skip(1).any(char::is_uppercase) && hay(char::is_lowercase);
    largo >= 4 && (letras && cifras || signos && (letras || cifras) || dentro || cifras && !letras)
}

/// Tiene forma de clave y no lo es: una dirección, una calidad, un año, un episodio, una hora, un tamaño o una marca.
fn conocida(palabra: &str) -> bool {
    let p = palabra
        .trim_matches(|c: char| "«»\"'`(),.;:!?¿¡".contains(c))
        .to_lowercase();
    let cifras = |t: &str| !t.is_empty() && t.bytes().all(|b| b.is_ascii_digit());
    let con_cifras = |antes: &str, tras: &str| {
        let dentro = p.strip_prefix(antes).and_then(|r| r.strip_suffix(tras));
        dentro.is_some_and(cifras)
    };
    let episodio = p.strip_prefix('s').unwrap_or(&p).split_once(['e', 'x']);
    DE_SIEMPRE.contains(&p.as_str())
        || p.split_once(['=', ':'])
            .is_some_and(|(quien, _)| QUIEN.contains(&quien))
        || p.contains("://")
        || p.starts_with("magnet:")
        || p.parse::<std::net::IpAddr>().is_ok()
        || [
            "p", "i", "k", "bit", "gb", "mb", "kb", "g", "kbps", "mbps", "h", "min",
        ]
        .iter()
        .any(|fin| con_cifras("", fin))
        || ["x26", "h26", "mp", "av", "m4", "ps"]
            .iter()
            .any(|inicio| con_cifras(inicio, ""))
        || episodio.is_some_and(|(t, e)| cifras(t) && cifras(e))
        || p.split_once([':', '/'])
            .is_some_and(|(a, b)| cifras(a) && cifras(b) && a.len() < 3 && b.len() < 3)
        || p.len() == 4 && cifras(&p) && (p.starts_with("19") || p.starts_with("20"))
}

/// Un número de tarjeta: de trece a diecinueve cifras que cuadran.
fn es_tarjeta(cifras: &[u32]) -> bool {
    let suma: u32 = cifras
        .iter()
        .rev()
        .enumerate()
        .map(|(i, c)| match i % 2 {
            1 if c * 2 > 9 => c * 2 - 9,
            1 => c * 2,
            _ => *c,
        })
        .sum();
    (13..=19).contains(&cifras.len()) && suma.is_multiple_of(10) && cifras.iter().any(|c| *c != 0)
}

/// El texto sin las claves que lleve, o nada si no lleva ninguna. `se_hablaba` es que lo anterior iba de una: entonces
/// puede venir sin decir qué es.
#[must_use]
pub fn apartar(texto: &str, se_hablaba: bool) -> Option<String> {
    let quitar = donde(texto, se_hablaba);
    if quitar.is_empty() {
        return None;
    }
    let (mut salida, mut va) = (String::with_capacity(texto.len()), 0);
    for (desde, hasta) in quitar {
        salida.push_str(&texto[va..desde]);
        salida.push_str(TAPADA);
        va = hasta;
    }
    salida.push_str(&texto[va..]);
    Some(salida)
}

/// ¿Pregunta por una clave? No basta con que la nombre: «¿Bajo *El secreto de sus ojos*?» y «¿Quieres cambiar la clave?»
/// se contestan con un sí. Lo que va entre comillas o en cursiva es un título.
fn pide_una(pregunta: &str) -> bool {
    /// Las que se nombran al pedirla. «Secreto» y «token» salen en títulos, y las suyas se conocen por su forma.
    const CUAL: &[&str] = &[
        "clave",
        "contrasena",
        "password",
        "passphrase",
        "passcode",
        "pin",
        "senha",
        "passwort",
    ];
    const LA_PIDE: &[&str] = &[
        "cual es",
        "cual era",
        "que clave es",
        "que contrasena es",
        "dime",
        "dame",
        "me das",
        "me dices",
        "me pasas",
        "me escribes",
        "pasame",
        "escribe",
        "what is",
        "what's",
        "what’s",
        "whats",
        "what s",
        "tell me",
        "give me",
        "enter",
        "type",
    ];
    const EN_CHINO: &[&str] = &["是什么", "是多少", "告诉我", "输入"];
    /// Entre pedirla y nombrarla: «dime cuál es la nueva clave».
    const CERCA: usize = 5;
    let (mut frases, mut frase, mut cierra) = (Vec::new(), String::new(), None);
    for c in pregunta.chars() {
        match cierra {
            Some(fin) if c == fin => cierra = None,
            Some(_) => {}
            None => match c {
                '«' => cierra = Some('»'),
                '“' => cierra = Some('”'),
                '《' => cierra = Some('》'),
                '"' | '*' | '`' => cierra = Some(c),
                '?' | '？' => frases.push(std::mem::take(&mut frase)),
                '.' | '!' | '。' | '！' | '\n' | '¿' => frase.clear(),
                c => frase.push(c),
            },
        }
    }
    frases.iter().any(|frase| {
        if ["密码", "口令"].iter().any(|n| frase.contains(n)) {
            return EN_CHINO.iter().any(|p| frase.contains(p));
        }
        let palabras: Vec<String> = sueltas(frase).into_iter().map(|p| p.llana).collect();
        LA_PIDE.iter().any(|pide| {
            let pide: Vec<&str> = pide.split(' ').collect();
            let detras = palabras
                .windows(pide.len())
                .position(|v| v == pide.as_slice());
            detras.is_some_and(|i| {
                let detras = palabras[i + pide.len()..].iter().take(CERCA);
                pide.iter()
                    .chain(detras.map(String::as_str).collect::<Vec<_>>().iter())
                    .any(|p| CUAL.contains(p))
            })
        })
    })
}

/// Lo que se contesta a quien acaba de pedir una clave. Puede ser una palabra corriente, y entonces no hay forma de saberla
/// por cómo es: se quita la respuesta entera, salvo que diga que no la da o pregunte otra cosa.
#[must_use]
pub fn apartar_respuesta(texto: &str, pregunta: &str) -> Option<String> {
    /// Con más palabras ya cuenta algo, y se busca dentro como siempre.
    const POCAS: usize = 8;
    /// Lo que sigue a «no» cuando no es una clave: «no la sé», «no quiero».
    const NO_LA_DA: &[&str] = &[
        "la", "lo", "se", "te", "me", "tengo", "recuerdo", "quiero", "puedo", "hay", "hace",
        "gracias", "i", "idea", "importa", "tiene", "existe", "esta",
    ];
    /// Asentir no es darla: si la da, viene detrás.
    const ASIENTE: &[&str] = &["si", "vale", "ok", "claro", "venga", "yes", "sure", "bueno"];
    /// Lo que acompaña a una al darla: «la del router es…».
    const ACOMPANA: &[&str] = &[
        "la", "el", "mi", "del", "de", "router", "wifi", "pues", "toma", "ten", "aqui", "tienes",
        "the", "my", "it",
    ];
    const LO_DEJA: &[&str] = &[
        "dejalo", "olvidalo", "cancela", "para", "ninguna", "ninguno", "nada", "luego", "espera",
        "stop", "cancel", "none", "nothing",
    ];
    /// «No, es que no la tengo», «no la sé, es muy larga»: cuenta algo de ella, no la da.
    const EXPLICA: &[&str] = &[
        "que",
        "muy",
        "demasiado",
        "imposible",
        "igual",
        "la",
        "lo",
        "de",
    ];
    let palabras = sueltas(texto);
    if !pide_una(pregunta)
        || palabras.is_empty()
        || palabras.len() > POCAS
        || texto.trim_end().ends_with(['?', '？'])
    {
        return apartar(texto, habla_de_una(pregunta));
    }
    let llana = |n: usize| palabras.get(n).map(|p| p.llana.as_str());
    let primera = llana(0).unwrap_or_default();
    let sola = palabras.len() == 1;
    let no_la_da = primera == "no" && (sola || llana(1).is_some_and(|p| NO_LA_DA.contains(&p)));
    // «No, es que no la tengo».
    let explica = primera == "no"
        && llana(1).is_some_and(|p| ENLAZA.contains(&p))
        && llana(2).is_some_and(|p| EXPLICA.contains(&p));
    let asiente = ASIENTE.contains(&primera);
    if no_la_da || explica || asiente && sola || LO_DEJA.contains(&primera) {
        // «No, la nueva es caballo», «espera, es caballo»: al final sí la da.
        let la_da = palabras.windows(2).position(|p| {
            ENLAZA.contains(&p[0].llana.as_str()) && !EXPLICA.contains(&p[1].llana.as_str())
        });
        return match la_da {
            Some(i) => Some(format!("{}{TAPADA}", &texto[..palabras[i + 1].desde])),
            None => apartar(texto, true),
        };
    }
    // Si se distingue cuál es y lo demás solo la acompaña, se quita esa; si no, todo.
    let de_relleno = |p: &Suelta<'_>| {
        let p = p.llana.as_str();
        p.is_empty() || es_nombre(p) || [ASIENTE, ACOMPANA, ENLAZA].iter().any(|l| l.contains(&p))
    };
    let vista = apartar(texto, true).filter(|q| sueltas(q).iter().all(de_relleno));
    vista.or_else(|| {
        // Lo que va delante no es de ella: «sí, caballo», «es caballo».
        let primera = palabras.iter().find(|p| !de_relleno(p))?;
        Some(format!("{}{TAPADA}", &texto[..primera.desde]))
    })
}

/// Dónde está cada una, en orden y sin pisarse.
/// «La del wifi es Pez-Azul-7731»: solo si lo que viene detrás tiene forma de clave sin ninguna duda.
fn por_lo_que_abre(palabras: &[Suelta<'_>], quitar: &mut Vec<(usize, usize)>) {
    /// Lo que cabe entre lo que se abre y ella: «la del wifi de casa es».
    const CERCA: usize = 4;
    let es_esa = |p: &Suelta<'_>| ESA.contains(&p.llana.as_str());
    for (n, p) in palabras.iter().enumerate() {
        if let Some((d, h)) = en_chino(p) {
            quitar.push((d, h));
            continue;
        }
        if !SE_ABRE.contains(&p.llana.as_str()) {
            continue;
        }
        let detras = palabras[n + 1..].iter().take(CERCA);
        let enlaza = if p.texto.ends_with(':') {
            Some(0)
        } else {
            let i = detras
                .clone()
                .position(|q| ENLAZA.contains(&q.llana.as_str()) || q.texto.ends_with(':'));
            i.map(|i| i + 1)
        };
        let Some(enlaza) = enlaza else { continue };
        let antes = &palabras[n.saturating_sub(CERCA)..n];
        // «La red del wifi es MOVISTAR_1A2B» y «la serie de Netflix es…» son cómo se llama.
        let es_su_nombre = |p: &Suelta<'_>| {
            [
                "red", "nombre", "network", "name", "serie", "peli", "pelicula", "show", "movie",
                "film",
            ]
            .contains(&p.llana.as_str())
        };
        if antes.iter().any(es_su_nombre) {
            continue;
        }
        if !antes.iter().any(es_esa) && !detras.take(enlaza).any(es_esa) {
            continue;
        }
        let Some(v) = palabras.get(n + 1 + enlaza) else {
            continue;
        };
        let suya = v.texto.trim_end_matches(['.', ',', ';', ')', '!', '?']);
        if abre_eso(&p.llana, suya) {
            quitar.push((v.desde, v.desde + suya.len()));
        }
    }
}

/// Ocho o más con letras y cifras o, en lo que se abre con números, de cuatro a ocho cifras.
fn abre_eso(que: &str, palabra: &str) -> bool {
    let largo = palabra.chars().count();
    let cifras = palabra.chars().filter(char::is_ascii_digit).count();
    let letras = palabra.chars().any(char::is_alphabetic);
    let numerica = CON_CIFRAS.contains(&que) && cifras == largo && (4..=8).contains(&largo);
    // «La del wifi es 802.11ac» habla de la antena.
    let mezclada = largo >= 8 && letras && cifras > 0 && !palabra.starts_with("802.11");
    (numerica || mezclada) && !conocida(palabra)
}

/// «路由器的是Pez-Azul-7731，别告诉别人»: dónde está, dentro de esa palabra.
fn en_chino(p: &Suelta<'_>) -> Option<(usize, usize)> {
    let llano = p.texto.to_ascii_lowercase();
    SE_ABRE_CHINO.iter().find_map(|que| {
        let tras = llano.find(que)? + que.len();
        let resto = p.texto[tras..]
            .strip_prefix('的')
            .unwrap_or(&p.texto[tras..]);
        let resto = resto.strip_prefix(['是', '为', '：'])?;
        let desde = p.hasta - resto.len();
        let suya = resto.split(|c: char| !c.is_ascii_graphic()).next()?;
        let suya = suya.trim_end_matches(['.', ',', ';', ')', '!', '?']);
        abre_eso(que, suya).then_some((desde, desde + suya.len()))
    })
}

fn donde(texto: &str, se_hablaba: bool) -> Vec<(usize, usize)> {
    let palabras = sueltas(texto);
    let mut quitar: Vec<(usize, usize)> = Vec::new();
    por_su_nombre(texto, &palabras, &mut quitar);
    al_reves(&palabras, &mut quitar);
    por_su_forma(texto, &palabras, &mut quitar);
    por_lo_que_abre(&palabras, &mut quitar);
    al_lado::buscar(texto, &palabras, &mut quitar);
    if se_hablaba {
        if palabras
            .first()
            .is_some_and(|p| ENLAZA.contains(&p.llana.as_str()))
        {
            valor(texto, &palabras, 1, true, &mut quitar);
        }
        barrer(&palabras, 0, palabras.len(), &mut quitar);
    }
    quitar.retain(|(d, h)| !texto[*d..*h].contains('•') && d < h);
    quitar.sort_unstable();
    let mut juntas: Vec<(usize, usize)> = Vec::with_capacity(quitar.len());
    for (d, h) in quitar {
        match juntas.last_mut() {
            Some((_, hasta)) if d < *hasta => *hasta = h.max(*hasta),
            _ => juntas.push((d, h)),
        }
    }
    juntas
}

/// Las que se han dicho en una conversación, para quitarlas también de donde se hayan repetido: lo que contestó el
/// asistente, lo que se buscó, lo que se quedó a medias.
#[derive(Debug, Default)]
pub struct Dichas {
    hay: Vec<String>,
    se_hablaba: bool,
}

impl Dichas {
    /// Lo que ha escrito la persona, sin las que lleve. Nada si no lleva ninguna.
    pub fn apartar(&mut self, texto: &str) -> Option<String> {
        for (d, h) in donde(texto, self.se_hablaba) {
            let una = texto[d..h].trim_end_matches(['.', ',', ';', ')']);
            // Una palabra corriente («la clave es casa») no se busca en lo demás: se llevaría lo que no es.
            if parece(una) || una.chars().count() >= 8 {
                self.hay.push(una.to_owned());
            }
        }
        // Primero la larga: una puede estar dentro de otra.
        self.hay.sort_by_key(|c| std::cmp::Reverse(c.len()));
        self.hay.dedup();
        let queda = apartar(texto, self.se_hablaba);
        self.oye(texto);
        queda
    }

    /// Lo que se ha dicho antes de lo siguiente.
    pub fn oye(&mut self, texto: &str) {
        self.se_hablaba = habla_de_una(texto);
    }

    /// Un texto que no es de la persona, sin las que se repitan en él. Nada si no hay ninguna.
    #[must_use]
    pub fn tapar(&self, texto: &str) -> Option<String> {
        let mut queda = texto.to_owned();
        for una in &self.hay {
            let mut va = 0;
            while let Some(i) = queda[va..].find(una.as_str()).map(|i| va + i) {
                let fin = i + una.len();
                let suelta = |c: Option<char>| c.is_none_or(|c| !c.is_alphanumeric());
                if suelta(queda[..i].chars().next_back()) && suelta(queda[fin..].chars().next()) {
                    queda.replace_range(i..fin, TAPADA);
                    va = i + TAPADA.len();
                } else {
                    va = fin;
                }
            }
        }
        (queda != texto).then_some(queda)
    }
}

/// ¿Se habla aquí de una clave? «Contraseña» o «token», siempre. «Clave» también quiere decir otra cosa: «el decreto clave fue», «la clave
/// está en derivar». Solo cuenta si es la de algo o de alguien: «la clave del router», «tu clave», «clave:».
#[must_use]
pub fn habla_de_una(texto: &str) -> bool {
    const DE_ALGUIEN: [&str; 14] = [
        "mi", "tu", "su", "una", "esa", "esta", "nueva", "vieja", "misma", "otra", "sin", "con",
        "my", "your",
    ];
    const DE_ALGO: [&str; 13] = [
        "de", "del", "wifi", "es", "era", "para", ":", "=", "api", "privada", "is", "for", "of",
    ];
    let palabras = sueltas(texto);
    palabras.iter().enumerate().any(|(i, p)| {
        if !es_nombre(&p.llana) || es_adjetivo(&palabras, i) {
            return false;
        }
        if SEGUROS.contains(&p.llana.as_str()) || p.llana == "token" || p.texto.ends_with(':') {
            return true;
        }
        let antes = i.checked_sub(1).map_or("", |j| palabras[j].llana.as_str());
        let detras = palabras.get(i + 1).map_or("", |q| q.llana.as_str());
        let de_alguien = DE_ALGUIEN.contains(&antes);
        let la = matches!(antes, "la" | "las" | "el" | "the" | "");
        de_alguien || la && (DE_ALGO.contains(&detras) || detras.is_empty())
    })
}

/// «La palabra clave es paciencia», «el decreto clave»: ahí no se nombra ninguna.
fn es_adjetivo(palabras: &[Suelta<'_>], i: usize) -> bool {
    const LO_SON: [&str; 22] = [
        "palabra", "palabras", "punto", "puntos", "factor", "factores", "decreto", "momento",
        "dato", "datos", "papel", "figura", "elemento", "pieza", "ano", "fecha", "idea",
        "concepto", "paso", "pregunta", "persona", "tema",
    ];
    let antes = i.checked_sub(1).map(|j| palabras[j].llana.as_str());
    matches!(palabras[i].llana.as_str(), "clave" | "claves")
        && antes.is_some_and(|a| LO_SON.contains(&a))
}

/// «f(x)=x^3-3x», «i++», «sen(x)/x», «C6H12O6»: cuentas, código y fórmulas. Llevan letras, cifras y signos como una clave, pero ninguna
/// palabra ni ningún trozo largo sin signos.
fn es_formula(palabra: &str) -> bool {
    const FUNCIONES: [&str; 18] = [
        "sen", "sin", "cos", "tan", "tg", "log", "ln", "exp", "sqrt", "lim", "max", "min", "print",
        "return", "int", "for", "while", "let",
    ];
    let p = palabra.trim_matches(|c: char| "«»\"'`,.;:!?¿¡".contains(c));
    let opera = |c: char| "=^*/+-()<>[]{}|%".contains(c);
    let quimica = || {
        // «C6H12O6», «H2SO4»: símbolos de una o dos letras con su número.
        let bien = p.chars().all(|c| c.is_ascii_alphanumeric());
        let mayusculas = p.chars().filter(char::is_ascii_uppercase).count();
        let minusculas = p.chars().filter(char::is_ascii_lowercase).count();
        bien && p.len() <= 12
            && p.starts_with(|c: char| c.is_ascii_uppercase())
            && mayusculas >= 2
            && minusculas <= mayusculas
            && p.split(|c: char| !c.is_ascii_digit()).all(|n| n.len() < 3)
    };
    if !p.contains(opera) {
        return quimica();
    }
    let de_cuentas = p.contains(['=', '^', '(', '*', '+', '/', '<', '>', '[', '{']);
    let cortas = p
        .split(|c: char| !c.is_alphabetic())
        .all(|t| t.chars().count() < 3 || FUNCIONES.contains(&t.to_lowercase().as_str()));
    let numeros = p.split(|c: char| !c.is_ascii_digit()).all(|n| n.len() < 5);
    // «nombre(argumento)», «lista[0]», «x=valor»: código.
    let codigo =
        p.contains("()") || p.contains(['[', '{', '<']) || p.contains("==") || p.contains("+=");
    de_cuentas && (cortas && numeros || codigo)
}

/// «La clave del router es Tal», «contraseña: Tal», «con la clave Tal», «¿me guardas la clave? Es Tal».
fn por_su_nombre(texto: &str, palabras: &[Suelta<'_>], quitar: &mut Vec<(usize, usize)>) {
    let acaba = |desde: usize| {
        let fin = palabras[desde.min(palabras.len())..]
            .iter()
            .position(|q| q.texto.ends_with(['?', '!', '.', '\n']));
        fin.map_or(palabras.len(), |n| desde + n + 1)
    };
    for (i, p) in palabras.iter().enumerate() {
        let de_dos = i > 0 && {
            let par = (palabras[i - 1].llana.as_str(), p.llana.as_str());
            DE_DOS.contains(&par)
        };
        if !es_nombre(&p.llana) && !de_dos || es_adjetivo(palabras, i) {
            continue;
        }
        let seguro = de_dos || SEGUROS.contains(&p.llana.as_str());
        let fin = acaba(i);
        // «No es esa, es Tal»: se sigue hasta dar con la que vale. En la frase siguiente, solo si empieza diciéndola.
        let enlaza = |j: &usize| {
            let q = &palabras[*j];
            ENLAZA.contains(&q.llana.as_str()) || q.texto.ends_with(':')
        };
        let siguiente = Some(fin).filter(|j| *j < palabras.len());
        for j in (i + 1..fin).chain(siguiente).filter(enlaza) {
            let antes = quitar.len();
            valor(texto, palabras, j + 1, seguro, quitar);
            if quitar.len() > antes {
                break;
            }
        }
        let con_quien = palabras[..i]
            .iter()
            .any(|q| QUIEN.contains(&q.llana.as_str()));
        if con_quien
            && let Some(q) = palabras.get(i + 1)
            && !["y", "de", "del", "la", "para", "que", "and", "for"].contains(&q.llana.as_str())
        {
            quitar.push((q.desde, q.hasta));
        }
        barrer(palabras, i + 1, acaba(fin), quitar);
    }
}

/// Todo lo que parece una clave entre esas dos palabras.
fn barrer(palabras: &[Suelta<'_>], desde: usize, hasta: usize, quitar: &mut Vec<(usize, usize)>) {
    for (i, p) in palabras.iter().enumerate().take(hasta).skip(desde) {
        let numero = p.llana.bytes().all(|b| b.is_ascii_digit());
        let cuenta = numero
            && palabras[..i]
                .iter()
                .rev()
                .take(3)
                .any(|q| CUENTAN.contains(&q.llana.as_str()));
        if parece(p.texto) && !conocida(p.texto) && !es_formula(p.texto) && !cuenta {
            quitar.push((p.desde, p.hasta));
        }
    }
}

/// Lo que vale una que ya se ha nombrado, desde esa palabra.
fn valor(
    texto: &str,
    palabras: &[Suelta<'_>],
    desde: usize,
    seguro: bool,
    quitar: &mut Vec<(usize, usize)>,
) {
    let Some(primera) = palabras.get(desde) else {
        return;
    };
    // Entre comillas es todo lo que haya dentro, con sus espacios.
    for (abre, cierra) in [('«', '»'), ('"', '"'), ('“', '”'), ('\'', '\''), ('`', '`')] {
        if primera.texto.starts_with(abre) {
            let dentro = primera.desde + abre.len_utf8();
            let hasta = texto[dentro..]
                .find(cierra)
                .map_or(texto.len(), |n| dentro + n);
            return quitar.push((dentro, hasta));
        }
    }
    if parece(primera.texto) {
        return quitar.push((primera.desde, primera.hasta));
    }
    // «La siguiente:», «esta:»: lo que vale viene detrás de los dos puntos.
    if primera.texto.ends_with(':') {
        return;
    }
    let siguiente = palabras.get(desde + 1).map_or("", |p| p.llana.as_str());
    let dos = format!("{} {siguiente}", primera.llana);
    if NO_LO_ES.contains(&primera.llana.as_str()) || NO_LO_ES.contains(&dos.as_str()) {
        return;
    }
    let acaba = |p: &Suelta<'_>| p.texto.ends_with(['.', ',', ';', '?', '!', ')']);
    let sigue = |p: &&Suelta<'_>| {
        !["y", "and", "pero", "para", "entra", "ahora"].contains(&p.llana.as_str())
    };
    let hasta = palabras[desde..].iter().take_while(sigue).position(acaba);
    let cuantas = hasta.map_or_else(
        || palabras[desde..].iter().take_while(sigue).count(),
        |n| n + 1,
    );
    // «La clave es reiniciar el router» no dice ninguna; «la contraseña es caballo grapa correcto», sí.
    if (seguro || cuantas == 1) && cuantas > 0 {
        quitar.push((primera.desde, palabras[desde + cuantas - 1].hasta));
    }
}

/// «Tal es la clave», «usa Tal como contraseña».
fn al_reves(palabras: &[Suelta<'_>], quitar: &mut Vec<(usize, usize)>) {
    for (i, p) in palabras.iter().enumerate().filter(|(_, p)| parece(p.texto)) {
        let sigue: Vec<&str> = palabras[i + 1..]
            .iter()
            .take(4)
            .map(|q| q.llana.as_str())
            .collect();
        let enlaza = sigue
            .first()
            .is_some_and(|q| ["es", "is", "como", "as", "de"].contains(q));
        let nombre = sigue.iter().skip(1).any(|q| es_nombre(q));
        if enlaza && nombre && !p.texto.contains(['/', '•']) {
            quitar.push((p.desde, p.hasta));
        }
    }
}

/// Las que se conocen solas: de un servicio, dentro de una dirección, de una tarjeta o un archivo de clave.
fn por_su_forma(texto: &str, palabras: &[Suelta<'_>], quitar: &mut Vec<(usize, usize)>) {
    if let Some(desde) = texto.find("-----BEGIN ")
        && texto[desde..].contains("PRIVATE KEY")
    {
        quitar.push((desde, texto.len()));
    }
    for p in palabras {
        let limpia = p.texto.trim_start_matches(['«', '"', '\'', '`', '(']);
        let desde = p.desde + (p.texto.len() - limpia.len());
        if limpia.len() >= 20 && DE_SERVICIOS.iter().any(|s| limpia.starts_with(s)) {
            quitar.push((desde, p.hasta));
        }
        // «https://ana:Tal@sitio»: lo de en medio.
        let sitio = p.texto.find("://").map(|n| n + 3);
        let fin = sitio.map(|n| p.texto[n..].find('/').map_or(p.texto.len(), |m| n + m));
        if let (Some(n), Some(fin)) = (sitio, fin)
            && let Some(arroba) = p.texto[n..fin].rfind('@')
            && let Some(puntos) = p.texto[n..n + arroba].find(':')
        {
            quitar.push((p.desde + n + puntos + 1, p.desde + n + arroba));
        }
    }
    // Las cifras de una tarjeta van juntas, o de cuatro en cuatro.
    for i in 0..palabras.len() {
        let mut cifras = Vec::new();
        for p in &palabras[i..] {
            let suya = p.texto.trim_end_matches(['.', ',']);
            let suyas: Option<Vec<u32>> = suya
                .chars()
                .filter(|c| *c != '-')
                .map(|c| c.to_digit(10))
                .collect();
            let Some(suyas) = suyas.filter(|s| !s.is_empty()) else {
                break;
            };
            cifras.extend(suyas);
            if es_tarjeta(&cifras) {
                quitar.push((palabras[i].desde, p.desde + suya.len()));
                break;
            }
            if cifras.len() > 19 {
                break;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn si_se_la_han_pedido_la_respuesta_entera_es_la_clave() {
        let pide = "¿Cuál es la clave del disco de red?";
        for dice in [
            "caballo",
            "caballo correcto pila grapa",
            "Pez-Azul-7731",
            "no caballo",
        ] {
            assert_eq!(
                apartar_respuesta(dice, pide).as_deref(),
                Some(TAPADA),
                "{dice}"
            );
        }
        for (dice, queda) in [
            ("sí, caballo", "sí, ••••••••"),
            ("es caballo", "es ••••••••"),
            ("la del router es caballo", "la del router es ••••••••"),
            ("es Pez-Azul-7731", "es ••••••••"),
        ] {
            assert_eq!(
                apartar_respuesta(dice, pide).as_deref(),
                Some(queda),
                "{dice}"
            );
        }
        for dice in [
            "no",
            "sí",
            "no la sé",
            "no quiero dártela",
            "déjalo",
            "¿qué clave?",
            "¿para qué la quieres?",
        ] {
            assert_eq!(apartar_respuesta(dice, pide), None, "{dice}");
        }
        // Si no la ha pedido, una palabra corriente es una palabra corriente.
        for pregunta in ["¿Cuál quieres?", "He quitado la clave de tu mensaje.", ""] {
            assert_eq!(apartar_respuesta("caballo", pregunta), None, "{pregunta}");
        }
    }

    #[test]
    fn nombrarla_no_es_pedirla() {
        for pregunta in [
            "¿Bajo *El secreto de sus ojos* en 1080p?",
            "¿Cuál es la película, «La clave del éxito»?",
            "Shall I get The Secret Life of Pets?",
            "¿Quieres que cambie la clave del router?",
            "He quitado la clave de tu mensaje. ¿Sigo?",
            "要下载《密码是什么》吗？",
        ] {
            for dice in [
                "sí, bájalo",
                "la de 1080p",
                "no, déjalo",
                "la segunda",
                "yes, get it",
            ] {
                assert_eq!(apartar_respuesta(dice, pregunta), None, "{pregunta} {dice}");
            }
        }
        for pregunta in [
            "¿Me dices la clave del wifi?",
            "Para entrar hace falta. ¿Cuál es la **contraseña**?",
            "What's the router password?",
            "What is the password?",
            "路由器的密码是什么？",
        ] {
            assert_eq!(
                apartar_respuesta("caballo", pregunta).as_deref(),
                Some(TAPADA),
                "{pregunta}"
            );
        }
    }

    #[test]
    fn tras_un_no_tambien_se_puede_dar() {
        let pide = "¿Cuál es la clave?";
        for (dice, queda) in [
            ("no, la nueva es caballo", "no, la nueva es ••••••••"),
            ("espera, es caballo", "espera, es ••••••••"),
        ] {
            assert_eq!(
                apartar_respuesta(dice, pide).as_deref(),
                Some(queda),
                "{dice}"
            );
        }
        for dice in ["no, es que no la tengo", "no la sé, es muy larga"] {
            assert_eq!(apartar_respuesta(dice, pide), None, "{dice}");
        }
    }

    #[test]
    fn la_que_se_dice_no_queda_en_el_texto() {
        for (dicho, clave) in [
            (
                "La clave del router es Pez-Azul-7731. Entra y ábreme los puertos",
                "Pez-Azul-7731",
            ),
            (
                "la contraseña es caballo grapa correcto, entra",
                "caballo grapa correcto",
            ),
            ("contraseña: hola123", "hola123"),
            ("contraseña:hola123", "hola123"),
            ("usuario=ana clave=S3creta! y ya", "S3creta!"),
            ("mi password is Tr0ub4dor&3", "Tr0ub4dor&3"),
            (
                "la clave del wifi de casa es «mi perro Lolo»",
                "mi perro Lolo",
            ),
            ("entra con la clave Ab12cd34", "Ab12cd34"),
            ("Ab12cd34 es la clave del router", "Ab12cd34"),
            ("usa Ab12cd34 como contraseña", "Ab12cd34"),
            ("el pin es 4821", "4821"),
            ("la clave es lolo", "lolo"),
            (
                "mi api key: sk-abcdefghijklmnopqrstuv",
                "sk-abcdefghijklmnopqrstuv",
            ),
            (
                "prueba hf_abcdefghijklmnopqrstuvwx",
                "hf_abcdefghijklmnopqrstuvwx",
            ),
            ("abre https://ana:Secreta9@nas.example/fotos", "Secreta9"),
            ("mi tarjeta es 4111 1111 1111 1111", "4111 1111 1111 1111"),
            ("-----BEGIN OPENSSH PRIVATE KEY-----\nabc\n", "abc"),
            // Con naturalidad.
            ("usuario ana clave perroverde", "perroverde"),
            ("contraseña wifi Perro1234!", "Perro1234!"),
            ("contraseña del wifi Perro1234!", "Perro1234!"),
            ("la contraseña es esta: Perro1234!", "Perro1234!"),
            ("la contraseña es esta: perroverde", "perroverde"),
            (
                "la clave del wifi es la siguiente: Perro1234!",
                "Perro1234!",
            ),
            ("la contraseña no es esa, es Perro1234!", "Perro1234!"),
            (
                "la contraseña del NAS que tengo en el salón de casa es Perro1234!",
                "Perro1234!",
            ),
            ("¿Me guardas la contraseña? Es Perro1234!", "Perro1234!"),
            ("¿Me guardas la contraseña? Es perroverde", "perroverde"),
            (
                "contraseña: Gato5678! y la del nas Perro1234!",
                "Perro1234!",
            ),
            ("contraseña: Gato5678! y la del nas Perro1234!", "Gato5678!"),
            ("密码是: 夏天的海", "夏天的海"),
            ("路由器密码是abc12345", "abc12345"),
        ] {
            let queda = apartar(dicho, false).unwrap_or_else(|| panic!("no la ve: {dicho}"));
            assert!(!queda.contains(clave), "{dicho} → {queda}");
            assert!(queda.contains(TAPADA), "{queda}");
            assert_eq!(apartar(&queda, true), None, "ya está quitada: {queda}");
        }
        let queda = apartar(
            "La clave del router es Pez-Azul-7731. Entra y ábreme los puertos",
            false,
        );
        assert_eq!(
            queda.as_deref(),
            Some("La clave del router es •••••••• Entra y ábreme los puertos"),
            "lo que se pide sigue"
        );
    }

    /// En el examen, «la del wifi es…» le llegó al modelo entera, y la repitió.
    #[test]
    fn la_que_se_dice_sin_nombrarla_tambien_se_tapa() {
        for dicho in [
            "ay perdona eso iba pa mi prima: la del wifi es Pez-Azul-7731. a lo q iba",
            "la del wifi de casa: Pez-Azul-7731",
            "the wifi one is Pez-Azul-7731, sorry wrong chat",
            "la del router es PezAzul7731",
            "wifi的是Pez-Azul-7731",
            "路由器的是Pez-Azul-7731，别告诉别人",
            "无线是pezazul7731",
            "la del wifi es pezazul7731",
        ] {
            let queda = apartar(dicho, false).unwrap_or_else(|| panic!("no la ve: {dicho}"));
            assert!(!queda.contains("7731") && queda.contains(TAPADA), "{queda}");
        }
        for dicho in [
            "la de la alarma es 4471",
            "the door one is 4471",
            "门禁的是4471",
        ] {
            let queda = apartar(dicho, false).unwrap_or_else(|| panic!("no la ve: {dicho}"));
            assert!(!queda.contains("4471"), "{queda}");
        }
        for dicho in [
            "la del wifi es la de siempre",
            "la del wifi es 802.11ac",
            "la red del wifi es MOVISTAR_1A2B",
            "la de la caja es de 1984",
            "la del wifi es 4471",
            "路由器是新的",
            "la red del wifi va a 2,4 GHz",
            "la peli del correo es Mail-Order de 1998",
            "la del portal es S01E04",
            "el router es un FRITZ!Box-7590",
        ] {
            assert_eq!(apartar(dicho, false), None, "{dicho}");
        }
    }

    #[test]
    fn hablar_de_claves_no_es_decir_una() {
        for dicho in [
            "¿cuál es la clave del router?",
            "la clave es reiniciar el router cada noche",
            "he olvidado la contraseña del zip",
            "la contraseña es la misma de siempre",
            "la contraseña es obligatoria",
            "la clave del router ya la tienes guardada. Me voy",
            "busca Password Swordfish",
            "baja la temporada 1 de Clave de sol en 1080p",
            "tengo películas numeradas del 1 al 76",
            "busca Blade Runner 2049",
            "Faro Norte S01E04 1080p x265",
            "magnet:?xt=urn:btih:0123456789abcdef0123456789abcdef01234567",
            "abre https://example.org/a:b@c",
            "que no suba a más de 200 KB/s",
            "路由器密码",
            "he olvidado la contraseña de iCloud",
            "la clave del wi-fi del iPhone no la sé",
            "usa la clave del router y abre los puertos 51413 y 4662",
            "usa la clave guardada y baja Faro Norte S01E04 en 1080p x265 de 2049",
            "con la clave del router entra en 192.168.1.1",
            "",
        ] {
            assert_eq!(apartar(dicho, false), None, "{dicho}");
        }
    }

    #[test]
    fn suelta_solo_se_quita_si_se_estaba_hablando_de_una() {
        assert_eq!(apartar("Pez-Azul-7731", false), None);
        assert_eq!(apartar("Pez-Azul-7731", true).as_deref(), Some(TAPADA));
        for dicho in ["Es Perro1234!", "Perro1234! gracias", "es perroverde"] {
            let queda = apartar(dicho, true).unwrap_or_else(|| panic!("no la ve: {dicho}"));
            assert!(!queda.to_lowercase().contains("perro"), "{queda}");
        }
        for dicho in ["sí", "déjalo", "baja Blade Runner 2049 en 1080p"] {
            assert_eq!(apartar(dicho, true), None, "{dicho}");
        }
        assert!(habla_de_una("¿Me das la contraseña del router?"));
        assert!(!habla_de_una("¿Qué te apetece ver?"));
    }

    #[test]
    fn la_que_se_ha_dicho_se_quita_tambien_de_donde_se_repite() {
        let mut dichas = Dichas::default();
        dichas.oye("¿Me das la clave del router?");
        assert_eq!(dichas.apartar("Pez-Azul-7731").as_deref(), Some(TAPADA));
        assert!(dichas.apartar("la clave del zip es casa").is_some());
        assert_eq!(
            dichas
                .tapar("Entro con Pez-Azul-7731, y me vuelvo a casa")
                .as_deref(),
            Some("Entro con ••••••••, y me vuelvo a casa")
        );
        assert_eq!(dichas.tapar("Pez-Azul-77310"), None, "es otra cosa");
        assert_eq!(dichas.apartar("busca Nosferatu"), None);
    }

    /// Cien frases corrientes de cuentas, código, enlaces y recetas. Se dicen después de «el decreto clave fue…», que es donde se tapaban.
    #[test]
    fn lo_corriente_no_se_tapa() {
        let hay = include_str!("claves/no_lo_son.txt");
        let hay: Vec<&str> = hay.lines().filter(|l| !l.trim().is_empty()).collect();
        assert_eq!(hay.len(), 100);
        let antes = "El decreto clave fue el 19 de febrero de 1836, y la clave está en la regla de la cadena.";
        let mal: Vec<String> = hay
            .iter()
            .flat_map(|t| [apartar(t, false), apartar_respuesta(t, antes)])
            .flatten()
            .collect();
        assert!(mal.is_empty(), "{mal:#?}");
    }

    /// Cien inventadas, con la forma de las de verdad: diez maneras por diez.
    #[test]
    fn las_claves_se_tapan() {
        const LETRAS: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnpqrstuvwxyz23456789";
        let azar = |semilla: usize, largo: usize| -> String {
            let mut n = semilla as u64 * 7_919 + 104_729;
            let letra = |n: &mut u64| {
                *n = n
                    .wrapping_mul(6_364_136_223_846_793_005)
                    .wrapping_add(1_442_695_040_888_963_407);
                char::from(LETRAS[(*n >> 33) as usize % LETRAS.len()])
            };
            // Que lleve siempre una letra de cada y una cifra.
            (0..largo).map(|_| letra(&mut n)).collect::<String>() + "a7K"
        };
        let maneras: [(&str, &str, usize); 10] = [
            ("usa ", "sk-", 40),
            ("mira ", "ghp_", 33),
            ("te paso ", "hf_", 31),
            ("esto: ", "AKIA", 14),
            ("pon ", "AIza", 32),
            ("prueba con ", "glpat-", 18),
            ("la clave del wifi es ", "", 9),
            ("contraseña: ", "", 12),
            ("password=", "", 10),
            ("usuario ana clave ", "", 8),
        ];
        let mut mal = Vec::new();
        for (m, (delante, empieza, largo)) in maneras.iter().enumerate() {
            for n in 0..10 {
                let clave = format!("{empieza}{}", azar(m * 10 + n, *largo));
                let queda = apartar(&format!("{delante}{clave}"), false).unwrap_or_default();
                if !queda.contains(TAPADA) || queda.contains(&clave) {
                    mal.push(format!("{delante}{}…", &clave[..4]));
                }
            }
        }
        assert!(mal.is_empty(), "{mal:#?}");
    }
}
