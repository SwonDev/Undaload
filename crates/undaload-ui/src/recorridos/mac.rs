//! Lo que en un recorrido hace macOS: enseña los avisos, los pulsa y dice cuánto queda en el disco.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, PoisonError};

use rune_notify::Click;

use crate::avisos_del_mac::AvisoDelMac;

/// Un aviso tal como se le da a macOS.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Avisado {
    pub(crate) id: String,
    pub(crate) titulo: String,
    pub(crate) cuerpo: String,
    /// Lo que devuelve al pulsarlo.
    info: Vec<(String, String)>,
}

type Atiende = Box<dyn Fn(Click) + Send + Sync>;

static AVISOS: Mutex<Vec<Avisado>> = Mutex::new(Vec::new());
static ATIENDE: Mutex<Option<Atiende>> = Mutex::new(None);
static QUEDA: Mutex<Option<u64>> = Mutex::new(None);
static SIN_WIFI: AtomicBool = AtomicBool::new(false);

fn abrir<T>(de: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    de.lock().unwrap_or_else(PoisonError::into_inner)
}

pub(crate) fn avisado(aviso: &AvisoDelMac) {
    abrir(&AVISOS).push(Avisado {
        id: aviso.id.clone(),
        titulo: aviso.titulo.clone(),
        cuerpo: aviso.cuerpo.clone(),
        info: aviso.lo_que_vuelve(),
    });
}

/// Los que ha mandado la app hasta ahora.
pub(crate) fn avisos() -> Vec<Avisado> {
    abrir(&AVISOS).clone()
}

pub(crate) fn atender_avisos(hacer: impl Fn(Click) + Send + Sync + 'static) {
    *abrir(&ATIENDE) = Some(Box::new(hacer));
}

/// La persona pulsa uno de los que hay. Contesta en otro hilo, como macOS.
pub(super) fn pulsar(id: &str) {
    let suyo = avisos().into_iter().rfind(|a| a.id == id);
    let clic = Click {
        id: id.to_owned(),
        info: suyo.expect("ese aviso no se ha mandado").info,
    };
    std::thread::scope(|hilo| {
        hilo.spawn(|| {
            let atiende = abrir(&ATIENDE);
            atiende.as_ref().expect("nadie atiende los avisos")(clic);
        });
    });
}

/// Desde ahora queda eso en el disco, o lo que de verdad quede.
pub(super) fn queda_en_el_disco(bytes: Option<u64>) {
    *abrir(&QUEDA) = bytes;
}

pub(crate) fn disco_lleno() -> Option<u64> {
    *abrir(&QUEDA)
}

/// Se va la wifi, o vuelve.
pub(super) fn sin_wifi(si: bool) {
    SIN_WIFI.store(si, Ordering::Relaxed);
}

/// Las redes de casa: como mucho, la de dentro de este Mac.
pub(crate) fn redes_de_casa() -> Vec<undaload_casa::Red> {
    let hay = !SIN_WIFI.load(Ordering::Relaxed);
    Vec::from_iter(hay.then(undaload_casa::Red::propia))
}
