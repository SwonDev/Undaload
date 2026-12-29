//! Cuánto se puede subir o bajar por segundo, entre todos los que lo usan.

use std::num::NonZeroU32;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use tokio::sync::Notify;
use tokio::time::Instant;

/// Un límite común y la cuenta de lo que ha pasado.
#[derive(Debug, Default)]
pub struct Ritmo {
    turno: Mutex<Turno>,
    cambio: Notify,
    pasado: AtomicU64,
}

#[derive(Debug, Default)]
struct Turno {
    tope: Option<NonZeroU32>,
    /// Hasta cuándo está dado lo que se puede pasar.
    libre: Option<Instant>,
}

impl Ritmo {
    /// Cambia el límite ya, también para quien estaba esperando. `None`, sin límite.
    pub fn fijar(&self, tope: Option<NonZeroU32>) {
        let mut turno = self.turno();
        if turno.tope == tope {
            return;
        }
        *turno = Turno { tope, libre: None };
        drop(turno);
        self.cambio.notify_waiters();
    }

    /// Espera a que quepan `bytes` y los cuenta.
    pub async fn pasar(&self, bytes: usize) {
        loop {
            let cambio = self.cambio.notified();
            tokio::pin!(cambio);
            // Antes de mirar: un cambio entre las dos cosas también despierta.
            cambio.as_mut().enable();
            let espera = {
                let mut turno = self.turno();
                match turno.tope {
                    None => None,
                    Some(tope) => {
                        let ahora = Instant::now();
                        let desde = turno.libre.map_or(ahora, |l| l.max(ahora));
                        let cuesta = Duration::from_secs_f64(bytes as f64 / f64::from(tope.get()));
                        turno.libre = Some(desde + cuesta);
                        Some(desde + cuesta)
                    }
                }
            };
            let Some(hasta) = espera else { break };
            tokio::select! {
                () = tokio::time::sleep_until(hasta) => break,
                () = cambio => {}
            }
        }
        self.pasado.fetch_add(bytes as u64, Ordering::Relaxed);
    }

    /// Todo lo que ha pasado desde que existe.
    #[must_use]
    pub fn pasado(&self) -> u64 {
        self.pasado.load(Ordering::Relaxed)
    }

    fn turno(&self) -> std::sync::MutexGuard<'_, Turno> {
        self.turno
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    #[tokio::test(start_paused = true)]
    async fn entre_todos_no_pasan_del_limite_y_al_quitarlo_no_espera_nadie() {
        let ritmo = Arc::new(Ritmo::default());
        ritmo.fijar(NonZeroU32::new(1_000));
        let antes = Instant::now();
        let todos: Vec<_> = (0..5)
            .map(|_| {
                let ritmo = Arc::clone(&ritmo);
                tokio::spawn(async move { ritmo.pasar(1_000).await })
            })
            .collect();
        for uno in todos {
            uno.await.unwrap();
        }
        assert_eq!(antes.elapsed().as_secs(), 5);
        assert_eq!(ritmo.pasado(), 5_000);
        let (antes, otro) = (Instant::now(), Arc::clone(&ritmo));
        let lento = tokio::spawn(async move { otro.pasar(100_000).await });
        tokio::time::sleep(Duration::from_secs(1)).await;
        ritmo.fijar(None);
        lento.await.unwrap();
        assert_eq!(antes.elapsed().as_secs(), 1);
    }
}
