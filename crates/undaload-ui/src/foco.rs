//! A dónde va el teclado cuando desaparece lo que se acaba de pulsar.
//!
//! De lo que se quita dentro de lo que se ve se encarga Rune: pasa a lo que queda en su sitio. Aquí va lo que él no puede
//! saber: que se ha cambiado de sección, donde lo que haya quedado en su sitio no tiene nada que ver, y que un cuadro se ha
//! cerrado y ya no está el botón que lo abrió. Entonces va a lo más cercano que haya, y nunca al principio de la app.

use std::cell::{Cell, RefCell};
use std::time::Duration;

use rune::{Key, KeyEvent, Tx};

use crate::state::State;

/// Lo que se espera a que alguien pida el foco para lo suyo.
const ESPERA: f64 = 0.25;
/// Lo que se le da a cada sitio para que lo coja antes de probar con el que lo envuelve.
const PASO: f64 = 0.05;

#[derive(Debug, Default)]
pub struct Foco {
    /// Lo que se está viendo en el panel.
    vista: RefCell<String>,
    /// Acaba de cambiar.
    cambia: Cell<bool>,
    /// Lo último que se pulsó con el teclado, por su camino.
    pulsado: RefCell<Option<String>>,
    /// Sigue estando.
    sigue: Cell<bool>,
    /// Los sitios que lo envolvían, del más cercano al más lejano, y cuándo se prueba con el siguiente.
    buscando: RefCell<Option<(Vec<String>, f64)>>,
}

impl Foco {
    /// Lo que se ve ahora en el panel, y si aún está lo que se pulsó. Dice si acaba de cambiar de sitio.
    pub(crate) fn ver(&self, vista: &str, esta: impl Fn(&str) -> bool) -> bool {
        if *self.vista.borrow() != vista {
            let antes = self.vista.replace(vista.to_owned());
            self.cambia.set(!antes.is_empty());
        }
        let pulsado = self.pulsado.borrow();
        self.sigue.set(pulsado.as_deref().is_some_and(esta));
        self.cambia.get()
    }

    /// El ratón manda: donde se quede el foco es cosa suya.
    pub(crate) fn olvidar(&self) {
        *self.pulsado.borrow_mut() = None;
        *self.buscando.borrow_mut() = None;
    }
}

/// Lo que tapa la ventana tiene su propio foco, y lo que hay debajo espera.
fn tapado(s: &State) -> bool {
    s.dialogo.is_some() || s.menus.abierto.is_some() || crate::vista::tapada(s)
}

/// Antes de que la tecla llegue a nadie. No se queda con ninguna.
pub(crate) fn tecla(s: &State, ev: &KeyEvent, tx: &mut Tx) {
    // Lo que se pulsa dentro de un cuadro no es a donde hay que volver.
    if tapado(s) {
        return;
    }
    let pulsa = matches!(&ev.key, Key::Enter) || matches!(&ev.key, Key::Text(t) if t == " ");
    *s.del_foco.buscando.borrow_mut() = None;
    *s.del_foco.pulsado.borrow_mut() = tx.focused_path().filter(|_| pulsa).map(str::to_owned);
    if pulsa {
        tx.request_poll();
    }
}

/// Si se ha perdido, lo lleva a lo más cercano.
pub(crate) fn latir(s: &State, ahora: f64, tx: &mut Tx) {
    let f = &s.del_foco;
    f.cambia.set(false);
    if tapado(s) {
        *f.buscando.borrow_mut() = None;
        return;
    }
    if tx.focused_path().is_some() {
        *f.buscando.borrow_mut() = None;
        return;
    }
    if f.buscando.borrow().is_none() {
        // Sigue ahí: se le ha quitado el foco a propósito.
        if f.sigue.get() {
            return;
        }
        let Some(pulsado) = f.pulsado.take() else {
            return;
        };
        *f.buscando.borrow_mut() = Some((los_que_lo_envuelven(&pulsado), ahora + ESPERA));
    }
    let mut buscando = f.buscando.borrow_mut();
    let Some((sitios, cuando)) = &mut *buscando else {
        return;
    };
    if ahora >= *cuando {
        if sitios.is_empty() {
            *buscando = None;
            return;
        }
        tx.focus_next_in(sitios.remove(0), true);
        *cuando = ahora + PASO;
    }
    tx.wake_after(Duration::from_secs_f64((*cuando - ahora).max(0.0)));
}

/// «a/b/c» estaba en «a/b», y ese en «a».
fn los_que_lo_envuelven(camino: &str) -> Vec<String> {
    let cortes: Vec<usize> = camino.match_indices('/').map(|(i, _)| i).collect();
    (cortes.into_iter().rev())
        .map(|i| camino[..i].to_owned())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn se_busca_del_sitio_mas_cercano_al_mas_lejano() {
        assert_eq!(los_que_lo_envuelven("a/b/c"), ["a/b", "a"]);
        assert!(los_que_lo_envuelven("a").is_empty());
    }

    #[test]
    fn se_nota_cuando_cambia_lo_que_se_ve_y_no_la_primera_vez() {
        let f = Foco::default();
        assert!(!f.ver("pantalla-Buscar-portada", |_| true));
        assert!(!f.ver("pantalla-Buscar-portada", |_| true));
        assert!(f.ver("pantalla-Ajustes-lista", |_| true));
        // Hasta que se mira, sigue recién cambiado: una misma vista se puede montar dos veces.
        assert!(f.ver("pantalla-Ajustes-lista", |_| true));
    }
}
