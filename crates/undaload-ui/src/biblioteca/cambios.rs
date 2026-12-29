//! Quién manda cuando se cruzan: lo que la persona acaba de cambiar o un índice que se empezó a leer antes. Lo que
//! cambia se ve en el acto y se escribe por detrás, así que esa lectura llega después trayendo lo de antes; ponerla
//! repondría lo que se acaba de deshacer. Cada cambio lleva su número y cada índice, hasta cuál lo tenía escrito.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use undaload_engines::manager::EngineManager;

use super::acciones::Vuelta;
use super::obras::Saber;
use super::obrero::{Indice, Obrero};
use crate::state::State;

/// Lo que se ha cambiado y lo que ya está escrito.
#[derive(Debug, Default)]
pub struct Cambios {
    /// El último, lo haya hecho la persona o la app sola.
    ultimo: u64,
    /// El último de la persona: sin él, un índice no vale.
    suyo: u64,
    /// Hasta cuál está ya en la base. Lo lee el obrero antes de leer el índice.
    escrito: Escrito,
    /// Con qué cambio se apuntó cada obra, mientras algún índice pueda no tenerlo.
    obras: HashMap<String, u64>,
    /// Lo que traía la primera lectura, si no valió: las demás ya no lo traen.
    de_abrir: Option<(Vec<Vuelta>, Vec<i64>)>,
}

/// Hasta qué cambio está escrito, para mirarlo desde otro hilo.
#[derive(Clone, Debug, Default)]
pub(crate) struct Escrito(Arc<AtomicU64>);

impl Escrito {
    pub(super) fn hasta(&self) -> u64 {
        self.0.load(Ordering::Acquire)
    }
}

impl Cambios {
    pub(super) fn escrito(&self) -> Escrito {
        self.escrito.clone()
    }
}

/// Escribe por detrás algo que la persona ha cambiado y que ya se ve. `despues` es lo que se le pide al obrero cuando
/// ya está en la base.
pub(super) fn escribir(
    s: &mut State,
    hacer: impl FnOnce(&EngineManager) + Send + 'static,
    despues: impl FnOnce(&Obrero) + Send + 'static,
) {
    s.biblioteca.cambios.suyo = s.biblioteca.cambios.ultimo + 1;
    en_fila(s, hacer, despues);
}

/// Escribe lo que se apunta de una obra. `sola` es que lo ha averiguado la app: el índice que se estuviera leyendo vale
/// para todo lo demás, y descartarlo cada vez dejaría la lista sin poner al día mientras se averiguan mil.
pub(super) fn escribir_obra(
    s: &mut State,
    clave: &str,
    sola: bool,
    hacer: impl FnOnce(&EngineManager) + Send + 'static,
) {
    let c = &mut s.biblioteca.cambios;
    c.obras.insert(clave.to_owned(), c.ultimo + 1);
    if sola {
        en_fila(s, hacer, |_| {});
    } else {
        escribir(s, hacer, |_| {});
    }
}

/// Lo mismo con muchas obras a la vez, dichas por la persona.
pub(super) fn escribir_obras(
    s: &mut State,
    claves: impl Iterator<Item = String>,
    hacer: impl FnOnce(&EngineManager) + Send + 'static,
) {
    let c = &mut s.biblioteca.cambios;
    let cual = c.ultimo + 1;
    c.obras.extend(claves.map(|clave| (clave, cual)));
    escribir(s, hacer, |_| {});
}

fn en_fila(
    s: &mut State,
    hacer: impl FnOnce(&EngineManager) + Send + 'static,
    despues: impl FnOnce(&Obrero) + Send + 'static,
) {
    let c = &mut s.biblioteca.cambios;
    c.ultimo += 1;
    let (cual, escrito) = (c.ultimo, c.escrito());
    let (motores, obrero) = (s.entorno.motores(), s.biblioteca.obrero.clone());
    s.entorno.en_fila(move || {
        hacer(&motores);
        // Aunque no se haya podido: lo que diga la base es entonces lo que hay.
        escrito.0.store(cual, Ordering::Release);
        if let Some(obrero) = obrero {
            despues(&obrero);
        }
    });
}

/// El índice que llega, si ya tiene lo que ha cambiado la persona. Si no, se pide otro para cuando esté escrito.
pub(super) fn si_vale(s: &mut State, mut indice: Box<Indice>) -> Option<Box<Indice>> {
    let c = &mut s.biblioteca.cambios;
    if indice.hasta < c.suyo {
        if indice.vueltas_nuevas {
            c.de_abrir = Some((indice.vueltas, indice.llevados));
        }
        if let Some(obrero) = s.biblioteca.obrero.clone() {
            s.entorno.en_fila(move || obrero.releer());
        }
        return None;
    }
    if let Some((vueltas, llevados)) = c.de_abrir.take()
        && !indice.vueltas_nuevas
    {
        (indice.vueltas, indice.llevados) = (vueltas, llevados);
        indice.vueltas_nuevas = true;
    }
    Some(indice)
}

/// Pone lo leído de las obras, menos lo que se haya apuntado después de leerlo.
pub(super) fn poner_saber(s: &mut State, hasta: u64, mut leido: Saber) {
    let b = &mut s.biblioteca;
    b.cambios.obras.retain(|_, cual| *cual > hasta);
    let saber = Arc::make_mut(&mut b.saber);
    for clave in b.cambios.obras.keys() {
        leido.averiguadas.remove(clave);
        match saber.apuntadas.remove(clave) {
            Some(a) => leido.apuntadas.insert(clave.clone(), a),
            None => leido.apuntadas.remove(clave),
        };
    }
    saber.poner(leido);
}

/// Lo que se podía deshacer al cerrar la app va debajo de lo hecho en esta.
pub(super) fn poner_vueltas(vueltas: &mut Vec<Vuelta>, de_antes: Vec<Vuelta>) {
    let ultimo = de_antes.iter().flat_map(Vuelta::apuntes).max().copied();
    let de_ahora = std::mem::replace(vueltas, de_antes);
    vueltas.extend(de_ahora.into_iter().filter(|v| {
        let suyos = v.apuntes();
        suyos.is_empty() || suyos.iter().any(|a| Some(*a) > ultimo)
    }));
}
