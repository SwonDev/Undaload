//! Una base que se abre la primera vez que se usa, y en el hilo que la usa. Abrirla crea o repasa sus archivos y espera al disco,
//! que con el Mac cargado puede ser mucho: la ventana solo la pasa a quien va a leerla.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

use undaload_engines::Result;

#[derive(Debug)]
pub(crate) struct Perezosa<T> {
    /// Sin ruta, en la memoria: las pruebas no tienen dónde guardar nada.
    ruta: Option<PathBuf>,
    abrir: fn(Option<&Path>) -> Result<T>,
    /// Cómo se llama en el diario.
    nombre: &'static str,
    abierta: OnceLock<Arc<T>>,
    /// Dos que la piden a la vez no la abren dos veces.
    turno: Mutex<()>,
}

impl<T> Perezosa<T> {
    pub(crate) fn nueva(
        nombre: &'static str,
        ruta: Option<PathBuf>,
        abrir: fn(Option<&Path>) -> Result<T>,
    ) -> Arc<Self> {
        Arc::new(Self {
            ruta,
            abrir,
            nombre,
            abierta: OnceLock::new(),
            turno: Mutex::new(()),
        })
    }

    /// La base, abriéndola si hace falta. Si no se puede queda en el diario, y se vuelve a probar la próxima vez.
    ///
    /// Espera al disco: nunca desde el hilo de la ventana.
    pub(crate) fn usar(&self) -> Option<Arc<T>> {
        if let Some(ya) = self.abierta.get() {
            return Some(Arc::clone(ya));
        }
        let _turno = self.turno.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(ya) = self.abierta.get() {
            return Some(Arc::clone(ya));
        }
        match (self.abrir)(self.ruta.as_deref()) {
            Ok(base) => Some(Arc::clone(self.abierta.get_or_init(|| Arc::new(base)))),
            Err(e) => {
                undaload_sistema::diario::anotar(self.nombre, e);
                None
            }
        }
    }

    /// Una que ya está abierta.
    #[cfg(test)]
    pub(crate) fn ya(base: Arc<T>) -> Arc<Self> {
        Arc::new(Self {
            ruta: None,
            abrir: |_| unreachable!("ya está abierta"),
            nombre: "de prueba",
            abierta: OnceLock::from(base),
            turno: Mutex::new(()),
        })
    }

    #[cfg(test)]
    pub(crate) fn esta_abierta(&self) -> bool {
        self.abierta.get().is_some()
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;

    #[test]
    fn se_abre_al_usarla_y_una_sola_vez() {
        static VECES: AtomicUsize = AtomicUsize::new(0);
        let base = Perezosa::nueva("prueba", None, |_| Ok(VECES.fetch_add(1, Ordering::SeqCst)));
        assert_eq!(VECES.load(Ordering::SeqCst), 0);
        assert!(!base.esta_abierta());
        std::thread::scope(|hilos| {
            for _ in 0..4 {
                hilos.spawn(|| assert_eq!(base.usar().as_deref(), Some(&0)));
            }
        });
        assert_eq!(VECES.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn si_no_se_puede_se_vuelve_a_probar() {
        static VECES: AtomicUsize = AtomicUsize::new(0);
        let base = Perezosa::nueva("prueba", None, |_| {
            match VECES.fetch_add(1, Ordering::SeqCst) {
                0 => Err(std::io::Error::other("el disco no contesta").into()),
                n => Ok(n),
            }
        });
        assert_eq!(base.usar(), None);
        assert_eq!(base.usar().as_deref(), Some(&1));
    }
}
