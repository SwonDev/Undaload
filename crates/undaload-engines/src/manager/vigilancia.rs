//! Carpetas: la que se vigila y la que toca a cada tipo de contenido.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::PoisonError;
use std::time::{Duration, Instant, SystemTime};

use super::EngineManager;
use crate::Result;
use crate::control::TipoContenido;
use crate::salud::{self, CausaFallo};

/// Cada cuánto se mira la carpeta vigilada si macOS no avisa de lo que cambia en ella.
const INTERVALO_VIGILANCIA: Duration = Duration::from_secs(2);
/// Cada cuánto se mira si ha vuelto, cuando no está.
const SI_HA_VUELTO: Duration = Duration::from_secs(60);
/// Lo que se espera para volver a probar con uno que no ha entrado: quizá ya lo comparta alguien.
const OTRA_VEZ: Duration = Duration::from_secs(10 * 60);

impl EngineManager {
    /// Devuelve (y crea si no existe) la subcarpeta correspondiente a `tipo` dentro de la
    /// carpeta de descargas.
    pub fn carpeta_para(&self, tipo: TipoContenido) -> Result<PathBuf> {
        let base = self
            .inner
            .rqbit_carpeta
            .as_ref()
            .ok_or("no hay carpeta de descargas configurada")?;
        let destino = base.join(tipo.nombre_carpeta());
        salud::crear_carpeta_segura(&destino).map_err(|e| {
            let causa = CausaFallo::clasificar_io(&e, Some(&destino));
            if causa == CausaFallo::Otro {
                format!(
                    "no se pudo crear la carpeta {} para {}: {}",
                    destino.display(),
                    tipo.nombre_carpeta(),
                    crate::fallos::causa(&e)
                )
            } else {
                causa.mensaje_usuario(Some(&destino))
            }
        })?;
        Ok(destino)
    }

    /// Activa o detiene la vigilancia de una carpeta para añadir automáticamente archivos
    /// `.torrent` nuevos marcándolos con un archivo lateral `.añadido` sin borrarlos.
    pub fn vigilar_carpeta(&self, carpeta: Option<PathBuf>) {
        if let Some(previa) = self
            .inner
            .tarea_vigilada
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take()
        {
            previa.abort();
        }
        *self
            .inner
            .carpeta_vigilada
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = carpeta.clone();
        if let Some(carpeta) = carpeta
            && let Some(rt) = self.ejecutor()
        {
            let tarea = rt.spawn(self.clone().cuidar_la_vigilada(carpeta));
            *self
                .inner
                .tarea_vigilada
                .lock()
                .unwrap_or_else(PoisonError::into_inner) = Some(tarea);
        }
    }

    /// Mira la carpeta vigilada cuando macOS avisa de que ha cambiado, y cuando toca volver a probar con algo
    /// que no entró.
    async fn cuidar_la_vigilada(self, carpeta: PathBuf) {
        let cambia = std::sync::Arc::new(tokio::sync::Notify::new());
        let mut vigilante = None;
        loop {
            // Antes de mirar: lo que llegue mientras tanto también avisa.
            if !carpeta.is_dir() {
                vigilante = None;
            } else if vigilante.is_none() {
                let cambia = cambia.clone();
                let desde = crate::fsevents::ahora();
                let carpetas = std::slice::from_ref(&carpeta);
                vigilante = crate::fsevents::vigilar(carpetas, desde, move |_| cambia.notify_one())
                    .inspect_err(|e| undaload_sistema::diario::anotar("carpeta vigilada", e))
                    .ok();
            }
            // Si no se puede leer ahora, se vuelve a mirar en la siguiente vuelta.
            let _ = self.escanear_carpeta_vigilada().await;
            let espera = if vigilante.is_some() {
                self.recogidos().cuando_probar()
            } else if carpeta.is_dir() {
                Some(INTERVALO_VIGILANCIA)
            } else {
                Some(SI_HA_VUELTO)
            };
            let toca = async {
                match espera {
                    Some(espera) => tokio::time::sleep(espera).await,
                    None => std::future::pending().await,
                }
            };
            tokio::select! {
                () = cambia.notified() => {}
                () = toca => {}
            }
        }
    }

    /// Llama a `avisar` cuando pase algo que la interfaz no ha pedido.
    pub fn al_haber_algo_nuevo(&self, avisar: impl Fn() + Send + Sync + 'static) {
        let _ = self.inner.al_haber_algo_nuevo.set(Box::new(avisar));
    }

    pub(super) fn hay_algo_nuevo(&self) {
        if let Some(avisar) = self.inner.al_haber_algo_nuevo.get() {
            avisar();
        }
    }

    /// Escanea una vez la carpeta vigilada, añade los `.torrent` no marcados y deja un marcador
    /// `<archivo>.añadido` sin borrar el `.torrent` original.
    pub async fn escanear_carpeta_vigilada(&self) -> Result<Vec<String>> {
        let Some(carpeta) = self
            .inner
            .carpeta_vigilada
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
        else {
            return Ok(Vec::new());
        };
        if !carpeta.is_dir() {
            return Ok(Vec::new());
        }
        self.recogidos()
            .contados
            .retain(|ruta, _| ruta.starts_with(&carpeta) && ruta.exists());
        let mut entradas = tokio::fs::read_dir(&carpeta).await?;
        let mut anadidos = Vec::new();
        while let Some(entrada) = entradas.next_entry().await? {
            let ruta = entrada.path();
            let extension = ruta
                .extension()
                .map(|e| e.to_string_lossy().to_ascii_lowercase());
            if !matches!(extension.as_deref(), Some("torrent" | "magnet")) {
                continue;
            }
            let marcador = ruta_marcador_torrent(&ruta);
            let ya = self
                .inner
                .sin_marca
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .contains(&ruta);
            if ya || marcador.exists() {
                continue;
            }
            let Some(version) = version_de(&ruta).await else {
                continue;
            };
            if !self.recogidos().empezar(&ruta, version) {
                continue;
            }
            if extension.as_deref() == Some("magnet") {
                let magnet = match leer_magnet(&ruta).await {
                    Ok(magnet) => magnet,
                    Err(motivo) => {
                        self.recogidos().fallar(&ruta, version, motivo);
                        self.hay_algo_nuevo();
                        continue;
                    }
                };
                // Encontrar a quien lo comparte puede tardar minutos: los demás no esperan por él.
                let gestor = self.clone();
                tokio::spawn(async move {
                    let alta = gestor.agregar_en(&magnet, None).await;
                    gestor.recoger(&ruta, version, alta).await;
                });
            } else {
                let alta = self.agregar_archivo(&ruta).await;
                anadidos.extend(self.recoger(&ruta, version, alta).await);
            }
        }
        Ok(anadidos)
    }

    /// Marca lo que ha entrado, o apunta por qué no.
    async fn recoger(&self, ruta: &Path, version: Version, alta: Result<String>) -> Option<String> {
        let entra = match alta {
            Ok(infohash) => {
                // Sin marca se recuerda mientras la app siga abierta: lo que se quite no vuelve solo.
                if tokio::fs::write(ruta_marcador_torrent(ruta), infohash.as_bytes())
                    .await
                    .is_err()
                {
                    self.inner
                        .sin_marca
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .insert(ruta.to_path_buf());
                }
                let mut recogidos = self.recogidos();
                recogidos.vistos.remove(ruta);
                recogidos.contados.remove(ruta);
                recogidos.entrados.push(infohash.clone());
                Some(infohash)
            }
            Err(e) => {
                let motivo = crate::fallos::frase(e.as_ref());
                self.recogidos().fallar(ruta, version, motivo);
                None
            }
        };
        self.hay_algo_nuevo();
        entra
    }

    fn recogidos(&self) -> std::sync::MutexGuard<'_, Recogidos> {
        self.inner
            .recogidos
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// Los archivos de la carpeta vigilada que no han podido entrar desde la última vez que se preguntó, y
    /// por qué. De cada uno se dice una sola vez mientras siga igual.
    #[must_use]
    pub fn no_recogidos(&self) -> Vec<(PathBuf, String)> {
        std::mem::take(&mut self.recogidos().por_contar)
    }

    /// Las descargas que han entrado por la carpeta vigilada desde la última vez que se preguntó.
    #[must_use]
    pub fn recien_recogidos(&self) -> Vec<String> {
        std::mem::take(&mut self.recogidos().entrados)
    }

    /// Los que siguen sin entrar ahora mismo.
    #[must_use]
    pub fn sin_recoger(&self) -> Vec<PathBuf> {
        let recogidos = self.recogidos();
        let mut siguen: Vec<PathBuf> = recogidos.contados.keys().cloned().collect();
        siguen.sort();
        siguen
    }
}

/// Tamaño y fecha: si cambian, es otro archivo y merece otra oportunidad.
type Version = (u64, Option<SystemTime>);

/// Lo que ya se ha intentado con lo que hay en la carpeta vigilada.
#[derive(Default)]
pub(super) struct Recogidos {
    /// Con qué versión de cada archivo, y cuándo se puede volver a probar. Nada si se está en ello.
    vistos: HashMap<PathBuf, (Version, Option<Instant>)>,
    /// Los que ya se han contado, con esa versión.
    contados: HashMap<PathBuf, Version>,
    por_contar: Vec<(PathBuf, String)>,
    /// Los que han entrado desde la última vez que se preguntó.
    entrados: Vec<String>,
}

impl Recogidos {
    /// ¿Toca intentarlo? Si sí, consta que se está en ello.
    fn empezar(&mut self, ruta: &Path, version: Version) -> bool {
        let toca = match self.vistos.get(ruta) {
            Some((de, _)) if *de != version => true,
            Some((_, cuando)) => cuando.is_some_and(|c| Instant::now() >= c),
            None => true,
        };
        if toca {
            self.vistos.insert(ruta.to_path_buf(), (version, None));
        }
        toca
    }

    /// Lo que falta para volver a probar con el primero que no entró. Nada si han entrado todos.
    fn cuando_probar(&self) -> Option<Duration> {
        let primero = self
            .vistos
            .values()
            .filter_map(|(_, cuando)| *cuando)
            .min()?;
        Some(primero.saturating_duration_since(Instant::now()))
    }

    fn fallar(&mut self, ruta: &Path, version: Version, motivo: String) {
        self.vistos.insert(
            ruta.to_path_buf(),
            (version, Some(Instant::now() + OTRA_VEZ)),
        );
        if self.contados.insert(ruta.to_path_buf(), version) != Some(version) {
            self.por_contar.push((ruta.to_path_buf(), motivo));
        }
    }
}

async fn version_de(ruta: &Path) -> Option<Version> {
    let datos = tokio::fs::metadata(ruta).await.ok()?;
    Some((datos.len(), datos.modified().ok()))
}

/// El magnet de un archivo `.magnet`.
///
/// # Errors
/// Con el motivo, para la persona, si es otra cosa o demasiado grande.
async fn leer_magnet(ruta: &Path) -> std::result::Result<String, String> {
    const MAXIMO: u64 = 32 * 1024;
    const NO_ES: &str = "No lleva dentro un magnet";
    let no_se_lee = |e: std::io::Error| crate::fallos::frase(&e);
    if tokio::fs::metadata(ruta).await.map_err(no_se_lee)?.len() > MAXIMO {
        return Err(NO_ES.to_owned());
    }
    let texto = tokio::fs::read_to_string(ruta)
        .await
        .map_err(|_| NO_ES.to_owned())?;
    let magnet = texto.trim();
    (!magnet.contains(char::is_whitespace) && crate::engine::magnet_infohash(magnet).is_some())
        .then(|| magnet.to_owned())
        .ok_or_else(|| NO_ES.to_owned())
}

fn ruta_marcador_torrent(ruta: &Path) -> PathBuf {
    let mut nombre = ruta.as_os_str().to_owned();
    nombre.push(".añadido");
    PathBuf::from(nombre)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::compartir::OpcionesCompartir;
    use crate::manager::pruebas::quien_comparte;
    use crate::store::Store;

    #[tokio::test]
    async fn carpeta_para_y_agregar_en_aplican_destino_real() {
        let base = std::env::temp_dir().join(format!("undaload-mgr-cat-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).expect("base");

        let manager = EngineManager::nueva(Store::en_memoria().expect("store"))
            .con_rqbit_persistente(&base, &base.join(".sesion"));
        let peliculas = manager
            .carpeta_para(TipoContenido::Peliculas)
            .expect("peliculas");
        assert!(peliculas.is_dir());
        assert_eq!(peliculas, base.join("Películas"));

        let (_otro, _, magnet) = quien_comparte(&base).await;
        let h = manager
            .agregar_en(&magnet, Some(peliculas.clone()))
            .await
            .expect("agregar_en");
        let reg = manager
            .store()
            .obtener(&h)
            .expect("obtener")
            .expect("registro");
        assert_eq!(
            reg.ruta.as_deref(),
            Some(peliculas.to_string_lossy().as_ref())
        );

        let _ = std::fs::remove_dir_all(&base);
    }

    /// Lo que llega entra sin que nadie pregunte, y se avisa a la interfaz.
    #[tokio::test(flavor = "multi_thread")]
    async fn lo_que_llega_a_la_carpeta_vigilada_avisa_solo() {
        let base = std::env::temp_dir().join(format!("undaload-avisa-{}", std::process::id()));
        std::fs::create_dir_all(&base).expect("base");
        let m = EngineManager::nueva(Store::en_memoria().expect("store"))
            .con_ejecutor(tokio::runtime::Handle::current());
        let avisado = std::sync::Arc::new(tokio::sync::Notify::new());
        let suyo = avisado.clone();
        m.al_haber_algo_nuevo(move || suyo.notify_one());
        m.vigilar_carpeta(Some(base.clone()));
        tokio::time::sleep(Duration::from_secs(1)).await;
        let malo = base.join("no-es.magnet");
        std::fs::write(&malo, "esto no es un magnet").expect("magnet");
        tokio::time::timeout(Duration::from_secs(15), avisado.notified())
            .await
            .expect("macOS avisa y se mira");
        assert_eq!(m.no_recogidos().len(), 1);
        let otra = m.recogidos().cuando_probar().expect("se volverá a probar");
        assert!(otra > Duration::from_secs(500));
        m.vigilar_carpeta(None);
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn vigilar_una_carpeta_desde_la_interfaz_no_cierra_la_app() {
        let motor = tokio::runtime::Runtime::new().expect("motor");
        // Sin nadie que lance tareas no hace nada, pero tampoco se cae.
        let suelto = EngineManager::nueva(Store::en_memoria().expect("store"));
        suelto.vigilar_carpeta(Some(std::env::temp_dir()));
        assert!(suelto.inner.tarea_vigilada.lock().expect("lock").is_none());

        let gestor = EngineManager::nueva(Store::en_memoria().expect("store"))
            .con_ejecutor(motor.handle().clone());
        gestor.vigilar_carpeta(Some("/no/existe".into()));
        assert!(gestor.inner.tarea_vigilada.lock().expect("lock").is_some());
        gestor.vigilar_carpeta(None);
        assert!(gestor.inner.tarea_vigilada.lock().expect("lock").is_none());
    }

    #[tokio::test]
    async fn vigilar_carpeta_anade_sin_borrar_ni_duplicar() {
        let base = std::env::temp_dir().join(format!("undaload-mgr-watch-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let descargas = base.join("descargas");
        let watch = base.join("watch");
        std::fs::create_dir_all(&descargas).expect("descargas");
        std::fs::create_dir_all(&watch).expect("watch");

        // Construimos un .torrent válido y lo copiamos a `watch`.
        let origen = base.join("origen.bin");
        std::fs::write(&origen, vec![9u8; 32_768]).expect("origen");
        let sesion_tmp = base.join("ses");
        std::fs::create_dir_all(&sesion_tmp).expect("ses");
        let generado = tokio::task::spawn_blocking(move || {
            crate::compartir::construir_torrent(
                &origen,
                &OpcionesCompartir {
                    nombre: None,
                    trackers: vec![],
                    privado: false,
                    en_ed2k: true,
                    ..OpcionesCompartir::default()
                },
            )
        })
        .await
        .expect("join")
        .expect("construir");
        let torrent_watch = watch.join("prueba.torrent");
        std::fs::write(&torrent_watch, &generado.bytes).expect("escribir");

        let manager = EngineManager::nueva(Store::en_memoria().expect("store"))
            .con_rqbit_persistente(&descargas, &descargas.join(".sesion"));
        manager.vigilar_carpeta(Some(watch.clone()));
        let primero = manager.escanear_carpeta_vigilada().await.expect("scan 1");
        assert_eq!(primero, vec![generado.infohash.clone()]);
        assert!(
            torrent_watch.exists(),
            "no debe borrar el .torrent original"
        );
        assert!(ruta_marcador_torrent(&torrent_watch).exists());

        // Segundo escaneo: no vuelve a añadirlo.
        let segundo = manager.escanear_carpeta_vigilada().await.expect("scan 2");
        assert!(segundo.is_empty());

        // Un `.magnet` se lee; lo que no lo es se deja en paz.
        let magnet = "magnet:?xt=urn:btih:08ada5a7a6183aae1e09d831df6748d566095a10";
        std::fs::write(watch.join("a.magnet"), format!("{magnet}\n")).expect("magnet");
        std::fs::write(watch.join("b.magnet"), "hola qué tal").expect("otro");
        assert_eq!(
            leer_magnet(&watch.join("a.magnet")).await.as_deref(),
            Ok(magnet)
        );
        assert!(leer_magnet(&watch.join("b.magnet")).await.is_err());

        manager.vigilar_carpeta(None);
        let _ = std::fs::remove_dir_all(&base);
    }

    /// Uno roto, uno que no comparte nadie y uno bueno: el bueno entra ya, y de los otros se avisa.
    #[tokio::test(flavor = "multi_thread")]
    async fn ni_uno_roto_ni_uno_sin_gente_frenan_a_los_demas() {
        let base = std::env::temp_dir().join(format!("undaload-mgr-atasco-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let watch = base.join("watch");
        std::fs::create_dir_all(&watch).expect("watch");
        let origen = base.join("origen.bin");
        std::fs::write(&origen, vec![5; 32_768]).expect("origen");
        let bueno =
            crate::importar::ejemplo::torrent_de(&origen, librqbit::TorrentFormat::V1).await;
        // El orden en que se leen es el de sus nombres: el bueno va detrás.
        // Hay alguien, pero no contesta: es lo que hace esperar hasta rendirse.
        let mudo = std::net::TcpListener::bind("127.0.0.1:0").expect("mudo");
        let puerto = mudo.local_addr().expect("puerto").port();
        std::fs::write(
            watch.join("a.magnet"),
            format!(
                "magnet:?xt=urn:btih:08ada5a7a6183aae1e09d831df6748d566095a10&x.pe=127.0.0.1:{puerto}"
            ),
        )
        .expect("sin gente");
        std::fs::write(watch.join("b.torrent"), "esto no es un torrent").expect("roto");
        std::fs::write(watch.join("c.torrent"), bueno).expect("bueno");
        std::fs::create_dir_all(base.join("descargas")).expect("descargas");
        let manager = crate::manager::pruebas::gestor(&base.join("descargas"));
        *manager.inner.carpeta_vigilada.lock().expect("carpeta") = Some(watch.clone());

        let antes = Instant::now();
        let vuelta = manager.escanear_carpeta_vigilada();
        let entrados = tokio::time::timeout(Duration::from_secs(5), vuelta)
            .await
            .expect("el que no comparte nadie no hace esperar")
            .expect("vuelta");
        println!("en {:?}", antes.elapsed());
        assert_eq!(entrados.len(), 1);
        let avisos = manager.no_recogidos();
        assert!(
            avisos.iter().any(|(r, _)| r.ends_with("b.torrent")),
            "{avisos:?}"
        );
        // Mientras siga igual no se repite ni el intento ni el aviso.
        manager.escanear_carpeta_vigilada().await.expect("otra");
        let otra = manager.no_recogidos();
        assert!(
            !otra.iter().any(|(r, _)| r.ends_with("b.torrent")),
            "{otra:?}"
        );
        std::fs::write(watch.join("b.torrent"), "ni esto tampoco lo es").expect("otro");
        manager.escanear_carpeta_vigilada().await.expect("cambiado");
        let del_roto = |(ruta, _): &(PathBuf, String)| ruta.ends_with("b.torrent");
        assert_eq!(
            manager
                .no_recogidos()
                .iter()
                .filter(|a| del_roto(a))
                .count(),
            1
        );
        manager.cerrar().await;
        let _ = std::fs::remove_dir_all(&base);
    }

    #[tokio::test]
    async fn en_una_carpeta_que_no_deja_marcar_no_se_vuelve_a_anadir_lo_quitado() {
        let base = std::env::temp_dir().join(format!("undaload-mgr-marca-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let watch = base.join("watch");
        std::fs::create_dir_all(&watch).expect("watch");
        let origen = base.join("origen.bin");
        std::fs::write(&origen, vec![7u8; 32_768]).expect("origen");
        let generado = tokio::task::spawn_blocking(move || {
            crate::compartir::construir_torrent(
                &origen,
                &OpcionesCompartir {
                    nombre: None,
                    trackers: vec![],
                    privado: false,
                    en_ed2k: true,
                    ..OpcionesCompartir::default()
                },
            )
        })
        .await
        .expect("join")
        .expect("construir");
        std::fs::write(watch.join("a.torrent"), generado.bytes).expect("torrent");
        std::fs::create_dir_all(base.join("descargas")).expect("descargas");
        let manager = crate::manager::pruebas::gestor(&base.join("descargas"));
        *manager.inner.carpeta_vigilada.lock().expect("carpeta") = Some(watch.clone());
        let _cerrada = crate::guardado::SoloLectura::en(&watch);
        let primero = manager.escanear_carpeta_vigilada().await.expect("uno");
        assert_eq!(primero.len(), 1);
        manager.quitar(&primero[0]).await.expect("quitar");
        let segundo = manager.escanear_carpeta_vigilada().await.expect("dos");
        assert!(segundo.is_empty(), "{segundo:?}");
    }
}
