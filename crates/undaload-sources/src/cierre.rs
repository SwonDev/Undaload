//! Encender la búsqueda privada cierra la conexión de siempre a todo lo que no debe verse: lo que estaba en marcha se deja
//! en el acto, y lo que esperaba su turno no llega a salir. Sin esto, cada consulta seguiría por donde empezó.

use std::sync::Arc;

use tokio::sync::watch;

/// Uno para toda la app: sus copias se cierran y se abren a la vez.
#[derive(Clone, Debug)]
pub struct Cierre(Arc<watch::Sender<bool>>);

impl Default for Cierre {
    fn default() -> Self {
        Self(Arc::new(watch::Sender::new(false)))
    }
}

impl Cierre {
    /// Cierra la conexión de siempre, o la vuelve a abrir.
    pub fn cerrar(&self, si: bool) {
        self.0.send_replace(si);
    }

    /// ¿Está cerrada?
    #[must_use]
    pub fn cerrada(&self) -> bool {
        *self.0.borrow()
    }

    /// Lo que dé `tarea`, que sale por la conexión de siempre. Nada si está cerrada, o si se cierra antes de que acabe.
    pub async fn mientras<T>(&self, tarea: impl Future<Output = T>) -> Option<T> {
        let mut cerrada = self.0.subscribe();
        tokio::select! {
            biased;
            _ = cerrada.wait_for(|si| *si) => None,
            hecho = tarea => Some(hecho),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn se_deja_lo_que_estaba_en_marcha_y_no_empieza_nada_mas() {
        let cierre = Cierre::default();
        assert_eq!(cierre.mientras(async { 7 }).await, Some(7));
        let (suyo, copia) = (cierre.clone(), cierre.clone());
        let en_marcha =
            tokio::spawn(async move { suyo.mientras(std::future::pending::<()>()).await });
        tokio::task::yield_now().await;
        copia.cerrar(true);
        assert_eq!(en_marcha.await.expect("acaba"), None);
        let mut ha_empezado = false;
        assert_eq!(cierre.mientras(async { ha_empezado = true }).await, None);
        assert!(!ha_empezado, "ni un paso");
        cierre.cerrar(false);
        assert_eq!(cierre.mientras(async { 8 }).await, Some(8));
    }
}
