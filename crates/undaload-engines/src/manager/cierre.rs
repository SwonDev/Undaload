//! Cerrar la app con cosas en marcha.

use std::sync::atomic::Ordering;

use super::EngineManager;
use crate::rqbit::RED_POR_ELEGIR;

impl EngineManager {
    /// Para todos los motores a la vez y guarda por dónde iba cada uno: al abrir de nuevo siguen solos.
    /// Desde que se llama no se arranca nada más.
    ///
    /// Avisa a los procesos y espera a que se cierren, sin límite propio: lo pone quien llama.
    pub async fn cerrar(&self) {
        tokio::join!(self.guardar_y_parar(), self.cerrar_procesos());
    }

    /// Para los torrents y las directas y espera a que conste en el disco lo que han bajado. Con un disco
    /// lento puede tardar: lo que no llegue a guardarse se volverá a comprobar o a bajar.
    pub async fn guardar_y_parar(&self) {
        self.inner.cerrando.store(true, Ordering::Release);
        let directas = async {
            if let Some(directas) = self.directas_instancia() {
                directas.cerrar().await;
            }
        };
        let torrents = async {
            // Quien la estuviera abriendo termina antes; quien venga detrás ya no abre otra.
            let _init = self.inner.rqbit_init.lock().await;
            let motor = self.inner.rqbit_cache.write().await.take();
            self.guardar_i2p(None);
            if let Some(motor) = motor {
                self.apuntar_la_gente(&motor, None);
                motor.cerrar().await;
                // Ya está todo guardado. Soltar la sesión para el hilo un segundo, y la app tiene los
                // justos para cerrarse.
                let asa = tokio::runtime::Handle::current();
                std::thread::spawn(move || {
                    let _dentro = asa.enter();
                    drop(motor);
                });
            }
        };
        tokio::join!(torrents, directas, self.cerrar_publicas());
    }

    /// Cierra los programas que lanzó la app y los puertos que abrió en el router.
    pub async fn cerrar_procesos(&self) {
        self.inner.cerrando.store(true, Ordering::Release);
        let videos = async {
            if let Some(videos) = self.videos_instancia() {
                videos.cerrar().await;
            }
        };
        let puertos = async {
            if let Some(mapeo) = self.inner.amule_mapeo.lock().await.take() {
                mapeo.cerrar().await;
            }
        };
        let ed2k = async {
            *self.inner.amule_cliente.lock().await = None;
            if let Some(mut amule) = self.inner.amule_propio.lock().await.take() {
                amule.detener().await;
            }
        };
        tokio::join!(videos, puertos, ed2k);
    }

    /// ¿Se puede abrir ahora la sesión de torrents? No al cerrar, ni sin saber por qué red.
    pub(super) fn exigir_salida(&self) -> crate::Result<()> {
        self.exigir_abierta()?;
        if self.interfaz_vpn().as_deref() == Some(RED_POR_ELEGIR) {
            return Err("en pausa hasta que elijas si descargas por una VPN".into());
        }
        if self.interfaz_vpn().as_deref() == Some(undaload_sources::net::proxy::SIN_LISTO) {
            return Err("en pausa hasta que se pueda usar el proxy".into());
        }
        Ok(())
    }

    pub(super) fn exigir_abierta(&self) -> crate::Result<()> {
        if self.inner.cerrando.load(Ordering::Acquire) {
            return Err("Undaload se está cerrando".into());
        }
        Ok(())
    }
}
