//! Lo terminado de un torrent se puede ver aunque su motor no arranque: los archivos están en el disco.

use std::path::{Path, PathBuf};

use super::EngineManager;
use super::con_nombre::TorrentMirado;
use crate::Result;
use crate::detalle::Archivo;
use crate::engine::EngineKind;
use crate::rqbit::MAX_TAMANO_TORRENT;
use crate::store::Descarga;

impl EngineManager {
    /// Los archivos de un torrent terminado que están en su sitio, con el número que les da su motor.
    /// Solo los suyos: en la carpeta puede haber cosas de otros.
    ///
    /// # Errors
    /// Si no ha terminado o no se puede leer qué trae.
    pub fn archivos_en_el_disco(&self, infohash: &str) -> Result<Vec<Archivo>> {
        let descarga = self
            .inner
            .store
            .obtener(infohash)?
            .ok_or("esa descarga ya no está en la lista")?;
        self.archivos_de_la_terminada(&descarga)
    }

    fn archivos_de_la_terminada(&self, d: &Descarga) -> Result<Vec<Archivo>> {
        if d.motor != EngineKind::Rqbit || !d.terminada() {
            return Err("Se podrá ver cuando termine de descargarse".into());
        }
        let (Some(sesion), Some(ruta)) = (&self.inner.rqbit_sesion, d.ruta.as_deref()) else {
            return Err("no se sabe dónde está el archivo".into());
        };
        let guardado = sesion.join(format!("{}.torrent", d.infohash));
        if guardado.metadata()?.len() > MAX_TAMANO_TORRENT {
            return Err("su .torrent es demasiado grande".into());
        }
        let mirado = TorrentMirado::leer(std::fs::read(guardado)?)?;
        let renombres = self.inner.store.ajustes_torrent(&d.infohash)?.renombres;
        let elegidos = self.inner.store.seleccion(&d.infohash)?;
        let ruta = Path::new(ruta);
        let uno_solo = ruta.is_file();
        let archivos: Vec<Archivo> = mirado
            .contenido
            .into_iter()
            .filter(|(indice, _)| elegidos.as_ref().is_none_or(|e| e.contains(indice)))
            .map(|(indice, suya)| (indice, renombres.get(&indice).cloned().unwrap_or(suya)))
            .filter_map(|(indice, suya)| {
                let suya: PathBuf = if uno_solo {
                    ruta.into()
                } else {
                    ruta.join(suya)
                };
                let datos = suya
                    .symlink_metadata()
                    .ok()
                    .filter(std::fs::Metadata::is_file)?;
                Some(Archivo {
                    indice,
                    ruta: suya,
                    tamano: datos.len(),
                    bajado: datos.len(),
                    elegido: true,
                    prioritario: false,
                    recuperable: None,
                })
            })
            .collect();
        if archivos.is_empty() {
            return Err("sus archivos ya no están en su carpeta".into());
        }
        Ok(archivos)
    }

    /// Pasa por los archivos de los torrents terminados sin preguntar a su motor.
    pub(super) fn recorrer_en_el_disco(
        &self,
        mut visita: impl FnMut(&str, &mut dyn Iterator<Item = (usize, &Path, u64)>),
    ) {
        for d in self.inner.store.listar().unwrap_or_default() {
            if let Ok(archivos) = self.archivos_de_la_terminada(&d) {
                let mut lista = archivos
                    .iter()
                    .map(|a| (a.indice, a.ruta.as_path(), a.tamano));
                visita(&d.infohash, &mut lista);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::EstadoDescarga;
    use crate::manager::pruebas::gestor;
    use crate::rqbit::OpcionesRed;

    /// Uno de varios archivos que se guardó suelto en una carpeta con cosas de otros: se sabe cuáles son los
    /// suyos, con motor y sin él.
    #[tokio::test(flavor = "multi_thread")]
    async fn de_un_torrent_suelto_se_sabe_que_es_suyo() {
        let base = std::env::temp_dir().join(format!("undaload-sueltos-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(base.join("otra/La serie")).expect("carpetas");
        let suyos = ["uno.mkv", "dos.mkv"].map(|a| base.join(a));
        for (i, a) in suyos.iter().enumerate() {
            let datos = vec![i as u8 + 1; 40_000];
            std::fs::write(a, &datos).expect("vídeo");
            let copia = base
                .join("otra/La serie")
                .join(a.file_name().expect("nombre"));
            std::fs::write(copia, datos).expect("copia");
        }
        std::fs::write(base.join("de otra.mkv"), "ajeno").expect("ajeno");
        let origen = base.join("otra/La serie");
        let torrent =
            crate::importar::ejemplo::torrent_de(&origen, librqbit::TorrentFormat::V1).await;
        let manager = gestor(&base);
        let motor = manager.rqbit().await.expect("motor");
        let id = motor
            .agregar_sobre_datos(torrent.clone(), &base, None)
            .await
            .expect("alta");
        assert!(motor.esperar_comprobacion(&id).await.expect("comprobar"));
        let ficha = Descarga {
            infohash: id.clone(),
            nombre: "La serie".into(),
            motor: EngineKind::Rqbit,
            // Se dejó de compartir: sigue terminado.
            estado: EstadoDescarga::Pausada,
            progreso: 100.0,
            tamano: Some(80_000),
            ruta: Some(base.display().to_string()),
        };
        manager.store().alta(&ficha).expect("ficha");
        let comprobar = |manager: &EngineManager| {
            let mut rutas = manager.sueltos().remove(&id).expect("está suelto");
            rutas.sort();
            let mut suyos = suyos.to_vec();
            suyos.sort();
            assert_eq!(rutas, suyos);
        };
        comprobar(&manager);
        manager.cerrar().await;
        let sin_motor = gestor(&base);
        sin_motor.store().alta(&ficha).expect("ficha");
        comprobar(&sin_motor);

        // En su propia carpeta, no.
        let suya = Descarga {
            ruta: Some(origen.display().to_string()),
            ..ficha
        };
        sin_motor.store().alta(&suya).expect("ficha");
        assert!(sin_motor.sueltos().is_empty());
        let _ = std::fs::remove_dir_all(&base);
    }

    /// B12: con la VPN caída no hay motor de torrents, pero lo terminado se ve igual. Y solo lo suyo.
    #[tokio::test(flavor = "multi_thread")]
    async fn lo_terminado_se_ve_aunque_su_motor_no_arranque() {
        let base = std::env::temp_dir().join(format!("undaload-sin-motor-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(base.join(".sesion")).expect("sesión");
        let video = base.join("obra.mkv");
        std::fs::write(&video, vec![7; 40_000]).expect("vídeo");
        std::fs::write(base.join("ajeno.mkv"), "de otra").expect("ajeno");
        let torrent =
            crate::importar::ejemplo::torrent_de(&video, librqbit::TorrentFormat::V1).await;
        let id = TorrentMirado::leer(torrent.clone())
            .expect("torrent")
            .infohash;
        std::fs::write(base.join(format!(".sesion/{id}.torrent")), torrent).expect("guardado");
        let manager = gestor(&base).con_opciones_red(OpcionesRed {
            interfaz: Some("interfaz_inexistente_undaload99".into()),
            ..OpcionesRed::default()
        });
        let mut ficha = Descarga {
            infohash: id.clone(),
            nombre: "obra.mkv".into(),
            motor: EngineKind::Rqbit,
            estado: EstadoDescarga::Completada,
            progreso: 100.0,
            tamano: Some(40_000),
            ruta: Some(video.display().to_string()),
        };
        // De un archivo suelto se guarda el archivo; de una carpeta elegida, la carpeta.
        for ruta in [&video, &base] {
            ficha.ruta = Some(ruta.display().to_string());
            manager.store().alta(&ficha).expect("ficha");
            let archivos = manager.archivos_en_el_disco(&id).expect("archivos");
            let rutas: Vec<_> = archivos.iter().map(|a| a.ruta.clone()).collect();
            assert_eq!(rutas, std::slice::from_ref(&video));
            manager.emitir(&id, 0).await.expect("se ve");
        }
        std::fs::remove_file(&video).expect("borrar");
        assert!(manager.emitir(&id, 0).await.is_err());
        // Y se quita igual, con su archivo o sin él. Lo de otra no se toca.
        std::fs::write(&video, vec![7; 40_000]).expect("vídeo");
        ficha.ruta = Some(video.display().to_string());
        manager.store().alta(&ficha).expect("ficha");
        let _basura = crate::salud::basura::Basura::de(&base);
        let movidas = manager.quitar_con_archivos(&id).await.expect("tirar");
        assert_eq!(movidas.len(), 1);
        assert!(!video.exists() && base.join("ajeno.mkv").is_file());
        assert!(manager.store().obtener(&id).expect("leer").is_none());
        manager.store().alta(&ficha).expect("ficha");
        manager.quitar(&id).await.expect("quitar");
        assert!(manager.store().obtener(&id).expect("leer").is_none());
        assert_eq!(
            manager.store().por_quitar().expect("leer"),
            std::slice::from_ref(&id)
        );
        // En cuanto hay motor, tampoco queda en su sesión ni vuelve a la lista.
        manager.elegir_red(None).await.expect("con motor");
        let filas = manager.panorama().await.expect("panorama").filas;
        assert!(filas.iter().all(|f| f.infohash != id), "{filas:?}");
        assert!(manager.store().por_quitar().expect("leer").is_empty());
        let _ = std::fs::remove_dir_all(&base);
    }
}
