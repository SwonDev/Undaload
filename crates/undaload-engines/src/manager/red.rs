//! Volver a estar en la red después de dormir, cambiar de wifi o quedarse sin conexión.

use std::sync::PoisonError;
use std::sync::atomic::Ordering;

use super::{BackoffAmuled, EngineManager};

impl EngineManager {
    /// Lo que se sabía de la red ya no vale: el Mac ha despertado o tiene otra dirección. Se busca
    /// gente de nuevo, se reintenta lo que esperaba conexión y se arregla lo que se haya caído. La
    /// sesión de torrents solo se reinicia si iba atada a una VPN que ha cambiado de dirección.
    ///
    /// Los puertos del router se piden aparte ([`Self::asegurar_id_alta`]), y ya no se da por buena
    /// la ID alta de antes.
    pub async fn red_nueva(&self) {
        self.inner.ed2k_dudoso.store(true, Ordering::Release);
        *self
            .inner
            .amule_backoff
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = BackoffAmuled::default();
        *self
            .inner
            .publicos_intento
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = None;
        if let Some(directas) = self.directas_instancia() {
            directas.hay_red();
        }
        if let Some(videos) = self.videos_instancia() {
            videos.hay_red();
        }
        self.reparar().await;
        if let Some(motor) = self.rqbit_actual() {
            motor.anunciar();
        }
        self.olvidar_callados();
        self.buscar_otra_vez();
    }

    /// Vuelve a entrar en eD2k con la red de ahora, sin tocar el router: lo que hace falta cuando los
    /// puertos los abrió la persona a mano. Con [`Self::asegurar_id_alta`] ya va incluido.
    pub async fn reconectar_ed2k(&self) {
        if !self.inner.ed2k_dudoso.swap(false, Ordering::AcqRel) {
            return;
        }
        let Some(cliente) = self.inner.amule_cliente.lock().await.clone() else {
            return;
        };
        // Si no se desconecta, `conectar` de abajo lo dirá; si ese falla, queda pendiente.
        let _ = cliente.desconectar("ed2k").await;
        if cliente.conectar("both").await.is_err() {
            self.inner.ed2k_dudoso.store(true, Ordering::Release);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::Ordering;

    use crate::manager::EngineManager;
    use crate::manager::pruebas::con_ed2k_en;
    use crate::store::Store;

    #[tokio::test]
    async fn si_no_se_puede_reconectar_ed2k_se_vuelve_a_intentar() {
        let puerto = {
            let escucha = std::net::TcpListener::bind("127.0.0.1:0").expect("escucha");
            escucha.local_addr().expect("puerto").port()
        };
        let manager = con_ed2k_en(
            EngineManager::nueva(Store::en_memoria().expect("store")),
            puerto,
        )
        .await;
        manager.inner.ed2k_dudoso.store(true, Ordering::Release);
        manager.reconectar_ed2k().await;
        assert!(manager.inner.ed2k_dudoso.load(Ordering::Acquire));
    }
}
