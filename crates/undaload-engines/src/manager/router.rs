//! Los puertos que eD2k tiene abiertos en el router porque se le han pedido.

use std::path::Path;
use std::time::SystemTime;

use super::EngineManager;
use crate::puertos::{Apuntes, Mapeo, Metodo, Protocolo};

/// Unos puertos que el router ha abierto a petición de la app.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Abiertos {
    /// Cuáles.
    pub puertos: Vec<(u16, Protocolo)>,
    /// De qué manera se le pidió.
    pub metodo: Metodo,
    /// Cuándo los abrió.
    pub desde: SystemTime,
}

impl From<&Mapeo> for Abiertos {
    fn from(m: &Mapeo) -> Self {
        Self {
            puertos: m.abiertos().to_vec(),
            metodo: m.metodo(),
            desde: m.desde(),
        }
    }
}

impl EngineManager {
    /// Apunta en ese archivo lo que se pide al router, y sabe por él lo que quedó abierto la última vez.
    #[must_use]
    pub fn con_apuntes_del_router(mut self, ruta: &Path) -> Self {
        let apuntes = Apuntes::en(ruta);
        // Se puede saber ya por dónde van los torrents.
        apuntes.vetar(self.interfaz_vpn().is_some());
        self.editar_interno(|m| m.apuntes_router = apuntes);
        self
    }

    /// Lo que se ha pedido al router.
    #[must_use]
    pub fn apuntes_del_router(&self) -> &Apuntes {
        &self.inner.apuntes_router
    }

    /// Los de eD2k, si hay. `Err` si ahora mismo se están abriendo o cerrando.
    ///
    /// # Errors
    /// No es un fallo: hay que volver a mirarlo.
    pub fn puertos_ed2k(&self) -> Result<Option<Abiertos>, tokio::sync::TryLockError> {
        let mapeo = self.inner.amule_mapeo.try_lock()?;
        Ok(mapeo.as_ref().map(Abiertos::from))
    }

    /// Cierra los de eD2k en el router. Lo que ya esté conectado sigue.
    pub async fn cerrar_puertos_ed2k(&self) {
        let mapeo = self.inner.amule_mapeo.lock().await.take();
        if let Some(mapeo) = mapeo {
            mapeo.cerrar().await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::Store;

    #[tokio::test]
    async fn los_de_ed2k_se_ven_y_se_cierran_en_el_router() {
        let m = EngineManager::nueva(Store::en_memoria().expect("store"));
        assert_eq!(m.puertos_ed2k().expect("libre"), None);
        let pedidos = vec![(24_662, Protocolo::Tcp), (24_672, Protocolo::Udp)];
        let (mapeo, mut cerrado) = Mapeo::simulado(pedidos.clone());
        *m.inner.amule_mapeo.lock().await = Some(mapeo);
        let hay = m.puertos_ed2k().expect("libre").expect("abiertos");
        assert_eq!((hay.puertos, hay.metodo), (pedidos, Metodo::Upnp));
        assert!(cerrado.try_recv().is_err(), "mirarlos no los cierra");
        m.cerrar_puertos_ed2k().await;
        assert!(cerrado.try_recv().is_ok());
        assert_eq!(m.puertos_ed2k().expect("libre"), None);
    }
}
