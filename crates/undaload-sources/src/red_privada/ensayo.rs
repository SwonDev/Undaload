//! El Tor de [`super::RedPrivada::de_ensayo`]: no sale de este equipo.

use std::path::Path;
use std::sync::Arc;

use async_trait::async_trait;
use tokio::io::DuplexStream;

use super::vigia::{Avance, Cliente, Conexion, Mal, Motor};
use crate::tor_atado::Donde;

type Abre = Arc<dyn Fn(&str) -> DuplexStream + Send + Sync>;

pub(super) struct DeEnsayo {
    entra: Box<dyn Fn() + Send + Sync>,
    abre: Abre,
}

struct Listo(Abre);

impl DeEnsayo {
    pub fn nuevo(
        entra: impl Fn() + Send + Sync + 'static,
        abre: impl Fn(&str) -> DuplexStream + Send + Sync + 'static,
    ) -> Self {
        Self {
            entra: Box::new(entra),
            abre: Arc::new(abre),
        }
    }
}

#[async_trait]
impl Motor for DeEnsayo {
    async fn arrancar(
        &self,
        _: &Path,
        _: Donde,
        _: &(dyn Fn(Avance) + Send + Sync),
    ) -> Result<Arc<dyn Cliente>, Mal> {
        (self.entra)();
        Ok(Arc::new(Listo(self.abre.clone())))
    }
}

#[async_trait]
impl Cliente for Listo {
    async fn abrir(
        &self,
        _: arti_client::IsolationToken,
        servidor: &str,
        _: u16,
    ) -> Result<Conexion, Mal> {
        Ok(Box::new((self.0)(servidor)))
    }
}
