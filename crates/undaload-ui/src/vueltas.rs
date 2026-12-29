//! Tapada, minimizada u oculta, Rune no compone: lo que cambia espera a que la ventana se vea. Pero si en ese rato llega
//! una letra que faltaba (chino, un emoji), pide un fotograma, se lo salta por estar tapada y lo vuelve a pedir en la
//! vuelta siguiente, sin parar: un núcleo entero hasta que se destape (anomalyco/rune#12008).
//!
//! Con una entrada pendiente sí compone, sin pintar. Así que, si las vueltas no paran, se le manda una que nadie oye y
//! se pone al día. Si ni así, se le hace esperar.

use std::time::{Duration, Instant};

use rune::{Key, KeyEvent, Modifier, Mods, Tx};

/// Tapada, la app da unas decenas de vueltas por segundo con todo en marcha. Estas en tan poco no son de trabajar.
const MUCHAS: u32 = 20;
const EN: Duration = Duration::from_millis(100);
/// Lo que se espera en cada una si no hay otra forma de pararlas.
const PAUSA: Duration = Duration::from_millis(20);

/// Las vueltas que se han dado con la ventana sin ver.
#[derive(Debug, Default)]
pub(crate) struct Vueltas {
    desde: Option<Instant>,
    cuantas: u32,
    /// Ya se le ha pedido que componga y aún no han parado.
    pedido: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Toca {
    Nada,
    Componer,
    Esperar,
}

impl Vueltas {
    fn otra(&mut self, ahora: Instant) -> Toca {
        if self.desde.is_none_or(|d| ahora.duration_since(d) >= EN) {
            // Un rato entero sin que fueran muchas: han parado.
            self.pedido &= self.cuantas >= MUCHAS;
            self.desde = Some(ahora);
            self.cuantas = 0;
        }
        self.cuantas += 1;
        match (self.cuantas >= MUCHAS, self.pedido) {
            (false, _) => Toca::Nada,
            (true, false) => {
                self.pedido = true;
                self.desde = Some(ahora);
                self.cuantas = 0;
                Toca::Componer
            }
            (true, true) => Toca::Esperar,
        }
    }

    /// Una vuelta de la app. `otra_ventana`: hay otra a la vista, que lleva este mismo hilo y no se puede hacer esperar.
    pub(crate) fn vuelta(&mut self, otra_ventana: bool, tx: &mut Tx) {
        if tx.window_visible() {
            *self = Self::default();
            return;
        }
        match self.otra(Instant::now()) {
            Toca::Nada => {}
            // Soltar una mayúscula: Rune solo se la da a quien pide oír esas teclas, y aquí no la pide nadie. No mueve
            // el foco ni hace que se vea.
            Toca::Componer => tx.send_key(KeyEvent {
                key: Key::Modifier {
                    modifier: Modifier::ShiftLeft,
                    pressed: false,
                },
                mods: Mods::default(),
            }),
            Toca::Esperar if otra_ventana => {}
            Toca::Esperar => std::thread::sleep(PAUSA),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::{Pantalla, State};

    #[test]
    fn pide_componer_una_vez_y_solo_espera_si_no_basta() {
        let ya = Instant::now();
        let en = |ms: u64| ya + Duration::from_millis(ms);
        let mut v = Vueltas::default();
        // Lo de siempre, con todo en marcha: 40 por segundo.
        assert!((0..200).all(|n| v.otra(en(n * 25)) == Toca::Nada));
        let luego = |v: &mut Vueltas, desde: u64, n: u32| -> Vec<Toca> {
            let todas = (0..n).map(|_| v.otra(en(desde)));
            todas.filter(|t| *t != Toca::Nada).collect()
        };
        assert_eq!(luego(&mut v, 6_000, 30), [Toca::Componer]);
        // Ha parado; mucho después vuelve a pasar.
        assert_eq!(luego(&mut v, 6_200, 2), []);
        assert_eq!(luego(&mut v, 6_400, 2), []);
        assert_eq!(luego(&mut v, 9_000, 30), [Toca::Componer]);
        // No ha parado: se le hace esperar.
        assert_eq!(luego(&mut v, 9_001, 12), [Toca::Esperar; 3]);
    }

    /// Lo que hace Rune en cada vuelta con la ventana tapada (`about_to_wait_in_turn` y `covered_frame`).
    fn tapada(rt: &mut rune::Runtime<State>, vueltas: usize) -> usize {
        rt.set_live_visible(false);
        (0..vueltas)
            .take_while(|_| {
                let pide = rt.core_mut().follow_font_families();
                if pide {
                    rt.covered_wake();
                }
                pide
            })
            .count()
    }

    #[test]
    fn una_letra_que_llega_con_la_ventana_tapada_no_la_deja_dando_vueltas() {
        let mut rt = crate::app_aislada().headless_runtime((1120.0, 740.0), rune::Env::default());
        rt.update(|s, _| s.pantalla = Pantalla::Descargas);
        for _ in 0..30 {
            rt.frame(1.0 / 60.0);
        }
        assert_eq!(tapada(&mut rt, 500), 0, "sin nada nuevo no da ninguna");
        let ver = |rt: &rune::Runtime<State>| {
            let vistos = rt.elements();
            let vistos = vistos.iter().map(|e| (e.path.to_string(), e.focus_visible));
            vistos.collect::<Vec<_>>()
        };
        let antes = ver(&rt);
        // Como cuando llega: cambia con qué se escribe, y no se ha vuelto a componer.
        rt.core_mut()
            .set_script_fallback(*b"Hani", Some("PingFang SC"));
        let dadas = tapada(&mut rt, 5_000);
        assert!((1..100).contains(&dadas), "ha dado {dadas}");
        assert_eq!(ver(&rt), antes, "no se nota nada");
        rt.core_mut().set_script_fallback(*b"Hani", None);
    }
}
