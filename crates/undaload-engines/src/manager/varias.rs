//! Pausar y continuar varias de una vez, sin que unas pongan en marcha a las otras.

use std::sync::PoisonError;

use super::EngineManager;
use crate::Result;
use crate::engine::EstadoDescarga;

/// Lo que no se ha podido hacer: con qué descarga, por su identificador, y por qué.
pub type Pegas = Vec<(String, String)>;

impl EngineManager {
    /// Pausa todo lo que baja o espera para bajar, también lo que seguiría solo al haber sitio o red.
    /// Devuelve las que siguen en marcha.
    ///
    /// # Errors
    /// Si no se puede leer la lista.
    pub async fn pausar_todas(&self) -> Result<Pegas> {
        let suyas: Vec<String> = self
            .inner
            .store
            .listar()?
            .into_iter()
            .filter(|d| match d.estado {
                EstadoDescarga::EnCola | EstadoDescarga::Descargando => true,
                EstadoDescarga::Error => self
                    .motivo_fallo(&d.infohash)
                    .is_some_and(|m| crate::salud::sigue_sola(&m)),
                EstadoDescarga::Pausada | EstadoDescarga::Completada => false,
            })
            .map(|d| d.infohash)
            .collect();
        self.parar(&suyas).await
    }

    /// Continúa `ids` en ese orden. Si hay un máximo a la vez, las que no caben esperan su turno.
    ///
    /// # Errors
    /// Si no se puede guardar.
    pub async fn retomar_varias(&self, ids: &[String]) -> Result<Pegas> {
        let mut pegas = Pegas::new();
        let mut siguen = Vec::new();
        for id in ids {
            // Continuarla sustituiría lo que ha cambiado la persona: eso se pide de una en una.
            if let Some(motivo) = self.motivo_de_tocarla(id) {
                pegas.push((id.clone(), motivo));
            } else {
                siguen.push(id.clone());
            }
        }
        let ids = &siguen[..];
        let con_maximo = {
            let mut cola = self
                .inner
                .cola
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            let con_maximo = cola.caben().is_some();
            if con_maximo {
                let ya: std::collections::HashSet<String> = cola.orden.iter().cloned().collect();
                cola.orden
                    .extend(ids.iter().filter(|id| !ya.contains(*id)).cloned());
            }
            con_maximo
        };
        for id in ids {
            if con_maximo {
                self.anotar_estado(id, EstadoDescarga::EnCola)?;
            } else if let Err(e) = self.retomar(id).await {
                pegas.push((id.clone(), crate::fallos::frase(e.as_ref())));
            }
        }
        if con_maximo {
            for _ in ids {
                self.promover_cola().await;
            }
        }
        Ok(pegas)
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::directa::Directas;
    use crate::engine::EngineKind;
    use crate::manager::pruebas::{con_ed2k_que_obedece, gestor};
    use crate::manager::verdad::web;
    use crate::store::Descarga;

    /// Una bajando y dos esperando: al pausarlas todas no empieza ninguna, y al continuarlas vuelve a
    /// haber una bajando y dos esperando.
    #[tokio::test]
    async fn pausar_todas_no_pone_en_marcha_las_que_esperaban() {
        let base = std::env::temp_dir().join(format!("undaload-varias-{}", std::process::id()));
        std::fs::create_dir_all(&base).expect("base");
        let ids: Vec<String> = ["a", "b", "c"].map(|l| l.repeat(32)).into();
        let m = con_ed2k_que_obedece(gestor(&base), &ids, &ids[..1]).await;
        m.maximo_activas(Some(1));
        for (i, id) in ids.iter().enumerate() {
            let ficha = Descarga {
                infohash: id.clone(),
                nombre: format!("obra {i}"),
                motor: EngineKind::Amule,
                estado: if i == 0 {
                    EstadoDescarga::Descargando
                } else {
                    EstadoDescarga::EnCola
                },
                progreso: 1.0,
                tamano: Some(9),
                ruta: None,
            };
            m.store().alta(&ficha).expect("alta");
        }
        m.inner.cola.lock().expect("cola").orden = ids[1..].to_vec();
        let estados = async || {
            let mut filas = m.panorama().await.expect("panorama").filas;
            filas.sort_by(|a, b| a.infohash.cmp(&b.infohash));
            filas.iter().map(|f| f.estado).collect::<Vec<_>>()
        };
        use EstadoDescarga::{Descargando, EnCola, Pausada};
        assert_eq!(estados().await, [Descargando, EnCola, EnCola]);
        assert!(m.pausar_todas().await.expect("pausar").is_empty());
        for _ in 0..2 {
            assert_eq!(estados().await, [Pausada; 3]);
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        m.retomar_varias(&ids).await.expect("continuar");
        for _ in 0..2 {
            assert_eq!(estados().await, [Descargando, EnCola, EnCola]);
        }
        let _ = std::fs::remove_dir_all(&base);
    }

    /// La que espera un hueco en su motor, y no en la cola de la app, también se detiene.
    #[tokio::test(flavor = "multi_thread")]
    async fn la_directa_que_espera_en_su_motor_se_pausa_y_no_arranca_sola() {
        use EstadoDescarga::{Descargando, EnCola, Pausada};
        let base = std::env::temp_dir().join(format!("undaload-espera-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(base.join("bajadas")).expect("base");
        let m = gestor(&base.join("bajadas"));
        *m.inner.directas.lock().expect("directas") =
            Some(Directas::nueva_para_pruebas(&base.join("directas")));
        let (url, _) = web(200_000_000);
        for i in 0..4 {
            m.agregar_directa(&format!("{url}?{i}"), Some(&format!("obra {i}.bin")), None)
                .expect("alta");
        }
        let limite = std::time::Instant::now() + Duration::from_secs(20);
        let espera = loop {
            let p = m.panorama().await.expect("panorama");
            let bajan = p.filas.iter().filter(|f| f.estado == Descargando).count();
            let esperan: Vec<_> = p.filas.iter().filter(|f| f.estado == EnCola).collect();
            if let ([una], 3) = (&esperan[..], bajan) {
                assert!(p.cola.is_empty(), "no la guarda la app: {:?}", p.cola);
                break una.infohash.clone();
            }
            assert!(std::time::Instant::now() < limite, "{:?}", p.filas);
            tokio::time::sleep(Duration::from_millis(20)).await;
        };
        m.pausar(&espera).await.expect("pausar");
        // Al quedar un hueco le tocaría a ella.
        let otra = m.panorama().await.expect("panorama").filas;
        let otra = otra.iter().find(|f| f.estado == Descargando).expect("una");
        m.pausar(&otra.infohash).await.expect("dejar hueco");
        for _ in 0..10 {
            let filas = m.panorama().await.expect("panorama").filas;
            let suya = filas.iter().find(|f| f.infohash == espera).expect("fila");
            assert_eq!(suya.estado, Pausada);
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        m.cerrar().await;
        let _ = std::fs::remove_dir_all(&base);
    }
}
