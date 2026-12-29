//! Lo que la persona comparte suyo: el motor solo lo lee. Si cambia, deja de compartirse; nunca se
//! «arregla» con lo que tengan otros.

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash as _, Hasher as _};
use std::sync::PoisonError;

use super::EngineManager;
use super::en_disco::sello;
use crate::engine::EstadoDescarga;

impl EngineManager {
    /// Por qué no se comparte algo de la persona que ya no es lo que publicó.
    pub(super) fn motivo_de_lo_suyo(&self, infohash: &str) -> Option<String> {
        let (por_ed2k, _) = self.inner.store.compartido_propio(infohash).ok()??;
        let motor = self.rqbit_actual()?;
        let fila = motor
            .listar()
            .into_iter()
            .find(|f| f.infohash == infohash)?;
        if fila.comprobando || fila.progreso >= 100.0 && fila.estado != EstadoDescarga::Error {
            return None;
        }
        let (_, archivos) = motor.rutas_archivos(infohash).ok()?;
        if let Some(disco) = archivos
            .first()
            .and_then(|a| crate::salud::volumen_ausente(a))
        {
            return Some(format!("Conecta el disco «{disco}»: lo compartes desde él"));
        }
        Some(if archivos.iter().any(|a| !a.exists()) {
            "Ya no está donde lo compartías. Devuélvelo a su sitio o deja de compartirlo".to_owned()
        } else {
            // aMule sirve la copia que se hizo al compartirlo.
            let donde = if por_ed2k.is_some() {
                "ya no se comparte por torrent; por eD2k sigue la copia de entonces"
            } else {
                "ya no se comparte"
            };
            format!(
                "Ha cambiado desde que lo compartes y {donde}. Tu archivo está como lo dejaste: para \
                 compartir el de ahora, deja de compartir este y vuelve a compartirlo"
            )
        })
    }

    /// ¿Merece la pena volver a leer algo de la persona que no coincidía? Solo si ha cambiado desde la
    /// última vez: entero, puede ser un disco.
    pub(super) fn ha_vuelto_a_cambiar(&self, infohash: &str) -> bool {
        let archivos = self
            .rqbit_actual()
            .and_then(|m| m.rutas_archivos(infohash).ok());
        let mut huella = DefaultHasher::new();
        for ruta in archivos.map(|(_, r)| r).unwrap_or_default() {
            sello(&ruta).hash(&mut huella);
        }
        let huella = huella.finish();
        let mut vistos = self
            .inner
            .suyos_mirados
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        // La primera vez acaba de mirarlo el motor.
        vistos
            .insert(infohash.to_owned(), huella)
            .is_some_and(|antes| antes != huella)
    }
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};
    use std::time::{Duration, Instant};

    use crate::compartir::OpcionesCompartir;
    use crate::engine::{EstadoDescarga, Transferencia};
    use crate::manager::EngineManager;
    use crate::manager::pruebas::opciones_local_aislada;
    use crate::rqbit::RqbitEngine;
    use crate::store::Store;

    struct Banco {
        base: PathBuf,
        m: EngineManager,
        id: String,
        torrent: Vec<u8>,
    }

    impl Banco {
        /// Algo de la persona, de unos 200 KB, que se está compartiendo desde su sitio.
        async fn nuevo(nombre: &str) -> Self {
            let base = std::env::temp_dir()
                .join(format!("undaload-propias-{nombre}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&base);
            for c in ["descargas", "mío", "otro", "viejo"] {
                std::fs::create_dir_all(base.join(c)).expect("carpetas");
            }
            std::fs::write(base.join("mío/obra.bin"), vec![7; 200_000]).expect("archivo");
            std::fs::write(base.join("viejo/obra.bin"), vec![7; 200_000]).expect("copia");
            let m = Self::abrir(&base);
            let opciones = OpcionesCompartir {
                trackers: Vec::new(),
                en_ed2k: false,
                ..OpcionesCompartir::default()
            };
            let hecho = m
                .compartir(&base.join("mío/obra.bin"), opciones)
                .await
                .expect("compartir");
            let b = Self {
                m,
                id: hecho.infohash,
                torrent: std::fs::read(hecho.torrent).expect("torrent"),
                base,
            };
            b.hasta("compartirse", |f| f.estado == EstadoDescarga::Completada)
                .await;
            b
        }

        fn abrir(base: &Path) -> EngineManager {
            EngineManager::nueva(Store::abrir(&base.join("datos.sqlite")).expect("store"))
                .con_rqbit_persistente(&base.join("descargas"), &base.join("descargas/.sesion"))
        }

        fn suyo(&self) -> PathBuf {
            self.base.join("mío/obra.bin")
        }

        async fn fila(&self) -> Option<Transferencia> {
            let filas = self.m.panorama().await.expect("panorama").filas;
            filas.into_iter().find(|f| f.infohash == self.id)
        }

        async fn hasta(&self, que: &str, vale: impl Fn(&Transferencia) -> bool) {
            let limite = Instant::now() + Duration::from_secs(20);
            loop {
                let fila = self.fila().await;
                if fila.as_ref().is_some_and(&vale) {
                    return;
                }
                assert!(Instant::now() < limite, "no llega a {que}: {fila:?}");
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        }

        /// Alguien que aún tiene la versión de antes, entera, y la ofrece.
        async fn quien_tiene_la_vieja(&self) -> RqbitEngine {
            let suya = self.base.join("viejo");
            let otro = RqbitEngine::nueva_con_opciones(&suya, opciones_local_aislada())
                .await
                .expect("otro");
            let aqui = self.m.puerto_escucha().expect("puerto");
            otro.agregar_bytes_en(
                self.torrent.clone(),
                Some(&suya),
                false,
                Some(vec![([127, 0, 0, 1], aqui).into()]),
            )
            .await
            .expect("alta");
            otro
        }
    }

    impl Drop for Banco {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.base);
        }
    }

    /// La persona ha seguido trabajando en su archivo: cambia algo y crece.
    fn cambiado() -> Vec<u8> {
        let mut nuevo = vec![7; 230_000];
        nuevo[1_000..1_020].fill(9);
        nuevo
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn comprobar_algo_propio_cambiado_no_lo_toca() {
        let b = Banco::nuevo("comprobar").await;
        std::fs::write(b.suyo(), cambiado()).expect("cambiar");
        let igual = b.m.comprobar_datos(&b.id).await.expect("comprobar");
        assert!(!igual, "ya no es lo que se compartió");
        let _otro = b.quien_tiene_la_vieja().await;
        for _ in 0..40 {
            let fila = b.fila().await;
            assert!(
                fila.is_none_or(|f| f.estado != EstadoDescarga::Descargando || f.comprobando),
                "no hay nada que bajar encima"
            );
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        assert!(
            std::fs::read(b.suyo()).expect("leer") == cambiado(),
            "su archivo ya no es el que dejó"
        );
        b.m.cerrar().await;
    }

    /// Ni siquiera hace falta comprobar: al abrir la app también se mira el disco.
    #[tokio::test(flavor = "multi_thread")]
    async fn abrir_la_app_con_algo_propio_cambiado_no_lo_toca() {
        let mut b = Banco::nuevo("reabrir").await;
        b.m.cerrar().await;
        std::fs::write(b.suyo(), cambiado()).expect("cambiar");
        b.m = Banco::abrir(&b.base);
        b.hasta("mirarlo", |f| !f.comprobando).await;
        let _otro = b.quien_tiene_la_vieja().await;
        for _ in 0..40 {
            b.fila().await;
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        assert!(
            std::fs::read(b.suyo()).expect("leer") == cambiado(),
            "su archivo ya no es el que dejó"
        );
        b.m.cerrar().await;
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn lo_propio_no_se_mueve_de_donde_lo_tiene() {
        let b = Banco::nuevo("mover").await;
        let error = b.m.mover_datos(&b.id, &b.base.join("otro")).await;
        assert!(b.suyo().is_file(), "se ha llevado su original");
        assert!(error.is_err_and(|e| e.to_string().contains("tuyo")));
        b.m.cerrar().await;
    }
}
