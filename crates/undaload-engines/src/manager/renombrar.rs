//! Ponerle otro nombre a algo ya descargado.

use std::path::{Path, PathBuf};

use super::EngineManager;
use crate::Result;
use crate::engine::{EngineKind, EstadoDescarga};
use crate::ordenar::{con_su_extension, copia_con_nombre};
use crate::rqbit::Quedan;
use crate::store::Descarga;

impl EngineManager {
    /// Cambia el nombre de una descarga terminada y dice dónde queda. Un torrent se sigue compartiendo
    /// igual que antes.
    ///
    /// # Errors
    /// Si no ha terminado, el nombre no vale o ya está cogido, o no se puede cambiar o guardar. Entonces
    /// sigue como estaba. Lo de eD2k no se puede: ver [`Self::copiar_con_otro_nombre`].
    pub async fn renombrar(&self, infohash: &str, nombre: &str) -> Result<PathBuf> {
        let (descarga, antes) = self.terminada(infohash)?;
        let nombre = con_su_extension(&antes, nombre)?;
        let la_lleva = self.la_lleva_su_motor(&descarga);
        let cambiar = |de: &Path, nombre: &str| match descarga.motor {
            _ if !la_lleva => Ok(crate::directa::cambiar_nombre(de, nombre)?),
            EngineKind::Directa => self
                .directas_instancia()
                .ok_or("descargas directas no configuradas")?
                .renombrar(infohash, nombre),
            _ => self.videos_configurados()?.renombrar(infohash, nombre),
        };
        match descarga.motor {
            EngineKind::Rqbit => return self.renombrar_torrent(infohash, nombre).await,
            EngineKind::Amule => {
                return Err("eD2k lo comparte por su nombre: solo se puede hacer una copia".into());
            }
            EngineKind::Directa | EngineKind::Video => {}
        }
        let ruta = cambiar(&antes, &nombre)?;
        let nuevo = |r: &std::path::Path| r.file_name().map(|n| n.to_string_lossy().into_owned());
        let guardado = self.inner.store.terminar_cambio(
            infohash,
            &Quedan {
                nombre: nuevo(&ruta),
                ruta: Some(ruta.clone()),
                ..Quedan::default()
            },
        );
        if let Err(error) = guardado {
            // Si tampoco vuelve, la lista enseña el nombre que tiene de verdad.
            if let Some(anterior) = nuevo(&antes) {
                let _ = cambiar(&ruta, &anterior);
            }
            return Err(error);
        }
        self.que_lo_sigan(Some(antes), Some(ruta.clone()));
        Ok(ruta)
    }

    async fn renombrar_torrent(&self, infohash: &str, nombre: String) -> Result<PathBuf> {
        let nombres = self.nombres_de(infohash).await?;
        match (&nombres.carpeta, nombres.actuales.as_slice()) {
            (Some(_), _) => {
                self.renombrar_en_torrent(infohash, &[], Some(&nombre))
                    .await?;
            }
            (None, [(_, unico)]) => {
                self.renombrar_en_torrent(infohash, &[(unico.clone(), nombre)], None)
                    .await?;
            }
            (None, _) => {
                return Err(
                    "esta descarga no tiene una carpeta suya a la que cambiar el nombre".into(),
                );
            }
        }
        self.rqbit()
            .await?
            .ruta(infohash)
            .ok_or_else(|| "no se sabe dónde está".into())
    }

    /// Deja al lado de una descarga de eD2k terminada una copia con otro nombre, que no ocupa más. aMule
    /// comparte los archivos por el nombre que tienen en su carpeta y no ofrece cambiarlo.
    ///
    /// # Errors
    /// Si no es de eD2k, no ha terminado, el nombre no vale o el disco no deja.
    pub async fn copiar_con_otro_nombre(&self, infohash: &str, nombre: &str) -> Result<PathBuf> {
        let (descarga, antes) = self.terminada(infohash)?;
        if descarga.motor != EngineKind::Amule {
            return Err("a esta se le puede cambiar el nombre sin hacer una copia".into());
        }
        let nombre = nombre.to_owned();
        tokio::task::spawn_blocking(move || copia_con_nombre(&antes, &nombre)).await?
    }

    fn terminada(&self, infohash: &str) -> Result<(Descarga, PathBuf)> {
        let descarga = self
            .inner
            .store
            .obtener(infohash)?
            .filter(|d| d.estado == EstadoDescarga::Completada)
            .ok_or("esa descarga aún no ha terminado")?;
        let antes = descarga
            .ruta
            .as_deref()
            .map(PathBuf::from)
            .filter(|r| descarga.motor != EngineKind::Amule || r.is_file())
            .ok_or("no se sabe dónde está")?;
        Ok((descarga, antes))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::manager::pruebas::gestor;

    fn anotar(m: &EngineManager, id: &str, motor: EngineKind, ruta: &std::path::Path) {
        m.store()
            .alta(&Descarga {
                infohash: id.into(),
                nombre: "x264-grupo.mkv".into(),
                motor,
                estado: EstadoDescarga::Completada,
                progreso: 100.0,
                tamano: Some(4),
                ruta: Some(ruta.display().to_string()),
            })
            .expect("alta");
    }

    #[tokio::test]
    async fn lo_de_la_web_cambia_en_su_sitio_y_de_ed2k_queda_una_copia() {
        let b = std::env::temp_dir().join(format!("undaload-renombrar-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&b);
        std::fs::create_dir_all(b.join("estado")).expect("base");
        let b = b.canonicalize().expect("base");
        let (web, ed2k) = (b.join("x264-grupo.mkv"), b.join("mula.mkv"));
        std::fs::write(&web, "web!").expect("web");
        std::fs::write(&ed2k, "mula").expect("ed2k");
        std::fs::write(b.join("Metrópolis.mkv"), "otra").expect("otra");
        let guardada = serde_json::json!({"descargas": [{
            "id": "directa:1", "url": "https://ejemplo.org/x.mkv", "nombre": "x264-grupo.mkv",
            "carpeta": b, "ruta_final": web, "estado": "completada", "tamano": 4, "descargado": 4,
        }]});
        std::fs::write(b.join("estado/directas.json"), guardada.to_string()).expect("estado");
        let m = gestor(&b).con_directas(&b.join("estado"));
        anotar(&m, "directa:1", EngineKind::Directa, &web);
        anotar(&m, "aa", EngineKind::Amule, &ed2k);

        let hecha = m.renombrar("directa:1", "Metrópolis").await.expect("web");
        assert!(!web.exists());
        assert_eq!(hecha, b.join("Metrópolis-2.mkv"), "sin pisar la otra");
        assert_eq!(std::fs::read_to_string(&hecha).expect("leer"), "web!");
        let fila = m
            .store()
            .obtener("directa:1")
            .expect("store")
            .expect("fila");
        assert_eq!(fila.nombre, "Metrópolis-2.mkv");
        assert_eq!(fila.ruta.as_deref(), hecha.to_str());
        // Solo mayúsculas: es el mismo archivo.
        let hecha = m.renombrar("directa:1", "metrópolis-2").await.expect("web");
        assert_eq!(hecha.file_name().expect("nombre"), "metrópolis-2.mkv");
        // Sin poder guardarlo, se llama como antes.
        m.store().sin_dejar("UPDATE ON downloads");
        m.renombrar("directa:1", "Otra").await.expect_err("base");
        m.store().dejar();
        assert!(hecha.exists() && !b.join("Otra.mkv").exists());
        let detalle = m.directas_instancia().expect("directas").transferencias();
        assert_eq!(detalle[0].ruta.as_deref(), Some(hecha.as_path()));

        assert!(m.renombrar("aa", "Mi película").await.is_err());
        let hecha = m
            .copiar_con_otro_nombre("aa", "Mi película")
            .await
            .expect("copia");
        assert!(ed2k.exists());
        assert_eq!(hecha, b.join("Mi película.mkv"));
        let fila = m.store().obtener("aa").expect("store").expect("fila");
        assert_eq!(fila.ruta.as_deref(), ed2k.to_str(), "la compartida, igual");
        for malo in ["", "..", "/"] {
            assert!(m.renombrar("directa:1", malo).await.is_err());
            assert!(m.copiar_con_otro_nombre("aa", malo).await.is_err());
        }
        assert!(m.copiar_con_otro_nombre("directa:1", "x").await.is_err());
        assert!(m.renombrar("no está", "x").await.is_err());
        let _ = std::fs::remove_dir_all(b);
    }
}
