//! Lo que se está llevando cada navegador con un enlace. Al caducar el enlace, eso es lo único que puede terminar: lo
//! mismo, y el mismo navegador.
//!
//! Se apunta qué partes han salido. Reanudar es seguir desde un sitio al que ya se había llegado; pedir otra cosa, o lo
//! mismo desde el principio, es empezar algo nuevo.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use tokio::sync::Notify;

use crate::Huella;
use crate::vecindad::cogido;

/// Lo que se espera a que se reanude una bajada cortada. Cuenta desde lo último que salió.
pub(super) const VALE_REANUDAR: Duration = Duration::from_secs(2 * 60 * 60);
/// Cuando ha salido todo, lo que puede tardar en llegar lo último.
const YA_ENTERA: Duration = Duration::from_secs(5 * 60);
/// Partes sueltas que se apuntan de una bajada. Un navegador hace una o dos.
const MAX_PARTES: usize = 64;

/// Qué se lleva.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum Cual {
    /// Uno, por su número en la lista.
    Uno(usize),
    /// Todos, en un ZIP.
    Todos,
}

#[derive(Debug)]
struct Bajada {
    /// El de lo que se empezó a dar: si el archivo cambia, ya no es lo mismo.
    sello: String,
    mide: u64,
    /// Lo que ha salido, de dónde a dónde.
    partes: Vec<(u64, u64)>,
    ultima: Instant,
}

impl Bajada {
    fn sale(&mut self, (mut desde, mut hasta): (u64, u64)) {
        self.partes.retain(|&(a, b)| {
            let se_tocan = a <= hasta && desde <= b;
            if se_tocan {
                (desde, hasta) = (desde.min(a), hasta.max(b));
            }
            !se_tocan
        });
        if self.partes.len() < MAX_PARTES {
            self.partes.push((desde, hasta));
        }
    }

    fn salido(&self) -> u64 {
        self.partes.iter().map(|(a, b)| b - a).sum()
    }

    fn entera(&self) -> bool {
        self.partes == [(0, self.mide)]
    }

    /// Hasta cuándo se puede seguir.
    fn hasta(&self) -> Instant {
        self.ultima
            + if self.entera() {
                YA_ENTERA
            } else {
                VALE_REANUDAR
            }
    }
}

#[derive(Debug, Default)]
pub(super) struct Bajadas {
    todas: Mutex<HashMap<(Huella, Cual), Bajada>>,
    /// Avisa de que ha salido algo más, y de que ya no va a salir nada.
    mueve: Arc<Notify>,
}

impl Drop for Bajadas {
    fn drop(&mut self) {
        self.mueve.notify_one();
    }
}

impl Bajadas {
    /// De lo que mide `mide` y tiene ese sello, a ese navegador le ha salido esa parte.
    pub fn apuntar(
        &self,
        de: (Huella, Cual),
        (sello, mide): (&str, u64),
        parte: (u64, u64),
        ahora: Instant,
    ) {
        let mut todas = cogido(&self.todas);
        let suya = todas.entry(de).or_insert_with(|| Bajada {
            sello: sello.to_owned(),
            mide,
            partes: Vec::new(),
            ultima: ahora,
        });
        if suya.sello != sello {
            sello.clone_into(&mut suya.sello);
            suya.mide = mide;
            suya.partes.clear();
        }
        suya.ultima = ahora;
        suya.sale(parte);
        self.mueve.notify_one();
    }

    pub fn al_moverse(&self) -> Arc<Notify> {
        Arc::clone(&self.mueve)
    }

    /// De cada navegador que ha empezado, qué parte se ha llevado de los `son` archivos, que miden `todo`. De cien, y
    /// cien solo si ha salido entero: en el ZIP o de uno en uno.
    pub fn tantos(&self, son: usize, todo: u64) -> Vec<u8> {
        let todas = cogido(&self.todas);
        let quienes: HashSet<Huella> = todas.keys().map(|(de, _)| *de).collect();
        let tanto = |enteros: bool, sale: u64, mide: u64| {
            if enteros {
                return 100;
            }
            let de_cien = u128::from(sale) * 100 / u128::from(mide.max(1));
            u8::try_from(de_cien.min(99)).unwrap_or(99)
        };
        let mut tantos: Vec<u8> = quienes
            .into_iter()
            .map(|quien| {
                let zip = todas.get(&(quien, Cual::Todos));
                let zip = zip.map_or(0, |b| tanto(b.entera(), b.salido(), b.mide));
                let sueltos = todas
                    .iter()
                    .filter(|((de, cual), _)| *de == quien && *cual != Cual::Todos);
                let (enteros, sale) = sueltos.fold((0, 0), |(n, sale), (_, b)| {
                    (n + usize::from(b.entera()), sale + b.salido())
                });
                zip.max(tanto(enteros == son, sale, todo))
            })
            .collect();
        tantos.sort_unstable();
        tantos
    }

    /// ¿Es seguir con lo que ese navegador ya se estaba llevando?
    pub fn es_seguir(&self, de: (Huella, Cual), sello: &str, desde: u64, ahora: Instant) -> bool {
        cogido(&self.todas).get(&de).is_some_and(|b| {
            let llego = |&(a, b): &(u64, u64)| a <= desde && desde <= b;
            desde > 0 && b.sello == sello && ahora < b.hasta() && b.partes.iter().any(llego)
        })
    }

    /// ¿Le queda a ese navegador algo a medias?
    pub fn tiene(&self, quien: Huella, ahora: Instant) -> bool {
        let todas = cogido(&self.todas);
        let mut suyas = todas.iter().filter(|((de, _), _)| *de == quien);
        suyas.any(|(_, b)| ahora < b.hasta())
    }

    /// Navegadores con algo a medias.
    pub fn cuantos(&self, ahora: Instant) -> usize {
        let todas = cogido(&self.todas);
        let quedan = todas.iter().filter(|(_, b)| ahora < b.hasta());
        quedan.map(|((de, _), _)| *de).collect::<HashSet<_>>().len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MIDE: u64 = 1000;

    #[test]
    fn cien_es_que_ha_salido_entero_en_el_zip_o_de_uno_en_uno() {
        let (yo, otro) = (Huella::de_texto("yo"), Huella::de_texto("otro"));
        let (b, ya) = (Bajadas::default(), Instant::now());
        assert!(b.tantos(2, 2 * MIDE).is_empty());
        b.apuntar((yo, Cual::Uno(0)), ("a", MIDE), (0, MIDE), ya);
        assert_eq!(b.tantos(2, 2 * MIDE), [50]);
        b.apuntar((yo, Cual::Uno(1)), ("b", MIDE), (0, MIDE - 1), ya);
        assert_eq!(b.tantos(2, 2 * MIDE), [99], "falta un byte");
        b.apuntar((otro, Cual::Todos), ("z", 3 * MIDE), (0, MIDE), ya);
        assert_eq!(b.tantos(2, 2 * MIDE), [33, 99]);
        b.apuntar((yo, Cual::Uno(1)), ("b", MIDE), (MIDE - 1, MIDE), ya);
        b.apuntar((otro, Cual::Todos), ("z", 3 * MIDE), (MIDE, 3 * MIDE), ya);
        assert_eq!(b.tantos(2, 2 * MIDE), [100, 100]);
        // Vacío: ha salido entero en cuanto se pide.
        let vacio = Bajadas::default();
        vacio.apuntar((yo, Cual::Uno(0)), ("a", 0), (0, 0), ya);
        assert_eq!(vacio.tantos(1, 0), [100]);
    }

    #[test]
    fn solo_sigue_el_mismo_con_lo_mismo_y_desde_donde_iba() {
        let (yo, otro) = (Huella::de_texto("yo"), Huella::de_texto("otro"));
        let (uno, ya) = (Cual::Uno(0), Instant::now());
        let b = Bajadas::default();
        b.apuntar((yo, uno), ("a", MIDE), (0, 0), ya);
        assert!(!b.es_seguir((yo, uno), "a", 1, ya), "no ha salido nada");
        b.apuntar((yo, uno), ("a", MIDE), (0, 400), ya);
        for desde in [1, 399, 400] {
            assert!(b.es_seguir((yo, uno), "a", desde, ya), "{desde}");
        }
        for desde in [0, 401, 999] {
            assert!(!b.es_seguir((yo, uno), "a", desde, ya), "{desde}");
        }
        assert!(!b.es_seguir((otro, uno), "a", 400, ya));
        assert!(!b.es_seguir((yo, Cual::Uno(1)), "a", 400, ya));
        assert!(!b.es_seguir((yo, Cual::Todos), "a", 400, ya));
        assert!(!b.es_seguir((yo, uno), "b", 400, ya), "ha cambiado");
        assert!(b.tiene(yo, ya) && !b.tiene(otro, ya));
        // Las dos horas cuentan desde lo último que salió.
        let luego = ya + VALE_REANUDAR;
        assert!(!b.es_seguir((yo, uno), "a", 400, luego));
        b.apuntar((yo, uno), ("a", MIDE), (400, 500), ya + VALE_REANUDAR / 2);
        assert!(b.es_seguir((yo, uno), "a", 500, luego));
        assert_eq!(b.cuantos(luego), 1);
        assert_eq!(b.cuantos(luego + VALE_REANUDAR), 0);
    }

    #[test]
    fn haber_mirado_el_final_no_es_tenerla_entera() {
        let (yo, ya) = (Huella::de_texto("yo"), Instant::now());
        let de = (yo, Cual::Todos);
        let b = Bajadas::default();
        let pronto = ya + YA_ENTERA;
        // El iPhone pide el final de un vídeo para enseñarlo.
        for parte in [(0, 300), (900, MIDE)] {
            b.apuntar(de, ("a", MIDE), parte, ya);
        }
        assert!(b.tiene(yo, pronto) && !b.es_seguir(de, "a", 600, ya));
        b.apuntar(de, ("a", MIDE), (300, 900), ya);
        assert!(b.tiene(yo, ya) && !b.tiene(yo, pronto), "ya está entera");
        // Con otro sello, de lo de antes no cuenta nada.
        b.apuntar(de, ("b", MIDE), (0, 10), ya);
        assert!(!b.es_seguir(de, "b", 300, ya) && b.es_seguir(de, "b", 10, ya));
        // A trocitos no se llena la memoria.
        for n in 0..10_000 {
            b.apuntar(de, ("b", 1 << 40), (n * 10, n * 10 + 1), ya);
        }
        assert!(cogido(&b.todas)[&de].partes.len() <= MAX_PARTES);
    }
}
