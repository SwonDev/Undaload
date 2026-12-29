//! Soltar lo que la app guarda por si acaso cuando nadie la está mirando.
//!
//! Lo que más ocupa son las imágenes abiertas y lo que han contestado las fuentes. Todo está en el disco o se puede volver
//! a leer: al ocultarla, y al rato de buscar, se queda con lo que se ve.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use tokio::runtime::Handle;

/// Al ocultarla: si solo se cambia de ventana un momento, nada.
pub(crate) const AL_OCULTARSE: Duration = Duration::from_secs(10);
/// Sin buscar otra cosa, lo guardado de las fuentes ya no vale: caduca a los cinco minutos.
pub(crate) const LO_GUARDADO: Duration = Duration::from_secs(5 * 60 + 15);

/// Los encargos de una clase. Vale el último: buscar tres veces seguidas no lo hace tres veces.
#[derive(Clone, Debug, Default)]
pub(crate) struct Encargo(Arc<AtomicU64>);

impl Encargo {
    /// Dentro de ese rato hace eso, en otro hilo.
    pub(crate) fn para_dentro_de(
        &self,
        espera: Duration,
        donde: &Handle,
        hacer: impl FnOnce() + Send + 'static,
    ) {
        let mio = self.0.fetch_add(1, Ordering::AcqRel) + 1;
        let cuenta = Arc::clone(&self.0);
        donde.spawn(async move {
            tokio::time::sleep(espera).await;
            if cuenta.load(Ordering::Acquire) != mio {
                return;
            }
            let _ = tokio::task::spawn_blocking(hacer).await;
        });
    }

    /// El que hubiera ya no hace falta.
    pub(crate) fn dejar(&self) {
        self.0.fetch_add(1, Ordering::AcqRel);
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn de_varios_encargos_se_hace_el_ultimo() {
        const ESPERA: Duration = Duration::from_millis(60);
        let runtime = tokio::runtime::Runtime::new().expect("runtime");
        let hechos = Arc::new(AtomicU64::new(0));
        let encargo = Encargo::default();
        let pedir = |cuanto: u64| {
            let suyos = Arc::clone(&hechos);
            encargo.para_dentro_de(ESPERA, runtime.handle(), move || {
                suyos.fetch_add(cuanto, Ordering::AcqRel);
            });
        };
        pedir(1);
        pedir(10);
        let empieza = std::time::Instant::now();
        while hechos.load(Ordering::Acquire) == 0 {
            assert!(empieza.elapsed() < Duration::from_secs(20), "no llega");
            std::thread::sleep(Duration::from_millis(5));
        }
        std::thread::sleep(ESPERA * 3);
        assert_eq!(hechos.swap(0, Ordering::AcqRel), 10);
        // Se vuelve a ver antes de tiempo: ya no hace falta.
        pedir(1);
        encargo.dejar();
        std::thread::sleep(ESPERA * 5);
        assert_eq!(hechos.load(Ordering::Acquire), 0);
    }

    /// macOS 27 se queda lo grande ya soltado por si hace falta otra vez: con cien portadas cerradas, la app seguía contando
    /// sus 240 MB. Con esta variable lo recoge, y tiene que estar puesta antes de abrirla. No está documentada: si un día
    /// deja de valer, todo vuelve a ser como antes. En Rune es la incidencia 12072.
    #[test]
    fn la_app_se_abre_sin_guardar_lo_grande_que_suelta() {
        let montar = include_str!("../../../scripts/bundle.sh");
        assert!(montar.contains("Add :LSEnvironment:MallocLargeCache string 0"));
    }
}
