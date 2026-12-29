//! Pacing por fuente y singleflight por término (capa 3 de anti-bloqueo): pacer de concurrencia
//! e intervalo (paridad del `pacer.ex` de magnetissimo: conc. 2, intervalo 1 s) y deduplicación
//! de peticiones idénticas en vuelo (un término, una vez).

use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use tokio::sync::Notify;

use super::transport::{Response, TransportError};

/// Config del pacer por fuente.
#[derive(Clone, Debug, PartialEq)]
pub struct PacerConfig {
    /// Intervalo mínimo entre peticiones de la misma fuente.
    pub interval: Duration,
    /// Peticiones concurrentes máximas de la fuente.
    pub concurrency: u32,
}

impl Default for PacerConfig {
    fn default() -> Self {
        Self {
            interval: Duration::from_secs(1),
            concurrency: 2,
        }
    }
}

#[derive(Debug)]
struct PacerState {
    last: Option<Instant>,
    in_flight: u32,
}

/// Pacer por fuente: espera intervalo y concurrencia antes de cada petición.
#[derive(Debug)]
pub struct Pacer {
    config: PacerConfig,
    state: Mutex<PacerState>,
}

/// Permit del pacer: decrementa `in_flight` al soltarlo.
pub struct Permit<'a> {
    pacer: &'a Pacer,
}

impl Drop for Permit<'_> {
    fn drop(&mut self) {
        let mut state = self
            .pacer
            .state
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        state.in_flight = state.in_flight.saturating_sub(1);
    }
}

impl Default for Pacer {
    fn default() -> Self {
        Self::new()
    }
}

impl Pacer {
    /// Pacer con config por defecto (conc. 2, intervalo 1 s).
    pub fn new() -> Self {
        Self::with_config(PacerConfig::default())
    }

    /// Pacer con config explícita.
    pub fn with_config(config: PacerConfig) -> Self {
        Self {
            config,
            state: Mutex::new(PacerState {
                last: None,
                in_flight: 0,
            }),
        }
    }

    /// Await de un permit (bloquea hasta que hay hueco de intervalo y concurrencia).
    pub async fn acquire(&self) -> Permit<'_> {
        loop {
            {
                let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
                let due = state
                    .last
                    .is_none_or(|last| last + self.config.interval <= Instant::now());
                if due && state.in_flight < self.config.concurrency {
                    state.in_flight += 1;
                    state.last = Some(Instant::now());
                    return Permit { pacer: self };
                }
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }
}

#[derive(Debug)]
struct Flight {
    ready: Notify,
    result: Mutex<Option<Result<Response, TransportError>>>,
}

/// Singleflight: peticiones idénticas (misma clave) comparten una sola ejecución en vuelo.
#[derive(Debug, Default)]
pub struct Singleflight {
    flights: Mutex<HashMap<String, std::sync::Arc<Flight>>>,
}

impl Singleflight {
    /// Singleflight vacío.
    pub fn new() -> Self {
        Self::default()
    }

    /// Ejecuta `run` bajo la clave; las llamadas concurrentes a la misma clave esperan el
    /// resultado del dueño en vez de repetir la petición.
    pub async fn shared<F, Fut>(&self, key: &str, run: F) -> Result<Response, TransportError>
    where
        F: FnOnce() -> Fut,
        Fut: std::future::Future<Output = Result<Response, TransportError>>,
    {
        let (flight, owner) = {
            let mut flights = self.flights.lock().unwrap_or_else(PoisonError::into_inner);
            match flights.get(key) {
                // Waiter: ya hay vuelo en curso.
                Some(existing) => (existing.clone(), false),
                // Dueño: primer llamador, inserta el vuelo.
                None => {
                    let flight = std::sync::Arc::new(Flight {
                        ready: Notify::new(),
                        result: Mutex::new(None),
                    });
                    flights.insert(key.to_owned(), flight.clone());
                    (flight, true)
                }
            }
        };
        if owner {
            let result = run().await;
            *flight.result.lock().unwrap_or_else(PoisonError::into_inner) = Some(result.clone());
            flight.ready.notify_waiters();
            self.flights
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .remove(key);
            return result;
        }
        loop {
            if let Some(result) = flight
                .result
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .clone()
            {
                return result;
            }
            flight.ready.notified().await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn response(status: u16) -> Response {
        Response {
            status,
            headers: vec![],
            body: b"hi".to_vec(),
        }
    }

    #[tokio::test]
    async fn pacer_respeta_interval_y_concurrencia() {
        let pacer = Pacer::with_config(PacerConfig {
            interval: Duration::from_millis(60),
            concurrency: 1,
        });
        let first = pacer.acquire().await;
        drop(first);
        let start = Instant::now();
        let _second = pacer.acquire().await;
        assert!(
            start.elapsed() >= Duration::from_millis(50),
            "intervalo respetado"
        );
    }

    #[tokio::test]
    async fn pacer_concurrencia_max() {
        let pacer = Pacer::with_config(PacerConfig {
            interval: Duration::ZERO,
            concurrency: 2,
        });
        let a = pacer.acquire().await;
        let b = pacer.acquire().await;
        // Tercero: bloquea hasta que caa uno.
        let third = tokio::time::timeout(Duration::from_millis(80), pacer.acquire()).await;
        assert!(third.is_err(), "concurrencia 2 saturada");
        drop(a);
        let c = tokio::time::timeout(Duration::from_millis(200), pacer.acquire()).await;
        assert!(c.is_ok(), "hueco tras drop");
        drop(b);
        drop(c.unwrap());
    }

    #[tokio::test]
    async fn singleflight_comparte_resultado() {
        let sf = Singleflight::new();
        let runs = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let counted = |runs: std::sync::Arc<std::sync::atomic::AtomicUsize>| {
            let runs = runs.clone();
            async move {
                runs.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                tokio::time::sleep(Duration::from_millis(40)).await;
                Ok::<Response, TransportError>(response(200))
            }
        };
        let (ra, rb) = tokio::join!(
            sf.shared("k", || counted(runs.clone())),
            sf.shared("k", || counted(runs.clone())),
        );
        assert_eq!(ra.unwrap().status, 200);
        assert_eq!(rb.unwrap().status, 200);
        // Sólo uno corrió de verdad.
        assert_eq!(runs.load(std::sync::atomic::Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn singleflight_propaga_error_del_dueño() {
        let sf = Singleflight::new();
        let result = sf
            .shared("k", || async {
                Err::<Response, _>(TransportError::Timeout {
                    url: "u".to_owned(),
                })
            })
            .await;
        assert!(result.is_err());
        // Segunda llamada tras el vuelo: nuevo dueño (el vuelo se limpió).
        let result = sf
            .shared("k", || async { Ok::<Response, _>(response(200)) })
            .await;
        assert_eq!(result.unwrap().status, 200);
    }
}
