//! Undaload's assistant: the local model (install, serve, decide), the semantic re-ranking and
//! the proactive hints.
//!
//! Leaf of the dependency direction (`undaload` → `undaload-ui` → `undaload-brain`): no source or
//! engine adapters live here. The [assistant] turns natural-language requests into a
//! [`SearchPlan`](assistant::SearchPlan) or one of a closed list of [actions](acciones); the
//! interface runs them once the person agrees.
//!
//! # Module overview
//!
//! - [`agente`]: what takes several steps: typed orders, permissions and the loop.
//! - [`assistant`]: request → decision, and machine facts.
//! - [`acciones`]: what the assistant may propose, and what the model is told about the app.
//! - [`avisos`]: proactive hints from what the app already knows.
//! - [`client`]: OpenAI-compatible chat client.
//! - [`contexto`]: how much conversation the model in charge takes, as its server tells it.
//! - [`eleccion`]: which engine, quality and context suit this Mac, and what to expect.
//! - `frases`: how what it proposes is told, to the person and back to the model.
//! - [`instalador`]: self-install and server of the app's own model.
//! - [`limites`]: raising or lowering a speed limit from the one in place.
//! - [`lista`]: whether what is asked for is already among the downloads.
//! - [`manager`]: a model manager already running on this Mac.
//! - [`memoria`]: how short of memory the Mac is right now.
//! - [`ocurrente`]: one short line for Undine, only from a model that is already loaded.
//! - [`servidor`]: the running engine, sandboxed.
//! - [`significado`]: semantic re-ranking with `llama-server` and EmbeddingGemma 2.

#[cfg(test)]
use undaload_encierro as _;

#[macro_use]
extern crate undaload_idioma;

pub mod acciones;
pub mod agente;
pub mod ajenos;
pub mod assistant;
pub mod avisos;
pub mod biblioteca;
pub mod camino;
pub mod claves;
pub mod client;
pub mod cofre;
pub mod consejo;
pub mod contexto;
pub mod descargar;
mod dicho;
pub mod eleccion;
mod frases;
pub mod fuentes;
pub mod instalador;
pub mod lengua;
pub mod lengua_pedida;
pub mod limites;
pub mod lista;
pub mod manager;
pub mod memoria;
pub mod motores;
pub mod ocurrente;
pub mod opinar;
pub mod parar;
pub mod piezas_de_frase;
pub mod proteccion;
pub mod quien;
pub mod rellenar;
pub mod revisiones;
pub mod salida;
pub mod servidor;
pub mod significado;
pub mod sin_titulo;
pub mod tal_como;
mod tema;
pub mod topes;
pub mod traducido;
pub mod turno;

pub use assistant::{Assistant, AssistantConfig};
pub use manager::ManagerClient;
pub use tema::es_chino;

use std::path::PathBuf;

/// Expand `~` (home directory) of a path; anything else passes through.
pub(crate) fn expand_home(path: &str) -> PathBuf {
    if path == "~" {
        return std::env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("~"));
    }
    if let Some(rest) = path.strip_prefix("~/") {
        return std::env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap_or_default()
            .join(rest);
    }
    PathBuf::from(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expand_home_deja_pasar_rutas_absolutas_y_relativas() {
        assert_eq!(
            expand_home("/Users/undaload/modelos.gguf"),
            PathBuf::from("/Users/undaload/modelos.gguf")
        );
        assert_eq!(expand_home("relativo/gguf"), PathBuf::from("relativo/gguf"));
    }
}
