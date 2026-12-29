//! Model manager client: what a model manager already running on this Mac serves.
//!
//! The manager reports the loaded model on `GET /health` and lists what it can load on
//! `GET /v1/models`; any chat request carrying a model id loads it.

use std::time::Duration;

use serde::Deserialize;

use crate::client::status_message;

/// Default manager base URL.
pub const DEFAULT_BASE_URL: &str = "http://127.0.0.1:8794";
/// Timeout of a manager call.
pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(30);

/// `GET /health` of the manager (Spanish wire keys, kept verbatim).
#[derive(Clone, Debug, Deserialize)]
pub struct ManagerState {
    /// Model currently served (`null` when nothing is loaded).
    #[serde(default)]
    pub modelo: Option<String>,
    /// Requests being answered or waiting their turn, ours included.
    #[serde(default)]
    pub en_vuelo: u32,
}

impl ManagerState {
    /// Model id currently served (`None` when idle).
    pub fn loaded_model(&self) -> Option<&str> {
        self.modelo.as_deref()
    }
}

/// One entry of `GET /v1/models`.
#[derive(Clone, Debug, Deserialize)]
pub struct ModelEntry {
    /// Model id (bare, as in the catalog).
    pub id: String,
}

/// Wrapper of the models list.
#[derive(Deserialize)]
struct ModelList {
    /// Entries.
    data: Vec<ModelEntry>,
}

/// Failure of a manager call.
#[derive(Debug)]
pub enum ManagerError {
    /// Transport failure (connect, timeout, body read).
    Transport(String),
    /// Non-2xx response.
    Status {
        /// HTTP status code.
        status: u16,
        /// Message parsed from the error body.
        message: String,
    },
    /// JSON body that did not parse.
    Decode(String),
}

impl ManagerError {
    /// Lo que se le dice a la persona; el detalle, al diario.
    pub fn message(&self) -> String {
        let (dicho, detalle) = match self {
            Self::Transport(detalle) => ("El gestor de modelos no contesta", detalle),
            Self::Decode(detalle) => (
                "El gestor de modelos contestó algo que no se entiende",
                detalle,
            ),
            Self::Status { status, message } => {
                undaload_sistema::diario::anotar("modelos", status);
                ("El gestor de modelos no pudo hacerlo", message)
            }
        };
        undaload_sistema::diario::anotar("modelos", detalle);
        dicho.to_owned()
    }
}

impl std::fmt::Display for ManagerError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message())
    }
}

impl std::error::Error for ManagerError {}

/// Client of the local model managers.
#[derive(Clone)]
pub struct ManagerClient {
    http: reqwest::Client,
    base_url: String,
}

impl Default for ManagerClient {
    fn default() -> Self {
        Self::new()
    }
}

impl ManagerClient {
    /// Client with the default base URL.
    pub fn new() -> Self {
        let http = reqwest::Client::builder()
            .timeout(DEFAULT_TIMEOUT)
            .build()
            .expect("cliente HTTP");
        Self {
            http,
            base_url: DEFAULT_BASE_URL.to_owned(),
        }
    }

    /// Point the client at `base_url`.
    pub fn with_base(mut self, base_url: &str) -> Self {
        self.base_url = base_url.to_owned();
        self
    }

    fn url(&self, path: &str) -> String {
        format!("{}{}", self.base_url.trim_end_matches('/'), path)
    }

    /// Current state of the manager (`GET /health`).
    pub async fn state(&self) -> Result<ManagerState, ManagerError> {
        let response = self
            .http
            .get(self.url("/health"))
            .send()
            .await
            .map_err(|error| ManagerError::Transport(error.to_string()))?;
        let status = response.status();
        if status.is_success() {
            return response
                .json()
                .await
                .map_err(|error| ManagerError::Decode(error.to_string()));
        }
        let message = status_message(response).await;
        Err(ManagerError::Status {
            status: status.as_u16(),
            message,
        })
    }

    /// Catalog models served by the manager (`GET /v1/models`).
    pub async fn models(&self) -> Result<Vec<ModelEntry>, ManagerError> {
        let response = self
            .http
            .get(self.url("/v1/models"))
            .send()
            .await
            .map_err(|error| ManagerError::Transport(error.to_string()))?;
        let status = response.status();
        if status.is_success() {
            let list: ModelList = response
                .json()
                .await
                .map_err(|error| ManagerError::Decode(error.to_string()))?;
            return Ok(list.data);
        }
        let message = status_message(response).await;
        Err(ManagerError::Status {
            status: status.as_u16(),
            message,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ningun_error_repite_lo_que_vino_de_fuera() {
        const AJENO: &str = "connection refused (os error 61) token=abc123";
        let todos = [
            ManagerError::Transport(AJENO.to_owned()),
            ManagerError::Status {
                status: 500,
                message: AJENO.to_owned(),
            },
            ManagerError::Decode(AJENO.to_owned()),
        ];
        for error in todos {
            // Si aparece una clase nueva, esto deja de compilar hasta que entre en la lista.
            match error {
                ManagerError::Transport(_)
                | ManagerError::Status { .. }
                | ManagerError::Decode(_) => {}
            }
            let dicho = error.message();
            for resto in ["refused", "os error", "abc123", "500"] {
                assert!(!dicho.contains(resto), "{dicho}");
            }
        }
    }

    #[test]
    fn state_parsea_el_health_real() {
        let health = r#"{"status":"ok","instancia":"principal","modelo":"qwen4-35b-a3b-uncensored","sesiones":4,"en_vuelo":2}"#;
        let state: ManagerState = serde_json::from_str(health).expect("parse");
        assert_eq!(state.loaded_model(), Some("qwen4-35b-a3b-uncensored"));
        assert_eq!(state.en_vuelo, 2);
        let idle: ManagerState =
            serde_json::from_str(r#"{"status":"ok","modelo":null}"#).expect("parse");
        assert_eq!(idle.loaded_model(), None);
    }
}
