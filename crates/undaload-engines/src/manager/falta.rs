//! Lo terminado cuyo archivo ya no está en su sitio: se borró, se movió o su disco se ha desconectado. Se
//! mira cada poco y aparte, porque un disco de red o dormido puede tardar en contestar.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use super::EngineManager;
use super::en_disco::EnDisco;
use crate::Result;
use crate::engine::{EngineKind, EstadoDescarga};
use crate::store::Descarga;

/// Cada cuánto se mira.
const CADA: Duration = Duration::from_secs(if cfg!(test) { 0 } else { 5 });

/// Lo que se vio la última vez.
#[derive(Debug, Default)]
pub(super) struct Faltas {
    estados: HashMap<String, EnDisco>,
    /// Cuándo se empezó a mirar por última vez, y si aún se está.
    desde: Option<Instant>,
    mirando: bool,
}

/// Dónde tiene que haber algo de una descarga: basta con uno.
struct Sitio {
    id: String,
    rutas: Vec<PathBuf>,
}

impl EngineManager {
    fn faltas(&self) -> MutexGuard<'_, Faltas> {
        self.inner
            .faltas
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// Las terminadas que no están donde se guardaron, y por qué. Las de eD2k se siguen por su huella.
    pub(super) fn lo_que_falta(&self) -> HashMap<String, EnDisco> {
        self.faltas().estados.clone()
    }

    /// Mira otra vez, aparte, si hace rato de la última.
    ///
    /// # Errors
    /// Si no se puede leer la lista.
    pub(super) fn mirar_lo_que_falta(&self) -> Result<()> {
        {
            let mut faltas = self.faltas();
            if faltas.mirando || faltas.desde.is_some_and(|d| d.elapsed() < CADA) {
                return Ok(());
            }
            faltas.mirando = true;
            faltas.desde = Some(Instant::now());
        }
        let sitios = self.donde_tienen_que_estar().inspect_err(|_| {
            self.faltas().mirando = false;
        })?;
        let gestor = self.clone();
        tokio::task::spawn_blocking(move || {
            let estados = sitios
                .into_iter()
                .filter_map(|s| Some((s.id, que_falta(&s.rutas)?)))
                .collect();
            let mut faltas = gestor.faltas();
            faltas.estados = estados;
            faltas.mirando = false;
        });
        Ok(())
    }

    fn donde_tienen_que_estar(&self) -> Result<Vec<Sitio>> {
        // Lo que se apartó no se ha perdido.
        let apartadas = self.inner.store.con_malware()?;
        let motor = self.rqbit_actual();
        let suyos = |d: &Descarga, ruta: &Path| {
            if d.motor != EngineKind::Rqbit {
                return None;
            }
            let (_, archivos) = motor.as_ref()?.rutas_archivos(&d.infohash).ok()?;
            let dentro = !archivos.is_empty() && archivos.iter().all(|a| a.starts_with(ruta));
            dentro.then_some(archivos)
        };
        Ok(self
            .inner
            .store
            .listar()?
            .into_iter()
            .filter(|d| d.motor != EngineKind::Amule && d.terminada())
            .filter(|d| !apartadas.contains(&d.infohash))
            .filter_map(|d| {
                let ruta = PathBuf::from(d.ruta.as_deref()?);
                // Su carpeta puede seguir ahí con cosas de otras.
                let rutas = suyos(&d, &ruta).unwrap_or_else(|| vec![ruta]);
                Some(Sitio {
                    id: d.infohash,
                    rutas,
                })
            })
            .collect())
    }

    /// Vuelve a bajar una terminada cuyo archivo ya no está, a la misma carpeta.
    ///
    /// # Errors
    /// Si su archivo sigue ahí, su disco no está o su motor no puede.
    pub async fn bajar_otra_vez(&self, infohash: &str) -> Result<()> {
        self.repetir_una(infohash).await
    }

    /// Mira si lo bajado de una web ha cambiado allí y, si es así, baja la nueva. La que había se queda al lado
    /// con otro nombre, que es el que devuelve. Nada si es la misma.
    ///
    /// # Errors
    /// Si no es de una web, no se puede saber o no se puede guardar.
    pub async fn bajar_la_nueva(&self, id: &str) -> Result<Option<PathBuf>> {
        let d = self.inner.store.obtener(id)?;
        let d = d.filter(|d| d.motor == EngineKind::Directa);
        let ruta = d.and_then(|d| d.ruta).map(PathBuf::from);
        let ruta = ruta.ok_or("eso solo se puede saber de lo que viene de una web")?;
        let directas = self.directas_instancia();
        let directas = directas.ok_or("descargas directas no configuradas")?;
        if !directas.ha_cambiado(id).await? {
            return Ok(None);
        }
        self.repetir_guardando(id, &ruta, "versión anterior")
            .await
            .map(Some)
    }

    /// Vuelve a bajar una que llegó cortada. La que hay se queda al lado con otro nombre, que es el que devuelve: puede
    /// que allí esté igual, y algo de ella sirva.
    ///
    /// # Errors
    /// Si es un torrent, que se comprueba y se repara; si no es un archivo suelto o si no se puede volver a pedir.
    /// Entonces queda como estaba.
    pub async fn bajar_la_entera(&self, id: &str) -> Result<PathBuf> {
        let d = self.inner.store.obtener(id)?;
        let d = d.filter(|d| d.motor != EngineKind::Rqbit);
        let ruta = d.and_then(|d| d.ruta).map(PathBuf::from);
        let ruta = ruta
            .filter(|r| r.is_file())
            .ok_or("no se sabe cuál de sus archivos hay que volver a descargar")?;
        self.repetir_guardando(id, &ruta, "incompleto").await
    }

    /// La baja otra vez y deja la que hay al lado, con lo que es entre paréntesis. Devuelve dónde ha quedado.
    async fn repetir_guardando(&self, id: &str, ruta: &Path, que_es: &str) -> Result<PathBuf> {
        let nombre = |parte: Option<&std::ffi::OsStr>| {
            parte.unwrap_or_default().to_string_lossy().into_owned()
        };
        let extension = match nombre(ruta.extension()) {
            suya if suya.is_empty() => suya,
            suya => format!(".{suya}"),
        };
        let antes = crate::ordenar::libre(
            ruta.parent().ok_or("no se sabe dónde está")?,
            &format!("{} ({que_es}){extension}", nombre(ruta.file_stem())),
        );
        std::fs::rename(ruta, &antes)?;
        if let Err(e) = self.repetir_una(id).await {
            // Sin la nueva, la de antes vuelve a su sitio.
            let _ = std::fs::rename(&antes, ruta);
            return Err(e);
        }
        Ok(antes)
    }

    async fn repetir_una(&self, infohash: &str) -> Result<()> {
        let d = self
            .inner
            .store
            .obtener(infohash)?
            .ok_or("esa descarga ya no está en la lista")?;
        if self.inner.store.es_compartido_propio(infohash)? {
            return Err("es algo tuyo: no hay de dónde descargarlo".into());
        }
        if let Some(ruta) = d.ruta.as_deref() {
            let ruta = Path::new(ruta);
            if let Some(disco) = crate::salud::volumen_ausente(ruta) {
                return Err(format!("el disco «{disco}» no está conectado").into());
            }
            if d.motor != EngineKind::Rqbit && ruta.exists() {
                return Err("su archivo sigue en su sitio".into());
            }
        }
        match d.motor {
            EngineKind::Rqbit => self.pedir_el_original(infohash).await?,
            EngineKind::Amule => self.pedir_otra_vez_a_ed2k(infohash).await?,
            EngineKind::Directa => self
                .directas_instancia()
                .ok_or("descargas directas no configuradas")?
                .repetir(infohash)?,
            EngineKind::Video => self.videos_configurados()?.repetir(infohash)?,
        }
        self.inner.store.olvidar_analisis(infohash)?;
        self.inner
            .store
            .actualizar(infohash, EstadoDescarga::Descargando, 0.0)?;
        self.faltas().estados.remove(infohash);
        Ok(())
    }
}

fn que_falta(rutas: &[PathBuf]) -> Option<EnDisco> {
    if let Some(disco) = rutas.first().and_then(|r| crate::salud::volumen_ausente(r)) {
        return Some(EnDisco::SinDisco(disco));
    }
    let mut motivo = None;
    for ruta in rutas {
        match ruta.symlink_metadata() {
            Ok(_) => return None,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            // Está o no está: no se puede saber.
            Err(e) => motivo = Some(EnDisco::SinPoderMirar(crate::fallos::causa(&e))),
        }
    }
    Some(motivo.unwrap_or(EnDisco::Falta))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::directa::Directas;
    use crate::manager::pruebas::gestor;
    use crate::manager::verdad::web;

    async fn hasta(m: &EngineManager, que: &str, vale: impl Fn(&super::super::Panorama) -> bool) {
        let limite = Instant::now() + Duration::from_secs(20);
        loop {
            let p = m.panorama().await.expect("panorama");
            if vale(&p) {
                return;
            }
            assert!(
                Instant::now() < limite,
                "{que}: {:?} {:?}",
                p.filas,
                p.en_disco
            );
            tokio::time::sleep(Duration::from_millis(30)).await;
        }
    }

    /// Se borra, vuelve, y se borra otra vez y se vuelve a bajar.
    #[tokio::test(flavor = "multi_thread")]
    async fn lo_que_se_borra_se_dice_y_al_volver_se_olvida() {
        let base = std::env::temp_dir().join(format!("undaload-falta-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(base.join("bajadas")).expect("base");
        let m = gestor(&base.join("bajadas"));
        *m.inner.directas.lock().expect("directas") =
            Some(Directas::nueva_para_pruebas(&base.join("directas")));
        let (url, _) = web(50_000);
        let id = m
            .agregar_directa(&url, Some("obra.bin"), None)
            .expect("directa");
        let hecha =
            |p: &super::super::Panorama| p.filas.iter().any(|f| f.infohash == id && f.terminada());
        hasta(&m, "bajar", hecha).await;
        let ruta = m.store().obtener(&id).expect("leer").expect("ficha").ruta;
        let ruta = PathBuf::from(ruta.expect("ruta"));
        assert!(m.bajar_otra_vez(&id).await.is_err(), "está ahí: no se pisa");
        let aparte = base.join("aparte.bin");
        std::fs::rename(&ruta, &aparte).expect("mover");
        hasta(&m, "echarlo en falta", |p| {
            p.en_disco.get(&id) == Some(&EnDisco::Falta)
        })
        .await;
        std::fs::rename(&aparte, &ruta).expect("volver");
        hasta(&m, "verlo volver", |p| !p.en_disco.contains_key(&id)).await;

        std::fs::remove_file(&ruta).expect("borrar");
        m.bajar_otra_vez(&id).await.expect("otra vez");
        hasta(&m, "bajarlo otra vez", |p| {
            hecha(p) && !p.en_disco.contains_key(&id)
        })
        .await;
        assert_eq!(std::fs::metadata(&ruta).expect("archivo").len(), 50_000);
        m.cerrar().await;
        let _ = std::fs::remove_dir_all(&base);
    }

    /// La cortada se vuelve a bajar y no se pierde: se queda al lado. Si no se puede pedir, todo sigue como estaba.
    #[tokio::test(flavor = "multi_thread")]
    async fn una_que_llego_cortada_se_baja_otra_vez_y_se_queda_al_lado() {
        let base = std::env::temp_dir().join(format!("undaload-cortada-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(base.join("bajadas")).expect("base");
        let m = gestor(&base.join("bajadas"));
        *m.inner.directas.lock().expect("directas") =
            Some(Directas::nueva_para_pruebas(&base.join("directas")));
        let (url, _) = web(50_000);
        let id = m
            .agregar_directa(&url, Some("obra.epub"), None)
            .expect("directa");
        let hecha =
            |p: &super::super::Panorama| p.filas.iter().any(|f| f.infohash == id && f.terminada());
        hasta(&m, "bajar", hecha).await;
        let ruta = m.store().obtener(&id).expect("leer").expect("ficha").ruta;
        let ruta = PathBuf::from(ruta.expect("ruta"));
        std::fs::write(&ruta, "media").expect("cortar");

        let antes = m.bajar_la_entera(&id).await.expect("otra vez");
        assert!(antes.ends_with("obra (incompleto).epub"), "{antes:?}");
        assert_eq!(std::fs::read(&antes).expect("sigue"), b"media");
        hasta(&m, "bajarla entera", |p| {
            hecha(p) && ruta.metadata().is_ok_and(|d| d.len() == 50_000)
        })
        .await;

        // Es de la persona: no hay a quién pedírsela, y no cambia de nombre.
        m.inner
            .store
            .registrar_compartido_propio(&id, None, None)
            .expect("suya");
        assert!(m.bajar_la_entera(&id).await.is_err());
        assert!(ruta.is_file());
        m.cerrar().await;
        let _ = std::fs::remove_dir_all(&base);
    }

    /// Lo mismo con un torrent, cuya carpeta puede seguir ahí.
    #[tokio::test(flavor = "multi_thread")]
    async fn un_torrent_borrado_se_echa_en_falta_y_al_volver_se_olvida() {
        let base = std::env::temp_dir().join(format!("undaload-falta-t-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let obra = base.join("bajadas/Obra");
        std::fs::create_dir_all(&obra).expect("base");
        std::fs::write(obra.join("uno.bin"), vec![7; 50_000]).expect("archivo");
        let m = EngineManager::nueva(crate::store::Store::en_memoria().expect("store"))
            .con_rqbit_persistente(&base.join("bajadas"), &base.join("sesion"));
        let torrent =
            crate::importar::ejemplo::torrent_de(&obra, librqbit::TorrentFormat::V1).await;
        let motor = m.rqbit().await.expect("motor");
        let id = motor
            .agregar_sobre_datos(torrent, &obra, None)
            .await
            .expect("alta");
        m.store()
            .alta(&Descarga {
                infohash: id.clone(),
                nombre: "Obra".into(),
                motor: EngineKind::Rqbit,
                estado: EstadoDescarga::Completada,
                progreso: 100.0,
                tamano: Some(50_000),
                ruta: Some(obra.display().to_string()),
            })
            .expect("ficha");
        hasta(&m, "estar entera", |p| {
            p.filas.iter().any(|f| f.infohash == id && f.terminada())
        })
        .await;
        let aparte = base.join("aparte.bin");
        std::fs::rename(obra.join("uno.bin"), &aparte).expect("mover");
        hasta(&m, "echarlo en falta", |p| {
            p.en_disco.get(&id) == Some(&EnDisco::Falta)
        })
        .await;
        std::fs::rename(&aparte, obra.join("uno.bin")).expect("volver");
        hasta(&m, "verlo volver", |p| !p.en_disco.contains_key(&id)).await;
        m.cerrar().await;
        let _ = std::fs::remove_dir_all(&base);
    }

    /// B1: por su fecha se sabe si hay que analizarlo otra vez, y abrir la app no la puede cambiar.
    #[tokio::test(flavor = "multi_thread")]
    async fn volver_a_abrir_un_torrent_entero_no_cambia_la_fecha_de_sus_archivos() {
        let base = std::env::temp_dir().join(format!("undaload-fecha-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let obra = base.join("bajadas/Obra");
        std::fs::create_dir_all(&obra).expect("base");
        let archivo = obra.join("uno.bin");
        std::fs::write(&archivo, vec![7; 50_000]).expect("archivo");
        let antes = std::time::SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        std::fs::File::options()
            .write(true)
            .open(&archivo)
            .and_then(|f| f.set_modified(antes))
            .expect("fecha");
        let store = crate::store::Store::en_memoria().expect("store");
        let abrir = || {
            EngineManager::nueva(store.clone())
                .con_rqbit_persistente(&base.join("bajadas"), &base.join("sesion"))
        };
        let torrent =
            crate::importar::ejemplo::torrent_de(&obra, librqbit::TorrentFormat::V1).await;
        let m = abrir();
        let motor = m.rqbit().await.expect("motor");
        let id = motor
            .agregar_sobre_datos(torrent, &obra, None)
            .await
            .expect("alta");
        let entera =
            |p: &super::super::Panorama| p.filas.iter().any(|f| f.infohash == id && f.terminada());
        hasta(&m, "estar entera", entera).await;
        m.cerrar().await;
        let m = abrir();
        hasta(&m, "volver a abrirse", entera).await;
        let ahora = archivo.metadata().and_then(|m| m.modified());
        assert_eq!(ahora.expect("fecha"), antes);
        m.cerrar().await;
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn un_disco_que_no_esta_no_es_un_archivo_borrado() {
        let fuera = PathBuf::from("/Volumes/UndaloadNoExiste99999/obra.mkv");
        assert_eq!(
            que_falta(&[fuera]),
            Some(EnDisco::SinDisco("UndaloadNoExiste99999".into()))
        );
        assert_eq!(que_falta(&["/no/está".into()]), Some(EnDisco::Falta));
        // De varios archivos, con que quede uno no se ha perdido.
        assert_eq!(que_falta(&["/no/está".into(), "/usr".into()]), None);
    }
}
