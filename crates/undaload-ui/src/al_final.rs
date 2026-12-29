//! Dónde está la persona en la charla. Al final, lo nuevo se ve entrar entero. Más arriba, leyendo, no se la mueve: se le
//! dice que hay algo más abajo.

use rune::Tx;

use crate::state::State;
use crate::vista::asistente::principio_de_la_ultima;

/// Qué conversación es, cuántos mensajes lleva y cuánto mide el último: cambia con cada letra que llega.
type Firma = (u64, usize, usize);

#[derive(Debug)]
pub struct AlFinal {
    /// No ha subido a leer. Que la app la haya parado antes del final no cuenta.
    pegada: bool,
    /// Queda algo por debajo de lo que se ve.
    lejos: bool,
    /// Lo que había la última vez que no había subido.
    visto: Firma,
    /// Con qué se la llevó al final por última vez.
    llevada: Firma,
}

impl Default for AlFinal {
    fn default() -> Self {
        Self {
            pegada: true,
            lejos: false,
            visto: Firma::default(),
            llevada: Firma::default(),
        }
    }
}

impl AlFinal {
    /// La charla se ha movido, o ha crecido. Dice si cambia algo de lo que se enseña.
    pub(crate) fn se_mueve(&mut self, queda: bool, la_persona: bool) -> bool {
        let antes = (self.pegada, self.lejos);
        self.lejos = queda;
        if !queda {
            self.pegada = true;
        } else if la_persona {
            self.pegada = false;
        }
        antes != (self.pegada, self.lejos)
    }

    /// Está mirando algo de más arriba, aunque no haya movido la charla: lo ha abierto.
    pub(crate) fn mira_mas_arriba(&mut self) {
        self.pegada = false;
    }

    /// Acaba de escribir, o abre otra conversación: va al final.
    pub(crate) fn vuelve(&mut self) {
        self.pegada = true;
    }
}

fn firma(s: &State) -> Firma {
    let ultimo = s.mensajes.last().map_or(0, |m| m.texto.len());
    (s.mensajes.vuelta(), s.mensajes.len(), ultimo)
}

/// Ha subido a leer, y desde entonces ha llegado algo.
#[must_use]
pub(crate) fn hay_nuevo(s: &State) -> bool {
    let a = &s.al_final;
    !a.pegada && a.lejos && a.visto != firma(s)
}

/// Si no ha subido, lo último se ve, también cuando la app la había parado en el principio de una respuesta larga.
pub(crate) fn latir(s: &mut State, tx: &mut Tx) {
    let ahora = firma(s);
    if s.al_final.visto.0 != ahora.0 {
        s.al_final.vuelve();
    }
    if !s.al_final.pegada {
        return;
    }
    s.al_final.visto = ahora;
    if s.al_final.lejos && s.al_final.llevada != ahora && principio_de_la_ultima(s).is_empty() {
        s.al_final.llevada = ahora;
        tx.scroll_to_bottom("charla");
    }
}
