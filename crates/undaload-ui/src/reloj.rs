//! Los despertares que se vuelven a pedir en cada vuelta. `Tx::wake_after` no sustituye al anterior: si una vuelta
//! llega por otro motivo, el suyo se suma y desde entonces hay dos cadenas que se renuevan solas, y luego tres. Con
//! el agua a 33 ms eso eran 60 fotogramas por segundo, para siempre. Con nombre, cada uno tiene uno solo.

use std::time::Duration;

use rune::{Tx, WakeKey};

/// Quién quiere que se le despierte.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Reloj {
    Agua,
    Compilando,
    MarDeMusica,
    Capitulo,
    Dormir,
    Panel,
    AguaDelPanel,
    Actualizar,
    Permiso,
    Abriendo,
    /// Mirar si ya está puesta la versión nueva.
    Poniendose,
    PorApagar,
    Yendose,
    TeleEnCalma,
    MirarLaTele,
    Tamano,
    CuentaAtras,
    EnLinea,
    Mando,
    Previa,
    Examen,
    Voz,
    Rendija,
    Hojear,
    FilaQuieta,
    Ficha,
    Parar,
    Cita,
}

impl Reloj {
    /// Pide una vuelta dentro de `cuanto`, en lugar de la que tuviera pedida.
    pub(crate) fn en(self, tx: &mut Tx, cuanto: Duration) {
        tx.wake_after_key(WakeKey::new(self as u64), cuanto);
    }
}
