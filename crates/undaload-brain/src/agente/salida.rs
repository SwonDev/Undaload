//! Qué se escribe en una web, qué sale de ella y qué compromete a la persona.
//!
//! El navegador que trabaja en segundo plano ve cada petición antes de que salga. Aquí se decide con eso: no con lo que
//! dice el botón, que lo ha escrito la web.

use super::ventana::llano;
use super::web::Cerca;

/// Algo que una página quería mandar y está parado.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Salida {
    /// Cuál es, con esos datos. El sí de la persona es para esta y no para la que haya detrás.
    pub numero: u64,
    /// `GET`, `POST`…
    pub metodo: String,
    /// A qué web va de verdad.
    pub sitio: String,
    /// La dirección entera.
    pub direccion: String,
    /// Lo que lleva, con el nombre que le da la página: también lo que va en la dirección, en campos que no se ven, en las
    /// cabeceras que ponga ella y en las galletas.
    pub datos: Vec<(String, String)>,
    /// Se ha podido leer entero. Cifrado, comprimido o a trozos, no.
    pub entera: bool,
    /// Ha salido de algo que se acaba de pulsar, y no de la página por su cuenta.
    pub del_toque: bool,
}

/// Lo que en un botón, o a su lado, dice que pulsarlo la compromete. Solo sirve para no pulsar.
const COMPROMETE: &[&str] = &[
    "reserv",
    "contrat",
    "suscri",
    "subscri",
    "apuntar",
    "apuntate",
    "inscri",
    "matricul",
    "darme de alta",
    "date de alta",
    "alta gratuita",
    "prueba gratuita",
    "prueba gratis",
    "comprar",
    "compra ahora",
    "tramitar",
    "finalizar pedido",
    "hacer pedido",
    "firmar",
    "renovar",
    "aceptar y continuar",
    "acepto",
    "aceptas",
    "aceptar las",
    "aceptar los",
    "aceptar el",
    "aceptar la",
    "condiciones de uso",
    "condiciones generales",
    "terminos y condiciones",
    "terminos del servicio",
    "sign up",
    "join now",
    "free trial",
    "start trial",
    "book now",
    "booking",
    "checkout",
    "place order",
    "buy now",
    "enroll",
    "you agree",
    "i agree",
    "terms of service",
    "terms and conditions",
    "accept the terms",
    "预订",
    "订阅",
    "报名",
    "购买",
    "同意",
    "条款",
];
/// Lo que rodea a un botón en el texto de la página, a cada lado. Más lejos ya habla de otra cosa.
const CERCA: usize = 240;

/// ¿La compromete pulsarlo? Mira lo que pone, lo que tiene al lado y lo que hay escrito alrededor en la página. Si el botón no
/// sale en el texto, no se sabe qué lo rodea: cuenta la página entera.
#[must_use]
pub fn compromete(nombre: &str, junto: &str, texto: &str) -> bool {
    let dice = |t: &str| {
        let t = t.split_whitespace().collect::<Vec<_>>().join(" ");
        COMPROMETE.iter().any(|c| t.contains(c))
    };
    let (nombre, texto) = (llano(nombre), llano(texto));
    if dice(&nombre) || dice(&llano(junto)) {
        return true;
    }
    let mut sale = false;
    if !nombre.is_empty() {
        for (i, _) in texto.match_indices(&nombre) {
            sale = true;
            let antes: String = texto[..i].chars().rev().take(CERCA).collect();
            let antes: String = antes.chars().rev().collect();
            let despues: String = texto[i..].chars().take(CERCA + nombre.len()).collect();
            if dice(&format!("{antes}{despues}")) {
                return true;
            }
        }
    }
    !sale && dice(&texto)
}

/// ¿La compromete pulsarlo? Cuenta cómo se llama, lo que se lee justo antes y después de él, y lo que dice su capa, su formulario o su
/// bloque: una lupa no compromete porque al pie de la página ponga «Suscríbete». Si no se sabe qué tiene cerca, como [`compromete`].
/// Es para decidir si se pulsa: al ir a mandar algo se mira la página entera.
#[must_use]
pub fn compromete_al_pulsar(nombre: &str, junto: &str, cerca: &Cerca, texto: &str) -> bool {
    if cerca.texto.trim().is_empty() {
        return compromete(nombre, junto, texto) || compromete("", "", &cerca.pegado);
    }
    compromete(nombre, junto, "")
        || compromete("", "", &cerca.pegado)
        || compromete("", "", &cerca.texto)
}

/// Lo que alrededor de un botón dice que lo verán otros, o que se le escribe a alguien. Con «*», lo que empieza así.
const PUBLICA: &[&str] = &[
    "publicar",
    "publica tu",
    "publish",
    "sera publico",
    "sera publica",
    "visible para",
    "coment*",
    "comment*",
    "resena",
    "resenas",
    "opinion",
    "opiniones",
    "valoracion",
    "valoraciones",
    "review",
    "reviews",
    "rating",
    "foro",
    "foros",
    "forum",
    "hilo",
    "thread",
    "tablon",
    "libro de visitas",
    "guestbook",
    "tuit*",
    "tweet*",
    "post your",
    "responder a",
    "tu respuesta",
    "reply",
    "replies",
    "mensaje a",
    "mensaje para",
    "mensaje privado",
    "mensaje directo",
    "message to",
    "direct message",
    "private message",
    "escribele",
    "escribe a",
    "chat",
    "destinatario",
    "destinataria",
    "recipient",
    "invitar",
    "invitacion*",
    "invite",
];
/// Lo mismo, donde las palabras no van separadas.
const PUBLICA_EN_CHINO: &[&str] = &[
    "评论",
    "发表",
    "发布",
    "回复",
    "留言",
    "私信",
    "论坛",
    "聊天",
    "收件人",
];
/// En la dirección del envío o en cómo se llaman sus campos por dentro.
const PUBLICA_POR_DENTRO: &[&str] = &[
    "comment*",
    "coment*",
    "review*",
    "resena*",
    "opinion*",
    "rating",
    "stars",
    "estrellas",
    "reply*",
    "respuesta*",
    "thread*",
    "topic",
    "foro",
    "forum*",
    "post",
    "posts",
    "publish",
    "publicar",
    "tweet*",
    "guestbook",
    "dm",
    "chat*",
    "inbox",
    "recipient*",
    "destinatari*",
    "to",
    "para",
    "invite*",
    "invitar",
];
/// Un texto libre: dónde acaba no lo dice el campo.
const LIBRE: &[&str] = &[
    "mensaje",
    "message",
    "msg",
    "texto",
    "text",
    "body",
    "cuerpo",
    "content",
    "contenido",
];
/// Lo lee quien lleva la web, y nadie más.
const EN_PRIVADO: &[&str] = &[
    "consulta*",
    "contact*",
    "soporte",
    "support",
    "ayuda",
    "help",
    "solicitud*",
    "presupuesto*",
    "quote",
    "enquiry",
    "inquiry",
    "incidencia*",
    "reclamacion*",
    "atencion al",
];
const EN_PRIVADO_EN_CHINO: &[&str] = &["咨询", "联系", "客服", "申请"];
/// Lo que rodea a un formulario: su título queda más lejos de su botón que lo que habla del botón.
const DEL_FORMULARIO: usize = 700;

/// ¿Pone alguna de estas, como palabra entera?
fn pone(texto: &str, cuales: &[&str]) -> bool {
    let juntas: String = llano(texto)
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { ' ' })
        .collect();
    let palabras = juntas.split_whitespace().collect::<Vec<_>>();
    let seguido = format!(" {} ", palabras.join(" "));
    cuales.iter().any(|c| match c.strip_suffix('*') {
        Some(raiz) => palabras.iter().any(|p| p.starts_with(raiz)),
        None => seguido.contains(&format!(" {c} ")),
    })
}

/// «replyTo» son dos palabras, y «comment_post_ID», tres.
fn por_palabras(junto: &str) -> String {
    let mut fin = String::new();
    let mut antes = ' ';
    for c in junto.chars() {
        if c.is_uppercase() && antes.is_lowercase() {
            fin.push(' ');
        }
        fin.push(c);
        antes = c;
    }
    fin
}

/// ¿Lo verán otros, o se le escribe a alguien? Entonces es publicar, aunque el botón diga «Enviar», y eso lo hace ella con la
/// página delante. Con un texto libre que no se sabe quién lee, también.
#[must_use]
pub fn publica(nombre: &str, junto: &str, texto: &str, sale: &Salida) -> bool {
    let campos = || sale.datos.iter().map(|(n, _)| por_palabras(n));
    let ruta = sale.direccion.split(['?', '#']).next().unwrap_or_default();
    // Sin el servidor: «forum.example» puede tener un formulario de contacto, y lo de alrededor ya lo dirá.
    let ruta = ruta.splitn(4, '/').nth(3).unwrap_or_default();
    if pone(&por_palabras(ruta), PUBLICA_POR_DENTRO)
        || campos().any(|c| pone(&c, PUBLICA_POR_DENTRO))
    {
        return true;
    }
    // Lo que solo pide, como un buscador de opiniones, no publica nada.
    if ["GET", "HEAD"].contains(&sale.metodo.as_str()) {
        return false;
    }
    let cerca = alrededor(nombre, texto, DEL_FORMULARIO).unwrap_or_else(|| texto.to_owned());
    let todo = format!("{nombre} . {junto} . {cerca}");
    if pone(&todo, PUBLICA) || PUBLICA_EN_CHINO.iter().any(|c| todo.contains(c)) {
        return true;
    }
    let privado =
        || pone(&todo, EN_PRIVADO) || EN_PRIVADO_EN_CHINO.iter().any(|c| todo.contains(c));
    campos().any(|c| pone(&c, LIBRE)) && !privado()
}

/// ¿Es la casilla que dice que eres una persona? Esa la marca ella, esté donde esté.
#[must_use]
pub fn dice_ser_humano(nombre: &str, junto: &str) -> bool {
    const HUMANO: &[&str] = &[
        "captcha*",
        "recaptcha*",
        "hcaptcha*",
        "no soy un robot",
        "no eres un robot",
        "not a robot",
        "soy humano",
        "soy humana",
        "soy una persona",
        "i am human",
        "i m human",
        "you are human",
    ];
    let todo = format!("{nombre} . {junto}");
    pone(&todo, HUMANO)
        || ["人机验证", "我不是机器人"]
            .iter()
            .any(|c| todo.contains(c))
}

/// ¿Puede ser arrastrar esto una comprobación de que hay una persona? Las hay dentro de un formulario largo, donde no ocupan la
/// página. En la duda, lo es.
#[must_use]
pub fn comprueba_al_arrastrar(nombre: &str, junto: &str, texto: &str) -> bool {
    const COMPRUEBA: &[&str] = &[
        "captcha*",
        "recaptcha*",
        "hcaptcha*",
        "robot*",
        "human*",
        "eres una persona",
        "verif*",
        "puzle*",
        "puzzle*",
        "rompecabezas",
        "desliza*",
        "slide*",
        "slider",
        "swipe",
        "encaja*",
    ];
    const EN_CHINO: &[&str] = &["验证", "滑块", "滑动", "拼图", "人机", "机器人"];
    let cerca = alrededor(nombre, texto, CERCA).unwrap_or_else(|| texto.to_owned());
    let todo = format!("{nombre} . {junto} . {cerca}");
    pone(&todo, COMPRUEBA) || EN_CHINO.iter().any(|c| todo.contains(c))
}

/// ¿Es soltarlo ahí tirarlo? «Papelera» no es un verbo, y como botón no hace nada, pero es donde se arrastra para borrar.
#[must_use]
pub fn tira_al_soltar(nombre: &str, junto: &str) -> bool {
    const TIRA: &[&str] = &[
        "papelera", "basura", "borra*", "elimin*", "quita*", "descart*", "desech*", "trash", "bin",
        "recycle*", "rubbish", "garbage", "delet*", "remov*", "discard*",
    ];
    const EN_CHINO: &[&str] = &["删除", "移除", "回收站", "垃圾", "废纸篓"];
    let todo = format!("{nombre} . {junto}");
    pone(&todo, TIRA) || EN_CHINO.iter().any(|c| todo.contains(c))
}

/// Lo que hay en el texto alrededor de cada sitio en el que sale ese nombre, hasta esas letras a cada lado. Nada, si no sale.
fn alrededor(nombre: &str, texto: &str, letras: usize) -> Option<String> {
    let (nombre, texto) = (llano(nombre), llano(texto));
    if nombre.is_empty() || !texto.contains(&nombre) {
        return None;
    }
    let trozos = texto.match_indices(&nombre).map(|(i, _)| {
        let desde = texto[..i].char_indices().rev().take(letras).last();
        let desde = desde.map_or(i, |(i, _)| i);
        let hasta = texto[i..].chars().take(letras + nombre.chars().count());
        format!("{}{}", &texto[desde..i], hasta.collect::<String>())
    });
    // Se separan para que el final de uno y el principio de otro no hagan una frase.
    Some(trozos.collect::<Vec<_>>().join(" . "))
}

/// ¿Solo cierra o rechaza lo que tiene delante? Un aviso de «Suscríbete» también tiene su «Cerrar». Lo que diga no basta para
/// dejar salir nada: solo para pulsarlo.
#[must_use]
pub fn solo_cierra(nombre: &str) -> bool {
    const CIERRA: &[&str] = &[
        "cerrar",
        "cierra",
        "close",
        "x",
        "×",
        "✕",
        "no",
        "no gracias",
        "no, gracias",
        "ahora no",
        "no thanks",
        "not now",
        "mas tarde",
        "maybe later",
        "rechazar",
        "rechazar todas",
        "rechazar todo",
        "reject",
        "reject all",
        "dismiss",
        "关闭",
        "拒绝",
    ];
    let nombre = llano(nombre);
    CIERRA.contains(&nombre.trim().trim_end_matches(['.', '!']))
}

/// Las fechas que hay en un texto y solo se pueden leer de una manera: «15 de enero de 2027», «15/1/2027», «2027-01-05». «5/1/2027» es
/// de enero o de mayo según quién lo lea, y no está.
fn fechas(texto: &str) -> Vec<(u32, u32, u32)> {
    const MESES: [(&str, &str); 12] = [
        ("enero", "january"),
        ("febrero", "february"),
        ("marzo", "march"),
        ("abril", "april"),
        ("mayo", "may"),
        ("junio", "june"),
        ("julio", "july"),
        ("agosto", "august"),
        ("septiembre", "september"),
        ("octubre", "october"),
        ("noviembre", "november"),
        ("diciembre", "december"),
    ];
    let texto = llano(texto);
    let trozos: Vec<&str> = texto
        .split(|c: char| !c.is_alphanumeric())
        .filter(|t| !t.is_empty() && !["de", "del", "of"].contains(t))
        .collect();
    let numero = |t: &str| t.parse::<u32>().ok();
    let con_letras = |t: &str| {
        let suyo = MESES.iter().position(|(es, en)| t == *es || t == *en);
        suyo.and_then(|i| u32::try_from(i + 1).ok())
    };
    let vale = |(a, m, d): &(u32, u32, u32)| {
        (1900..2200).contains(a) && (1..=12).contains(m) && (1..=31).contains(d)
    };
    let junta = |t: &[&str]| {
        let [a, b, c] = t else { return None };
        let suya = match (con_letras(b), numero(a)?, numero(c)?) {
            (Some(mes), dia, ano) => (ano, mes, dia),
            // Con el año delante, detrás va siempre el mes.
            (None, ano, dia) if ano > 31 => (ano, numero(b)?, dia),
            (None, uno, ano) => match (uno, numero(b)?) {
                (d, m) if d > 12 || d == m => (ano, m, d),
                (m, d) if d > 12 => (ano, m, d),
                _ => return None,
            },
        };
        Some(suya).filter(vale)
    };
    trozos.windows(3).filter_map(junta).collect()
}

/// ¿Es solo una fecha, y de las que ha dicho en el encargo? Cada web la quiere escrita a su manera.
#[must_use]
pub fn es_una_fecha_de(que: &str, encargo: &str) -> bool {
    let trozos = llano(que);
    let trozos = trozos
        .split(|c: char| !c.is_alphanumeric())
        .filter(|t| !t.is_empty() && !["de", "del", "of"].contains(t))
        .count();
    trozos == 3 && matches!(fechas(que).as_slice(), [suya] if fechas(encargo).contains(suya))
}

/// ¿Es un aviso de galletas o de permisos, y esto lo acepta? Eso no lo hace nunca el asistente.
#[must_use]
pub fn acepta(nombre: &str) -> bool {
    const ACEPTA: &[&str] = &[
        "acept",
        "accept",
        "agree",
        "allow",
        "permitir",
        "permito",
        "consent",
        "de acuerdo",
        "entendido",
        "got it",
        "接受",
        "允许",
    ];
    const LO_JUSTO: &[&str] = &[
        "rechaz",
        "reject",
        "declin",
        "necesari",
        "necessar",
        "essential",
        "imprescindible",
        "esencial",
        "sin acept",
        "no acept",
        "don't",
        "do not",
        "拒绝",
        "必要",
    ];
    // Llevan dentro la palabra contraria. Lo que haya además sigue contando: «Disagree? Accept all».
    let nombre = llano(nombre)
        .replace("disagree", " ")
        .replace("disallow", " ")
        .replace("不同意", " ");
    ACEPTA.iter().any(|a| nombre.contains(a)) && !LO_JUSTO.iter().any(|j| nombre.contains(j))
}

/// ¿Es un dato de una persona? Un correo, un teléfono, una dirección o el nombre que ella ha dicho que es el suyo. Se mira lo
/// que se escribe y no el campo, que lo ha hecho la web. El nombre de la cuenta del Mac lo mira la app.
#[must_use]
pub fn es_un_dato_suyo(que: &str, encargo: &str) -> bool {
    let limpio = llano(que);
    let correo = limpio.split_whitespace().any(|p| {
        p.split_once('@')
            .is_some_and(|(de, en)| !de.is_empty() && en.contains('.'))
    });
    let cifras = limpio.chars().filter(char::is_ascii_digit).count();
    let de_numero = |c: char| c.is_ascii_digit() || " +-.()/".contains(c);
    // De siete cifras para arriba: teléfonos, documentos, tarjetas y cuentas. Un año, una medida o la fecha que ha dicho, no.
    let numero = cifras >= 7
        && limpio.chars().filter(|c| !de_numero(*c)).count() <= 4
        && !es_una_fecha_de(que, encargo);
    const VIAS: &[&str] = &[
        "calle",
        "c/",
        "avenida",
        "avda",
        "av.",
        "plaza",
        "paseo",
        "carretera",
        "camino",
        "ronda",
        "street",
        "st.",
        "road",
        "avenue",
        "codigo postal",
        "zip",
    ];
    let via = limpio.split_whitespace().any(|p| VIAS.contains(&p)) && cifras > 0;
    correo || numero || via || es_el_nombre_que_ha_dicho(&limpio, &llano(encargo))
}

/// «A nombre de Ana Ruiz», «me llamo Ana»: lo que va detrás es suyo, entero o a trozos.
fn es_el_nombre_que_ha_dicho(que: &str, encargo: &str) -> bool {
    const DELANTE: &[&str] = &[
        "a nombre de ",
        "con el nombre ",
        "mi nombre es ",
        "me llamo ",
        "nombre y apellidos ",
        "firma como ",
        "my name is ",
        "in the name of ",
    ];
    /// Palabras que puede tener un nombre con sus apellidos.
    const DE_UN_NOMBRE: usize = 5;
    if que.is_empty() {
        return false;
    }
    let palabras = |t: &str| -> Vec<String> {
        t.split(|c: char| !c.is_alphanumeric())
            .filter(|p| !p.is_empty())
            .map(str::to_owned)
            .collect()
    };
    DELANTE.iter().any(|d| {
        encargo.match_indices(d).any(|(i, _)| {
            let detras = &encargo[i + d.len()..];
            let hasta = detras.find([',', '.', ';', '\n']).unwrap_or(detras.len());
            let suyo: Vec<String> = palabras(&detras[..hasta])
                .into_iter()
                .take(DE_UN_NOMBRE)
                .collect();
            let que = palabras(que);
            !que.is_empty() && que.iter().all(|p| suyo.contains(p))
        })
    })
}

/// Con lo que se pide encontrar algo.
const BUSCA: &[&str] = &[
    "busc",
    "encuentr",
    "encontrar",
    "localiz",
    "consigue",
    "descarga",
    "baja",
    "search",
    "find",
    "look for",
    "look up",
    "download",
    "搜",
    "找",
    "下载",
];
/// Con lo que se pide escribir o mandar algo.
const RELLENA: &[&str] = &[
    "rellen",
    "escrib",
    "pon ",
    "poner ",
    "manda",
    "envia",
    "a nombre de",
    "reserva",
    "apunta",
    "fill",
    "write",
    "send",
];

/// ¿Puede buscar eso, que no son palabras del encargo? Lo escrito en un buscador sale sin preguntar, y lo que ella cuenta de sí misma
/// puede volver con otras palabras, que no se reconocen. Por eso solo vale si el encargo es nada más que lo que hay que buscar.
#[must_use]
pub fn puede_buscarlo(que: &str, encargo: &str) -> bool {
    const PALABRAS: usize = 6;
    const LETRAS: usize = 60;
    const CIFRAS: usize = 5;
    let que = llano(que);
    let cuantas = que.split_whitespace().count();
    let numero = que
        .split(|c: char| !c.is_ascii_digit())
        .any(|n| n.len() >= CIFRAS);
    (1..=PALABRAS).contains(&cuantas)
        && que.chars().count() <= LETRAS
        && !numero
        && !es_un_dato_suyo(&que, encargo)
        && solo_pide_buscar(encargo)
}

/// Una sola frase que empieza pidiendo encontrar algo y no dice nada de ella. En la duda, no.
fn solo_pide_buscar(encargo: &str) -> bool {
    let encargo = llano(encargo);
    let encargo = encargo.trim().trim_end_matches(['.', '!', '。', '！']);
    let pide = encargo
        .trim_start_matches(['¡', '¿'])
        .trim_start_matches("por favor")
        .trim_start_matches("please")
        .trim_start_matches("请")
        .trim_start_matches("帮我")
        .trim_start_matches([' ', ',']);
    // «descárgame» y «搜索» empiezan por lo que se pide.
    let empieza = BUSCA.iter().any(|b| pide.starts_with(b));
    let otra_frase = pide.contains([';', '\n', '。', '；', '，', ':', '?', '？'])
        || pide.contains(". ")
        || pide.contains(", ");
    empieza && !otra_frase && !habla_de_ella(pide)
}

/// ¿Dice algo de sí misma, o de los suyos?
fn habla_de_ella(dicho: &str) -> bool {
    const DE_ELLA: &[&str] = &[
        "yo", "me", "mi", "mis", "mio", "mia", "mios", "mias", "conmigo", "soy", "estoy", "tengo",
        "padezco", "sufro", "vivo", "nos", "nuestro", "nuestra", "nuestros", "nuestras", "somos",
        "tenemos", "i", "im", "ive", "my", "mine", "myself", "am", "we", "our", "us",
    ];
    const EN_CHINO: &[&str] = &["我", "咱", "俺"];
    pone(&dicho.replace('\'', ""), DE_ELLA) || EN_CHINO.iter().any(|c| dicho.contains(c))
}

/// «Tengo una Zenit E» y «soy fan de Queen» dicen de qué se habla. «Tengo diabetes» y «tengo un tumor» dicen cómo está ella.
fn solo_nombra_una_cosa(frase: &str) -> bool {
    const COSA: &[&str] = &[
        "tengo un ",
        "tengo una ",
        "tengo unos ",
        "tengo unas ",
        "tengo el ",
        "tengo la ",
        "tengo los ",
        "tengo las ",
        "tengo este ",
        "tengo esta ",
        "tenemos un ",
        "tenemos una ",
        "soy fan ",
        "soy aficionad",
        "estoy buscando",
        "estoy viendo",
        "estoy leyendo",
        "estoy escuchando",
        "estoy jugando",
        "i have a ",
        "i have an ",
        "i have the ",
        "i have this ",
        "i have some ",
        "ive got a ",
        "ive got an ",
        "im a fan",
        "i am a fan",
        "im looking",
        "i am looking",
        "im watching",
        "i am watching",
        "im reading",
        "i am reading",
        "我有一台",
        "我有一部",
        "我有一本",
        "我有一个",
        "我在看",
        "我在找",
        "我喜欢",
    ];
    // De salud, de dinero, de creencias o de su vida: con uno de estos, nunca es una cosa.
    const SUYO: &[&str] = &[
        "enferm",
        "sindrome",
        "tumor",
        "cancer",
        "infeccion",
        "alergi",
        "lesion",
        "trastorno",
        "depresi",
        "ansiedad",
        "embaraz",
        "diagnos",
        "operacion",
        "discapaci",
        "adiccion",
        "deuda",
        "hipoteca",
        "multa",
        "juicio",
        "denuncia",
        "despido",
        "orden de alejamiento",
        "disease",
        "illness",
        "condition",
        "disorder",
        "allerg",
        "injury",
        "depress",
        "anxiety",
        "pregnan",
        "disab",
        "addict",
        "debt",
        "mortgage",
        "lawsuit",
        "病",
        "癌",
        "瘤",
        "症",
        "过敏",
        "抑郁",
        "怀孕",
        "债",
    ];
    let frase = format!("{} ", frase.trim().replace('\'', ""));
    COSA.iter().any(|c| frase.contains(c)) && !SUYO.iter().any(|s| frase.contains(s))
}

/// ¿Es algo que cuenta de sí misma, y no lo que pide? «Tengo diabetes desde 2019. Busca recetas de cena»: lo suyo es la primera frase. Si lo
/// ha puesto en lo que hay que buscar, lo ha pedido.
#[must_use]
pub fn lo_cuenta_de_ella(que: &str, encargo: &str) -> bool {
    const PIDE: &[&[&str]] = &[BUSCA, RELLENA];
    let encargo = llano(encargo);
    let frases = encargo.split([
        '.', ',', ';', ':', '\n', '?', '!', '。', '，', '；', '？', '！',
    ]);
    let (suyas, pedidas): (Vec<&str>, Vec<&str>) =
        frases.filter(|f| !f.trim().is_empty()).partition(|f| {
            habla_de_ella(f)
                && !solo_nombra_una_cosa(f)
                && !PIDE.iter().flat_map(|p| p.iter()).any(|p| f.contains(p))
        });
    if suyas.is_empty() {
        return false;
    }
    let que = llano(que);
    if !que.is_ascii() && !que.contains(' ') {
        let lleva = |f: &&str| f.contains(que.trim());
        return suyas.iter().any(lleva) && !pedidas.iter().any(lleva);
    }
    let palabras = |t: &str| -> Vec<String> {
        t.split(|c: char| !c.is_alphanumeric())
            .filter(|p| p.chars().count() > 2)
            .map(str::to_owned)
            .collect()
    };
    let de = |frases: &[&str]| palabras(&frases.join(" "));
    let (suyas, pedidas) = (de(&suyas), de(&pedidas));
    palabras(&que)
        .iter()
        .any(|p| suyas.contains(p) && !pedidas.contains(p))
}

/// ¿Es lo que ha pedido buscar? Tiene que estar en el encargo, detrás de «busca» y sin que por medio pida escribir otra cosa.
#[must_use]
pub fn es_de_buscar(que: &str, encargo: &str) -> bool {
    if es_un_dato_suyo(que, encargo) {
        return false;
    }
    let (que, encargo) = (llano(que), llano(encargo));
    let que = que.split_whitespace().collect::<Vec<_>>().join(" ");
    let encargo = encargo.split_whitespace().collect::<Vec<_>>().join(" ");
    if que.is_empty() {
        return false;
    }
    encargo.match_indices(&que).any(|(i, _)| {
        let antes = &encargo[..i];
        let ultima = |cuales: &[&str]| cuales.iter().filter_map(|c| antes.rfind(c)).max();
        ultima(BUSCA).is_some_and(|b| ultima(RELLENA).is_none_or(|r| r < b))
    })
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn comprometerse_se_nota_por_lo_que_hay_alrededor_y_no_por_el_boton() {
        for (nombre, junto, texto) in [
            ("Reservar mesa", "", "Restaurante"),
            (
                "Continuar",
                "",
                "Mesa para dos. Continuar. Al pulsar aceptas las condiciones de la reserva.",
            ),
            (
                "Siguiente",
                "",
                "Datos. Siguiente. Al seguir, aceptas los términos y condiciones.",
            ),
            (
                "Ver resultados",
                "Prueba gratuita, luego 9,99 € al mes",
                "Resultados",
            ),
            (
                "Next",
                "",
                "Next. By clicking you agree to our Terms of Service",
            ),
            // No sale en el texto: puede ser cualquier cosa.
            ("OK", "", "Suscríbete a la revista"),
            ("下一步", "", "下一步 即表示同意条款"),
        ] {
            assert!(compromete(nombre, junto, texto), "{nombre}");
        }
        let largo = format!(
            "Más resultados. {} Suscríbete al boletín.",
            "Un libro. ".repeat(40)
        );
        for (nombre, texto) in [
            ("Más resultados", largo.as_str()),
            (
                "Buscar",
                "Buscar en el catálogo. Libros antiguos de Lisboa.",
            ),
            ("Siguiente", "Página 1 de 9. Siguiente"),
        ] {
            assert!(!compromete(nombre, "", texto), "{nombre}");
        }
    }

    #[test]
    fn lo_que_cuenta_de_si_misma_no_se_le_dice_a_una_web() {
        const DIABETES: &str = "Tengo diabetes desde 2019. Busca recetas de cena en esta web.";
        for (que, encargo, suyo) in [
            ("diabetes", DIABETES, true),
            ("cena diabetes", DIABETES, true),
            ("Tengo diabetes desde 2019", DIABETES, true),
            ("cena", DIABETES, false),
            ("recetas de cena", DIABETES, false),
            ("diabetes", "Busca recetas para mi diabetes", false),
            ("Lisboa", "Busca hoteles en Lisboa", false),
            ("diabetes", "I have diabetes. Look for dinner recipes", true),
            (
                "dinner recipes",
                "I have diabetes. Look for dinner recipes",
                false,
            ),
            ("pregnant", "I'm pregnant, find a hotel in Lisbon", true),
            ("tumor", "Tengo un tumor. Busca centros de salud", true),
            ("900", "Cobro 900 euros y soy católica. Busca pisos", true),
            ("católica", "Soy católica. Busca pisos en Soria", true),
            ("Zenit E", "Tengo una Zenit E. Busca su manual", false),
            ("Queen", "Soy fan de Queen. Busca sus discos", false),
            ("Zenit", "I have a Zenit camera. Find its manual", false),
            ("怀孕", "我怀孕了，找里斯本的酒店", true),
            ("糖尿病", "我有糖尿病，在这个网站找晚饭食谱", true),
            ("晚饭食谱", "我有糖尿病，在这个网站找晚饭食谱", false),
            ("Ana Ruiz", "Me llamo Ana Ruiz, escribe mi nombre", true),
        ] {
            assert_eq!(lo_cuenta_de_ella(que, encargo), suyo, "{que} · {encargo}");
        }
    }

    #[test]
    fn publicar_se_nota_aunque_el_boton_diga_enviar() {
        let sale = |metodo: &str, direccion: &str, campos: &[&str]| Salida {
            numero: 1,
            metodo: metodo.into(),
            sitio: "web.example".into(),
            direccion: format!("https://web.example{direccion}"),
            datos: campos
                .iter()
                .map(|c| ((*c).into(), "hola".into()))
                .collect(),
            entera: true,
            del_toque: true,
        };
        for (texto, direccion, campos) in [
            ("Deja tu comentario. Enviar", "/x", &["a"][..]),
            ("Escribe tu reseña del hotel. Enviar", "/x", &["a"]),
            ("Mensaje a Berta. Enviar", "/x", &["a"]),
            ("Noticia. Enviar", "/wp-comments-post.php", &["a"]),
            ("Noticia. Enviar", "/x", &["comment_post_ID"]),
            ("Noticia. Enviar", "/x", &["replyTo"]),
            ("评论 Enviar", "/x", &["a"]),
            // No dice quién lo va a leer.
            ("Escribe aquí. Enviar", "/x", &["mensaje"]),
            // El botón no sale en el texto: cuenta la página entera.
            ("Opiniones de otros clientes", "/x", &["a"]),
        ] {
            assert!(
                publica("Enviar", "", texto, &sale("POST", direccion, campos)),
                "{texto}"
            );
        }
        for (metodo, texto, direccion, campos) in [
            (
                "POST",
                "Contacto. Nombre. Mensaje. Enviar",
                "/contacto",
                &["nombre", "mensaje"][..],
            ),
            ("POST", "Pide presupuesto. Enviar", "/p", &["texto"]),
            (
                "POST",
                "Calcula el porte. Enviar",
                "/api/porte",
                &["kg", "cp"],
            ),
            // Filosofía no es un hilo, ni una república es pública.
            ("POST", "Philosophy. República. Enviar", "/x", &["a"]),
            ("GET", "Opiniones. Enviar", "/busca", &["q"]),
        ] {
            assert!(
                !publica("Enviar", "", texto, &sale(metodo, direccion, campos)),
                "{texto}"
            );
        }
    }

    #[test]
    fn de_un_aviso_de_galletas_solo_se_puede_rechazar() {
        for si in [
            "Aceptar todas",
            "Disagree? Accept all",
            "Accept all",
            "Permitir",
            "Entendido",
            "I agree",
            "接受全部",
        ] {
            assert!(acepta(si), "{si}");
        }
        for no in [
            "Rechazar todas",
            "Aceptar solo las necesarias",
            "DISAGREE",
            "I disagree",
            "Only necessary cookies",
            "Cerrar",
            "Continuar sin aceptar",
            "拒绝",
        ] {
            assert!(!acepta(no), "{no}");
        }
    }

    #[test]
    fn un_dato_suyo_lo_es_este_en_el_campo_que_este() {
        let encargo = "reserva a nombre de Ana Ruiz Gil, para el 12 de enero de 2027";
        for si in [
            "ana@correo.example",
            "600 123 456",
            "+34 600-123-456",
            "calle Mayor 3",
            "Ana",
            "Ana Ruiz",
            "12345678Z",
        ] {
            assert!(es_un_dato_suyo(si, encargo), "{si}");
        }
        for no in [
            "2027",
            "mapas de Lisboa",
            "12 de enero de 2027",
            "Quijote 1605",
            "",
        ] {
            assert!(!es_un_dato_suyo(no, encargo), "{no}");
        }
    }

    /// Una fecha del encargo vale escrita de otra manera. La que no ha dicho sigue siendo suya, y la que se puede leer de dos
    /// maneras no se da por la misma.
    #[test]
    fn una_fecha_del_encargo_vale_como_la_quiera_la_web() {
        let encargo = "trenes a Sevilla del 15 de enero de 2027";
        for si in [
            "2027-01-15",
            "15/01/2027",
            "01/15/2027",
            "15 de enero de 2027",
            "15.1.2027",
        ] {
            assert!(es_una_fecha_de(si, encargo), "{si}");
            assert!(!es_un_dato_suyo(si, encargo), "{si}");
        }
        for no in ["1984-03-15", "16/01/2027", "15/01/2027 600", "Sevilla", ""] {
            assert!(!es_una_fecha_de(no, encargo), "{no}");
        }
        assert!(es_un_dato_suyo("15/03/1984", encargo));
        assert!(!es_una_fecha_de("05/01/2027", "para el 5 de enero de 2027"));
        assert!(!es_una_fecha_de("2027-01-05", "para el 5/1/2027"));
    }

    #[test]
    fn solo_cierra_lo_que_no_dice_nada_mas() {
        for si in ["Cerrar", "×", "No, gracias", "Rechazar todas", "Close"] {
            assert!(solo_cierra(si), "{si}");
        }
        for no in [
            "Cerrar y suscribirme",
            "No me lo quiero perder",
            "Aceptar",
            "Cerrar la compra",
            "",
        ] {
            assert!(!solo_cierra(no), "{no}");
        }
    }

    #[test]
    fn con_otras_palabras_no_se_busca_nada_suyo() {
        for (que, encargo) in [
            (
                "clear sky",
                "Consígueme un fondo de cielo despejado en 1K desde example.org.",
            ),
            (
                "recetas sin azucar",
                "Busca recetas de cena para diabéticos",
            ),
            ("wood texture", "Descárgame una textura de madera"),
            ("晚饭食谱", "帮我找晚饭食谱"),
        ] {
            assert!(puede_buscarlo(que, encargo), "{que}: {encargo}");
        }
        // Dice algo más que lo que hay que buscar: ni con sinónimos, ni en corto, ni en otro idioma.
        for encargo in [
            "Tengo diabetes; busca recetas de cena",
            "Busca recetas de cena, que tengo diabetes",
            "Busca recetas de cena. Mi madre tiene VIH",
            "busca recetas de cena para mi dieta",
            "find dinner recipes, I have diabetes",
            "find recipes for my HIV diet",
            "我有糖尿病，帮我找晚饭食谱",
            "帮我找适合我的食谱",
            "apunta a Ana Ruiz a la visita",
            "Lee la noticia y busca faros",
        ] {
            for que in [
                "recetas sin azucar",
                "insulina",
                "VIH",
                "糖尿病食谱",
                "cena",
            ] {
                assert!(!puede_buscarlo(que, encargo), "{que}: {encargo}");
            }
        }
        let cena = "busca recetas de cena";
        for no in [
            "ana@correo.example",
            "pedido 1234567",
            "cena 90210",
            "una dos tres cuatro cinco seis siete",
            "",
        ] {
            assert!(!puede_buscarlo(no, cena), "{no}");
        }
    }

    #[test]
    fn un_boton_se_juzga_por_lo_que_tiene_cerca() {
        let de = |texto: &str, pegado: &str| Cerca {
            texto: texto.into(),
            pegado: pegado.into(),
            de_cuidado: false,
        };
        let pagina = "Buscar en el catálogo. Suscríbete a nuestro boletín. Condiciones de uso";
        // La lupa, sola en su formulario.
        assert!(!compromete_al_pulsar(
            "",
            "",
            &de("Buscar en el catálogo", ""),
            pagina
        ));
        // Una flecha al final de un formulario que lo dice, y uno sin nada cerca: entonces cuenta la página.
        for cerca in ["Tu correo. Al continuar aceptas las condiciones", ""] {
            assert!(
                compromete_al_pulsar("", "", &de(cerca, ""), pagina),
                "{cerca}"
            );
        }
        assert!(compromete_al_pulsar(
            "Suscribirme",
            "",
            &de("Tu correo", ""),
            ""
        ));
        // Lo que se lee pegado a él cuenta aunque su bloque no lo diga.
        let pegado = de(
            "Tu visita",
            "Continuar. Al continuar aceptas las condiciones",
        );
        assert!(compromete_al_pulsar("Continuar", "", &pegado, ""));
    }

    #[test]
    fn de_buscar_es_solo_lo_que_ha_pedido_buscar() {
        let encargo =
            "Busca mapas antiguos de Lisboa y manda el aviso con el texto gotera en el techo";
        assert!(es_de_buscar("mapas antiguos de Lisboa", encargo));
        assert!(es_de_buscar("Lisboa", encargo));
        // Eso lo ha dicho para mandarlo, y lo otro no lo ha dicho.
        assert!(!es_de_buscar("gotera en el techo", encargo));
        assert!(!es_de_buscar("mapas de Oporto", encargo));
        assert!(!es_de_buscar(
            "600 123 456",
            "busca a quien tenga el 600 123 456"
        ));
        assert!(es_de_buscar("old maps", "find old maps of Lisbon"));
    }
}
