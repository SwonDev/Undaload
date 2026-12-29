//! A cuánto baja una descarga ahora: lo de hace un rato no dice cómo va, ni cuánto le queda.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

/// De cuánto tiempo es la media.
const RATO: Duration = Duration::from_secs(5);

/// Cuenta lo que llega en los últimos segundos.
#[derive(Debug)]
pub(super) struct Ritmo(VecDeque<(Instant, u64)>);

impl Ritmo {
    pub(super) fn desde(ahora: Instant) -> Self {
        Self(VecDeque::from([(ahora, 0)]))
    }

    /// Lleva `bytes` desde que empezó. Devuelve los bytes por segundo de los últimos.
    pub(super) fn anotar(&mut self, bytes: u64, ahora: Instant) -> u64 {
        // Se queda el último de antes del rato, que es desde el que se cuenta.
        while self
            .0
            .get(1)
            .is_some_and(|(cuando, _)| ahora.duration_since(*cuando) >= RATO)
        {
            self.0.pop_front();
        }
        self.0.push_back((ahora, bytes));
        self.0.front().map_or(0, |(cuando, habia)| {
            let segundos = ahora.duration_since(*cuando).as_secs_f64().max(0.001);
            (bytes.saturating_sub(*habia) as f64 / segundos) as u64
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dice_como_va_ahora_y_no_como_iba() {
        let t0 = Instant::now();
        let mut ritmo = Ritmo::desde(t0);
        let (mut bytes, mut va) = (0, 0);
        for n in 1..=600 {
            // Un minuto a 1 MB/s, y después a 1 KB/s.
            bytes += if n <= 300 { 200_000 } else { 200 };
            va = ritmo.anotar(bytes, t0 + Duration::from_millis(200) * n);
            if n == 300 {
                assert!((990_000..=1_010_000).contains(&va), "{va}");
            }
            if n == 330 {
                assert!(va < 1_100, "a los seis segundos ya se nota: {va}");
            }
        }
        assert!((990..=1_010).contains(&va), "{va}");
    }
}
