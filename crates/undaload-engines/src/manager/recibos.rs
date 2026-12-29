//! Los recibos de las descargas: se apuntan al pedirlas y, cuando terminan, se escriben junto a lo
//! bajado. Si luego cambia de nombre o de sitio, el texto va detrás. Lo de eD2k se queda solo en el
//! registro: su carpeta se comparte, y un texto allí contaría a otros qué se buscó y cuándo.

use std::path::PathBuf;

use super::EngineManager;
use crate::recibo::{Recibo, al_lado};
use crate::{EngineKind, EstadoDescarga, Result};

impl EngineManager {
    /// Completa el recibo de `infohash`, o el del recurso del que es una pieza, y deja su texto junto
    /// a lo bajado. Nada si no hay recibo; mientras no haya terminado todo, se devuelve como está. Se
    /// puede llamar tantas veces como haga falta.
    ///
    /// # Errors
    /// Si no se puede leer lo bajado, escribir el texto o guardar.
    pub async fn al_dia_el_recibo(&self, infohash: &str) -> Result<Option<Recibo>> {
        let store = &self.inner.store;
        let (id, mut recibo) = match store.recibo(infohash)? {
            Some(recibo) => (infohash.to_owned(), recibo),
            None => {
                let Some(id) = store.recibo_con_pieza(infohash)? else {
                    return Ok(None);
                };
                let Some(recibo) = store.recibo(&id)? else {
                    return Ok(None);
                };
                (id, recibo)
            }
        };
        // Lo que no se sabía al pedirlo, porque la dirección se resuelve después, lo sabe el motor.
        if recibo.piezas.is_empty()
            && let Some((url, huella)) = self.directas_instancia().and_then(|d| d.pedido(&id))
        {
            recibo.archivo.get_or_insert(url);
            recibo.huella_publicada = recibo.huella_publicada.take().or(huella);
        }
        let Some(descarga) = store.obtener(&id)? else {
            return Ok(Some(recibo));
        };
        let entera = |id: &str| -> Result<bool> {
            Ok(store
                .obtener(id)?
                .is_some_and(|d| d.estado == EstadoDescarga::Completada))
        };
        let mut completa = entera(&id)?;
        for pieza in &recibo.piezas {
            completa &= entera(&pieza.id)?;
        }
        let ruta = match &recibo.carpeta {
            Some(carpeta) => Some(carpeta.clone()),
            None => descarga.ruta.map(PathBuf::from),
        };
        let Some(ruta) = ruta.filter(|r| completa && r.exists()) else {
            return Ok(Some(recibo));
        };
        let destino = (descarga.motor != EngineKind::Amule).then(|| al_lado(&ruta));
        let al_dia = destino
            .as_ref()
            .is_none_or(|d| recibo.escrito.as_ref() == Some(d) && d.exists());
        if !recibo.calculadas.is_empty() && al_dia {
            return Ok(Some(recibo));
        }
        let recibo = tokio::task::spawn_blocking(move || -> Result<Recibo> {
            if recibo.calculadas.is_empty() {
                recibo.calcular(&ruta)?;
            }
            if let Some(antes) = recibo.escrito.take()
                && Some(&antes) != destino.as_ref()
            {
                // Puede no estar: lo ha movido o borrado la persona.
                let _ = std::fs::remove_file(antes);
            }
            if let Some(destino) = destino {
                std::fs::write(&destino, recibo.texto())?;
                recibo.escrito = Some(destino);
            }
            Ok(recibo)
        })
        .await
        .map_err(|e| crate::fallos::frase(&e))??;
        store.guardar_recibo(&id, &recibo)?;
        Ok(Some(recibo))
    }
}

#[cfg(test)]
mod pruebas {
    use std::path::Path;

    use super::*;
    use crate::recibo::Pieza;
    use crate::store::{Descarga, Store};

    #[tokio::test]
    async fn al_terminar_se_escribe_y_sigue_al_archivo() {
        let base = std::env::temp_dir().join(format!("undaload-recibos-{}", std::process::id()));
        std::fs::create_dir_all(&base).expect("carpeta");
        let archivo = base.join("foto.jpg");
        std::fs::write(&archivo, b"algo").expect("escribir");
        let manager = EngineManager::nueva(Store::en_memoria().expect("store"));
        let store = &manager.inner.store;
        store
            .alta(&Descarga {
                infohash: "a".repeat(40),
                nombre: "foto.jpg".to_owned(),
                motor: crate::EngineKind::Directa,
                estado: crate::EstadoDescarga::Completada,
                progreso: 100.0,
                tamano: Some(4),
                ruta: Some(archivo.to_string_lossy().into_owned()),
            })
            .expect("registrar");
        let id = "a".repeat(40);
        assert_eq!(manager.al_dia_el_recibo(&id).await.expect("nada"), None);
        store
            .guardar_recibo(
                &id,
                &Recibo {
                    titulo: "Foto".to_owned(),
                    ..Recibo::default()
                },
            )
            .expect("guardar");
        let recibo = manager
            .al_dia_el_recibo(&id)
            .await
            .expect("ok")
            .expect("hay");
        assert_eq!(recibo.calculadas.len(), 1);
        assert!(al_lado(&archivo).is_file());
        // Cambia de nombre: el texto va detrás y el viejo no se queda.
        let otro = base.join("otra.jpg");
        std::fs::rename(&archivo, &otro).expect("renombrar");
        store.cambiar_ruta(&id, &otro).expect("ruta");
        manager.al_dia_el_recibo(&id).await.expect("ok");
        assert!(al_lado(&otro).is_file() && !al_lado(&archivo).exists());
        store.quitar(&id).expect("quitar");
        assert_eq!(store.recibo(&id).expect("leer"), None);
        std::fs::remove_dir_all(&base).expect("limpiar");
    }

    fn apuntar(store: &Store, id: &str, motor: EngineKind, estado: EstadoDescarga, ruta: &Path) {
        store
            .alta(&Descarga {
                infohash: id.to_owned(),
                nombre: "a".to_owned(),
                motor,
                estado,
                progreso: 0.0,
                tamano: None,
                ruta: Some(ruta.to_string_lossy().into_owned()),
            })
            .expect("registrar");
    }

    #[tokio::test]
    async fn en_la_carpeta_que_comparte_ed2k_no_se_escribe_nada() {
        let base =
            std::env::temp_dir().join(format!("undaload-recibo-ed2k-{}", std::process::id()));
        std::fs::create_dir_all(&base).expect("carpeta");
        let archivo = base.join("x.avi");
        std::fs::write(&archivo, b"algo").expect("escribir");
        let manager = EngineManager::nueva(Store::en_memoria().expect("store"));
        let store = &manager.inner.store;
        let id = "b".repeat(32);
        apuntar(
            store,
            &id,
            EngineKind::Amule,
            EstadoDescarga::Completada,
            &archivo,
        );
        store
            .guardar_recibo(&id, &Recibo::default())
            .expect("guardar");
        let recibo = manager
            .al_dia_el_recibo(&id)
            .await
            .expect("ok")
            .expect("hay");
        // Se calcula y se puede copiar, pero en la carpeta no aparece ningún texto.
        assert_eq!(recibo.calculadas.len(), 1);
        assert_eq!(recibo.escrito, None);
        assert_eq!(std::fs::read_dir(&base).expect("leer").count(), 1);
        std::fs::remove_dir_all(&base).expect("limpiar");
    }

    #[tokio::test]
    async fn un_recurso_de_varios_archivos_tiene_un_recibo_fuera_de_su_carpeta() {
        let base =
            std::env::temp_dir().join(format!("undaload-recibo-varios-{}", std::process::id()));
        let carpeta = base.join("Ladrillo");
        std::fs::create_dir_all(carpeta.join("texturas")).expect("carpeta");
        std::fs::write(carpeta.join("a.gltf"), b"hola").expect("escribir");
        std::fs::write(carpeta.join("texturas/b.jpg"), b"hola").expect("escribir");
        let manager = EngineManager::nueva(Store::en_memoria().expect("store"));
        let store = &manager.inner.store;
        let (una, otra) = ("c".repeat(40), "d".repeat(40));
        let pieza = |id: &str, nombre: &str| Pieza {
            id: id.to_owned(),
            nombre: nombre.to_owned(),
            url: format!("https://ejemplo.org/{nombre}"),
            // MD5 de «hola».
            huella: "4d186321c1a7f0f354b297e8914ab240".to_owned(),
        };
        store
            .guardar_recibo(
                &una,
                &Recibo {
                    carpeta: Some(carpeta.clone()),
                    piezas: vec![pieza(&una, "a.gltf"), pieza(&otra, "texturas/b.jpg")],
                    ..Recibo::default()
                },
            )
            .expect("guardar");
        let principal = carpeta.join("a.gltf");
        apuntar(
            store,
            &una,
            EngineKind::Directa,
            EstadoDescarga::Completada,
            &principal,
        );
        apuntar(
            store,
            &otra,
            EngineKind::Directa,
            EstadoDescarga::Descargando,
            &principal,
        );
        // Con una pieza a medias no se escribe.
        manager.al_dia_el_recibo(&una).await.expect("ok");
        assert!(!al_lado(&carpeta).exists());
        apuntar(
            store,
            &otra,
            EngineKind::Directa,
            EstadoDescarga::Completada,
            &principal,
        );
        // Al acabar la última, aunque no sea la principal.
        let recibo = manager
            .al_dia_el_recibo(&otra)
            .await
            .expect("ok")
            .expect("hay");
        assert_eq!(recibo.coincide, Some(true));
        assert_eq!(recibo.calculadas.len(), 2);
        assert_eq!(recibo.escrito.as_deref(), Some(al_lado(&carpeta).as_path()));
        let texto = std::fs::read_to_string(al_lado(&carpeta)).expect("leer");
        assert!(
            texto.contains("todas coinciden") && texto.contains("texturas/b.jpg"),
            "{texto}"
        );
        std::fs::remove_dir_all(&base).expect("limpiar");
    }
}
