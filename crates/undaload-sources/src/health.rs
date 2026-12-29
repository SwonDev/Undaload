//! Qué fuentes no contestan (capa 8 de anti-bloqueo): tras unos fallos seguidos se deja de preguntar a una durante un
//! rato, cada vez más largo. Mutación interior para compartirlo entre clientes.

use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use crate::source::SourceKind;

/// Por qué no ha servido una consulta a una fuente.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SourceStatus {
    /// Falló (transporte, parseo o 503 ddos-guard/CF).
    Failed,
    /// Timeout de la consulta.
    Timeout,
    /// La fuente pidió esperar antes de volver a preguntar.
    RateLimited,
    /// Challenge Cloudflare sin cookie o solver.
    Challenged,
}

/// Fallos seguidos tras los que se la deja descansar.
const FALLOS: u32 = 3;

/// Lo que descansa la primera vez.
const DESCANSO: Duration = Duration::from_secs(180);

/// Lo más que se deja de preguntar a una fuente que no contesta.
const DESCANSO_MAXIMO: Duration = Duration::from_secs(3_600);

/// Lo que se sabe de una fuente.
#[derive(Clone, Copy, Debug, Default)]
struct Salud {
    /// Fallos seguidos. Vuelve a cero con cada éxito.
    fallos: u32,
    /// Descansa hasta entonces.
    descansa: Option<Instant>,
    /// La última vez no se llegó a ella porque la conexión la bloquea.
    bloqueada: bool,
}

/// Tablero de salud por fuente.
#[derive(Debug, Default)]
pub struct HealthBoard {
    entries: Mutex<HashMap<SourceKind, Salud>>,
}

impl HealthBoard {
    /// Uno en el que todas contestan.
    pub fn new() -> Self {
        Self::default()
    }

    fn slot(&self) -> std::sync::MutexGuard<'_, HashMap<SourceKind, Salud>> {
        self.entries.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Ha contestado: se olvida lo de antes.
    pub fn record_success(&self, kind: SourceKind) {
        self.slot().insert(kind, Salud::default());
    }

    /// Ha fallado: al llegar a [`FALLOS`] seguidos, descansa.
    pub fn record_failure(&self, kind: SourceKind, status: SourceStatus) {
        let mut entries = self.slot();
        let entry = entries.entry(kind).or_default();
        if matches!(status, SourceStatus::RateLimited | SourceStatus::Challenged) {
            // Una pausa o una comprobación humana no es una caída.
            *entry = Salud::default();
            return;
        }
        entry.fallos += 1;
        entry.bloqueada = false;
        if let Some(de_mas) = entry.fallos.checked_sub(FALLOS) {
            // Cada vez se la deja descansar el doble: una que no contesta nunca no puede retrasar todas
            // las búsquedas.
            let descanso = DESCANSO.saturating_mul(1 << de_mas.min(10));
            entry.descansa = Some(Instant::now() + descanso.min(DESCANSO_MAXIMO));
        }
    }

    /// El último fallo ha sido porque la conexión la bloquea. Descansa igual que las demás: solo cambia lo que se dice.
    pub fn anotar_bloqueo(&self, kind: SourceKind) {
        self.slot().entry(kind).or_default().bloqueada = true;
    }

    /// ¿Fue su último fallo un bloqueo de la conexión?
    pub fn bloqueada(&self, kind: SourceKind) -> bool {
        self.slot().get(&kind).is_some_and(|entry| entry.bloqueada)
    }

    /// ¿Se la está dejando descansar?
    pub fn is_open(&self, kind: SourceKind, now: Instant) -> bool {
        self.slot()
            .get(&kind)
            .and_then(|entry| entry.descansa)
            .is_some_and(|until| now < until)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn abierta(board: &HealthBoard, minutos: u64) -> bool {
        let cuando = Instant::now() + Duration::from_secs(minutos * 60);
        board.is_open(SourceKind::Gutenberg, cuando)
    }

    #[test]
    fn descansa_al_tercer_fallo_seguido_y_despues_vuelve() {
        let board = HealthBoard::new();
        for status in [SourceStatus::Failed, SourceStatus::Failed] {
            board.record_failure(SourceKind::Gutenberg, status);
        }
        assert!(!abierta(&board, 0));
        board.record_failure(SourceKind::Gutenberg, SourceStatus::Timeout);
        assert!(abierta(&board, 0) && !abierta(&board, 4));
        assert!(
            !board.is_open(SourceKind::LibriVox, Instant::now()),
            "las demás no"
        );
    }

    #[test]
    fn la_que_no_contesta_nunca_descansa_cada_vez_mas_y_al_contestar_vuelve() {
        let board = HealthBoard::new();
        for _ in 0..3 {
            board.record_failure(SourceKind::Gutenberg, SourceStatus::Timeout);
        }
        assert!(abierta(&board, 2) && !abierta(&board, 4));
        board.record_failure(SourceKind::Gutenberg, SourceStatus::Timeout);
        assert!(abierta(&board, 5) && !abierta(&board, 7));
        for _ in 0..40 {
            board.record_failure(SourceKind::Gutenberg, SourceStatus::Timeout);
        }
        assert!(abierta(&board, 59) && !abierta(&board, 61));
        board.record_success(SourceKind::Gutenberg);
        assert!(!abierta(&board, 0));
        board.record_failure(SourceKind::Gutenberg, SourceStatus::Timeout);
        assert!(!abierta(&board, 0), "vuelve a empezar de cero");
    }

    #[test]
    fn una_pausa_o_un_reto_humano_no_abren_el_circuito_de_fuente_caida() {
        for pausa in [SourceStatus::Challenged, SourceStatus::RateLimited] {
            let board = HealthBoard::new();
            for status in [SourceStatus::Failed, SourceStatus::Failed, pausa] {
                board.record_failure(SourceKind::Gutenberg, status);
            }
            assert!(!abierta(&board, 0));
            for _ in 0..2 {
                board.record_failure(SourceKind::Gutenberg, SourceStatus::Failed);
            }
            assert!(!abierta(&board, 0), "vuelve a empezar de cero");
        }
    }
}
