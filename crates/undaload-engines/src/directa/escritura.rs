//! Si lo que frena una descarga es el disco: se compara lo que se espera a que llegue algo con lo que se espera a que
//! quede escrito. Con un disco que no da abasto, lo que llega ya está esperando y casi todo el rato se va en escribir.

use std::time::{Duration, Instant};

use super::{Directas, bloquear};

/// Cada cuánto se echan las cuentas.
const RATO: Duration = Duration::from_secs(5);
/// Sin noticias en este tiempo, lo de antes ya no dice nada.
const CADUCA: Duration = Duration::from_secs(15);
/// La parte del rato que tiene que irse en escribir.
const PARTE: f64 = 0.6;

/// En qué se le va el tiempo a una descarga.
#[derive(Debug)]
pub(super) struct Escritura {
    desde: Instant,
    red: Duration,
    disco: Duration,
    /// Cuándo se vio por última vez que era el disco.
    frena: Option<Instant>,
}

impl Escritura {
    fn nueva(ahora: Instant) -> Self {
        Self {
            desde: ahora,
            red: Duration::ZERO,
            disco: Duration::ZERO,
            frena: None,
        }
    }

    fn anotar(&mut self, red: Duration, disco: Duration, ahora: Instant) {
        self.red += red;
        self.disco += disco;
        if ahora.duration_since(self.desde) < RATO {
            return;
        }
        let todo = (self.red + self.disco).as_secs_f64();
        let frena = todo > 1.0 && self.disco.as_secs_f64() > todo * PARTE;
        *self = Self {
            frena: frena.then_some(ahora),
            ..Self::nueva(ahora)
        };
    }

    fn frena(&self, ahora: Instant) -> bool {
        self.frena
            .is_some_and(|cuando| ahora.duration_since(cuando) < CADUCA)
    }
}

impl Directas {
    /// Lo que ha esperado una de sus conexiones a la red y al disco desde la última vez.
    pub(super) fn anotar_escritura(&self, id: &str, red: Duration, disco: Duration) {
        let ahora = Instant::now();
        bloquear(&self.inner.escrituras)
            .entry(id.to_owned())
            .or_insert_with(|| Escritura::nueva(ahora))
            .anotar(red, disco, ahora);
    }

    pub(super) fn olvidar_escritura(&self, id: &str) {
        bloquear(&self.inner.escrituras).remove(id);
    }

    /// ¿Va ahora al paso del disco, y no al de la conexión?
    #[must_use]
    pub fn frena_el_disco(&self, id: &str) -> bool {
        bloquear(&self.inner.escrituras)
            .get(id)
            .is_some_and(|e| e.frena(Instant::now()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn solo_es_el_disco_si_casi_todo_el_rato_se_va_en_escribir() {
        let inicio = Instant::now();
        let ms = Duration::from_millis;
        let tras = |red: u64, disco: u64| {
            let mut e = Escritura::nueva(inicio);
            // Seis segundos, de décima en décima.
            for i in 1..=60 {
                e.anotar(ms(red), ms(disco), inicio + ms(100 * i));
            }
            e
        };
        let ahora = inicio + ms(6000);
        assert!(tras(10, 90).frena(ahora));
        assert!(!tras(90, 10).frena(ahora), "espera a la red");
        assert!(!tras(50, 50).frena(ahora), "van a la par");
        assert!(!tras(0, 1).frena(ahora), "casi no ha escrito nada");
        assert!(!tras(10, 90).frena(ahora + CADUCA), "eso fue antes");
        let mut e = tras(10, 90);
        for i in 61..=120 {
            e.anotar(ms(95), ms(5), inicio + ms(100 * i));
        }
        assert!(!e.frena(inicio + ms(12_000)), "ya no");
    }
}
