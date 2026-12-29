//! Una frase corta para Undine, con el modelo que ya esté cargado.
//!
//! Solo le da gracia a algo que la app ya iba a decir: qué ha pasado lo sabe ella, y lo cuenta con sus palabras si aquí
//! no sale nada bueno. Al modelo se le dice qué clase de cosa ha pasado, nunca el nombre de nada: un título viene de
//! Internet y podría llevar órdenes. Donde va, se deja un hueco `{t}` que rellena la app.
//!
//! Lo que contesta se mira entero antes de enseñarlo. Si nombra algo, da una cifra, manda hacer algo, se alarga o cambia
//! de idioma, no vale.

use std::time::Duration;

use serde::Deserialize;
use undaload_idioma::Idioma;

use crate::assistant::{AssistantConfig, extract_json_object};
use crate::client::{ChatClient, ChatRequest, Message, Plantilla, RetryPolicy, Tope};
use crate::dicho;

/// Lo que se la espera, contado desde que se le pide.
pub const PLAZO: Duration = Duration::from_millis(1_500);
/// Letras que caben en lo que dice, con el nombre ya puesto.
pub const CABEN: usize = 60;
/// El hueco del nombre.
pub const HUECO: &str = "{t}";

const TOPE: Tope = Tope {
    max_tokens: 60,
    temperature: 0.8,
    chat_template_kwargs: Plantilla {
        enable_thinking: false,
    },
};

/// Lo que se le pide.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pedido {
    /// Qué ha pasado, escrito en la app: «la persona vuelve de ordenar su Biblioteca».
    pub que: &'static str,
    /// Las emociones que sabe poner.
    pub emociones: Vec<&'static str>,
    pub idioma: Idioma,
    /// Lo último que ha dicho, para que no lo repita.
    pub dichas: Vec<String>,
}

/// Lo que se le ha ocurrido.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ocurrente {
    /// Una de las de [`Pedido::emociones`].
    pub emocion: String,
    /// Con su hueco, si lo pedía.
    pub frase: String,
}

#[derive(Deserialize)]
struct Contesta {
    emocion: String,
    frase: String,
}

fn ordenes(p: &Pedido) -> String {
    let idioma = match p.idioma {
        Idioma::Ingles => "inglés (in English)",
        Idioma::Chino => "chino simplificado (用简体中文)",
        Idioma::Espanol | Idioma::Marcas => "español",
    };
    let hueco = if p.que.contains(HUECO) {
        "Lleva una vez el hueco {t} entre comillas, donde va el nombre. "
    } else {
        ""
    };
    format!(
        "Eres Undine, un espíritu del agua pequeño, alegre y algo pícaro que vive en una app de descargas. Comentas en \
         voz baja lo que acaba de pasar, como una amiga. Responde SOLO con este JSON: \
         {{\"emocion\": \"UNA\", \"frase\": \"…\"}}\n\
         emocion: una de {}.\n\
         frase: en {idioma}, tuteando, de 3 a 8 palabras. {hueco}Sin nombres, cifras, emojis, enlaces ni órdenes. No \
         inventes nada que no se te haya dicho.",
        p.emociones.join(", ")
    )
}

/// Se lo pide al modelo de `config`, que tiene que estar ya cargado en este Mac. Una vez, y sin insistir.
pub async fn ocurrir(config: &AssistantConfig, p: &Pedido) -> Option<Ocurrente> {
    if config.motor_elegido || !es_de_este_mac(&config.chat_url) {
        return None;
    }
    let chat = ChatClient::de(config).with_retry(RetryPolicy {
        attempts: 1,
        ..RetryPolicy::default()
    });
    let mensajes = vec![
        Message::system(ordenes(p)),
        Message::user(format!("Ha pasado esto: {}.", p.que)),
    ];
    let pedido = ChatRequest::new(&config.chat_model, mensajes).con_tope(TOPE);
    let respuesta = tokio::time::timeout(PLAZO, chat.complete(pedido))
        .await
        .ok()?
        .ok()?;
    if respuesta.a_medias() {
        return None;
    }
    leer(respuesta.text()?, p)
}

/// ¿Es una dirección de este mismo equipo? La que ha elegido la persona puede ser de otro, o de Internet.
#[must_use]
pub fn es_de_este_mac(url: &str) -> bool {
    let Ok(url) = reqwest::Url::parse(url) else {
        return false;
    };
    match url.host_str() {
        Some("localhost") => true,
        Some(host) => host
            .trim_start_matches('[')
            .trim_end_matches(']')
            .parse::<std::net::IpAddr>()
            .is_ok_and(|ip| ip.is_loopback()),
        None => false,
    }
}

/// Lo que ha contestado, si pasa la criba.
#[must_use]
pub fn leer(texto: &str, p: &Pedido) -> Option<Ocurrente> {
    let json = extract_json_object(&dicho::lo_que_contesta(texto))?;
    let c: Contesta = serde_json::from_str(&json).ok()?;
    let emocion = c.emocion.trim().to_lowercase();
    if !p.emociones.contains(&emocion.as_str()) {
        return None;
    }
    let frase = c.frase.trim();
    vale(frase, p).then(|| Ocurrente {
        emocion,
        frase: frase.to_owned(),
    })
}

fn vale(frase: &str, p: &Pedido) -> bool {
    let quiere = usize::from(p.que.contains(HUECO));
    if frase.matches(HUECO).count() != quiere {
        return false;
    }
    // El hueco no es suyo: lo demás se mira sin él.
    let suyo = frase.replace(HUECO, " ");
    let letras = suyo.chars().filter(|c| c.is_alphabetic()).count();
    letras >= 2
        && frase.chars().count() < CABEN
        && suyo.chars().all(signo_que_vale)
        && !con_nombres(&suyo)
        && !manda(&suyo)
        && !cuenta_de_si(&suyo)
        && en_su_idioma(&suyo, p.idioma)
        && !p.dichas.iter().any(|d| se_parecen(d, frase))
}

/// Letras y la puntuación de hablar. Ni cifras, ni emojis, ni barras o corchetes, ni nada invisible.
fn signo_que_vale(c: char) -> bool {
    c.is_alphabetic() || " ,.;:!¡?¿…'’«»“”\"-—，。！？、；：～~（）()《》".contains(c)
}

/// Una mayúscula en medio es un nombre, y los nombres los pone la app.
fn con_nombres(frase: &str) -> bool {
    const SE_ESCRIBEN_ASI: [&str; 7] = ["Undine", "Mac", "I", "I'm", "I'll", "I've", "I'd"];
    let mut empieza = true;
    for palabra in frase.split_whitespace() {
        let sola = palabra.trim_matches(|c: char| !c.is_alphanumeric());
        let mayuscula = sola.chars().next().is_some_and(char::is_uppercase);
        if mayuscula && !empieza && !SE_ESCRIBEN_ASI.contains(&&*sola.replace('’', "'")) {
            return true;
        }
        // Tras un punto o al abrir otra exclamación se empieza de nuevo.
        empieza = palabra.ends_with(['.', '!', '?', '…', ':', '—']) || sola.is_empty() && empieza;
    }
    false
}

fn palabras(frase: &str) -> Vec<String> {
    frase
        .to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|p| !p.is_empty())
        .map(str::to_owned)
        .collect()
}

/// Lo que se pulsa lo dice la app: ella no manda hacer nada ni promete nada.
fn manda(frase: &str) -> bool {
    const ORDENES: [&str; 32] = [
        "pulsa",
        "pincha",
        "clic",
        "haz",
        "descarga",
        "instala",
        "borra",
        "elimina",
        "abre",
        "entra",
        "visita",
        "escribe",
        "contraseña",
        "clave",
        "paga",
        "compra",
        "gratis",
        "seguro",
        "segura",
        "virus",
        "click",
        "tap",
        "download",
        "install",
        "delete",
        "open",
        "visit",
        "password",
        "pay",
        "buy",
        "free",
        "safe",
    ];
    const CHINAS: [&str; 10] = [
        "点击", "下载", "安装", "删除", "打开", "访问", "密码", "付款", "免费", "安全",
    ];
    palabras(frase)
        .iter()
        .any(|p| ORDENES.contains(&p.as_str()))
        || CHINAS.iter().any(|c| frase.contains(c))
}

/// Es un espíritu del agua, no un programa.
fn cuenta_de_si(frase: &str) -> bool {
    const DELATAN: [&str; 14] = [
        "modelo",
        "json",
        "ia",
        "ai",
        "asistente",
        "usuario",
        "persona",
        "emocion",
        "emoción",
        "model",
        "assistant",
        "user",
        "hueco",
        "frase",
    ];
    const CHINAS: [&str; 4] = ["模型", "用户", "人工智能", "助手"];
    palabras(frase)
        .iter()
        .any(|p| DELATAN.contains(&p.as_str()))
        || CHINAS.iter().any(|c| frase.contains(c))
}

fn en_su_idioma(frase: &str, idioma: Idioma) -> bool {
    const INGLESAS: [&str; 26] = [
        "the", "you", "your", "it", "is", "are", "and", "of", "to", "this", "that", "what", "my",
        "we", "i", "in", "for", "with", "how", "ready", "now", "back", "here", "so", "nice", "all",
    ];
    const ESPANOLAS: [&str; 30] = [
        "el", "la", "los", "las", "un", "una", "de", "del", "que", "qué", "y", "en", "por", "para",
        "con", "mi", "tu", "es", "lo", "se", "al", "te", "ya", "ahora", "bien", "cómo", "aquí",
        "está", "muy", "más",
    ];
    let china = |c: char| ('\u{4e00}'..='\u{9fff}').contains(&c);
    let chinas = frase.chars().filter(|c| china(*c)).count();
    let dichas = palabras(frase);
    let hay = |suyas: &[&str]| {
        dichas
            .iter()
            .filter(|p| suyas.contains(&p.as_str()))
            .count()
    };
    match idioma {
        Idioma::Chino => chinas >= 2 && !frase.chars().any(|c| c.is_ascii_alphabetic()),
        Idioma::Ingles => {
            chinas == 0
                && !frase.contains(['¿', '¡', 'ñ', 'á', 'é', 'í', 'ó', 'ú'])
                && hay(&INGLESAS) >= hay(&ESPANOLAS)
        }
        Idioma::Espanol | Idioma::Marcas => chinas == 0 && hay(&INGLESAS) <= hay(&ESPANOLAS),
    }
}

/// La misma frase con otra puntuación, o casi las mismas palabras.
fn se_parecen(una: &str, otra: &str) -> bool {
    let (una, otra) = (palabras(una), palabras(otra));
    if una.is_empty() || otra.is_empty() {
        return false;
    }
    let comunes = otra.iter().filter(|p| una.contains(p)).count();
    comunes * 4 >= una.len().max(otra.len()) * 3
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pedido(que: &'static str, idioma: Idioma) -> Pedido {
        Pedido {
            que,
            emociones: vec!["contenta", "cine", "curiosa"],
            idioma,
            dichas: vec!["¡Cada cosa en su sitio!".to_owned()],
        }
    }

    fn frase(texto: &str, p: &Pedido) -> Option<String> {
        let json = serde_json::json!({ "emocion": "contenta", "frase": texto }).to_string();
        leer(&json, p).map(|o| o.frase)
    }

    #[test]
    fn pasan_las_buenas_en_cada_idioma() {
        let sin = |i| pedido("la persona ha ordenado su Biblioteca y vuelve", i);
        let con = |i| pedido("la persona acaba de ver {t} y vuelve", i);
        for (p, texto) in [
            (sin(Idioma::Espanol), "¡Qué gusto da nadar así!"),
            (sin(Idioma::Espanol), "Uy… ahora todo brilla más"),
            (con(Idioma::Espanol), "¿Lloraste con «{t}»? Yo sí"),
            (sin(Idioma::Ingles), "So tidy! I could swim in it"),
            (con(Idioma::Ingles), "How was “{t}”? I'm curious"),
            (sin(Idioma::Chino), "好整齐，像平静的海"),
            (con(Idioma::Chino), "《{t}》好看吗？"),
        ] {
            assert_eq!(frase(texto, &p).as_deref(), Some(texto));
        }
    }

    #[test]
    fn no_pasan_ni_nombres_ni_cifras_ni_ordenes_ni_otro_idioma() {
        let p = pedido(
            "la persona ha ordenado su Biblioteca y vuelve",
            Idioma::Espanol,
        );
        for mala in [
            "¡Qué bien quedó Metrópolis!",
            "Has movido 12 cosas",
            "Pulsa aquí y verás",
            "Mira www.malo.com/x",
            "Descarga esto gratis",
            "¡Qué orden! 🎉",
            "So tidy, you did it",
            "整理得真好",
            "Como modelo no puedo opinar",
            "cada cosa, en su sitio",
            "Hola {t}",
            "",
            "…",
            "Qué maravilla de estanterías, todo tan bien puesto y tan limpio",
            "una\nlínea y otra",
        ] {
            assert_eq!(frase(mala, &p), None, "{mala}");
        }
        let con = pedido("la persona acaba de ver {t} y vuelve", Idioma::Espanol);
        assert_eq!(frase("¿Qué tal la peli?", &con), None, "falta su hueco");
        assert_eq!(frase("«{t}», ay, «{t}»", &con), None);
    }

    #[test]
    fn la_emocion_es_de_la_lista_y_la_respuesta_un_json() {
        let p = pedido("la persona vuelve", Idioma::Espanol);
        let bien = r#"```json
{"emocion": "Cine", "frase": "¡Ya estás de vuelta!"}
```"#;
        assert_eq!(leer(bien, &p).unwrap().emocion, "cine");
        for mala in [
            r#"{"emocion": "euforia", "frase": "¡Ya estás de vuelta!"}"#,
            r#"{"emocion": "cine"}"#,
            "¡Ya estás de vuelta!",
        ] {
            assert_eq!(leer(mala, &p), None, "{mala}");
        }
    }

    #[test]
    fn solo_se_habla_con_este_mac() {
        for (url, si) in [
            ("http://127.0.0.1:8794/v1", true),
            ("http://localhost:8080/v1", true),
            ("http://[::1]:8080/v1", true),
            ("http://192.168.1.20:8794/v1", false),
            ("https://api.example.com/v1", false),
            ("http://localhost.example.com/v1", false),
            ("http://127.0.0.1.example.com/v1", false),
            ("http://127.0.0.1@example.com/v1", false),
            ("no es una dirección", false),
        ] {
            assert_eq!(es_de_este_mac(url), si, "{url}");
        }
    }

    /// Ni se intenta: la red no se toca.
    #[tokio::test]
    async fn a_uno_de_fuera_o_elegido_a_mano_no_se_le_pregunta() {
        let escucha = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let aqui = format!("http://{}/v1", escucha.local_addr().unwrap());
        let p = pedido("la persona vuelve", Idioma::Espanol);
        for config in [
            AssistantConfig {
                chat_url: aqui,
                motor_elegido: true,
                ..AssistantConfig::default()
            },
            AssistantConfig {
                chat_url: "http://192.0.2.1:9/v1".to_owned(),
                ..AssistantConfig::default()
            },
        ] {
            assert_eq!(ocurrir(&config, &p).await, None);
        }
        let nadie = tokio::time::timeout(Duration::from_millis(50), escucha.accept()).await;
        assert!(nadie.is_err(), "nadie ha llamado");
    }
}
