//! Sirve un archivo del disco como si fuera una descarga terminada.

use std::path::Path;

use undaload_engines::emision::Emision;
use undaload_engines::manager::EngineManager;
use undaload_engines::store::Descarga;
use undaload_engines::{EngineKind, EstadoDescarga};

pub async fn emitir(manager: &EngineManager, ruta: &Path) -> Emision {
    let id = ruta.display().to_string();
    manager
        .store()
        .alta(&Descarga {
            infohash: id.clone(),
            nombre: "Sintel".into(),
            motor: EngineKind::Directa,
            estado: EstadoDescarga::Completada,
            progreso: 100.0,
            tamano: None,
            ruta: Some(id.clone()),
        })
        .expect("registra");
    manager.emitir(&id, 0).await.expect("emite")
}
