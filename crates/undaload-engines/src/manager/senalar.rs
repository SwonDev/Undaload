//! Lo que la persona ha movido por fuera, con el Finder: dice dónde está y sigue desde allí, sin volver a bajar nada.
//! Señalar una basta: lo que faltaba y está al lado en el mismo orden va con ella.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use super::EngineManager;
use super::mudandose::lo_suyo;
use super::por_torrent::EnLaBase;
use crate::Result;
use crate::engine::EngineKind;
use crate::rqbit::Quedan;
use crate::store::Descarga;

const NO_ESTA: &str = "en esa carpeta no están sus archivos";

/// Dónde ha quedado una que se ha señalado.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Senalada {
    pub carpeta: PathBuf,
    /// Las que han ido con ella.
    pub con_ella: Vec<String>,
}

fn esta(ruta: &Path) -> bool {
    ruta.symlink_metadata().is_ok()
}

/// Lo que cambia entre dos rutas que acaban igual: «/a/Undaload» y «/b/c» de «/a/Undaload/Cine/x» y «/b/c/Cine/x».
fn lo_que_cambia(vieja: &Path, nueva: &Path) -> (PathBuf, PathBuf) {
    let (mut vieja, mut nueva) = (vieja.to_path_buf(), nueva.to_path_buf());
    while vieja.file_name().is_some() && vieja.file_name() == nueva.file_name() {
        vieja.pop();
        nueva.pop();
    }
    (vieja, nueva)
}

impl EngineManager {
    /// La persona ha movido los archivos de una descarga por su cuenta y dice en qué carpeta están. Los de un torrent se
    /// comprueban enteros; los demás tienen que llamarse y medir lo mismo, y hay que volver a analizarlos.
    ///
    /// # Errors
    /// Si no están o no son los suyos. No se toca nada.
    pub async fn usar_carpeta(&self, infohash: &str, carpeta: &Path) -> Result<Senalada> {
        let d = self.inner.store.obtener(infohash)?;
        let d = d.ok_or("esa descarga ya no está en la lista")?;
        if self.inner.store.es_compartido_propio(infohash)? {
            return Err("es algo tuyo que compartes: vuelve a compartirlo desde su sitio".into());
        }
        let estaba = d.ruta.as_deref().map(PathBuf::from);
        let queda = match d.motor {
            EngineKind::Rqbit => {
                self.usar_carpeta_en_torrent(infohash, carpeta, false)
                    .await?
            }
            EngineKind::Directa | EngineKind::Video => {
                let estaba = estaba.as_deref().ok_or("no se sabe dónde está")?;
                // La suya, o la general con todo en su orden dentro.
                let general = self.carpeta_general();
                let en_su_orden =
                    general.and_then(|g| Some(estaba.strip_prefix(g).ok()?.to_owned()));
                let nombre = estaba.file_name().map(PathBuf::from);
                let donde = [nombre, en_su_orden];
                let mut donde = donde.into_iter().flatten().map(|r| carpeta.join(r));
                let ruta = donde.find(|r| esta(r)).ok_or(NO_ESTA)?;
                self.situar_en(&d, &ruta)?;
                ruta.parent().unwrap_or(carpeta).to_path_buf()
            }
            EngineKind::Amule => return Err("los de eD2k se buscan solos en su carpeta".into()),
        };
        let ahora = self.inner.store.obtener(infohash)?.and_then(|d| d.ruta);
        let con_ella = match estaba.zip(ahora.map(PathBuf::from)) {
            Some((estaba, ahora)) => {
                let (de, a) = lo_que_cambia(&estaba, &ahora);
                self.seguir_a_la_carpeta(&de, &a).await?
            }
            None => Vec::new(),
        };
        Ok(Senalada {
            carpeta: queda,
            con_ella,
        })
    }

    /// Las que estaban en `vieja`, ya no están y se ven en `nueva` en el mismo orden: las ha movido la persona.
    ///
    /// # Errors
    /// Si no se puede leer la lista.
    pub fn las_que_estan_en(&self, vieja: &Path, nueva: &Path) -> Result<HashSet<String>> {
        let suyas = self.movidas(vieja, nueva)?.into_iter();
        Ok(suyas.map(|(d, _)| d.infohash).collect())
    }

    fn movidas(&self, vieja: &Path, nueva: &Path) -> Result<Vec<(Descarga, PathBuf)>> {
        if vieja == nueva {
            return Ok(Vec::new());
        }
        let movida = |d: Descarga| {
            let ruta = PathBuf::from(d.ruta.as_deref()?);
            let alli = nueva.join(ruta.strip_prefix(vieja).ok()?);
            let se_ha_ido = d.motor != EngineKind::Amule
                && crate::salud::volumen_ausente(&ruta).is_none()
                && !esta(&ruta);
            (se_ha_ido && esta(&alli)).then_some((d, alli))
        };
        let suyas = self.por_mudar(vieja)?.into_iter();
        Ok(suyas.filter_map(movida).collect())
    }

    /// La persona ha llevado a `nueva` lo que había en `vieja`: cada una sigue desde donde está ahora. La que no sea la
    /// suya se queda como estaba. Dice cuáles.
    ///
    /// Al abrir se está mirando lo que hay, y a esos se les espera: aquí nadie vuelve a pedirlo después.
    ///
    /// # Errors
    /// Si no se puede leer la lista.
    pub async fn seguir_a_la_carpeta(&self, vieja: &Path, nueva: &Path) -> Result<Vec<String>> {
        let mut siguen = Vec::new();
        for (d, alli) in self.movidas(vieja, nueva)? {
            let fin = if d.motor == EngineKind::Rqbit {
                let suya = if alli.is_dir() {
                    alli.as_path()
                } else {
                    alli.parent().unwrap_or(nueva)
                };
                self.usar_carpeta_en_torrent(&d.infohash, suya, true)
                    .await
                    .map(drop)
            } else {
                self.situar_en(&d, &alli)
            };
            match fin {
                Ok(()) => siguen.push(d.infohash),
                Err(e) => undaload_sistema::diario::anotar("carpetas", e),
            }
        }
        Ok(siguen)
    }

    async fn usar_carpeta_en_torrent(
        &self,
        infohash: &str,
        carpeta: &Path,
        esperar: bool,
    ) -> Result<PathBuf> {
        let motor = self.propio(infohash).await?;
        let antes = lo_suyo(&motor, infohash).or_else(|| motor.ruta(infohash));
        let entera = self.inner.store.estuvo_entera(infohash)?;
        let queda = {
            let _cambio = self.inner.cambio.lock().await;
            let apuntes = EnLaBase(&self.inner.store, infohash);
            self.sin_perder_turno(infohash, || {
                motor.usar_carpeta(infohash, carpeta, entera, esperar, &apuntes)
            })
            .await?
        };
        self.que_lo_sigan(antes, lo_suyo(&motor, infohash));
        Ok(queda)
    }

    /// Una terminada que no es un torrent está ahora en `ruta`. Se llama y mide lo mismo, pero no se sabe si es la misma:
    /// lo que dijo el análisis ya no vale.
    fn situar_en(&self, d: &Descarga, ruta: &Path) -> Result<()> {
        let hay = ruta.symlink_metadata()?;
        if !d.terminada() || !hay.is_file() || d.tamano.is_some_and(|mide| mide != hay.len()) {
            return Err(NO_ESTA.into());
        }
        let estaba = d.ruta.as_deref().map(PathBuf::from);
        self.situar_en_su_motor(d, ruta)?;
        let quedan = Quedan {
            ruta: Some(ruta.to_path_buf()),
            ..Quedan::default()
        };
        if let Err(e) = self.inner.store.terminar_cambio(&d.infohash, &quedan) {
            if let Some(estaba) = &estaba {
                let _ = self.situar_en_su_motor(d, estaba);
            }
            return Err(e);
        }
        self.inner.store.olvidar_analisis(&d.infohash)?;
        self.que_lo_sigan(estaba, Some(ruta.to_path_buf()));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::EstadoDescarga;
    use crate::manager::pruebas::opciones_local_aislada;
    use crate::rqbit::RqbitEngine;
    use crate::store::Store;

    /// Quien elige la carpeta nueva nada más abrir pilla al motor mirando lo que hay. Se quedaba con la vieja, y no se
    /// volvía a intentar.
    #[tokio::test(flavor = "multi_thread")]
    async fn si_se_estaba_comprobando_tambien_sigue_a_la_carpeta() {
        let raiz = std::env::temp_dir().join(format!("undaload-seguir-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&raiz);
        std::fs::create_dir_all(raiz.join("bajadas/Obra")).expect("carpetas");
        let raiz = raiz.canonicalize().expect("raíz");
        let (vieja, nueva) = (raiz.join("bajadas"), raiz.join("sitio nuevo"));
        let obra = vieja.join("Obra");
        // Comprobarla tarda lo bastante para pillarlo a medias.
        let trozo: Vec<u8> = (0..1_048_573_u32).map(|i| (i / 7) as u8).collect();
        std::fs::write(obra.join("uno.bin"), trozo.repeat(128)).expect("uno");
        let bytes = crate::importar::ejemplo::torrent_de(&obra, librqbit::TorrentFormat::V1).await;
        let motor = RqbitEngine::nueva_con_opciones(&vieja, opciones_local_aislada())
            .await
            .expect("motor");
        let m = EngineManager::nueva(Store::en_memoria().expect("store"))
            .con_rqbit_persistente(&vieja, &raiz.join("sesion"));
        *m.inner.rqbit_cache.write().await = Some(motor.clone());
        let id = motor
            .agregar_bytes_en(bytes, Some(&obra), true, None)
            .await
            .expect("alta");
        assert!(motor.esperar_comprobacion(&id).await.expect("entera"));
        let ficha = Descarga {
            infohash: id.clone(),
            nombre: "Obra".into(),
            motor: EngineKind::Rqbit,
            estado: EstadoDescarga::Completada,
            progreso: 100.0,
            tamano: None,
            ruta: Some(obra.display().to_string()),
        };
        m.store().alta(&ficha).expect("ficha");

        let apuntes = EnLaBase(&m.inner.store, &id);
        motor.comprobar_datos(&id, &apuntes).await.expect("empieza");
        std::fs::rename(&vieja, &nueva).expect("mover");
        assert!(
            motor.exigir_comprobado(&id).is_err(),
            "tenía que pillarlo comprobándose: la prueba no probaría nada"
        );
        let siguen = m.seguir_a_la_carpeta(&vieja, &nueva).await.expect("sigue");
        assert_eq!(siguen, std::slice::from_ref(&id));
        assert_eq!(motor.carpeta_de(&id), Some(nueva.join("Obra")));
        let ruta = m.store().obtener(&id).expect("leer").and_then(|d| d.ruta);
        let ruta = ruta.expect("consta");
        assert!(Path::new(&ruta).starts_with(&nueva), "{ruta}");
        m.cerrar().await;
        let _ = std::fs::remove_dir_all(raiz);
    }

    #[test]
    fn de_dos_rutas_se_sabe_que_carpeta_ha_cambiado() {
        let cambia = |a: &str, b: &str| lo_que_cambia(Path::new(a), Path::new(b));
        let son = |a: &str, b: &str| (PathBuf::from(a), PathBuf::from(b));
        assert_eq!(
            cambia("/a/Undaload/Cine/x.mkv", "/b/Cine/x.mkv"),
            son("/a/Undaload", "/b")
        );
        assert_eq!(cambia("/a/x", "/a/x"), son("/", "/"));
        assert_eq!(cambia("/a/x", "/a/y"), son("/a/x", "/a/y"));
    }
}
