//! Devolver a la lista lo que se ha quitado de ella sin tocar sus archivos: un torrent, con su carpeta, lo elegido, sus
//! límites y si estaba en marcha; lo demás, si había terminado, con lo que constaba. Lo que otro motor llevaba a medias
//! se borra al quitarlo, y no se ofrece.
//!
//! Vive en la memoria: es para quien se acaba de equivocar.

use std::path::PathBuf;

use super::EngineManager;
use super::biblioteca::Devuelta;
use super::tanda::Tanda;
use crate::Result;
use crate::store::Descarga;

/// Una quitada, con lo que hace falta para que vuelva.
#[derive(Clone, Debug, PartialEq)]
pub struct Repuesta {
    id: String,
    con: Devuelta,
}

impl Repuesta {
    /// La descarga que era.
    #[must_use]
    pub fn id(&self) -> &str {
        &self.id
    }
}

impl EngineManager {
    /// Lo que hace falta para devolver `ids`, antes de quitarlas. Las que no podrían volver como estaban no salen: ni lo
    /// que comparte la persona suyo, que volvería como si se hubiera bajado, ni lo que otro motor lleva a medias.
    pub async fn para_reponer(&self, ids: &[String]) -> Vec<Repuesta> {
        let mut hay = Vec::new();
        for id in ids {
            if self.inner.store.es_compartido_propio(id).unwrap_or(true) {
                continue;
            }
            let con = self.para_devolverla(id, &Tanda::default()).await;
            if con.torrent.is_some() || con.ficha.is_some() {
                hay.push(Repuesta {
                    id: id.clone(),
                    con,
                });
            }
        }
        hay
    }

    /// La devuelve a la lista. Si entretanto se ha vuelto a pedir, manda la de ahora.
    ///
    /// # Errors
    /// Si ya está o su motor no la admite.
    pub async fn reponer(&self, una: Repuesta) -> Result<()> {
        let Devuelta {
            torrent,
            ficha,
            seguia,
        } = una.con;
        if let Some(torrent) = torrent {
            let carpeta = PathBuf::from(&torrent.carpeta);
            self.traer_torrent(&torrent, &carpeta).await?;
            if let Some(infohash) = seguia {
                self.retomar(&infohash).await?;
            }
        }
        if let Some(ficha) = ficha {
            let store = &self.inner.store;
            if store.obtener(&ficha.infohash)?.is_some() {
                return Err("ya está en la lista".into());
            }
            store.alta(&Descarga::from(*ficha))?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;
    use crate::engine::{EngineKind, EstadoDescarga};
    use crate::importar::ejemplo::{datos, torrent_de};
    use crate::manager::pruebas::opciones_local_aislada;
    use crate::rqbit::RqbitEngine;
    use crate::store::Store;

    async fn gestor(raiz: &Path) -> (EngineManager, RqbitEngine) {
        let bajadas = raiz.join("bajadas");
        let motor = RqbitEngine::nueva_con_opciones(&bajadas, opciones_local_aislada())
            .await
            .expect("motor");
        let gestor = EngineManager::nueva(Store::en_memoria().expect("store"))
            .con_rqbit_persistente(&bajadas, &raiz.join("sesion"));
        *gestor.inner.rqbit_cache.write().await = Some(motor.clone());
        (gestor, motor)
    }

    #[tokio::test]
    async fn lo_quitado_por_error_vuelve_como_estaba() {
        let raiz = std::env::temp_dir().join(format!("undaload-reponer-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&raiz);
        let obra = raiz.join("Obra");
        std::fs::create_dir_all(&obra).expect("obra");
        std::fs::write(obra.join("uno.bin"), datos(40_000, 1)).expect("uno");
        std::fs::write(obra.join("dos.bin"), datos(30_000, 2)).expect("dos");
        let bytes = torrent_de(&obra, librqbit::TorrentFormat::V1).await;
        let (m, motor) = gestor(&raiz).await;
        let mirado = crate::manager::TorrentMirado::leer(bytes).expect("se lee");
        let id = m.agregar_mirado(mirado, None, None).await.expect("alta");
        motor.esperar_comprobacion(&id).await.expect("mirado");
        let donde = motor.carpeta_de(&id);
        // Y una de una web, terminada.
        let web = Descarga {
            infohash: "directa:a".into(),
            nombre: "a.iso".into(),
            motor: EngineKind::Directa,
            estado: EstadoDescarga::Completada,
            progreso: 100.0,
            tamano: Some(5),
            ruta: Some("/x/a.iso".into()),
        };
        m.store().alta(&web).expect("alta");
        let a_medias = Descarga {
            infohash: "directa:b".into(),
            estado: EstadoDescarga::Pausada,
            progreso: 10.0,
            ..web.clone()
        };
        m.store().alta(&a_medias).expect("alta");

        let ids = [id.clone(), "directa:a".to_owned(), "directa:b".to_owned()];
        let hay = m.para_reponer(&ids).await;
        let suyas: Vec<&str> = hay.iter().map(Repuesta::id).collect();
        assert_eq!(suyas, [id.as_str(), "directa:a"], "a medias no vuelve");
        // Mientras siga en la lista no se pone dos veces.
        assert!(m.reponer(hay[1].clone()).await.is_err());

        m.quitar(&id).await.expect("quitar");
        m.store().quitar("directa:a").expect("quitar");
        assert!(motor.carpeta_de(&id).is_none());
        for una in hay {
            m.reponer(una).await.expect("vuelve");
        }
        assert_eq!(motor.carpeta_de(&id), donde);
        let sigue = motor.listar().into_iter().find(|t| t.infohash == id);
        assert_eq!(
            sigue.map(|t| t.estado),
            Some(EstadoDescarga::Descargando),
            "estaba en marcha"
        );
        assert_eq!(m.store().obtener("directa:a").expect("leer"), Some(web));
        motor.session().stop().await;
        let _ = std::fs::remove_dir_all(&raiz);
    }
}
