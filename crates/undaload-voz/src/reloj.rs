//! Por dónde va lo que se oye. Lo apunta el hilo que sirve el sonido, que no puede esperar a nadie ni pedir memoria, y lo
//! mira la interfaz.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicI64, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use crate::{Silaba, Va};

/// Una frase lista para sonar.
#[derive(Debug)]
struct Lista {
    frase: u64,
    guion: Arc<[Silaba]>,
    dura: f32,
}

#[derive(Debug)]
pub(crate) struct Reloj {
    /// Desde aquí se cuentan los nanosegundos.
    origen: Instant,
    listas: Mutex<VecDeque<Lista>>,
    /// La que suena, o cero.
    frase: AtomicU64,
    /// Cuándo se empieza a oír.
    empieza: AtomicI64,
    /// Lo que tarda el altavoz.
    tarda: AtomicI64,
}

impl Default for Reloj {
    fn default() -> Self {
        Self {
            origen: Instant::now(),
            listas: Mutex::default(),
            frase: AtomicU64::new(0),
            empieza: AtomicI64::new(0),
            tarda: AtomicI64::new(0),
        }
    }
}

impl Reloj {
    fn nanos(&self, cuando: Instant) -> i64 {
        i64::try_from(cuando.saturating_duration_since(self.origen).as_nanos()).unwrap_or(i64::MAX)
    }

    pub(crate) fn tarda(&self, cuanto: Duration) {
        let nanos = i64::try_from(cuanto.as_nanos()).unwrap_or(0);
        self.tarda.store(nanos, Ordering::Relaxed);
    }

    pub(crate) fn va_a_sonar(&self, frase: u64, guion: Vec<Silaba>, dura: f32) {
        /// Una respuesta se dice en tres o cuatro trozos.
        const CABEN: usize = 8;
        let mut listas = self.listas.lock().unwrap_or_else(PoisonError::into_inner);
        if listas.len() == CABEN {
            listas.pop_front();
        }
        listas.push_back(Lista {
            frase,
            guion: guion.into(),
            dura,
        });
    }

    /// Desde el hilo del sonido.
    pub(crate) fn empieza(&self, frase: u64, se_oye: Instant) {
        // Primero se quita la de antes: nadie ve la nueva con la hora de la otra.
        self.frase.store(0, Ordering::Release);
        self.empieza.store(
            self.nanos(se_oye) + self.tarda.load(Ordering::Relaxed),
            Ordering::Release,
        );
        self.frase.store(frase, Ordering::Release);
    }

    pub(crate) fn calla(&self) {
        self.frase.store(0, Ordering::Release);
    }

    pub(crate) fn va(&self) -> Option<Va> {
        let frase = self.frase.load(Ordering::Acquire);
        if frase == 0 {
            return None;
        }
        let empieza = self.empieza.load(Ordering::Acquire);
        let segundos = (self.nanos(Instant::now()) - empieza) as f32 / 1e9;
        let listas = self.listas.lock().unwrap_or_else(PoisonError::into_inner);
        let suya = listas.iter().find(|l| l.frase == frase)?;
        (segundos < suya.dura).then(|| Va {
            frase,
            segundos,
            guion: Arc::clone(&suya.guion),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dice_por_donde_va_y_se_acaba_solo() {
        let r = Reloj::default();
        assert!(r.va().is_none());
        r.va_a_sonar(7, Vec::new(), 0.5);
        assert!(r.va().is_none(), "lista, pero no ha empezado");
        r.tarda(Duration::from_millis(100));
        r.empieza(7, Instant::now());
        let va = r.va().expect("suena");
        assert_eq!(va.frase, 7);
        assert!(
            (-0.1..-0.05).contains(&va.segundos),
            "aún no se oye: {}",
            va.segundos
        );
        r.tarda(Duration::ZERO);
        r.va_a_sonar(8, Vec::new(), 0.01);
        r.empieza(8, Instant::now());
        std::thread::sleep(Duration::from_millis(20));
        assert!(r.va().is_none(), "ya ha acabado");
        r.empieza(7, Instant::now());
        r.calla();
        assert!(r.va().is_none());
    }
}
