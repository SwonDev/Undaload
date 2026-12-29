//! Los modelos que ya sirve otro programa en este Mac: cuáles valen para conversar, cómo se llaman para una persona y si
//! saben usar herramientas.
//!
//! Son de ese programa. Aquí solo se le pregunta: ni se le cambia nada ni se le manda soltar el que tenga.

use std::time::Duration;

use serde_json::{Value, json};

/// Cargar uno grande y contestar a la prueba.
const PRUEBA: Duration = Duration::from_secs(240);
/// Lo que se espera a que diga qué tiene. Es de este Mac: o contesta enseguida o no está.
const LISTA: Duration = Duration::from_millis(700);
/// Una lista mayor no la manda un servidor de modelos.
const MAX_LISTA: usize = 128 * 1024;
/// Letras de un nombre que caben en la portada.
const MAX_NOMBRE: usize = 60;

/// Un modelo de los que anuncia un servidor.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Anunciado {
    /// Como lo llama el servidor, que es como hay que pedírselo.
    pub id: String,
    /// Como se le dice a una persona.
    pub nombre: String,
    /// Ya está en la memoria.
    pub cargado: bool,
}

/// Lo que dice de sí un servidor.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Servidor {
    /// Los que valen para conversar.
    pub modelos: Vec<Anunciado>,
    /// Tiene uno cargado, valga o no: pedirle otro se lo quitaría a quien lo use.
    pub con_uno: bool,
    /// Está contestando a alguien.
    pub ocupado: bool,
}

/// Si un modelo sabe usar herramientas.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Sirve {
    /// Todavía no se le ha preguntado.
    #[default]
    SinMirar,
    /// Se le está preguntando.
    Mirando,
    /// Ha usado la que se le ha dado.
    Si,
    /// Ha contestado sin usarla, o su servidor no las admite.
    No,
    /// No ha contestado, o estaba con otra cosa.
    NoSeSabe,
}

/// Lo que ofrece el servidor de `base`, que acaba en `/v1`. Nada si ahí no hay ninguno.
pub async fn preguntar(cliente: &reqwest::Client, base: &str) -> Option<Servidor> {
    let lista = leer(cliente, &format!("{base}/models")).await?;
    let raiz = base.trim_end_matches('/').trim_end_matches("/v1");
    // Cada programa dice a su manera cuál tiene cargado.
    let salud = leer(cliente, &format!("{raiz}/health")).await;
    let ollama = leer(cliente, &format!("{raiz}/api/ps")).await;
    let studio = leer(cliente, &format!("{raiz}/api/v0/models")).await;
    entender(&lista, [salud.as_ref(), ollama.as_ref(), studio.as_ref()])
}

async fn leer(cliente: &reqwest::Client, url: &str) -> Option<Value> {
    let pide = cliente.get(url).timeout(LISTA).send();
    let mut respuesta = pide.await.ok().filter(|r| r.status().is_success())?;
    let mut datos = Vec::new();
    while let Some(trozo) = respuesta.chunk().await.ok()? {
        if datos.len().saturating_add(trozo.len()) > MAX_LISTA {
            return None;
        }
        datos.extend_from_slice(&trozo);
    }
    serde_json::from_slice(&datos).ok()
}

/// `de_mas`: lo que dicen de su estado un gestor en `/health`, Ollama en `/api/ps` y LM Studio en `/api/v0/models`.
fn entender(lista: &Value, de_mas: [Option<&Value>; 3]) -> Option<Servidor> {
    let nada = Value::Null;
    let [salud, ollama, studio] = de_mas.map(|v| v.unwrap_or(&nada));
    let textos = |v: &Value, donde: &str, clave: &str| -> Vec<String> {
        let suyos = v[donde].as_array().into_iter().flatten();
        suyos
            .filter_map(|m| m[clave].as_str().map(str::to_owned))
            .collect()
    };
    let mut cargados = textos(ollama, "models", "name");
    cargados.extend(salud["modelo"].as_str().map(str::to_owned));
    // Un gestor puede tener además otros en marcha, cada uno en su motor.
    let suyos = salud["dedicados_en_vuelo"].as_object();
    cargados.extend(suyos.into_iter().flat_map(|d| d.keys().cloned()));
    let mut otros = Vec::new();
    for m in studio["data"].as_array().into_iter().flatten() {
        let Some(id) = m["id"].as_str() else { continue };
        if m["state"] == "loaded" {
            cargados.push(id.to_owned());
        }
        if matches!(m["type"].as_str(), Some(t) if t != "llm" && t != "vlm") {
            otros.push(id);
        }
    }
    let anunciados = lista["data"].as_array()?;
    let mut con_uno = !cargados.is_empty();
    let mut modelos = Vec::new();
    for m in anunciados.iter().take(64) {
        let Some(id) = m["id"].as_str() else { continue };
        if id.is_empty() || id.len() > 256 || id.chars().any(char::is_control) {
            continue;
        }
        // llama-server sirve uno, y ya lo tiene puesto; con varios, dice cómo está cada uno.
        let cargado = cargados.iter().any(|c| c == id)
            || match m["status"]["value"].as_str() {
                Some(como) => como == "loaded",
                None => m["owned_by"] == "llamacpp",
            };
        con_uno |= cargado;
        if !conversa(id) || otros.contains(&id) {
            continue;
        }
        modelos.push(Anunciado {
            nombre: m["display_name"]
                .as_str()
                .filter(|n| se_puede_ensenar(n))
                .map_or_else(|| nombre_legible(id), |n| n.trim().to_owned()),
            id: id.to_owned(),
            cargado,
        });
    }
    Some(Servidor {
        modelos,
        con_uno,
        ocupado: salud["en_vuelo"].as_u64().unwrap_or(0) > 0,
    })
}

fn se_puede_ensenar(nombre: &str) -> bool {
    let n = nombre.trim();
    !n.is_empty() && n.chars().count() <= MAX_NOMBRE && !n.chars().any(char::is_control)
}

/// ¿Es de los que contestan a una persona? Los que buscan por significado, dibujan, hablan o transcriben, no.
fn conversa(id: &str) -> bool {
    const PALABRAS: [&str; 34] = [
        "embed",
        "embedding",
        "embeddings",
        "embeddinggemma",
        "bge",
        "gte",
        "e5",
        "minilm",
        "rerank",
        "reranker",
        "colbert",
        "clip",
        "siglip",
        "whisper",
        "parakeet",
        "asr",
        "tts",
        "stt",
        "kokoro",
        "bark",
        "speech",
        "voice",
        "audio",
        "musicgen",
        "music",
        "diffusion",
        "flux",
        "sdxl",
        "image",
        "imagen",
        "video",
        "wan",
        "ltx",
        "guard",
    ];
    let id = id.to_lowercase();
    !id.split(|c: char| !c.is_alphanumeric())
        .any(|p| PALABRAS.contains(&p) || p.starts_with("embed") || p.starts_with("whisper"))
}

/// «Muse Glimmer 1.5 30B» de `muse-glimmer-1.5-30b`: sin de quién es, sin el formato y con las mayúsculas de un nombre.
#[must_use]
pub fn nombre_legible(id: &str) -> String {
    let suyo = id.rsplit('/').next().unwrap_or(id);
    let suyo = suyo.strip_suffix(".gguf").unwrap_or(suyo);
    let suyo = suyo.strip_suffix(":latest").unwrap_or(suyo);
    let partes = suyo.split(['-', '_', ':', ' ']).filter(|p| !p.is_empty());
    let nombre: Vec<String> = partes
        .take_while(|p| !es_del_formato(p))
        .map(con_mayusculas)
        .collect();
    let nombre: String = nombre.join(" ").chars().take(MAX_NOMBRE).collect();
    if nombre.is_empty() {
        suyo.chars().take(MAX_NOMBRE).collect()
    } else {
        nombre
    }
}

/// Desde ahí ya no es el nombre: `Q4`, `IQ2`, `4bit`, `bf16`…
fn es_del_formato(parte: &str) -> bool {
    let p = parte.to_lowercase();
    let cifra = |r: &str| r.starts_with(|c: char| c.is_ascii_digit());
    ["gguf", "mlx", "awq", "gptq", "bf16", "fp16", "f16"].contains(&p.as_str())
        || p.strip_suffix("bit").is_some_and(cifra)
        || p.strip_prefix("iq").is_some_and(cifra)
        || p.strip_prefix('q').is_some_and(cifra)
}

fn con_mayusculas(parte: &str) -> String {
    if parte.chars().any(char::is_uppercase) {
        return parte.to_owned();
    }
    let sin_letra = parte.strip_prefix(['a', 'e']).unwrap_or(parte);
    let tamano = sin_letra
        .strip_suffix(['b', 'm'])
        .is_some_and(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit() || c == '.'));
    if tamano || ["gpt", "oss", "glm", "vl", "it", "moe"].contains(&parte) {
        return parte.to_uppercase();
    }
    let mut letras = parte.chars();
    letras.next().map_or_else(String::new, |primera| {
        primera.to_uppercase().chain(letras).collect()
    })
}

/// Le da una herramienta y le pregunta algo que solo se sabe con ella. Si no estaba cargado, su programa lo carga ahora,
/// como con cualquier pregunta.
pub async fn usa_herramientas(cliente: &reqwest::Client, base: &str, modelo: &str) -> Sirve {
    const HERRAMIENTA: &str = "mirar_descargas";
    let mut cuerpo = json!({
        "model": modelo,
        "messages": [{"role": "user", "content": "¿Qué se está bajando ahora?"}],
        "tools": [{"type": "function", "function": {
            "name": HERRAMIENTA,
            "description": "Dice qué se está bajando ahora y cuánto le falta",
            "parameters": {"type": "object", "properties": {}, "required": []},
        }}],
        // Con sitio por si razona aunque se le pida que no.
        "max_tokens": 1500,
        "temperature": 0.0,
        "chat_template_kwargs": {"enable_thinking": false},
    });
    sin_razonar(base, &mut cuerpo);
    let url = format!("{}/chat/completions", base.trim_end_matches('/'));
    let pide = cliente.post(url).timeout(PRUEBA).json(&cuerpo).send();
    let Ok(respuesta) = pide.await else {
        return Sirve::NoSeSabe;
    };
    let estado = respuesta.status();
    let Ok(dice) = respuesta.json::<Value>().await else {
        return Sirve::NoSeSabe;
    };
    if !estado.is_success() {
        // Ollama lo dice así: «… does not support tools».
        let motivo = dice["error"]["message"].as_str().unwrap_or_default();
        let las_niega = estado.as_u16() == 400 && motivo.to_lowercase().contains("tool");
        return if las_niega {
            Sirve::No
        } else {
            Sirve::NoSeSabe
        };
    }
    let llamadas = dice["choices"][0]["message"]["tool_calls"].as_array();
    if llamadas.is_some_and(|l| l.iter().any(|l| l["function"]["name"] == HERRAMIENTA)) {
        Sirve::Si
    } else {
        Sirve::No
    }
}

/// Pide que no razone a quien no lee `chat_template_kwargs`: Ollama lo entiende de otra manera.
pub(crate) fn sin_razonar(base: &str, cuerpo: &mut Value) {
    let ollama = reqwest::Url::parse(base).is_ok_and(|u| u.port() == Some(11434));
    if ollama && cuerpo["chat_template_kwargs"]["enable_thinking"] == false {
        cuerpo["reasoning_effort"] = json!("none");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

    #[test]
    fn el_nombre_se_lee_como_un_nombre() {
        for (id, nombre) in [
            ("muse-glimmer-1.5-30b", "Muse Glimmer 1.5 30B"),
            ("qwen4-35b-a3b", "Qwen4 35B A3B"),
            ("llama3.2:3b", "Llama3.2 3B"),
            ("mistral:latest", "Mistral"),
            ("openai/gpt-oss-20b", "GPT OSS 20B"),
            (
                "Qwen4-35B-A3B-Uncensored-AD-IQ2_XS.gguf",
                "Qwen4 35B A3B Uncensored AD",
            ),
            ("mlx-community/gemma-4-e4b-it-4bit", "Gemma 4 E4B IT"),
            ("q4", "q4"),
        ] {
            assert_eq!(nombre_legible(id), nombre, "{id}");
        }
    }

    #[test]
    fn lo_que_no_conversa_no_se_ofrece() {
        for id in [
            "text-embedding-nomic-embed-text-v1.5",
            "embeddinggemma-2",
            "bge-m3",
            "whisper-large-v3-turbo",
            "qwen-image-2",
            "kokoro-82m",
            "flux-2-klein",
        ] {
            assert!(!conversa(id), "{id}");
        }
        for id in [
            "muse-glimmer-1.5-30b",
            "qwen4-35b-a3b",
            "gpt-oss-20b",
            "mistral-5-nano-95b",
        ] {
            assert!(conversa(id), "{id}");
        }
    }

    #[test]
    fn cada_programa_dice_a_su_manera_cual_tiene_cargado() {
        let lista = json!({"data": [
            {"id": "mistral-5-nano-95b", "display_name": "Mistral 5 Nano 95B"},
            {"id": "muse-glimmer-1.5-30b", "display_name": "Muse Glimmer 1.5 30B"},
            {"id": "bge-m3"},
        ]});
        let cargados = |de_mas| -> Vec<String> {
            let s = entender(&lista, de_mas).expect("es una lista");
            assert_eq!(s.modelos.len(), 2);
            assert!(s.con_uno || s.modelos.iter().all(|m| !m.cargado));
            s.modelos
                .into_iter()
                .filter(|m| m.cargado)
                .map(|m| m.nombre)
                .collect()
        };
        let muse = ["Muse Glimmer 1.5 30B"];
        assert!(cargados([None, None, None]).is_empty());
        let gestor = json!({"status": "ok", "modelo": "muse-glimmer-1.5-30b", "en_vuelo": 1});
        assert_eq!(cargados([Some(&gestor), None, None]), muse);
        assert!(
            entender(&lista, [Some(&gestor), None, None])
                .unwrap()
                .ocupado
        );
        let aparte = json!({"modelo": null, "en_vuelo": 1, "dedicados_en_vuelo": {"muse-glimmer-1.5-30b": 1}});
        assert_eq!(cargados([Some(&aparte), None, None]), muse);
        let ollama = json!({"models": [{"name": "muse-glimmer-1.5-30b"}]});
        assert_eq!(cargados([None, Some(&ollama), None]), muse);
        let studio =
            json!({"data": [{"id": "muse-glimmer-1.5-30b", "type": "vlm", "state": "loaded"}]});
        assert_eq!(cargados([None, None, Some(&studio)]), muse);
        // Lo que tiene cargado no conversa, pero lo tiene: pedirle otro se lo quitaría.
        let ocupa = json!({"modelo": "bge-m3"});
        let s = entender(&lista, [Some(&ocupa), None, None]).unwrap();
        assert!(s.con_uno && s.modelos.iter().all(|m| !m.cargado));
        assert!(entender(&json!({"hola": 1}), [None, None, None]).is_none());
    }

    /// Un nombre que manda otro programa no puede llenar la portada ni partir una línea.
    #[test]
    fn un_nombre_raro_se_cambia_por_el_suyo() {
        for raro in ["", "a\nb", &"x".repeat(200)] {
            let lista = json!({"data": [{"id": "muse-glimmer-1.5-30b", "display_name": raro}]});
            let s = entender(&lista, [None, None, None]).unwrap();
            assert_eq!(s.modelos[0].nombre, "Muse Glimmer 1.5 30B");
        }
    }

    #[tokio::test]
    async fn sabe_usar_herramientas_quien_las_usa_y_no_quien_lo_dice() {
        let usa = r#"{"choices":[{"message":{"content":"Voy","tool_calls":[{"function":{"name":"mirar_descargas","arguments":"{}"}}]}}]}"#;
        let habla = r#"{"choices":[{"message":{"content":"Sé usar herramientas."}}]}"#;
        let no_admite = r#"{"error":{"message":"m does not support tools"}}"#;
        let sin_sitio = r#"{"error":{"message":"no cabe en la memoria"}}"#;
        for (estado, cuerpo, sale) in [
            ("200 OK", usa, Sirve::Si),
            ("200 OK", habla, Sirve::No),
            ("400 Bad Request", no_admite, Sirve::No),
            ("503 Service Unavailable", sin_sitio, Sirve::NoSeSabe),
            ("200 OK", "esto no es", Sirve::NoSeSabe),
        ] {
            let escucha = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let base = format!("http://{}/v1", escucha.local_addr().unwrap());
            let sirve = async {
                let (mut quien, _) = escucha.accept().await.unwrap();
                let mut leido = Vec::new();
                let mut trozo = [0u8; 4096];
                // Hasta el final de lo pedido, que acaba con la orden de no razonar.
                while !String::from_utf8_lossy(&leido).contains("\"enable_thinking\":false}}") {
                    let n = quien.read(&mut trozo).await.unwrap();
                    assert!(n > 0, "se ha cortado");
                    leido.extend_from_slice(&trozo[..n]);
                }
                let dice = format!(
                    "HTTP/1.1 {estado}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{cuerpo}",
                    cuerpo.len()
                );
                quien.write_all(dice.as_bytes()).await.unwrap();
            };
            let cliente = reqwest::Client::new();
            let (dice, ()) = tokio::join!(usa_herramientas(&cliente, &base, "m"), sirve);
            assert_eq!(dice, sale, "{cuerpo}");
        }
        // Donde no hay nadie, no se sabe.
        let cliente = reqwest::Client::new();
        let nadie = usa_herramientas(&cliente, "http://127.0.0.1:9/v1", "m").await;
        assert_eq!(nadie, Sirve::NoSeSabe);
    }

    #[test]
    fn a_ollama_se_le_pide_que_no_razone_a_su_manera() {
        let pedido = |base: &str| {
            let mut c = json!({"chat_template_kwargs": {"enable_thinking": false}});
            sin_razonar(base, &mut c);
            c["reasoning_effort"].as_str().map(str::to_owned)
        };
        assert_eq!(pedido("http://127.0.0.1:11434/v1").as_deref(), Some("none"));
        assert_eq!(pedido("http://127.0.0.1:8800/v1"), None);
    }
}
