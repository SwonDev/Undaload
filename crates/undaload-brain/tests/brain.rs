//! Pruebas de integración del asistente: un servidor HTTP guiado por respuestas grabadas (chat y
//! gestor de modelos) y la superficie pública del crate, sin red real.
//!
//! Grabadas el 20-dic-2026 contra los servidores vivos:
//! - `chat_ok_reasoning.json` — respuesta real de `/v1/chat/completions`: `content: null` con
//!   `reasoning_content` al agotarse el presupuesto razonando.
//! - `chat_ok_content.json` — la misma forma con texto.
//! - `chat_error_503.json` — error 503 del gestor.
//! - `chat_plan.json` — el modelo contestando un plan de búsqueda en JSON.
//! - `manager_health.json` / `manager_health_idle.json` — `GET /health` con y sin modelo.
//! - `manager_models.json` — `GET /v1/models`.

use undaload_encierro as _;

use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

use undaload_brain::acciones::Situacion;
use undaload_brain::assistant::{
    Assistant, AssistantConfig, CHAT_SYSTEM_PROMPT, Category, Decision,
};
use undaload_brain::client::{ChatClient, ChatError, ChatRequest, Message, RetryPolicy};
use undaload_brain::manager::ManagerClient;

const CHAT_OK_REASONING: &[u8] = include_bytes!("fixtures/chat_ok_reasoning.json");
const CHAT_OK_CONTENT: &[u8] = include_bytes!("fixtures/chat_ok_content.json");
const OCUPADO: &[u8] = br#"{"error":{"message":"request queue is full"}}"#;
const CHAT_ERROR: &[u8] = include_bytes!("fixtures/chat_error_503.json");
const CHAT_PLAN: &[u8] = include_bytes!("fixtures/chat_plan.json");
const MANAGER_HEALTH: &[u8] = include_bytes!("fixtures/manager_health.json");
const MANAGER_HEALTH_IDLE: &[u8] = include_bytes!("fixtures/manager_health_idle.json");
const MANAGER_MODELS: &[u8] = include_bytes!("fixtures/manager_models.json");

const MODEL: &str = "local/qwen4-35b-a3b-uncensored";
const BARE_MODEL: &str = "qwen4-35b-a3b-uncensored";

// ---------------------------------------------------------------------------
// Servidor HTTP guiado por fixtures
// ---------------------------------------------------------------------------

/// Una respuesta servida por el scripted server.
#[derive(Clone)]
struct Reply {
    status: u16,
    body: Vec<u8>,
}

fn reply(status: u16, body: &[u8]) -> Reply {
    Reply {
        status,
        body: body.to_vec(),
    }
}

/// Petición capturada (método, ruta y cuerpo).
#[derive(Clone)]
struct Captured {
    method: String,
    path: String,
    body: Vec<u8>,
}

/// Guion del servidor: cada petición recibe `replies[min(n, len-1)]` (la última se
/// repite al agotar la lista) y todas las peticiones quedan capturadas.
struct Script {
    replies: Vec<Reply>,
    requests: Arc<Mutex<Vec<Captured>>>,
}

impl Script {
    fn new(replies: Vec<Reply>) -> Self {
        Self {
            replies,
            requests: Arc::new(Mutex::new(vec![])),
        }
    }

    fn requests(&self) -> Vec<Captured> {
        self.requests.lock().expect("mutex sin veneno").clone()
    }
}

/// Servidor espiando: URL base y peticiones capturadas.
struct Scripted {
    base: String,
    script: Arc<Script>,
}

impl Scripted {
    fn base(&self) -> String {
        self.base.clone()
    }

    fn requests(&self) -> Vec<Captured> {
        self.script.requests()
    }
}

async fn spawn(script: Script) -> Scripted {
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind de puerto libre");
    let port = listener.local_addr().expect("dirección local").port();
    let script = Arc::new(script);
    let handle = script.clone();
    tokio::spawn(async move {
        loop {
            let (stream, _) = listener.accept().await.expect("aceptar conexión");
            let script = script.clone();
            tokio::spawn(async move { serve(stream, script).await });
        }
    });
    Scripted {
        base: format!("http://127.0.0.1:{port}"),
        script: handle,
    }
}

async fn serve(stream: tokio::net::TcpStream, script: Arc<Script>) {
    let (mut reader, mut writer) = stream.into_split();
    loop {
        // Cabecera HTTP byte a byte hasta `\r\n\r\n` (las peticiones son cortas).
        let mut head = Vec::new();
        let mut eof = false;
        loop {
            let mut byte = [0u8; 1];
            match reader.read(&mut byte).await {
                Ok(0) => {
                    eof = true;
                    break;
                }
                Ok(_) => {}
                Err(_) => {
                    eof = true;
                    break;
                }
            }
            head.push(byte[0]);
            if head.ends_with(b"\r\n\r\n") {
                break;
            }
        }
        if eof {
            return;
        }
        let head_text = String::from_utf8_lossy(&head);
        let mut lines = head_text.lines();
        let request_line = lines.next().unwrap_or_default();
        let mut parts = request_line.split_whitespace();
        let method = parts.next().unwrap_or_default().to_owned();
        let path = parts.next().unwrap_or_default().to_owned();
        let mut content_length = 0usize;
        for line in lines {
            if let Some((name, value)) = line.split_once(':')
                && name.eq_ignore_ascii_case("content-length")
            {
                content_length = value.trim().parse().unwrap_or(0);
            }
        }
        let mut body = vec![0u8; content_length];
        if content_length > 0 && reader.read_exact(&mut body).await.is_err() {
            return;
        }
        let reply = {
            let mut requests = script.requests.lock().expect("mutex sin veneno");
            let index = requests.len();
            requests.push(Captured {
                method,
                path,
                body: body.clone(),
            });
            script.replies[index.min(script.replies.len() - 1)].clone()
        };
        let status_text = match reply.status {
            200 => "OK",
            400 => "Bad Request",
            409 => "Conflict",
            503 => "Service Unavailable",
            _ => "OK",
        };
        let mut response = format!("HTTP/1.1 {} {status_text}\r\n", reply.status).into_bytes();
        response.extend_from_slice(b"Content-Type: application/json\r\n");
        response
            .extend_from_slice(format!("Content-Length: {}\r\n\r\n", reply.body.len()).as_bytes());
        response.extend_from_slice(&reply.body);
        if writer.write_all(&response).await.is_err() || writer.flush().await.is_err() {
            return;
        }
    }
}

/// Una pregunta suelta.
async fn preguntar(
    client: &ChatClient,
    texto: &str,
) -> Result<undaload_brain::client::ChatCompletion, ChatError> {
    let request = ChatRequest::new(MODEL, vec![Message::user(texto)]);
    client.complete(request).await
}

/// Política de retry sin esperas reales (los tests no duermen).
fn retry_sin_espera() -> RetryPolicy {
    RetryPolicy {
        attempts: 3,
        base: Duration::ZERO,
        max: Duration::ZERO,
    }
}

fn json_of(request: &Captured) -> serde_json::Value {
    serde_json::from_slice(&request.body).expect("cuerpo JSON de la petición")
}

// ---------------------------------------------------------------------------
// Chat (client.rs contra el gestor 8794)
// ---------------------------------------------------------------------------

#[tokio::test]
async fn chat_complete_parsea_el_content_null_de_reasoning() {
    let server = spawn(Script::new(vec![reply(200, CHAT_OK_REASONING)])).await;
    let client = ChatClient::new().with_base(&format!("{}/v1", server.base()));
    let completion = preguntar(&client, "¿Qué es The Witch?")
        .await
        .expect("200 OK");

    assert!(
        completion.text().is_none(),
        "content null → sin texto utilizable"
    );

    let requests = server.requests();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].method, "POST");
    assert_eq!(requests[0].path, "/v1/chat/completions");
    let body = json_of(&requests[0]);
    assert_eq!(body["model"], MODEL);
    assert_eq!(body["messages"][0]["role"], "user");
    assert_eq!(body["messages"][0]["content"], "¿Qué es The Witch?");
}

#[tokio::test]
async fn chat_complete_extrae_el_texto() {
    let server = spawn(Script::new(vec![reply(200, CHAT_OK_CONTENT)])).await;
    let client = ChatClient::new().with_base(&format!("{}/v1", server.base()));
    let completion = preguntar(&client, "¿Qué es The Witch?")
        .await
        .expect("200 OK");
    assert_eq!(
        completion.text(),
        Some(
            "The witch (2016) es una película de brujas; en español suele venderse como «La Bruja» (The Witch)."
        )
    );
}

#[tokio::test]
async fn chat_reintenta_un_503_con_backoff_cero() {
    let server = spawn(Script::new(vec![
        reply(503, OCUPADO),
        reply(200, CHAT_OK_CONTENT),
    ]))
    .await;
    let client = ChatClient::new()
        .with_base(&format!("{}/v1", server.base()))
        .with_retry(retry_sin_espera());
    let completion = preguntar(&client, "hola").await.expect("éxito tras el 503");
    assert!(completion.text().is_some());
    assert_eq!(server.requests().len(), 2, "un 503 y un reintento");
}

#[tokio::test]
async fn chat_agota_intentos_y_devuelve_el_error() {
    let server = spawn(Script::new(vec![reply(503, OCUPADO)])).await;
    let client = ChatClient::new()
        .with_base(&format!("{}/v1", server.base()))
        .with_retry(retry_sin_espera());
    let error = preguntar(&client, "hola")
        .await
        .expect_err("los 3 intentos agotan");
    match error {
        ChatError::Status {
            status, message, ..
        } => {
            assert_eq!(status, 503);
            assert!(message.contains("queue is full"), "{message}");
        }
        other => panic!("esperábamos Status, hay {other:?}"),
    }
    assert_eq!(server.requests().len(), 3, "attempts=3 sin retry extra");
}

/// El 403 de un servidor que ha elegido la persona se le achaca a él, y no al programa que coge la app sola.
#[tokio::test]
async fn un_no_se_le_achaca_a_quien_lo_ha_dicho() {
    for (motor_elegido, dice) in [
        (true, "El servidor que elegiste en este Mac"),
        (false, "El programa que tiene el modelo en este Mac"),
    ] {
        let server = spawn(Script::new(vec![reply(403, b"{}")])).await;
        let client = ChatClient::de(&AssistantConfig {
            chat_url: format!("{}/v1", server.base()),
            motor_elegido,
            ..AssistantConfig::default()
        });
        let error = preguntar(&client, "hola").await.expect_err("no deja");
        assert!(error.message().starts_with(dice), "{}", error.message());
        assert_eq!(server.requests().len(), 1, "insistir no lo arregla");
    }
}

/// Insistir no hace sitio, y cada petición a un gestor puede echar el modelo que esté usando otro programa.
#[tokio::test]
async fn que_no_quepa_se_sabe_a_la_primera_y_no_se_insiste() {
    let server = spawn(Script::new(vec![reply(503, CHAT_ERROR)])).await;
    let client = ChatClient::new()
        .with_base(&format!("{}/v1", server.base()))
        .with_retry(retry_sin_espera());
    let error = preguntar(&client, "hola").await.expect_err("no cabe");
    let ChatError::SinMemoria(falta) = &error else {
        panic!("esperábamos SinMemoria, hay {error:?}");
    };
    assert_eq!(falta.necesita, Some(14.0));
    assert!(
        error.message().contains("unos 14 GB"),
        "{}",
        error.message()
    );
    assert_eq!(server.requests().len(), 1);
}

// ---------------------------------------------------------------------------
// Gestor de modelos (manager.rs contra 8794)
// ---------------------------------------------------------------------------

#[tokio::test]
async fn manager_estado_desde_health() {
    let server = spawn(Script::new(vec![reply(200, MANAGER_HEALTH)])).await;
    let client = ManagerClient::new().with_base(&server.base());
    let state = client.state().await.expect("200 OK");
    assert_eq!(state.loaded_model(), Some(BARE_MODEL));
    assert_eq!(server.requests()[0].path, "/health");
}

#[tokio::test]
async fn manager_idle_modelo_null() {
    let server = spawn(Script::new(vec![reply(200, MANAGER_HEALTH_IDLE)])).await;
    let client = ManagerClient::new().with_base(&server.base());
    let state = client.state().await.expect("200 OK");
    assert_eq!(state.loaded_model(), None, "modelo null → nada cargado");
}

#[tokio::test]
async fn manager_models_lista_el_catalogo() {
    let server = spawn(Script::new(vec![reply(200, MANAGER_MODELS)])).await;
    let client = ManagerClient::new().with_base(&server.base());
    let models = client.models().await.expect("200 OK");
    assert_eq!(models.len(), 5);
    assert_eq!(models[3].id, BARE_MODEL);
    assert_eq!(server.requests()[0].path, "/v1/models");
}

// ---------------------------------------------------------------------------
// Asistente (assistant.rs)
// ---------------------------------------------------------------------------

async fn decidir(respuesta: &[u8], peticion: &str) -> (Decision, serde_json::Value) {
    let server = spawn(Script::new(vec![reply(200, respuesta)])).await;
    let assistant = Assistant::new(AssistantConfig {
        chat_url: format!("{}/v1", server.base()),
        ..Default::default()
    });
    let decision = assistant
        .decide(
            vec![Message::user(peticion)],
            peticion,
            &Situacion::default(),
        )
        .await
        .expect("decisión");
    (decision, json_of(&server.requests()[0]))
}

/// Tras una búsqueda no se aconseja a quien solo se queja: no ha dicho qué quiere.
#[tokio::test]
async fn sin_decir_de_que_se_pregunta() {
    let pide = r#"{"action":"suggest","category":"anime","about":"One Punch Man","language":null,"words":"anime"}"#;
    let cuerpo = serde_json::json!({"choices":[{"message":{"role":"assistant","content":pide},"finish_reason":"stop"}]});
    let (decision, _) = decidir(cuerpo.to_string().as_bytes(), "ninguna me vale").await;
    assert_eq!(decision, Decision::SinEntender);
}

/// De un juego no se repite para qué máquina es; una película sí puede ir de alguien «libre y con patria».
#[tokio::test]
async fn la_frase_se_limpia_solo_en_lo_que_se_abre() {
    use undaload_brain::consejo::Pedido;

    let ideas =
        r#"{"ideas":[{"title":"Algo","fits":true,"why":"Karts con objetos, gratis y para Mac"}]}"#;
    let cuerpo = serde_json::json!({"choices":[{"message":{"role":"assistant","content":ideas},"finish_reason":"stop"}]});
    let server = spawn(Script::new(vec![reply(200, cuerpo.to_string().as_bytes())])).await;
    let assistant = Assistant::new(AssistantConfig {
        chat_url: format!("{}/v1", server.base()),
        ..Default::default()
    });
    for (clase, queda) in [
        (Category::Games, "Karts con objetos"),
        (Category::Movies, "Karts con objetos, gratis y para Mac"),
    ] {
        let pedido = Pedido {
            clase,
            sobre: "algo".to_owned(),
            idioma: None,
            en_ingles: Vec::new(),
        };
        let hay = ["- Algo: racing game".to_owned()];
        let salen = assistant
            .proponer(&pedido, &[], &[], &hay, &[], true)
            .await
            .expect("ideas");
        assert_eq!(salen.ideas[0].porque, queda);
    }
    let pide = json_of(&server.requests()[0]).to_string();
    assert!(pide.contains("Solo se pueden bajar estos"), "{pide}");
}

/// «Terror» puede ser un título. Después de aconsejar, no: dice de qué las quiere.
#[tokio::test]
async fn una_palabra_suelta_se_busca_salvo_despues_de_aconsejar() {
    let pide = r#"{"action":"suggest","category":"movies","about":"películas","language":null,"words":"movies"}"#;
    let antes = r#"{"action":"suggest","category":"movies","about":"películas","language":null,"shown":["Alien"]}"#;
    let cuerpo = serde_json::json!({"choices":[{"message":{"role":"assistant","content":pide},"finish_reason":"stop"}]});
    let server = spawn(Script::new(vec![reply(200, cuerpo.to_string().as_bytes())])).await;
    let assistant = Assistant::new(AssistantConfig {
        chat_url: format!("{}/v1", server.base()),
        ..Default::default()
    });
    for pide in ["terror", "esas no me gustan"] {
        for (dicho, aconseja) in [(vec![], false), (vec![Message::assistant(antes)], true)] {
            let primero = vec![Message::user("una peli")];
            let historia = [primero, dicho, vec![Message::user(pide)]].concat();
            let decision = assistant
                .decide(historia, pide, &Situacion::default())
                .await;
            let decision = decision.expect("decisión");
            assert_eq!(
                matches!(decision, Decision::Consejo(_)),
                aconseja,
                "{pide}: {decision:?}"
            );
        }
    }
}

#[tokio::test]
async fn el_asistente_busca_con_el_plan_del_modelo() {
    let peticion = "busca la película The Witch en español 1080p";
    let (decision, body) = decidir(CHAT_PLAN, peticion).await;
    let Decision::Search(plan) = decision else {
        panic!("esperábamos una búsqueda, hay {decision:?}");
    };
    // El modelo añade el año por su cuenta; nadie lo ha dicho y dejaría fuera lo que no lo lleve.
    assert_eq!(plan.query, "the witch movie");
    assert_eq!(plan.category, Category::Movies);
    assert_eq!(plan.language.as_deref(), Some("es"));
    assert_eq!(plan.quality.expect("calidad").resolution, Some(1080));
    assert_eq!(body["model"], "qwen4-35b-a3b-uncensored");
    assert_eq!(body["messages"][0]["role"], "system");
    let sistema = body["messages"][0]["content"].as_str().expect("texto");
    assert!(sistema.starts_with(CHAT_SYSTEM_PROMPT));
    assert_eq!(body["messages"][1]["content"], peticion);
}

#[tokio::test]
async fn sin_respuesta_del_modelo_lo_que_tiene_nombre_se_busca_igual() {
    let (decision, _) = decidir(CHAT_OK_REASONING, "la película The Witch en español").await;
    let Decision::Search(plan) = decision else {
        panic!("esperábamos una búsqueda, hay {decision:?}");
    };
    assert_eq!(plan.category, Category::Movies);
    assert_eq!(plan.language.as_deref(), Some("es"));
}

/// Un servidor que acepta la petición y no contesta nunca. Avisa cuando se le suelta.
async fn atascado() -> (String, tokio::sync::oneshot::Receiver<()>) {
    use tokio::io::AsyncReadExt as _;
    let escucha = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("puerto");
    let base = format!("http://{}/v1", escucha.local_addr().expect("puerto"));
    let (avisa, soltado) = tokio::sync::oneshot::channel();
    tokio::spawn(async move {
        let (mut c, _) = escucha.accept().await.expect("conexión");
        let mut leido = [0_u8; 4096];
        while c.read(&mut leido).await.is_ok_and(|n| n > 0) {}
        let _ = avisa.send(());
    });
    (base, soltado)
}

#[tokio::test]
async fn lo_que_tarda_demasiado_se_deja_y_se_dice() {
    let (base, soltado) = atascado().await;
    let asistente = Assistant::new(AssistantConfig {
        chat_url: base,
        limite: std::time::Duration::from_millis(200),
        ..Default::default()
    });
    let peticion = "llámala Sintel en 4K, a sintel";
    let fallo = asistente
        .decide(
            vec![Message::user(peticion)],
            peticion,
            &Situacion::default(),
        )
        .await
        .expect_err("ni se busca esa frase ni se espera más");
    assert!(fallo.message().contains("Dímelo de otra forma"));
    // Se corta la conexión, que es como el motor sabe que puede dejar de generar.
    tokio::time::timeout(std::time::Duration::from_secs(5), soltado)
        .await
        .expect("se suelta")
        .expect("avisa");
}

#[tokio::test]
async fn una_respuesta_cortada_no_se_ensena_ni_se_ejecuta() {
    let cortada = r#"{"choices":[{"index":0,"message":{"role":"assistant","content":"{\"action\": \"pause\", \"item\": nu"},"finish_reason":"length"}]}"#;
    let server = spawn(Script::new(vec![reply(200, cortada.as_bytes())])).await;
    let asistente = Assistant::new(AssistantConfig {
        chat_url: format!("{}/v1", server.base()),
        ..Default::default()
    });
    let fallo = asistente
        .decide(
            vec![Message::user("páusalo")],
            "páusalo",
            &Situacion::default(),
        )
        .await
        .expect_err("a medias");
    assert!(fallo.message().contains("Dímelo de otra forma"));
}

#[tokio::test]
async fn la_peticion_lleva_tope_y_no_razona() {
    let (_, body) = decidir(CHAT_PLAN, "busca The Witch").await;
    assert!(body["max_tokens"].as_u64().is_some_and(|n| n <= 1_000));
    assert_eq!(body["chat_template_kwargs"]["enable_thinking"], false);
}
