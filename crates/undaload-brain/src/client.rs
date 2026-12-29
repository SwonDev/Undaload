//! OpenAI-compatible chat client for the local model servers: the app's own Splash or a
//! model manager already running on this Mac.
//!
//! Managers expose `/v1/chat/completions` and queue turns by KV-cache capacity: the request
//! carries the model id and the manager makes sure the backend serves it before relaying the
//! request. Long waits are normal (model load plus queue), so the request timeout is generous and
//! retryable failures retry with a capped exponential backoff.
//!
//! Reasoning models can spend their whole budget on `reasoning_content` and leave
//! `message.content` as `null`: [`ChatCompletion::text`] answers `None` instead of pretending the
//! model said nothing.
//!
//! [`status_message`] is shared with the manager client.

use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::assistant::AssistantConfig;
use crate::memoria::Falta;
use crate::quien::Quien;

/// Default manager base URL.
pub const DEFAULT_BASE_URL: &str = "http://127.0.0.1:8794/v1";
/// Generous request timeout: the manager may spend minutes loading the model.
pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(1800);

/// Lo más que se espera callado entre un trozo y el siguiente: leer entera la conversación más larga que se ofrece lleva unos diez
/// minutos en el Mac más lento.
const CALLADO: Duration = Duration::from_secs(900);
/// Tokens para quien razona sin que se le pida: lo que piense y, detrás, la respuesta.
const CON_LO_QUE_RAZONE: u32 = 6_000;
/// Un suceso mayor no lo manda el motor.
const MAX_SUCESO: usize = 4 << 20;

/// Message role on the wire (lowercase, OpenAI-compatible).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum MessageRole {
    /// System instruction.
    System,
    /// User message.
    User,
    /// Assistant reply.
    Assistant,
}

/// One chat message.
#[derive(Clone, Debug, Serialize)]
pub struct Message {
    /// Role of the message.
    pub role: MessageRole,
    /// Text content.
    pub content: String,
}

impl Message {
    /// System message.
    pub fn system(content: impl Into<String>) -> Self {
        Self {
            role: MessageRole::System,
            content: content.into(),
        }
    }

    /// User message.
    pub fn user(content: impl Into<String>) -> Self {
        Self {
            role: MessageRole::User,
            content: content.into(),
        }
    }

    /// Assistant message.
    pub fn assistant(content: impl Into<String>) -> Self {
        Self {
            role: MessageRole::Assistant,
            content: content.into(),
        }
    }
}

/// Chat completion request (OpenAI-compatible).
#[derive(Clone, Debug, Serialize)]
pub struct ChatRequest {
    /// Model id; the manager strips any provider prefix before the last `/`.
    pub model: String,
    /// Conversation so far.
    pub messages: Vec<Message>,
    /// How much it may think and write; the server's own defaults without it.
    #[serde(flatten, skip_serializing_if = "Option::is_none")]
    pub tope: Option<Tope>,
}

/// Hasta dónde puede llegar una respuesta. Sin esto el modelo razona sin fin: 13 000 tokens y 105 s
/// para cambiar un nombre.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Tope {
    /// Tokens de la respuesta, con lo que razone.
    pub max_tokens: u32,
    /// Azar al elegir cada palabra.
    pub temperature: f32,
    /// Lo que lee la plantilla del modelo; la entienden Splash y `llama-server`.
    pub chat_template_kwargs: Plantilla,
}

/// Opciones de la plantilla del modelo.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Plantilla {
    /// Razonar antes de contestar.
    pub enable_thinking: bool,
}

impl ChatRequest {
    /// Request with an explicit message list.
    pub fn new(model: &str, messages: Vec<Message>) -> Self {
        Self {
            model: model.to_owned(),
            messages,
            tope: None,
        }
    }

    /// The same request, bounded.
    pub fn con_tope(mut self, tope: Tope) -> Self {
        self.tope = Some(tope);
        self
    }
}

/// Parsed chat completion.
#[derive(Clone, Debug, Deserialize)]
pub struct ChatCompletion {
    /// Choices (the client only reads the first one).
    #[serde(default)]
    pub choices: Vec<ChatChoice>,
}

/// One choice of the completion.
#[derive(Clone, Debug, Deserialize)]
pub struct ChatChoice {
    /// Assistant message.
    pub message: ChatMessage,
    /// Why it stopped (`stop`, `length`…).
    #[serde(default)]
    pub finish_reason: Option<String>,
}

/// Assistant message of a choice.
#[derive(Clone, Debug, Deserialize)]
pub struct ChatMessage {
    /// `null` when the model spent its whole budget on reasoning.
    pub content: Option<String>,
}

impl ChatCompletion {
    /// Content of the first choice (`None` when reasoning-only).
    pub fn text(&self) -> Option<&str> {
        self.choices.first()?.message.content.as_deref()
    }

    /// It ran out of tokens: what it wrote is half an answer.
    pub fn a_medias(&self) -> bool {
        self.choices
            .first()
            .is_some_and(|c| c.finish_reason.as_deref() == Some("length"))
    }
}

/// Retry policy for chat requests.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RetryPolicy {
    /// Total attempts (1 = one-shot, no retry).
    pub attempts: u32,
    /// Base delay of the exponential backoff.
    pub base: Duration,
    /// Cap of the backoff.
    pub max: Duration,
}

impl Default for RetryPolicy {
    fn default() -> Self {
        Self {
            attempts: 3,
            base: Duration::from_secs(2),
            max: Duration::from_secs(30),
        }
    }
}

impl RetryPolicy {
    /// Delay before retrying after `attempt` (1-based): `base · 2^(attempt-1)` capped at
    /// `max`. The shift saturates at 10 so huge attempt counts stay sane.
    pub fn delay(&self, attempt: u32) -> Duration {
        let exponent = attempt.saturating_sub(1).min(10);
        let factor = 2u32.pow(exponent) as f64;
        Duration::from_secs_f64(self.base.as_secs_f64() * factor).min(self.max)
    }
}

/// Retryable statuses (torlink parity from `undaload-sources`: 408, 425, 429 and 5xx).
pub fn is_retryable_status(status: u16) -> bool {
    matches!(status, 408 | 425 | 429 | 500..=599)
}

/// Failure of a chat call.
#[derive(Debug)]
pub enum ChatError {
    /// Transport failure (connect, timeout, body read).
    Transport(String),
    /// Non-2xx response; `message` is the `error.message` of the body when present.
    Status {
        /// HTTP status code.
        status: u16,
        /// Message parsed from the error body.
        message: String,
        /// Whose answer it is.
        quien: Quien,
    },
    /// JSON body that did not parse.
    Decode(String),
    /// It took longer than a decision may take, or wrote without getting to the point.
    Tarde,
    /// The model does not fit in memory right now: it is a wait, not a failure.
    SinMemoria(Falta),
    /// Another app has kept the model busy for as long as we are willing to wait.
    Ocupado,
    /// Nobody could load the model; what the person is told, already in words.
    NoCarga(String),
}

impl ChatError {
    /// ¿Puede ir bien si se repite? Un corte, un servidor lleno o que se reinicia, sí; una clave mala o un modelo que no existe, no.
    #[must_use]
    pub fn puede_pasarse(&self) -> bool {
        match self {
            Self::Transport(_) | Self::Ocupado | Self::Tarde => true,
            Self::Status { status, .. } => is_retryable_status(*status),
            Self::Decode(_) | Self::SinMemoria(_) | Self::NoCarga(_) => false,
        }
    }

    /// ¿Dice que ahora no le cabe nadie más?
    #[must_use]
    pub fn esta_lleno(&self) -> bool {
        matches!(
            self,
            Self::Ocupado
                | Self::Status {
                    status: 429 | 503,
                    ..
                }
        )
    }

    /// Lo que contestó quien sirve el modelo al decir que no.
    fn de_respuesta(status: u16, message: String, quien: Quien) -> Self {
        // A otro equipo puede faltarle memoria, y esperar a que la haya en este Mac no arregla nada.
        let falta = Falta::leer(&message).filter(|_| !quien.esta_fuera());
        match falta {
            Some(falta) => {
                undaload_sistema::diario::anotar("asistente", &message);
                Self::SinMemoria(falta)
            }
            None => Self::Status {
                status,
                message,
                quien,
            },
        }
    }

    /// Lo que se le dice a la persona; el detalle, al diario.
    pub fn message(&self) -> String {
        let (dicho, detalle) = match self {
            Self::Transport(detalle) => (
                "No he podido hablar con el modelo. Vuelve a preguntármelo.",
                detalle,
            ),
            Self::Decode(detalle) => (
                "El modelo ha contestado algo que no se entiende. Vuelve a preguntármelo.",
                detalle,
            ),
            Self::Status {
                status,
                message,
                quien,
            } => {
                undaload_sistema::diario::anotar("asistente", status);
                undaload_sistema::diario::anotar("asistente", message);
                return quien.frase(*status);
            }
            // Lo que contestó quien no lo ha cargado ya está en el diario.
            Self::SinMemoria(falta) => return falta.frase(),
            Self::NoCarga(dicho) => {
                undaload_sistema::diario::anotar("asistente", dicho);
                return dicho.clone();
            }
            Self::Ocupado => {
                undaload_sistema::diario::anotar(
                    "asistente",
                    "el modelo ha estado ocupado con otra app todo lo que se podía esperar",
                );
                return "El modelo lleva mucho rato ocupado con otra app y no me ha tocado. Vuelve a \
                        preguntármelo cuando acabe."
                    .to_owned();
            }
            Self::Tarde => {
                undaload_sistema::diario::anotar(
                    "asistente",
                    "el modelo no ha contestado a tiempo, o nada que se entienda",
                );
                return "Me he liado con eso y lo he dejado. Dímelo de otra forma, o más corto."
                    .to_owned();
            }
        };
        undaload_sistema::diario::anotar("asistente", detalle);
        dicho.to_owned()
    }

    /// El motor dice que la conversación no le cabe.
    #[must_use]
    pub fn no_cabe(&self) -> bool {
        matches!(self, Self::Status { status: 400 | 413, message, .. }
            if ["context", "too long", "exceed"].iter().any(|p| message.to_lowercase().contains(p)))
    }

    /// Puede ir bien a la siguiente. Que falte memoria no se arregla insistiendo: hay que esperar a que la haya.
    pub(crate) fn merece_otra(&self) -> bool {
        match self {
            Self::Transport(_) | Self::Decode(_) => true,
            Self::Status { status, .. } => is_retryable_status(*status),
            Self::Tarde | Self::Ocupado | Self::NoCarga(_) | Self::SinMemoria(_) => false,
        }
    }
}

impl std::fmt::Display for ChatError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message())
    }
}

impl std::error::Error for ChatError {}

/// Error envelope of the manager (`{"error": {"message": …}}`).
#[derive(Deserialize)]
struct ErrorBody {
    /// Error detail.
    error: Option<ErrorDetail>,
}

/// Error detail of the manager.
#[derive(Deserialize)]
struct ErrorDetail {
    /// Message.
    message: Option<String>,
}

/// Extract the message of an error response (OpenAI error envelope when present).
pub(crate) async fn status_message(response: reqwest::Response) -> String {
    let text = response.text().await.unwrap_or_default();
    let trimmed = text.trim();
    if let Ok(body) = serde_json::from_str::<ErrorBody>(trimmed)
        && let Some(detail) = body.error
        && let Some(message) = detail.message
    {
        return message;
    }
    if trimmed.is_empty() {
        "respuesta sin cuerpo".to_owned()
    } else {
        trimmed.to_owned()
    }
}

/// Chat client over the local model managers.
#[derive(Clone)]
pub struct ChatClient {
    http: reqwest::Client,
    base_url: String,
    key: Option<String>,
    retry: RetryPolicy,
    /// The person chose that server.
    elegido: bool,
}

impl Default for ChatClient {
    fn default() -> Self {
        Self::new()
    }
}

impl ChatClient {
    /// Client with the default base URL and retry policy.
    pub fn new() -> Self {
        let http = reqwest::Client::builder()
            // Una dirección distinta no se autoriza por un redireccionamiento del servidor elegido.
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .expect("cliente HTTP");
        Self {
            http,
            base_url: DEFAULT_BASE_URL.to_owned(),
            key: None,
            retry: RetryPolicy::default(),
            elegido: false,
        }
    }

    /// The client for the server of `config`, through whatever it says it has to go.
    #[must_use]
    pub fn de(config: &AssistantConfig) -> Self {
        let mut cliente = Self::new().with_base(&config.chat_url);
        cliente.elegido = config.motor_elegido;
        if let Some(por) = &config.por {
            cliente.http = por.0.clone();
        }
        if let Some(clave) = &config.chat_key {
            cliente = cliente.with_key(clave);
        }
        cliente
    }

    /// Point the client at `base_url` (a `/v1`-style base).
    pub fn with_base(mut self, base_url: &str) -> Self {
        self.base_url = base_url.to_owned();
        self
    }

    /// Send `key` as a bearer token (the server started by the app requires it).
    pub fn with_key(mut self, key: &str) -> Self {
        self.key = Some(key.to_owned());
        self
    }

    /// Override the retry policy.
    pub fn with_retry(mut self, retry: RetryPolicy) -> Self {
        self.retry = retry;
        self
    }

    fn quien(&self) -> Quien {
        Quien::de(&self.base_url, self.elegido)
    }

    /// La dirección, con su `/v1`.
    pub(crate) fn base(&self) -> &str {
        &self.base_url
    }

    /// Lo que contesta esa dirección del mismo servidor, si es JSON y no pasa de `tope` bytes.
    pub(crate) async fn ficha_de(&self, url: &str, tope: usize) -> Option<serde_json::Value> {
        let mut pide = self.http.get(url);
        if let Some(clave) = &self.key {
            pide = pide.bearer_auth(clave);
        }
        let mut respuesta = pide.send().await.ok().filter(|r| r.status().is_success())?;
        let mut datos = Vec::new();
        while let Some(trozo) = respuesta.chunk().await.ok()? {
            if datos.len().saturating_add(trozo.len()) > tope {
                return None;
            }
            datos.extend_from_slice(&trozo);
        }
        serde_json::from_slice(&datos).ok()
    }

    fn completions_url(&self) -> String {
        format!("{}/chat/completions", self.base_url.trim_end_matches('/'))
    }

    /// Pide una respuesta y entrega cada suceso según llega. Si se corta a mitad es un error: quien llama sabe
    /// si puede pedirla otra vez.
    pub(crate) async fn segun_llega(
        &self,
        cuerpo: &serde_json::Value,
        mut suceso: impl FnMut(&serde_json::Value) -> bool,
    ) -> Result<(), ChatError> {
        let mut respuesta = self.send(cuerpo).await?;
        let mut resto: Vec<u8> = Vec::new();
        loop {
            let trozo = tokio::time::timeout(CALLADO, respuesta.chunk())
                .await
                .map_err(|_| ChatError::Tarde)?
                .map_err(|e| ChatError::Transport(e.to_string()))?;
            let Some(trozo) = trozo else {
                return Err(ChatError::Transport(
                    "la respuesta se cortó antes de acabar".to_owned(),
                ));
            };
            resto.extend_from_slice(&trozo);
            if resto.len() > MAX_SUCESO {
                return Err(ChatError::Decode("un suceso demasiado largo".to_owned()));
            }
            while let Some(fin) = resto.iter().position(|b| *b == b'\n') {
                let linea: Vec<u8> = resto.drain(..=fin).collect();
                let linea = String::from_utf8_lossy(&linea);
                let Some(dato) = linea.trim_end().strip_prefix("data:") else {
                    continue;
                };
                let dato = dato.trim_start();
                if dato == "[DONE]" {
                    return Ok(());
                }
                let valor: serde_json::Value =
                    serde_json::from_str(dato).map_err(|e| ChatError::Decode(e.to_string()))?;
                // Un gestor de modelos puede fallar cuando ya había empezado a contestar.
                if let Some(e) = valor.get("error") {
                    let motivo = e["message"].as_str().unwrap_or_default().to_owned();
                    return Err(ChatError::de_respuesta(503, motivo, self.quien()));
                }
                // Al soltar la respuesta, el motor deja de escribir.
                if !suceso(&valor) {
                    return Ok(());
                }
            }
        }
    }

    /// Send `request` with retries; the caller parses the success body.
    async fn send(&self, request: &impl Serialize) -> Result<reqwest::Response, ChatError> {
        let url = self.completions_url();
        let mut request =
            serde_json::to_value(request).map_err(|e| ChatError::Decode(e.to_string()))?;
        if self.elegido {
            crate::ajenos::sin_razonar(&self.base_url, &mut request);
        }
        let mut attempt = 0u32;
        loop {
            attempt += 1;
            // También con un cliente que venga ya hecho.
            let mut post = self.http.post(&url).timeout(DEFAULT_TIMEOUT).json(&request);
            if let Some(key) = &self.key {
                post = post.bearer_auth(key);
            }
            match post.send().await {
                Ok(response) => {
                    let status = response.status();
                    if status.is_success() {
                        return Ok(response);
                    }
                    let message = status_message(response).await;
                    let error = ChatError::de_respuesta(status.as_u16(), message, self.quien());
                    if error.merece_otra() && attempt < self.retry.attempts {
                        tokio::time::sleep(self.retry.delay(attempt)).await;
                        continue;
                    }
                    return Err(error);
                }
                Err(error) => {
                    if attempt < self.retry.attempts {
                        tokio::time::sleep(self.retry.delay(attempt)).await;
                        continue;
                    }
                    return Err(ChatError::Transport(error.to_string()));
                }
            }
        }
    }

    /// Full completion.
    pub async fn complete(&self, mut request: ChatRequest) -> Result<ChatCompletion, ChatError> {
        let completa = self.una(&request).await?;
        // El que ha elegido la persona puede razonar aunque se le pida que no, y gastar en eso todo su sitio.
        let sin_decir_nada = completa.a_medias() && completa.text().is_none_or(str::is_empty);
        match &mut request.tope {
            Some(tope) if self.elegido && sin_decir_nada => {
                tope.max_tokens = tope.max_tokens.max(CON_LO_QUE_RAZONE);
                self.una(&request).await
            }
            _ => Ok(completa),
        }
    }

    async fn una(&self, request: &ChatRequest) -> Result<ChatCompletion, ChatError> {
        let response = self.send(request).await?;
        response
            .json()
            .await
            .map_err(|error| ChatError::Decode(error.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ningun_error_repite_lo_que_vino_de_fuera() {
        const AJENO: &str = "connection refused (os error 61) token=abc123";
        let todos = [
            ChatError::Transport(AJENO.to_owned()),
            ChatError::Status {
                status: 500,
                message: AJENO.to_owned(),
                quien: Quien::Internet("modelos.example".to_owned()),
            },
            ChatError::Decode(AJENO.to_owned()),
            ChatError::Tarde,
            ChatError::Ocupado,
            ChatError::SinMemoria(Falta::leer(&format!("out of memory: {AJENO}")).expect("lo es")),
            ChatError::NoCarga("No cabe en la memoria.".to_owned()),
        ];
        for error in todos {
            // Si aparece una clase nueva, esto deja de compilar hasta que entre en la lista.
            match error {
                ChatError::Transport(_)
                | ChatError::Status { .. }
                | ChatError::Decode(_)
                | ChatError::Tarde
                | ChatError::Ocupado
                | ChatError::SinMemoria(_)
                | ChatError::NoCarga(_) => {}
            }
            let dicho = error.message();
            for resto in ["refused", "os error", "abc123"] {
                assert!(!dicho.contains(resto), "{dicho}");
            }
        }
    }

    /// Un número de error no le dice nada a nadie: cada estado tiene su frase, y dice qué hacer.
    #[test]
    fn ningun_estado_ensena_su_numero() {
        for status in 100..=599 {
            let error = ChatError::Status {
                status,
                message: String::new(),
                quien: Quien::EsteMac,
            };
            let dicho = error.message();
            assert!(!dicho.contains(char::is_numeric), "{status}: {dicho}");
            assert!(!dicho.to_lowercase().contains("error"), "{status}: {dicho}");
            let salidas = ["uelve a", "Prueba", "Empieza", "Ajustes"];
            assert!(
                salidas.iter().any(|s| dicho.contains(s)),
                "{status}: {dicho}"
            );
        }
    }

    /// Si a un servicio de fuera le falta memoria, no se espera a que la haya aquí.
    #[test]
    fn la_memoria_que_falta_fuera_no_es_la_de_este_mac() {
        let dice = |direccion: &str| {
            let quien = Quien::de(direccion, true);
            ChatError::de_respuesta(503, "CUDA out of memory".to_owned(), quien)
        };
        let aqui = dice("http://127.0.0.1:1234/v1");
        assert!(matches!(aqui, ChatError::SinMemoria(_)), "{aqui:?}");
        for fuera in ["http://192.168.1.8:1234/v1", "https://modelos.example/v1"] {
            let error = dice(fuera);
            assert!(matches!(error, ChatError::Status { .. }), "{error:?}");
            assert!(!error.message().contains("Mac"), "{}", error.message());
        }
    }

    use serde_json::json;

    const OK_REASONING: &str = r#"{"id":"chatcmpl-1","object":"chat.completion","created":1,"model":"qwen4-35b-a3b-uncensored","choices":[{"index":0,"message":{"role":"assistant","content":null,"reasoning_content":"The user says \""},"finish_reason":"length"}],"usage":{"prompt_tokens":27,"completion_tokens":4,"total_tokens":31}}"#;
    const OK_CONTENT: &str = r#"{"id":"chatcmpl-2","object":"chat.completion","created":1,"model":"qwen4-35b-a3b-uncensored","choices":[{"index":0,"message":{"role":"assistant","content":"La Bruja (2016)"},"finish_reason":"stop"}],"usage":{"prompt_tokens":9,"completion_tokens":4,"total_tokens":13}}"#;
    const ERROR_503: &str = r#"{"error":{"message":"no cabe en la memoria disponible"}}"#;

    #[test]
    fn message_roles_son_lowercase_en_el_wire() {
        let request = ChatRequest::new(
            "m",
            vec![
                Message::system("s"),
                Message::user("u"),
                Message::assistant("a"),
            ],
        );
        let value = serde_json::to_value(&request).expect("serializar");
        assert_eq!(value["messages"][0]["role"], "system");
        assert_eq!(value["messages"][1]["role"], "user");
        assert_eq!(value["messages"][2]["role"], "assistant");
    }

    #[test]
    fn endpoint_une_base_y_ruta_con_o_sin_barra_final() {
        let client = ChatClient::new();
        assert_eq!(
            client.completions_url(),
            "http://127.0.0.1:8794/v1/chat/completions"
        );
        let trailing = ChatClient::new().with_base("http://127.0.0.1:8794/v1/");
        assert_eq!(
            trailing.completions_url(),
            "http://127.0.0.1:8794/v1/chat/completions"
        );
    }

    #[test]
    fn delay_del_backoff_es_exponencial_y_tope() {
        let policy = RetryPolicy::default();
        assert_eq!(policy.delay(1), Duration::from_secs(2));
        assert_eq!(policy.delay(2), Duration::from_secs(4));
        assert_eq!(policy.delay(3), Duration::from_secs(8));
        assert_eq!(policy.delay(4), Duration::from_secs(16));
        assert_eq!(
            policy.delay(5),
            Duration::from_secs(30),
            "2·2⁴=32 → techo 30"
        );
        assert_eq!(
            policy.delay(100),
            Duration::from_secs(30),
            "exponente saturado"
        );
    }

    #[test]
    fn statuses_reintentables_sigue_la_parity_de_torlink() {
        assert!(is_retryable_status(408));
        assert!(is_retryable_status(425));
        assert!(is_retryable_status(429));
        assert!(is_retryable_status(500));
        assert!(is_retryable_status(503));
        assert!(!is_retryable_status(400));
        assert!(!is_retryable_status(404));
        assert!(!is_retryable_status(409));
    }

    #[test]
    fn completion_con_content_null_expone_solo_reasoning() {
        let completion: ChatCompletion = serde_json::from_str(OK_REASONING).expect("parse");
        assert!(completion.text().is_none(), "content null → sin texto");
    }

    #[test]
    fn completion_con_content_texto() {
        let completion: ChatCompletion = serde_json::from_str(OK_CONTENT).expect("parse");
        assert_eq!(completion.text(), Some("La Bruja (2016)"));
    }

    /// Uno que razona aunque se le pida que no se queda sin sitio para contestar: se le da más, una vez, y lo que ha
    /// pensado no se toma por respuesta.
    #[tokio::test]
    async fn a_quien_gasta_su_sitio_razonando_se_le_da_mas_si_lo_ha_elegido_la_persona() {
        use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
        for (elegido, veces, dice) in [(true, 2, Some("La Bruja (2016)")), (false, 1, None)] {
            let escucha = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let base = format!("http://{}/v1", escucha.local_addr().unwrap());
            let mut cliente = ChatClient::new().with_base(&base);
            cliente.elegido = elegido;
            let sirve = async {
                let mut pedidos = Vec::new();
                for cuerpo in [OK_REASONING, OK_CONTENT].into_iter().take(veces) {
                    let (mut quien, _) = escucha.accept().await.unwrap();
                    let mut leido = Vec::new();
                    let mut trozo = [0u8; 4096];
                    while !String::from_utf8_lossy(&leido).contains("\"enable_thinking\":false}}") {
                        let n = quien.read(&mut trozo).await.unwrap();
                        assert!(n > 0, "se ha cortado");
                        leido.extend_from_slice(&trozo[..n]);
                    }
                    let cuantos = cuerpo.len();
                    let dice = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {cuantos}\r\nConnection: close\r\n\r\n{cuerpo}"
                    );
                    quien.write_all(dice.as_bytes()).await.unwrap();
                    pedidos.push(String::from_utf8_lossy(&leido).into_owned());
                }
                pedidos
            };
            let tope = Tope {
                max_tokens: 700,
                temperature: 0.0,
                chat_template_kwargs: Plantilla {
                    enable_thinking: false,
                },
            };
            let pregunta = ChatRequest::new("m", vec![Message::user("u")]).con_tope(tope);
            let (sale, pedidos) = tokio::join!(cliente.complete(pregunta), sirve);
            assert_eq!(sale.unwrap().text(), dice);
            assert!(pedidos[0].contains("\"max_tokens\":700"));
            assert!(
                pedidos
                    .iter()
                    .skip(1)
                    .all(|p| p.contains("\"max_tokens\":6000"))
            );
        }
    }

    #[test]
    fn status_message_extrae_el_error_del_gestor() {
        let body: ErrorBody = serde_json::from_str(ERROR_503).expect("parse");
        assert_eq!(
            body.error.expect("error presente").message.as_deref(),
            Some("no cabe en la memoria disponible")
        );
    }

    #[test]
    fn chat_request_construye_messages_completas() {
        let request = ChatRequest::new(
            "local/qwen4-35b-a3b-uncensored",
            vec![Message::system("planner"), Message::user("la película")],
        );
        let value = serde_json::to_value(&request).expect("serializar");
        assert_eq!(
            value,
            json!({
                "model": "local/qwen4-35b-a3b-uncensored",
                "messages": [
                    {"role": "system", "content": "planner"},
                    {"role": "user", "content": "la película"},
                ],
            })
        );
    }
}
