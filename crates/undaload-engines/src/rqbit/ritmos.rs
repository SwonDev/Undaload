//! A cuánto va ahora cada persona conectada. El motor solo cuenta el total de cada una: la velocidad sale de lo que ha
//! cambiado desde las veces anteriores que se miró, así que la primera vez no se sabe.

use std::collections::{HashMap, VecDeque};
use std::time::{Duration, Instant};

/// De cuánto tiempo es la media.
const RATO: Duration = Duration::from_secs(5);
/// Mirado otra vez antes de esto, no da para echar la cuenta: vale lo de antes.
const POCO: Duration = Duration::from_millis(500);
/// Sin mirarla en este tiempo, se empieza de nuevo: la media diría cómo iba entonces.
const OLVIDO: Duration = Duration::from_secs(20);

/// Lo que se bajó y se subió de alguien hasta un momento.
type Totales = [u64; 2];

/// Una persona, con sus últimas cuentas y lo que salió de ellas.
#[derive(Debug, Default)]
struct Suyo {
    vistas: VecDeque<(Instant, Totales)>,
    va: Option<Totales>,
}

impl Suyo {
    fn anotar(&mut self, totales: Totales, ahora: Instant) -> Option<Totales> {
        if let Some((cuando, habia)) = self.vistas.back() {
            // Con menos que antes es otra conexión, que empieza a contar de cero.
            let otra = totales.iter().zip(habia).any(|(hay, habia)| hay < habia);
            let hace = ahora.duration_since(*cuando);
            if otra || hace > OLVIDO {
                *self = Self::default();
            } else if hace < POCO {
                return self.va;
            }
        }
        // Se queda la última de antes del rato, que es desde la que se cuenta.
        while self
            .vistas
            .get(1)
            .is_some_and(|(cuando, _)| ahora.duration_since(*cuando) >= RATO)
        {
            self.vistas.pop_front();
        }
        self.va = self.vistas.front().map(|(cuando, habia)| {
            let segundos = ahora.duration_since(*cuando).as_secs_f64();
            [0, 1].map(|i| ((totales[i] - habia[i]) as f64 / segundos) as u64)
        });
        self.vistas.push_back((ahora, totales));
        self.va
    }
}

/// Las de los torrents que se están mirando, por torrent y dirección.
#[derive(Debug, Default)]
pub(super) struct Ritmos(HashMap<String, (Instant, HashMap<String, Suyo>)>);

impl Ritmos {
    /// Bytes por segundo que bajan y suben ahora con cada una de `gente`, en su mismo orden.
    pub(super) fn de<'a>(
        &mut self,
        torrent: &str,
        gente: impl Iterator<Item = (&'a str, Totales)>,
        ahora: Instant,
    ) -> Vec<Option<Totales>> {
        self.0
            .retain(|_, (cuando, _)| ahora.duration_since(*cuando) <= OLVIDO);
        let (cuando, antes) = self
            .0
            .entry(torrent.to_owned())
            .or_insert_with(|| (ahora, HashMap::new()));
        *cuando = ahora;
        // Quien se ha ido no se guarda.
        let mut siguen = HashMap::new();
        let van = gente
            .map(|(quien, totales)| {
                let mut suyo = antes.remove(quien).unwrap_or_default();
                let va = suyo.anotar(totales, ahora);
                siguen.insert(quien.to_owned(), suyo);
                va
            })
            .collect();
        *antes = siguen;
        van
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MB: u64 = 1_000_000;

    /// Lo que se enseñaba antes: el total como si fuera la velocidad.
    #[test]
    fn es_lo_que_va_ahora_y_no_lo_que_lleva() {
        let t0 = Instant::now();
        let mut ritmos = Ritmos::default();
        let mut mira = |seg: f64, totales| {
            let ahora = t0 + Duration::from_secs_f64(seg);
            ritmos.de("a", [("uno", totales)].into_iter(), ahora)[0]
        };
        assert_eq!(mira(0.0, [900 * MB, 40 * MB]), None, "aún no se sabe");
        assert_eq!(mira(1.0, [902 * MB, 40 * MB]), Some([2 * MB, 0]));
        // Preguntado dos veces seguidas no sale un disparate.
        assert_eq!(mira(1.01, [903 * MB, 40 * MB]), Some([2 * MB, 0]));
        for i in 2..=8 {
            mira(f64::from(i), [902 * MB, 40 * MB]);
        }
        assert_eq!(mira(9.0, [902 * MB, 40 * MB]), Some([0, 0]), "ha parado");
        // Vuelve a conectar y cuenta de cero, o hacía mucho que no se miraba.
        assert_eq!(mira(10.0, [MB, 0]), None);
        assert_eq!(mira(11.0, [2 * MB, MB]), Some([MB, MB]));
        assert_eq!(mira(60.0, [500 * MB, MB]), None);
    }

    #[test]
    fn cada_uno_lo_suyo_y_de_quien_se_va_no_queda_nada() {
        let t0 = Instant::now();
        let seg = |n| t0 + Duration::from_secs(n);
        let mut ritmos = Ritmos::default();
        let dos = |a, b| [("uno", [a, 0]), ("dos", [b, 0])].into_iter();
        ritmos.de("a", dos(0, 0), seg(0));
        ritmos.de("b", [("uno", [7 * MB, 0])].into_iter(), seg(0));
        assert_eq!(
            ritmos.de("a", dos(MB, 3 * MB), seg(1)),
            [Some([MB, 0]), Some([3 * MB, 0])]
        );
        assert_eq!(
            ritmos
                .de("a", [("dos", [3 * MB, 0])].into_iter(), seg(2))
                .len(),
            1
        );
        assert_eq!(ritmos.0["a"].1.len(), 1);
        // El que se dejó de mirar tampoco.
        ritmos.de("a", std::iter::empty(), seg(30));
        assert_eq!(ritmos.0.keys().collect::<Vec<_>>(), ["a"]);
    }
}
