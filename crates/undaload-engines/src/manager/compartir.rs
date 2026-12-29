//! Lo que comparte la persona y hasta cuándo se comparte lo bajado.

use std::path::{Path, PathBuf};
use std::sync::PoisonError;
use std::time::Duration;

use super::EngineManager;
use crate::Result;
use crate::amule::AmlueapiClient;
use crate::compartir::{Compartido, OpcionesCompartir};
use crate::engine::{EngineKind, EstadoDescarga, Transferencia};
use crate::fallos::HaFallado as _;
use crate::store::{AjustesTorrent, Descarga, ReglaCompartir};

impl EngineManager {
    /// Fija el ratio máximo para descargas completadas de librqbit (`None` = sin límite).
    pub fn limite_ratio(&self, ratio: Option<f64>) {
        let limpio = ratio.filter(|r| r.is_finite() && *r >= 0.0);
        *self
            .inner
            .limite_ratio_val
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = limpio;
        if limpio.is_none()
            && let Ok(mut pausados) = self.inner.pausados_por_ratio.try_lock()
        {
            pausados.clear();
        }
    }

    /// Cuánto se sigue compartiendo una descarga después de terminar (`None` = sin límite).
    pub fn limite_tiempo_compartiendo(&self, tiempo: Option<Duration>) {
        *self
            .inner
            .limite_tiempo_val
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = tiempo;
    }

    /// ¿Lleva compartiéndose más de `limite`?
    fn compartida_de_sobra(&self, infohash: &str, limite: Option<Duration>) -> bool {
        let ahora = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs() as i64);
        limite.is_some_and(|l| {
            self.inner
                .store
                .compartida_desde(infohash)
                .is_ok_and(|fin| ahora - fin > l.as_secs() as i64)
        })
    }

    /// ¿Ha llegado una terminada a lo que se eligió para dejar de compartirla?
    pub(super) fn ya_ha_compartido_bastante(
        &self,
        fila: &Transferencia,
        propios: Option<&AjustesTorrent>,
    ) -> bool {
        let (ratio, tiempo) = match propios.map(|a| a.regla).unwrap_or_default() {
            ReglaCompartir::General => (
                *self
                    .inner
                    .limite_ratio_val
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner),
                *self
                    .inner
                    .limite_tiempo_val
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner),
            ),
            ReglaCompartir::Siempre => return false,
            ReglaCompartir::Propia { ratio, tiempo } => (ratio, tiempo),
        };
        // El motor cuenta lo subido desde que arrancó; el almacén, desde siempre.
        let subido = fila
            .subido
            .max(propios.map(|a| a.subido).filter(|s| *s > 0));
        let pasa_de_ratio = match (ratio, subido, fila.tamano) {
            (Some(max), Some(subido), Some(tamano)) if tamano > 0 => {
                subido as f64 / tamano as f64 >= max
            }
            _ => false,
        };
        pasa_de_ratio || self.compartida_de_sobra(&fila.infohash, tiempo)
    }

    /// Vuelve a compartir un torrent terminado. Si ya había llegado a lo que se eligió para dejar de
    /// hacerlo, desde ahora es sin límite: si no, se pararía otra vez él solo. Dice si lo ha cambiado.
    ///
    /// # Errors
    /// Si su motor no lo admite o no se puede guardar.
    pub async fn volver_a_compartir(&self, infohash: &str) -> Result<bool> {
        let filas = self.listar_de(EngineKind::Rqbit).await?;
        let fila = filas
            .iter()
            .find(|f| f.infohash == infohash)
            .ok_or("ese torrent ya no está en la lista")?;
        let ajustes = self.inner.store.ajustes_torrent(infohash)?;
        let nadie = ajustes.regla == ReglaCompartir::General
            && self.nadie_la_pide(fila, std::time::Instant::now());
        let sin_limite = nadie || self.ya_ha_compartido_bastante(fila, Some(&ajustes));
        if sin_limite {
            self.fijar_regla(infohash, ReglaCompartir::Siempre).await?;
        }
        self.retomar(infohash).await?;
        Ok(sin_limite)
    }

    /// Pausa una sola vez cada descarga completada que supere el ratio o el tiempo elegidos.
    /// Solo marca el infohash como pausado si la llamada al motor tuvo éxito, de modo que un
    /// fallo transitorio se reintente en el siguiente ciclo.
    pub(super) async fn aplicar_limite_ratio(
        &self,
        filas: &mut [Transferencia],
        fallos: &mut Vec<(EngineKind, String)>,
    ) {
        let ajustes = self.inner.store.todos_ajustes().unwrap_or_default();
        for fila in filas {
            if fila.estado != EstadoDescarga::Completada {
                continue;
            }
            let suyos = ajustes.get(&fila.infohash);
            let sin_regla = suyos.is_none_or(|a| a.regla == ReglaCompartir::General);
            let nadie = sin_regla && self.nadie_la_pide(fila, std::time::Instant::now());
            if !nadie && !self.ya_ha_compartido_bastante(fila, suyos) {
                continue;
            }
            // Lo que la persona comparte suyo no lo ha bajado: se comparte hasta que ella lo quite.
            if self
                .inner
                .store
                .es_compartido_propio(&fila.infohash)
                .unwrap_or(true)
            {
                continue;
            }
            if self
                .inner
                .pausados_por_ratio
                .lock()
                .await
                .contains(&fila.infohash)
            {
                continue;
            }
            let res = match fila.motor {
                EngineKind::Rqbit => match self.rqbit_actual() {
                    Some(motor) => motor.pausar(&fila.infohash).await,
                    None => continue,
                },
                // eD2k comparte siempre lo que hay en su carpeta; Ajustes ya lo dice.
                EngineKind::Amule | EngineKind::Directa | EngineKind::Video => continue,
            };
            match res {
                Ok(()) => {
                    self.inner
                        .pausados_por_ratio
                        .lock()
                        .await
                        .insert(fila.infohash.clone());
                    fila.estado = EstadoDescarga::Pausada;
                }
                Err(err) => {
                    fallos.push((
                        fila.motor,
                        format!(
                            "No se pudo pausar una descarga al llegar a su límite de compartir: {}",
                            crate::fallos::causa(&err)
                        ),
                    ));
                }
            }
        }
    }

    /// Crea un `.torrent` de un archivo o carpeta, lo guarda en la carpeta de sesión y lo deja
    /// sembrando en el sitio sin mover ni modificar los originales.
    ///
    /// Si eD2k está activo y la compartición no es privada, publica también lo elegido en eD2k/Kad
    /// usando una carpeta aislada dentro de los datos de la app (clon APFS o enlace duro, sin
    /// duplicar espacio ni exponer vecinos). Si eD2k falla, el torrent sigue activo y se informa
    /// en [`Compartido::aviso_ed2k`].
    pub async fn compartir(&self, ruta: &Path, opciones: OpcionesCompartir) -> Result<Compartido> {
        let en_ed2k = opciones.en_ed2k && !opciones.privado;
        let sesion_dir = self
            .inner
            .rqbit_sesion
            .as_deref()
            .or(self.inner.rqbit_carpeta.as_deref())
            .ok_or("librqbit sin carpeta de sesión")?
            .to_path_buf();
        self.estrenar_red().await;
        let motor = self.rqbit().await?;
        let mut compartido = motor.compartir(ruta, &sesion_dir, opciones).await?;

        // Registra como compartición propia antes de cualquier panorama() para no cuarentenar
        // ni quitar bits de ejecución a archivos propios de la persona. Sin eso no se comparte.
        let store = &self.inner.store;
        let apuntado = store
            .registrar_compartido_propio(&compartido.infohash, None, None)
            .and_then(|()| {
                store.alta(&Descarga {
                    infohash: compartido.infohash.clone(),
                    nombre: compartido.nombre.clone(),
                    motor: EngineKind::Rqbit,
                    estado: EstadoDescarga::Completada,
                    progreso: 100.0,
                    tamano: Some(compartido.tamano),
                    ruta: Some(ruta.to_string_lossy().into_owned()),
                })
            });
        if let Err(error) = apuntado {
            // Lo que ya se compartía antes de pedirlo otra vez conserva su ficha y sigue.
            if matches!(store.obtener(&compartido.infohash), Ok(None)) {
                self.sacar_del_motor(&motor, &compartido.infohash).await;
                let _ = store
                    .quitar_compartido_propio(&compartido.infohash)
                    .ha_fallado("motor");
            }
            return Err(error);
        }

        // Publicarlo puede tener que leer el archivo entero. Con el cerrojo cogido, mientras tanto no se podría listar,
        // parar ni cerrar nada de eD2k.
        if en_ed2k && let Err(e) = self.despertar_ed2k().await {
            compartido.aviso_ed2k = Some(format!(
                "No se pudo publicar en eD2k: {}",
                crate::fallos::causa(&e)
            ));
        }
        if en_ed2k && let Ok(cliente) = self.amule_cliente().await {
            match self
                .publicar_en_ed2k(&cliente, ruta, &compartido.infohash, compartido.tamano)
                .await
            {
                Ok((carpeta_staging, enlace_ed2k)) => {
                    let apuntado = self.inner.store.registrar_compartido_propio(
                        &compartido.infohash,
                        Some(&carpeta_staging),
                        enlace_ed2k.as_deref(),
                    );
                    match apuntado {
                        Ok(()) => {
                            compartido.en_ed2k = true;
                            compartido.ed2k = enlace_ed2k;
                        }
                        // Sin apuntarlo, al quitarlo seguiría publicado.
                        Err(err) => {
                            // Sin la carpeta no queda nada que servir, lo diga aMule o no.
                            let _ = std::fs::remove_dir_all(&carpeta_staging);
                            let _ = cliente.dejar_de_compartir_carpeta(&carpeta_staging).await;
                            compartido.aviso_ed2k = Some(format!(
                                "No se ha publicado en eD2k porque no se ha podido apuntar: {}",
                                crate::fallos::causa(&err)
                            ));
                        }
                    }
                }
                Err(err) => {
                    compartido.aviso_ed2k = Some(format!(
                        "No se pudo publicar en eD2k: {}",
                        crate::fallos::causa(&err)
                    ));
                }
            }
        }

        Ok(compartido)
    }

    pub(super) fn raiz_compartidos_ed2k(&self) -> Result<PathBuf> {
        self.inner
            .amule_propio_carpeta
            .as_deref()
            .or(self.inner.rqbit_sesion.as_deref())
            .or(self.inner.rqbit_carpeta.as_deref())
            .map(|base| base.join("compartidos"))
            .ok_or_else(|| "no hay carpeta de datos de la app para compartir por eD2k".into())
    }

    async fn publicar_en_ed2k(
        &self,
        cliente: &AmlueapiClient,
        ruta: &Path,
        infohash: &str,
        tamano_total: u64,
    ) -> Result<(PathBuf, Option<String>)> {
        let raiz = self.raiz_compartidos_ed2k()?;
        let carpeta_staging = raiz.join(infohash);
        let origen = ruta.to_path_buf();
        let staging_clon = carpeta_staging.clone();
        let es_carpeta = ruta.is_dir();

        let archivo_unico = tokio::task::spawn_blocking(move || {
            crate::compartir::preparar_carpeta_ed2k(&origen, &staging_clon)
        })
        .await
        .map_err(|e| {
            format!(
                "no se pudo preparar la carpeta de eD2k: {}",
                crate::fallos::causa(&e)
            )
        })??;

        if let Err(err) = cliente
            .compartir_carpeta(&carpeta_staging, es_carpeta)
            .await
        {
            let _ = std::fs::remove_dir_all(&carpeta_staging);
            return Err(err);
        }

        let enlace = if let Some(ref unico) = archivo_unico {
            let nombre_archivo = unico
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or_default()
                .to_string();
            let tamano_archivo = std::fs::metadata(unico)
                .map(|m| m.len())
                .unwrap_or(tamano_total);

            let mut hash_api = None;
            for intento in 0..3 {
                if let Ok(lista) = cliente.compartidos().await
                    && let Some(item) = lista
                        .iter()
                        .find(|c| c.nombre == nombre_archivo && c.tamano == tamano_archivo)
                {
                    hash_api = Some(item.hash.clone());
                    break;
                }
                if intento < 2 {
                    tokio::time::sleep(Duration::from_millis(150)).await;
                }
            }

            let hash = match hash_api {
                Some(h) if !h.is_empty() => h,
                _ => {
                    let ruta_hash = unico.clone();
                    tokio::task::spawn_blocking(move || crate::compartir::hash_ed2k(&ruta_hash))
                        .await
                        .map_err(|e| {
                            format!(
                                "no se pudo preparar para eD2k: {}",
                                crate::fallos::causa(&e)
                            )
                        })??
                }
            };
            Some(crate::amule::construir_enlace_ed2k(
                &nombre_archivo,
                tamano_archivo,
                &hash,
            ))
        } else {
            None
        };

        Ok((carpeta_staging, enlace))
    }

    pub(super) async fn limpiar_compartido_ed2k(&self, infohash: &str) {
        let Ok(Some((Some(carpeta), _))) = self.inner.store.compartido_propio(infohash) else {
            return;
        };
        // Seguridad: solo borrar si la carpeta está estrictamente dentro de nuestra raíz `compartidos`.
        if let Ok(raiz) = self.raiz_compartidos_ed2k()
            && carpeta.starts_with(&raiz)
            && carpeta != raiz
        {
            let _ = std::fs::remove_dir_all(&carpeta);
        }
        if let Ok(cliente) = self.amule_cliente().await {
            // Borrada la carpeta, que es nuestra, no queda nada que servir aunque aMule no conteste.
            let _ = cliente.dejar_de_compartir_carpeta(&carpeta).await;
        }
        // Quien quita la descarga borra también esta ficha, y ahí sí se cuenta si falla.
        let _ = self.inner.store.quitar_compartido_propio(infohash);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::manager::pruebas::{
        Colgado, HASH, con_ed2k_en, gestor, leer_peticion, opciones_local_aislada,
    };
    use crate::rqbit::RqbitEngine;
    use crate::store::Store;
    use std::num::NonZeroU32;
    use std::sync::Arc;

    /// B9: volver a compartir uno que ya había llegado a su límite no lo para otra vez en la siguiente vuelta.
    #[tokio::test]
    async fn volver_a_compartir_no_se_para_solo_otra_vez() {
        let base = std::env::temp_dir().join(format!("undaload-volver-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).expect("base");
        let archivo = base.join("datos.bin");
        std::fs::write(&archivo, vec![7; 40_000]).expect("archivo");
        let m = gestor(&base);
        let opciones = OpcionesCompartir {
            trackers: vec![],
            en_ed2k: false,
            ..OpcionesCompartir::default()
        };
        let id = m
            .compartir(&archivo, opciones)
            .await
            .expect("compartir")
            .infohash;
        m.store()
            .quitar_compartido_propio(&id)
            .expect("como bajada");
        let al_acabar = ReglaCompartir::Propia {
            ratio: None,
            tiempo: Some(Duration::ZERO),
        };
        m.fijar_regla(&id, al_acabar).await.expect("regla");
        let hasta = async |quiero: EstadoDescarga| {
            for _ in 0..200 {
                let filas = m.panorama().await.expect("panorama").filas;
                let suya = filas.iter().find(|f| f.infohash == id);
                if suya.is_some_and(|f| f.estado == quiero && f.terminada()) {
                    return;
                }
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
            panic!("no llega a {quiero:?}");
        };
        hasta(EstadoDescarga::Pausada).await;
        assert!(m.volver_a_compartir(&id).await.expect("volver"));
        for _ in 0..5 {
            hasta(EstadoDescarga::Completada).await;
            tokio::time::sleep(Duration::from_millis(300)).await;
        }
        let regla = m.store().ajustes_torrent(&id).expect("ajustes").regla;
        assert_eq!(regla, ReglaCompartir::Siempre, "y su ficha lo dice");
        m.cerrar().await;
        let _ = std::fs::remove_dir_all(&base);
    }

    #[tokio::test]
    async fn limite_ratio_pausa_una_sola_vez_y_respeta_retomar() {
        let base = std::env::temp_dir().join(format!("undaload-mgr-ratio-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let descargas = base.join("descargas");
        let destino = base.join("destino");
        std::fs::create_dir_all(&descargas).expect("descargas");
        std::fs::create_dir_all(&destino).expect("destino");

        let archivo = base.join("datos.bin");
        std::fs::write(&archivo, vec![7u8; 256 * 1024]).expect("archivo");

        let manager = EngineManager::nueva(Store::en_memoria().expect("store"))
            .con_rqbit_persistente(&descargas, &descargas.join(".sesion"));
        let opciones_sesion = || librqbit::SessionOptions {
            listen: Some(librqbit::ListenerOptions {
                mode: librqbit::ListenerMode::TcpOnly,
                listen_addr: std::net::SocketAddr::from(([127, 0, 0, 1], 0)),
                enable_upnp_port_forwarding: false,
                ipv4_only: true,
                ..librqbit::ListenerOptions::default()
            }),
            dht: None,
            disable_trackers: true,
            disable_local_service_discovery: true,
            ipv4_only: true,
            ..librqbit::SessionOptions::default()
        };
        let motor = RqbitEngine::nueva_con_opciones(&descargas, opciones_sesion())
            .await
            .expect("rqbit aislado");
        *manager.inner.rqbit_cache.write().await = Some(motor);

        manager.limite_ratio(Some(0.0));
        let comp = manager
            .compartir(
                &archivo,
                OpcionesCompartir {
                    nombre: None,
                    trackers: vec![],
                    privado: false,
                    en_ed2k: true,
                    ..OpcionesCompartir::default()
                },
            )
            .await
            .expect("compartir");
        // Aquí hace de descarga terminada: lo propio de la persona no tiene límite.
        manager
            .store()
            .quitar_compartido_propio(&comp.infohash)
            .expect("como descarga");
        let emisor = manager.rqbit().await.expect("rqbit");
        let handle_emisor = emisor
            .session()
            .get(crate::rqbit::hash_o_id(&comp.infohash).expect("id"))
            .expect("handle emisor");
        handle_emisor
            .wait_until_completed()
            .await
            .expect("emisor completo");

        let puerto = manager.puerto_escucha().expect("puerto");
        let receptor = RqbitEngine::nueva_con_opciones(&destino, opciones_sesion())
            .await
            .expect("receptor");
        let hash_receptor = receptor
            .agregar_bytes_en(
                std::fs::read(&comp.torrent).expect("leer torrent"),
                None,
                false,
                Some(vec![std::net::SocketAddr::from(([127, 0, 0, 1], puerto))]),
            )
            .await
            .expect("agregar al receptor");
        let handle_receptor = receptor
            .session()
            .get(crate::rqbit::hash_o_id(&hash_receptor).expect("id receptor"))
            .expect("handle receptor");
        tokio::time::timeout(
            Duration::from_secs(15),
            handle_receptor.wait_until_completed(),
        )
        .await
        .expect("timeout de descarga")
        .expect("descarga completa");

        tokio::time::timeout(Duration::from_secs(3), async {
            while handle_emisor.stats().uploaded_bytes == 0 {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .expect("subida registrada");

        let panorama = manager.panorama().await.expect("panorama");
        let fila = panorama
            .filas
            .iter()
            .find(|fila| fila.infohash == comp.infohash)
            .expect("transferencia compartida");
        assert_eq!(fila.estado, EstadoDescarga::Pausada);
        assert!(handle_emisor.is_paused());

        // La persona la retoma manualmente: el siguiente panorama no vuelve a pausarla.
        manager.retomar(&comp.infohash).await.expect("retomar");
        assert!(!handle_emisor.is_paused());
        let panorama = manager.panorama().await.expect("panorama tras retomar");
        let fila = panorama
            .filas
            .iter()
            .find(|fila| fila.infohash == comp.infohash)
            .expect("transferencia retomada");
        assert_eq!(fila.estado, EstadoDescarga::Completada);
        assert!(!handle_emisor.is_paused());

        drop(handle_receptor);
        drop(handle_emisor);
        drop(receptor);
        drop(emisor);
        drop(manager);
        let _ = std::fs::remove_dir_all(&base);
    }

    #[tokio::test]
    async fn aplicar_limite_ratio_reintenta_si_falla_pausa() {
        // Si el motor da error, el infohash NO entra en `pausados_por_ratio` y se vuelve a contar el
        // fallo en el siguiente ciclo. Aquí falla porque el torrent no está en la sesión.
        let base = std::env::temp_dir().join(format!("undaload-mgr-ratio2-{}", std::process::id()));
        std::fs::create_dir_all(&base).expect("base");
        let manager = gestor(&base);
        let motor = RqbitEngine::nueva_con_opciones(&base, opciones_local_aislada())
            .await
            .expect("motor");
        *manager.inner.rqbit_cache.write().await = Some(motor);
        manager.limite_ratio(Some(0.5));
        let mut filas = vec![Transferencia {
            infohash: HASH.to_string(),
            nombre: "Sintel".to_string(),
            progreso: 100.0,
            estado: EstadoDescarga::Completada,
            tamano: Some(1000),
            motor: EngineKind::Rqbit,
            velocidad: Some(0),
            restante: None,
            ruta: None,
            subida: Some(0),
            subido: Some(1000),
            pares: Some(0),
            comprobando: false,
        }];
        let mut fallos1 = Vec::new();
        manager.aplicar_limite_ratio(&mut filas, &mut fallos1).await;
        assert_eq!(fallos1.len(), 1);
        assert!(!manager.inner.pausados_por_ratio.lock().await.contains(HASH));
        // Segundo intento: vuelve a intentar pausar (no quedó bloqueado).
        let mut fallos2 = Vec::new();
        manager.aplicar_limite_ratio(&mut filas, &mut fallos2).await;
        assert_eq!(fallos2.len(), 1);

        // Con tope cero, como lo manda Radarr para no compartir, se para sin haber subido nada.
        manager.limite_ratio(Some(0.0));
        filas[0].subido = Some(0);
        let mut fallos = Vec::new();
        manager.aplicar_limite_ratio(&mut filas, &mut fallos).await;
        assert_eq!(fallos.len(), 1);

        // Por tiempo: solo cuando ya ha pasado, y nunca lo que la persona comparte suyo.
        manager.limite_ratio(None);
        manager.limite_tiempo_compartiendo(Some(Duration::from_secs(3600)));
        let mut fallos = Vec::new();
        manager.aplicar_limite_ratio(&mut filas, &mut fallos).await;
        assert!(fallos.is_empty(), "acaba de terminar");
        manager.limite_tiempo_compartiendo(Some(Duration::ZERO));
        tokio::time::sleep(Duration::from_millis(2100)).await;
        manager.aplicar_limite_ratio(&mut filas, &mut fallos).await;
        assert_eq!(fallos.len(), 1, "ya ha pasado");
        manager
            .store()
            .registrar_compartido_propio(HASH, None, None)
            .expect("propio");
        manager.aplicar_limite_ratio(&mut filas, &mut fallos).await;
        assert_eq!(fallos.len(), 1, "lo suyo no se toca");
        let _ = std::fs::remove_dir_all(&base);
    }

    /// Publicar un archivo grande puede tardar minutos, porque hay que leerlo entero. Mientras, lo demás de eD2k se
    /// tiene que poder ver, parar y cerrar.
    #[tokio::test]
    async fn mientras_se_habla_con_amule_no_se_para_lo_demas() {
        let base = std::env::temp_dir().join(format!("undaload-colgado-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).expect("base");
        let archivo = base.join("datos.bin");
        std::fs::write(&archivo, vec![7; 40_000]).expect("archivo");
        let m = gestor(&base).con_amule_propio(&base.join("amule"));
        let motor = RqbitEngine::nueva_con_opciones(&base, opciones_local_aislada());
        *m.inner.rqbit_cache.write().await = Some(motor.await.expect("rqbit"));

        let amule = Colgado::nuevo();
        let m = con_ed2k_en(m, amule.puerto).await;
        let opciones = OpcionesCompartir {
            trackers: vec![],
            en_ed2k: true,
            ..OpcionesCompartir::default()
        };
        let hecho = amule
            .no_para_a_los_demas(&m, m.compartir(&archivo, opciones))
            .await
            .expect("compartir");
        assert!(hecho.en_ed2k, "{:?}", hecho.aviso_ed2k);

        let amule = Colgado::nuevo();
        let m = con_ed2k_en(m, amule.puerto).await;
        amule
            .no_para_a_los_demas(&m, m.limpiar_compartido_ed2k(&hecho.infohash))
            .await;
        assert!(
            !base
                .join("amule/compartidos")
                .join(&hecho.infohash)
                .exists()
        );

        let amule = Colgado::nuevo();
        let m = con_ed2k_en(m, amule.puerto).await;
        let limite = NonZeroU32::new(1 << 20);
        let _ = amule
            .no_para_a_los_demas(&m, m.aplicar_limites(limite, limite))
            .await;

        let amule = Colgado::nuevo();
        let m = con_ed2k_en(m, amule.puerto).await;
        amule.no_para_a_los_demas(&m, m.revisar_sitio(false)).await;

        let amule = Colgado::nuevo();
        let m = con_ed2k_en(m, amule.puerto).await;
        amule.no_para_a_los_demas(&m, m.quitar_de_ed2k(1)).await;
        m.cerrar().await;
        let _ = std::fs::remove_dir_all(&base);
    }

    #[tokio::test]
    async fn compartir_publica_ed2k_aislado_hash_local_aviso_y_quita() {
        use std::sync::atomic::{AtomicBool, Ordering};

        let base = std::env::temp_dir().join(format!(
            "undaload-manager-compartir-ed2k-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&base);
        let origen = base.join("origen");
        let descargas = base.join("descargas");
        let sesion = base.join("sesion");
        let amule_dir = base.join("amule");
        std::fs::create_dir_all(&origen).expect("origen");
        std::fs::create_dir_all(&descargas).expect("descargas");
        std::fs::create_dir_all(&sesion).expect("sesion");
        std::fs::create_dir_all(&amule_dir).expect("amule");

        let elegido = origen.join("abc.bin");
        let vecino = origen.join("secreto.txt");
        std::fs::write(&elegido, b"abc").expect("elegido");
        std::fs::write(&vecino, b"no compartir").expect("vecino");

        let fallar_share = Arc::new(AtomicBool::new(false));
        let fallar_share_srv = Arc::clone(&fallar_share);
        let peticiones = Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
        let peticiones_srv = Arc::clone(&peticiones);
        let listener = std::net::TcpListener::bind((crate::rqbit::anfitrion(), 0)).expect("bind");
        let port = listener.local_addr().expect("addr").port();
        std::thread::spawn(move || {
            for flujo in listener.incoming() {
                let Ok(mut sock) = flujo else { continue };
                let Some(req) = leer_peticion(&mut sock) else {
                    continue;
                };
                peticiones_srv
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .push(req.clone());
                let (status, cuerpo) = if req.contains("GET /api/v1/health") {
                    ("200 OK", r#"{"ok":true}"#)
                } else if req.contains("POST /api/v1/share_directories") {
                    if fallar_share_srv.load(Ordering::SeqCst) {
                        ("500 Error", r#"{"code":"boom","message":"fallo ed2k"}"#)
                    } else {
                        ("200 OK", r#"{"ok":true}"#)
                    }
                } else if req.contains("DELETE /api/v1/share_directories") {
                    ("204 No Content", "")
                } else if req.contains("POST /api/v1/shared_reload") {
                    ("202 Accepted", r#"{"message":"ok"}"#)
                } else if req.contains("GET /api/v1/shared") {
                    // Devuelve vacío para forzar el cálculo de hash eD2k en Rust.
                    ("200 OK", r#"{"shared":[]}"#)
                } else {
                    ("404 Not Found", r#"{}"#)
                };
                let _ = std::io::Write::write_all(
                    &mut sock,
                    format!(
                        "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{cuerpo}",
                        cuerpo.len()
                    )
                    .as_bytes(),
                );
            }
        });

        let manager = EngineManager::nueva(Store::en_memoria().expect("store"))
            .con_rqbit_persistente(&descargas, &sesion)
            .con_amule_propio(&amule_dir);
        let manager = con_ed2k_en(manager, port).await;
        let motor_rq = RqbitEngine::nueva_con_opciones(&descargas, opciones_local_aislada())
            .await
            .expect("rqbit");
        *manager.inner.rqbit_cache.write().await = Some(motor_rq);

        // 1) Éxito: publica carpeta aislada (sin vecinos) y calcula hash MD4 en Rust.
        let comp = manager
            .compartir(
                &elegido,
                OpcionesCompartir {
                    nombre: None,
                    trackers: vec![],
                    privado: false,
                    en_ed2k: true,
                    ..OpcionesCompartir::default()
                },
            )
            .await
            .expect("compartir");
        assert_eq!(comp.aviso_ed2k, None);
        assert_eq!(
            comp.ed2k.as_deref(),
            Some("ed2k://|file|abc.bin|3|A448017AAF21D8525FC10AE87AA6729D|/")
        );
        let staging = amule_dir.join("compartidos").join(&comp.infohash);
        assert!(staging.join("abc.bin").exists());
        assert!(!staging.join("secreto.txt").exists());
        assert!(
            manager
                .store()
                .es_compartido_propio(&comp.infohash)
                .expect("es propio")
        );

        // 2) Quitar: borra la carpeta de staging y llama DELETE + shared_reload.
        manager.quitar(&comp.infohash).await.expect("quitar");
        assert!(!staging.exists());
        assert!(elegido.exists(), "el original nunca se borra");
        let vistas = peticiones
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        assert!(
            vistas
                .iter()
                .any(|p| p.contains("DELETE /api/v1/share_directories"))
        );
        assert!(
            vistas
                .iter()
                .any(|p| p.contains("POST /api/v1/shared_reload"))
        );

        // 3) Si eD2k falla, el torrent sigue activo y se informa en aviso_ed2k.
        fallar_share.store(true, Ordering::SeqCst);
        let comp2 = manager
            .compartir(
                &elegido,
                OpcionesCompartir {
                    nombre: None,
                    trackers: vec![],
                    privado: false,
                    en_ed2k: true,
                    ..OpcionesCompartir::default()
                },
            )
            .await
            .expect("compartir con fallo ed2k");
        assert!(comp2.ed2k.is_none());
        assert!(
            comp2
                .aviso_ed2k
                .as_deref()
                .is_some_and(|m| m.contains("eD2k"))
        );
        assert!(
            manager
                .store()
                .obtener(&comp2.infohash)
                .expect("store")
                .is_some()
        );
        assert!(!amule_dir.join("compartidos").join(&comp2.infohash).exists());

        // 4) Si lo publicado no se puede apuntar, no se deja publicado.
        fallar_share.store(false, Ordering::SeqCst);
        manager.store().sin_dejar("UPDATE ON compartidos_propios");
        let otro = origen.join("def.bin");
        std::fs::write(&otro, b"def").expect("otro");
        let comp3 = manager
            .compartir(
                &otro,
                OpcionesCompartir {
                    nombre: None,
                    trackers: vec![],
                    privado: false,
                    en_ed2k: true,
                    ..OpcionesCompartir::default()
                },
            )
            .await
            .expect("compartir sin apuntar");
        assert!(comp3.ed2k.is_none());
        assert!(
            comp3
                .aviso_ed2k
                .as_deref()
                .is_some_and(|m| m.contains("apuntar")),
            "{:?}",
            comp3.aviso_ed2k
        );
        assert!(!amule_dir.join("compartidos").join(&comp3.infohash).exists());

        let _ = std::fs::remove_dir_all(&base);
    }
}
