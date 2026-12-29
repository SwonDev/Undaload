//! El router de I2P de la sesión de torrents: se abre con ella y se cierra con ella.

use std::sync::{Arc, Mutex, PoisonError};

use tokio_util::sync::CancellationToken;

use super::EngineManager;
use crate::Result;
use crate::directa::PoliticaRed;
use crate::i2p::{self, EstadoI2p, Router};
use crate::rqbit::OpcionesRed;

/// Por dónde entra en I2P una sesión.
#[derive(Debug)]
pub(super) enum Puente {
    /// El router que ya tenía la persona, y su puerto.
    Suyo(u16),
    /// El de Undaload.
    Nuestro(Router),
}

impl Puente {
    pub(super) fn puerto(&self) -> u16 {
        match self {
            Self::Suyo(puerto) => *puerto,
            Self::Nuestro(router) => router.puerto(),
        }
    }
}

#[derive(Default)]
pub(super) struct Invisible {
    puente: Mutex<Option<Puente>>,
    turno: Arc<tokio::sync::Mutex<()>>,
}

impl EngineManager {
    /// El puente de la sesión que se va a abrir con `red`; ninguno, si I2P está apagado.
    pub(super) async fn abrir_i2p(
        &self,
        red: &OpcionesRed,
        corte: &CancellationToken,
    ) -> Result<Option<Puente>> {
        let gestor = self
            .inner
            .componentes
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        let Some(gestor) = gestor.filter(|_| red.i2p) else {
            return Ok(None);
        };
        if let Some(puerto) = i2p::el_de_la_persona(red.interfaz.as_deref()).await {
            return Ok(Some(Puente::Suyo(puerto)));
        }
        let turno = self.inner.invisible.turno.clone();
        let router = Router::abrir(
            gestor,
            red.interfaz.clone(),
            PoliticaRed::PRODUCCION,
            corte,
            turno,
        )?;
        Ok(Some(Puente::Nuestro(router)))
    }

    /// Lo que dura la sesión. El de antes se cierra.
    pub(super) fn guardar_i2p(&self, puente: Option<Puente>) {
        *self
            .inner
            .invisible
            .puente
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = puente;
    }

    /// La persona lo ha apagado: el router sobra.
    pub(super) async fn quitar_i2p(&self) {
        let gestor = self
            .inner
            .componentes
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        if let Some(gestor) = gestor {
            // Hasta que haya acabado del todo, su carpeta es suya.
            let _turno = self.inner.invisible.turno.lock().await;
            if let Err(e) = gestor.quitar_i2pd().await {
                undaload_sistema::diario::anotar("i2p", e);
            }
        }
    }

    /// Cómo está I2P. Nada si está apagado o si los torrents aún no se han puesto en marcha.
    #[must_use]
    pub fn estado_i2p(&self) -> Option<EstadoI2p> {
        if self.rqbit_actual()?.session().i2p_status()?.connected {
            return Some(EstadoI2p::Dentro);
        }
        let puente = self
            .inner
            .invisible
            .puente
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        Some(match puente.as_ref()? {
            Puente::Suyo(_) => EstadoI2p::Entrando,
            Puente::Nuestro(router) => router.estado(),
        })
    }
}
