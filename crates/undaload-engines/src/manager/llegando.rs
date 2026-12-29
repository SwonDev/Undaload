//! Ver lo que aún está bajando de una web o de eD2k. Un torrent lo sirve su propio motor.

use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use super::EngineManager;
use crate::Result;
use crate::emision::{Emision, Fuente, Llegando};
use crate::engine::{EngineKind, EstadoDescarga};

/// Cada cuánto se pregunta a aMule qué trozos nuevos hay mientras se está viendo.
const MIRAR_TROZOS: Duration = Duration::from_secs(2);

/// Se deja de preguntar al soltarlo.
struct Mirando(tokio::task::JoinHandle<()>);

impl Drop for Mirando {
    fn drop(&mut self) {
        self.0.abort();
    }
}

impl EngineManager {
    /// Sirve lo que un motor está bajando, o nada si ya ha terminado y basta con el disco.
    ///
    /// # Errors
    /// Si todavía no se puede, con el motivo.
    pub(super) async fn emitir_llegando(
        &self,
        id: &str,
        motor: EngineKind,
    ) -> Result<Option<Emision>> {
        match motor {
            EngineKind::Directa => self.emitir_directa(id).await,
            EngineKind::Amule => self.emitir_de_ed2k(id).await,
            // Bajan la imagen y el sonido por separado: hasta juntarlos no hay nada que ver. Para eso
            // está verlo en línea.
            EngineKind::Video | EngineKind::Rqbit => Ok(None),
        }
    }

    async fn emitir_directa(&self, id: &str) -> Result<Option<Emision>> {
        let Some(directas) = self.directas_instancia() else {
            return Ok(None);
        };
        let suya = directas
            .transferencias()
            .into_iter()
            .find(|t| t.infohash.eq_ignore_ascii_case(id));
        if suya.is_none_or(|t| t.estado == EstadoDescarga::Completada) {
            return Ok(None);
        }
        let (ruta, tamano, nombre) = directas.para_ver(id)?;
        let (donde, hasta, quiere) = (directas.clone(), directas.clone(), directas.clone());
        let (a, b, c) = (id.to_owned(), id.to_owned(), id.to_owned());
        let fuente = Fuente::llegando(
            Llegando {
                ruta: Arc::new(move || donde.para_ver(&a).map_or_else(|_| ruta.clone(), |r| r.0)),
                tamano,
                hasta: Arc::new(move |desde| hasta.hay_desde(&b, desde)),
                quiere: Arc::new(move |desde| quiere.quiere_ver(&c, desde)),
            },
            nombre,
        );
        self.inner.emisor.emitir(fuente, || {}).await.map(Some)
    }

    /// aMule elige el orden de los trozos, así que no se le puede pedir el que hace falta: solo se le
    /// dice, al arrancar, que el primero y el último van antes.
    async fn emitir_de_ed2k(&self, hash: &str) -> Result<Option<Emision>> {
        let terminada = self
            .inner
            .store
            .obtener(hash)?
            .is_some_and(|d| d.estado == EstadoDescarga::Completada);
        if terminada {
            return Ok(None);
        }
        let cliente = self.amule_cliente().await?;
        let ahora = cliente.a_medias(hash).await?;
        if ahora.hasta(0) == 0 {
            return Err(
                "Aún no ha llegado el principio. En eD2k llega por trozos de 9 MB: \
                        prueba dentro de un rato"
                    .into(),
            );
        }
        let (tamano, nombre) = (ahora.tamano, ahora.nombre.clone());
        let ultimo = Arc::new(Mutex::new(ahora));
        let mirando = {
            let (ultimo, hash) = (ultimo.clone(), hash.to_owned());
            Mirando(tokio::spawn(async move {
                loop {
                    tokio::time::sleep(MIRAR_TROZOS).await;
                    // Si la quitan o aMule se para, se sigue viendo lo que ya se sabe que hay.
                    if let Ok(nuevo) = cliente.a_medias(&hash).await {
                        *ultimo.lock().unwrap_or_else(PoisonError::into_inner) = nuevo;
                    }
                }
            }))
        };
        let (donde, hasta) = (ultimo.clone(), ultimo);
        let fuente = Fuente::llegando(
            Llegando {
                ruta: Arc::new(move || -> PathBuf {
                    let u = donde.lock().unwrap_or_else(PoisonError::into_inner);
                    u.ruta.clone()
                }),
                tamano,
                hasta: Arc::new(move |desde| {
                    let u = hasta.lock().unwrap_or_else(PoisonError::into_inner);
                    u.hasta(desde)
                }),
                quiere: Arc::new(|_| {}),
            },
            nombre,
        );
        let emision = self
            .inner
            .emisor
            .emitir(fuente, move || drop(mirando))
            .await?;
        Ok(Some(emision))
    }
}

#[cfg(test)]
mod tests;
