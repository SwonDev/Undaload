//! Lo que un torrent tiene a medias lleva en el Finder la etiqueta «A medias», que se quita al acabar. Las webs
//! ya lo dicen con `.parcial`, y eD2k y los vídeos bajan a una carpeta aparte. A un torrent no se le cambia el
//! nombre: por él lo encuentran su motor, otros programas y las sesiones de antes.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use super::EngineManager;
use crate::biblioteca::etiquetas;
use crate::engine::{EngineKind, EstadoDescarga, Transferencia};

/// La etiqueta, como se lee en el Finder.
pub const A_MEDIAS: &str = "A medias";

/// Cómo se dejó marcado cada uno desde que se abrió la app, y dónde estaba.
#[derive(Default)]
pub(super) struct Marcados(Mutex<HashMap<String, (bool, PathBuf)>>);

impl EngineManager {
    /// Marca lo que esté a medias y desmarca lo que ya no.
    pub(super) async fn marcar_lo_que_esta_a_medias(&self, filas: &[Transferencia]) {
        let por_poner: Vec<(PathBuf, bool)> = {
            let marcados = &self.inner.marcados.0;
            let mut marcados = marcados.lock().unwrap_or_else(PoisonError::into_inner);
            let mut por_poner = Vec::new();
            for f in filas {
                // Mientras se comprueba el disco no se sabe.
                let (EngineKind::Rqbit, false, Some(ruta)) = (f.motor, f.comprobando, &f.ruta)
                else {
                    continue;
                };
                let entera = f.estado == EstadoDescarga::Completada || f.progreso >= 100.0;
                let como = (!entera, ruta.clone());
                if marcados.get(&f.infohash) == Some(&como) || !ruta.exists() {
                    continue;
                }
                marcados.insert(f.infohash.clone(), como);
                let propia = self.inner.store.es_compartido_propio(&f.infohash);
                if propia.is_ok_and(|p| !p) {
                    por_poner.push((ruta.clone(), !entera));
                }
            }
            por_poner
        };
        if por_poner.is_empty() {
            return;
        }
        // Es solo un aviso para quien mire en el Finder: si un disco no admite etiquetas, no pasa nada.
        let _ = tokio::task::spawn_blocking(move || {
            for (ruta, a_medias) in por_poner {
                marcar(&ruta, a_medias);
            }
        })
        .await;
    }
}

/// Pone o quita la etiqueta, sin tocar las que haya puesto la persona.
fn marcar(ruta: &Path, a_medias: bool) {
    let mut puestas = etiquetas::leer(ruta);
    let estaba = puestas.iter().any(|e| e == A_MEDIAS);
    if estaba == a_medias {
        return;
    }
    if a_medias {
        puestas.push(A_MEDIAS.to_owned());
    } else {
        puestas.retain(|e| e != A_MEDIAS);
    }
    let _ = etiquetas::poner(ruta, &puestas);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::Store;

    #[tokio::test]
    async fn lo_que_esta_a_medias_se_ve_en_el_finder_y_al_acabar_se_quita() {
        let base =
            std::env::temp_dir().join(format!("undaload-etiqueta-a-medias-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).expect("carpeta");
        let suyo = base.join("obra.mkv");
        std::fs::write(&suyo, b"a medias").expect("archivo");
        etiquetas::poner(&suyo, &["Cine".to_owned()]).expect("la de la persona");
        let m = EngineManager::nueva(Store::en_memoria().expect("base"));
        let mut fila = Transferencia {
            motor: EngineKind::Rqbit,
            progreso: 40.0,
            ruta: Some(suyo.clone()),
            ..crate::manager::pruebas::fila_amule("a", EstadoDescarga::Descargando)
        };
        m.marcar_lo_que_esta_a_medias(std::slice::from_ref(&fila))
            .await;
        assert_eq!(etiquetas::leer(&suyo), ["Cine", A_MEDIAS]);
        // La app se cierra y se abre con ella ya entera.
        let m = EngineManager::nueva(Store::en_memoria().expect("base"));
        (fila.estado, fila.progreso) = (EstadoDescarga::Completada, 100.0);
        m.marcar_lo_que_esta_a_medias(std::slice::from_ref(&fila))
            .await;
        assert_eq!(etiquetas::leer(&suyo), ["Cine"]);
        assert_eq!(std::fs::read(&suyo).expect("igual"), b"a medias");
        let _ = std::fs::remove_dir_all(base);
    }
}
