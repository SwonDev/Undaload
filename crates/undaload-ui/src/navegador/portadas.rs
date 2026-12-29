//! Las portadas de puntos de lo marcado, en la página de inicio. Salen del título, así que para enseñarlas no se le
//! pide nada a ninguna web. Se componen una vez y fuera del hilo de la ventana.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

use rune::Waker;
use undaload_sources::Category;

use super::libro;
use crate::estampas::{self, Compuesta, Estampa};

type Llegan = Arc<Mutex<Vec<(u64, Compuesta)>>>;

/// Las que ya están, y las que faltan.
#[derive(Default)]
pub struct Portadas {
    /// Nada mientras se está componiendo.
    hechas: RefCell<HashMap<u64, Option<Estampa>>>,
    faltan: RefCell<Vec<(u64, Category, String)>>,
    llegan: Llegan,
    /// Quien despierta a la ventana cuando llega alguna. Sin él, en las capturas, se componen al pedirlas.
    despertador: Option<Waker>,
}

/// De qué clase es una página. De las de adultos sale la misma para todas.
pub(super) fn clase(url: &str, titulo: &str) -> Category {
    if libro::de_adultos(url, titulo) {
        Category::Adult
    } else {
        Category::Otros
    }
}

impl Portadas {
    pub(super) fn encender(&mut self, despertador: Waker) {
        self.despertador = Some(despertador);
    }

    /// La de un título. Si aún no está, se pide, y mientras se ve su mar.
    pub(super) fn de(&self, clase: Category, titulo: &str) -> Estampa {
        let clave = estampas::clave_de(&estampas::obra(clase, titulo));
        if let Some(hecha) = self.hechas.borrow().get(&clave) {
            return hecha.clone().unwrap_or_else(Estampa::mar);
        }
        let Some(despertar) = &self.despertador else {
            let hecha = Estampa::from(estampas::del_titulo(clase, titulo));
            self.hechas.borrow_mut().insert(clave, Some(hecha.clone()));
            return hecha;
        };
        self.hechas.borrow_mut().insert(clave, None);
        let mut faltan = self.faltan.borrow_mut();
        faltan.push((clave, clase, titulo.to_owned()));
        // Al dibujar no se puede componer: que alguien venga a por ellas.
        if faltan.len() == 1 {
            despertar();
        }
        Estampa::mar()
    }

    /// Encarga las que faltan y recoge las hechas. Dice si ha llegado alguna.
    pub(super) fn latir(&mut self) -> bool {
        let faltan = std::mem::take(self.faltan.get_mut());
        if let Some(despertar) = self.despertador.clone().filter(|_| !faltan.is_empty()) {
            let llegan = self.llegan.clone();
            std::thread::spawn(move || {
                let hechas: Vec<_> = faltan
                    .into_iter()
                    .map(|(clave, clase, titulo)| (clave, estampas::del_titulo(clase, &titulo)))
                    .collect();
                let mut buzon = llegan.lock().unwrap_or_else(PoisonError::into_inner);
                buzon.extend(hechas);
                drop(buzon);
                despertar();
            });
        }
        let llegan =
            std::mem::take(&mut *self.llegan.lock().unwrap_or_else(PoisonError::into_inner));
        let hay = !llegan.is_empty();
        for (clave, hecha) in llegan {
            let suya = Some(Estampa::from(hecha));
            self.hechas.get_mut().insert(clave, suya);
        }
        hay
    }
}

#[cfg(test)]
mod pruebas {
    use std::time::{Duration, Instant};

    use super::*;

    /// En la app se componen aparte: al pedirla sale el mar, y al rato la suya, la misma que en una captura.
    #[test]
    fn se_componen_aparte_y_llegan_una_vez() {
        let puntos = |e: &Estampa| e.puntos.to_rgba().expect("tiene puntos").2;
        let pide = |p: &Portadas| p.de(Category::Otros, "El faro (2019)");
        let mut p = Portadas::default();
        p.encender(Arc::new(|| {}));
        assert_eq!(puntos(&pide(&p)), puntos(&Estampa::mar()));
        let hasta = Instant::now() + Duration::from_secs(20);
        while !p.latir() {
            assert!(Instant::now() < hasta, "no llega");
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(puntos(&pide(&p)), puntos(&pide(&Portadas::default())));
        assert!(p.faltan.borrow().is_empty(), "no se vuelve a pedir");
    }
}
