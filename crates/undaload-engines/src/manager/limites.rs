//! Límites de velocidad generales, modo tranquilo y horario.

use std::num::NonZeroU32;

use super::EngineManager;
use crate::Result;
use crate::amuled;
use crate::control::{ControlVelocidad, Cuota, Cuotas, Horario, MINIMO, Uso, bloquear_control};
use crate::engine::{EngineKind, EstadoDescarga, Transferencia};
use crate::linea::{MERECE, Respiro};
use crate::rqbit::RqbitEngine;

impl EngineManager {
    /// Ajusta el límite total de bajada y de subida en caliente (bytes/s; `None` = sin límite). Se reparte
    /// entre los motores que estén bajando o subiendo: la suma no lo pasa.
    pub fn limites(&self, bajada: Option<NonZeroU32>, subida: Option<NonZeroU32>) {
        self.con_control(|ctrl| ctrl.fijar_usuario(bajada, subida));
        self.propagar_cuotas();
    }

    /// Hace algo con los límites, sabiendo qué motores hay.
    fn con_control<T>(&self, hacer: impl FnOnce(&mut ControlVelocidad) -> T) -> T {
        let existen = [
            self.inner.rqbit_carpeta.is_some(),
            self.inner.amule_propio_carpeta.is_some(),
            self.directas_instancia().is_some(),
            self.videos_instancia().is_some(),
            self.inner.carpetas.hay_privadas(),
            self.inner.carpetas.hay_publicas(),
        ];
        let mut ctrl = bloquear_control(&self.inner.control_vel);
        ctrl.anotar_existen(existen);
        hacer(&mut ctrl)
    }

    /// Lo que toca ahora a cada motor.
    pub(super) fn cuotas(&self) -> Cuotas {
        self.con_control(ControlVelocidad::cuotas)
    }

    /// Reparte el límite según lo que esté haciendo cada motor en esta vuelta. `sube_ed2k` es lo que envía
    /// aMule de lo que no sale en la lista.
    pub(super) fn repartir_limites(&self, filas: &[Transferencia], sube_ed2k: u64) {
        let usos = [
            EngineKind::Rqbit,
            EngineKind::Amule,
            EngineKind::Directa,
            EngineKind::Video,
        ]
        .map(|motor| {
            let suyas = || filas.iter().filter(move |f| f.motor == motor);
            let suma = |de: fn(&Transferencia) -> Option<u64>| {
                suyas().filter_map(de).fold(0, u64::saturating_add)
            };
            Uso {
                existe: false,
                baja: suyas().any(|f| f.estado == EstadoDescarga::Descargando && !f.comprobando),
                sube: suyas().any(|f| {
                    matches!(
                        f.estado,
                        EstadoDescarga::Descargando | EstadoDescarga::Completada
                    )
                }) || motor == EngineKind::Amule && sube_ed2k > 0,
                bajada: suma(|f| f.velocidad),
                subida: suma(|f| f.subida)
                    + if motor == EngineKind::Amule {
                        sube_ed2k
                    } else {
                        0
                    },
            }
        });
        let [privadas, publicas] = self.inner.carpetas.usos();
        let [torrents, ed2k, directas, videos] = usos;
        let linea = &self.inner.linea;
        if [torrents, directas, videos]
            .iter()
            .any(|u| u.bajada >= MERECE)
            && let Some(rt) = self.ejecutor()
        {
            linea.vigilar(&rt);
        }
        linea.anotar_ed2k(ed2k.bajada);
        linea.anotar_torrents(
            torrents.bajada,
            torrents.bajada + directas.bajada + videos.bajada,
        );
        let mut usos = [torrents, ed2k, directas, videos, privadas, publicas];
        self.con_control(|ctrl| {
            for (uso, antes) in usos.iter_mut().zip(ctrl.usos()) {
                uso.existe = antes.existe;
            }
            ctrl.anotar_usos(usos);
        });
    }

    fn propagar_cuotas(&self) {
        let (cuotas, total) = self.con_control(|ctrl| (ctrl.cuotas(), ctrl.limites_efectivos().0));
        self.repartir_en_los_propios(cuotas, total, self.rqbit_actual());
        // Cada vuelta de `panorama` vuelve a pasar por aquí: lo que falle de aMule se repite. Al
        // cambiarlo a mano se usa `aplicar_limites`, que sí lo cuenta.
        let Cuota { bajada, subida } = cuotas.ed2k;
        if let Some(ref carpeta) = self.inner.amule_propio_carpeta {
            let conf = carpeta.join("config").join("amule.conf");
            let _ = amuled::aplicar_limites_conf(&conf, bajada, subida);
        }
        // Dejar sitio es de ahora: no se guarda en su configuración.
        let bajada = bajada
            .into_iter()
            .chain(self.inner.linea.tope_de_ed2k())
            .min();
        if let Some(rt) = self.ejecutor() {
            let gestor = self.clone();
            rt.spawn(async move {
                let cliente = gestor.inner.amule_cliente.lock().await.clone();
                if let Some(cli) = cliente {
                    let _ = cli.mantener_limites(bajada, subida).await;
                }
            });
        }
    }

    /// Como [`Self::limites`], para un motor que se acaba de configurar.
    pub(super) fn repartir_en_los_nuevos(&self) {
        let (cuotas, total) = self.con_control(|ctrl| (ctrl.cuotas(), ctrl.limites_efectivos().0));
        self.repartir_en_los_propios(cuotas, total, None);
    }

    /// Los que no pueden negarse. `total` es para los vídeos: `yt-dlp` se vuelve a lanzar si cambia lo
    /// que se le pide, y eso solo merece la pena cuando lo cambia la persona. Su parte la cumple el paso
    /// por el que sale a Internet.
    fn repartir_en_los_propios(
        &self,
        cuotas: Cuotas,
        total: Option<NonZeroU32>,
        torrents: Option<RqbitEngine>,
    ) {
        if let Some(motor) = torrents {
            let linea = &self.inner.linea;
            linea.con_torrents(motor.session(), cuotas.torrents.bajada);
            // Mientras se frena para no llenar la línea, lo que baja se lo dice ella.
            let bajada = if linea.frena_torrents() {
                motor.session().ratelimits.get_download_bps()
            } else {
                cuotas.torrents.bajada
            };
            motor.limites(bajada, cuotas.torrents.subida);
        }
        if let Some(dir) = self.directas_instancia() {
            dir.limites(cuotas.directas.bajada);
        }
        if let Some(videos) = self.videos_instancia() {
            videos.limites(total);
            videos.parte(cuotas.videos.bajada);
        }
        self.inner
            .carpetas
            .limitar(cuotas.privadas, cuotas.publicas);
    }

    /// Si las descargas van ahora más despacio porque alguien más usa la línea.
    pub(super) fn deja_sitio(&self) -> bool {
        self.inner.linea.respiro() == Respiro::DejaSitio
    }

    /// ¿Se está ahora en la franja de ir despacio?
    #[must_use]
    pub fn horario_activo(&self) -> bool {
        bloquear_control(&self.inner.control_vel).en_franja()
    }

    /// Ajusta los límites globales en todos los motores. Devuelve un error legible para la interfaz si
    /// alguno no los acepta, o si se piden tan bajos que hay que dejarlos en lo mínimo que se puede cumplir.
    pub async fn aplicar_limites(
        &self,
        bajada: Option<NonZeroU32>,
        subida: Option<NonZeroU32>,
    ) -> Result<()> {
        let (cuotas, total) = self.con_control(|ctrl| {
            ctrl.fijar_usuario(bajada, subida);
            (ctrl.cuotas(), ctrl.limites_efectivos().0)
        });
        let mut avisos = Vec::new();
        if bajada.into_iter().chain(subida).any(|l| l < MINIMO) {
            avisos.push(format!(
                "El límite más bajo que se puede cumplir es {} KB/s: se queda en ese",
                MINIMO.get() / 1024
            ));
        }
        // Al abrir la sesión se le ponen: por ellos no hace falta abrirla.
        let torrents = if self.en_espera() {
            None
        } else {
            self.rqbit().await.ok()
        };
        self.repartir_en_los_propios(cuotas, total, torrents);
        let Cuota { bajada, subida } = cuotas.ed2k;
        if let Some(ref carpeta) = self.inner.amule_propio_carpeta {
            let conf = carpeta.join("config").join("amule.conf");
            if let Err(e) = amuled::aplicar_limites_conf(&conf, bajada, subida) {
                avisos.push(format!(
                    "aMule propio (amule.conf): {}",
                    crate::fallos::causa(&e)
                ));
            }
        }
        if let Ok(cli) = self.amule_cliente().await
            && let Err(e) = cli.fijar_limites(bajada, subida).await
        {
            avisos.push(format!(
                "aMule propio (amuleapi): {}",
                crate::fallos::causa(&e)
            ));
        }
        if avisos.is_empty() {
            Ok(())
        } else {
            Err(avisos.join("; ").into())
        }
    }

    /// Límites efectivos actualmente (teniendo en cuenta modo silencioso y horario).
    #[must_use]
    pub fn limites_efectivos(&self) -> (Option<NonZeroU32>, Option<NonZeroU32>) {
        bloquear_control(&self.inner.control_vel).limites_efectivos()
    }

    /// Activa o desactiva el modo silencioso: limita la bajada al 50 % y la subida al 10 % de la
    /// velocidad medida; al apagarlo restaura exactamente lo que había.
    pub fn modo_silencioso(&self, activo: bool) {
        self.con_control(|ctrl| ctrl.modo_silencioso(activo));
        self.propagar_cuotas();
    }

    /// Configura una franja horaria de límites de velocidad (`None` = desactivada).
    pub fn horario(&self, horario: Option<Horario>) {
        self.con_control(|ctrl| ctrl.fijar_horario(horario));
        self.propagar_cuotas();
    }

    /// Actualiza manualmente la velocidad medida (bytes/s) usada por el modo silencioso.
    pub fn actualizar_medida_velocidad(&self, bajada: u64, subida: u64) {
        self.con_control(|ctrl| ctrl.registrar_medida(bajada, subida));
        self.propagar_cuotas();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::amule::AmlueapiClient;
    use crate::manager::pruebas::{gestor, leer_peticion, opciones_local_aislada};
    use crate::store::Store;
    use std::io::Write;
    use std::net::TcpListener;
    use std::path::Path;
    use std::sync::{Arc, Mutex};
    use std::time::{Duration, Instant};

    #[tokio::test]
    async fn limites_modo_silencioso_y_horario_llegan_a_amuled_propio() {
        let base = std::env::temp_dir().join(format!("undaload-mgr-amlim-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(base.join("config")).expect("config");

        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let puerto = listener.local_addr().expect("addr").port();
        let cuerpos = Arc::new(Mutex::new(Vec::<String>::new()));
        let cuerpos_srv = cuerpos.clone();
        std::thread::spawn(move || {
            for flujo in listener.incoming() {
                let Ok(mut flujo) = flujo else { continue };
                let Some(pet) = leer_peticion(&mut flujo) else {
                    continue;
                };
                if pet.contains("PATCH /api/v1/preferences") {
                    cuerpos_srv.lock().expect("lock").push(pet.clone());
                }
                let cuerpo = if pet.contains("POST /api/v1/auth/login") {
                    r#"{"token":"tok-lim","role":"admin"}"#
                } else {
                    "{}"
                };
                let _ = write!(
                    &mut flujo,
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{cuerpo}",
                    cuerpo.len()
                );
                let _ = flujo.flush();
            }
        });

        let manager =
            EngineManager::nueva(Store::en_memoria().expect("store")).con_amule_propio(&base);
        *manager.inner.amule_cliente.lock().await = Some(AmlueapiClient::nueva_con_clave(
            &format!("http://127.0.0.1:{puerto}"),
            "clave",
        ));

        manager
            .aplicar_limites(NonZeroU32::new(512 * 1024), NonZeroU32::new(128 * 1024))
            .await
            .expect("aplicar_limites");
        let imposible = manager.aplicar_limites(NonZeroU32::new(1), None).await;
        let dicho = imposible.expect_err("no se puede cumplir").to_string();
        assert!(dicho.contains("4 KB/s"), "{dicho}");
        manager
            .aplicar_limites(NonZeroU32::new(512 * 1024), NonZeroU32::new(128 * 1024))
            .await
            .expect("los de antes");
        let conf = base.join("config").join("amule.conf");
        let txt = std::fs::read_to_string(&conf).expect("amule.conf");
        assert!(txt.contains("MaxDownload=512"), "{txt}");
        assert!(txt.contains("MaxUpload=128"), "{txt}");
        let patches = cuerpos.lock().expect("lock");
        assert!(
            patches
                .iter()
                .any(|p| p.contains("\"max_download_kibibytes_per_second\":512")
                    && p.contains("\"max_upload_kibibytes_per_second\":128")),
            "patches: {patches:?}"
        );
        drop(patches);

        // Modo silencioso reduce también amule.conf (60% down / 10% up de la medida).
        manager.actualizar_medida_velocidad(1024 * 1024, 512 * 1024);
        manager.modo_silencioso(true);
        let txt_sil = std::fs::read_to_string(&conf).expect("amule.conf sil");
        assert!(
            txt_sil.contains("MaxDownload=512"),
            "min con limite usuario: {txt_sil}"
        );
        assert!(
            txt_sil.contains("MaxUpload=51"),
            "10% de 512 KiB/s, en KiB enteros sin pasarse: {txt_sil}"
        );

        manager.modo_silencioso(false);
        let txt_rest = std::fs::read_to_string(&conf).expect("amule.conf rest");
        assert!(txt_rest.contains("MaxDownload=512"), "{txt_rest}");
        assert!(txt_rest.contains("MaxUpload=128"), "{txt_rest}");

        // Horario activo todo el día.
        manager.horario(Some(Horario {
            desde_min: 0,
            hasta_min: 0,
            dias: 0x7F,
            bajada: NonZeroU32::new(256 * 1024),
            subida: NonZeroU32::new(64 * 1024),
        }));
        let txt_hor = std::fs::read_to_string(&conf).expect("amule.conf hor");
        assert!(txt_hor.contains("MaxDownload=256"), "{txt_hor}");
        assert!(txt_hor.contains("MaxUpload=64"), "{txt_hor}");

        let _ = std::fs::remove_dir_all(&base);
    }

    /// Bytes por segundo que entran durante `cuanto`, tras un momento para que el tope asiente. Se
    /// lista por el camino, como hace la app: de ahí sale la velocidad de referencia.
    async fn ritmo(manager: &EngineManager, id: &str, cuanto: Duration) -> f64 {
        let bajado = async || {
            let filas = manager.listar().await.expect("listar");
            let fila = filas.iter().find(|f| f.infohash == id).expect("fila");
            fila.progreso / 100.0 * fila.tamano.expect("tamaño") as f64
        };
        // El tope nuevo estrena un segundo de margen, que se gasta antes de medir.
        for _ in 0..8 {
            tokio::time::sleep(Duration::from_millis(500)).await;
            bajado().await;
        }
        let (desde, antes) = (bajado().await, Instant::now());
        while antes.elapsed() < cuanto {
            tokio::time::sleep(Duration::from_millis(500)).await;
            bajado().await;
        }
        (bajado().await - desde) / antes.elapsed().as_secs_f64()
    }

    /// Alguien en este Mac que da `megas` MiB a un máximo de 4 MiB/s.
    async fn quien_da(base: &Path, megas: usize) -> (RqbitEngine, String) {
        let suya = base.join("de otro");
        std::fs::create_dir_all(&suya).expect("carpeta");
        let archivo = suya.join("obra.bin");
        std::fs::write(&archivo, vec![7; megas << 20]).expect("archivo");
        let torrent =
            crate::importar::ejemplo::torrent_de(&archivo, librqbit::TorrentFormat::V1).await;
        let motor = RqbitEngine::nueva_con_opciones(&suya, opciones_local_aislada())
            .await
            .expect("quien comparte");
        let hash = motor
            .agregar_bytes_en(torrent, Some(&suya), true, None)
            .await
            .expect("alta");
        motor.limites(None, NonZeroU32::new(4 << 20));
        let puerto = motor.puerto_escucha().expect("puerto");
        (
            motor,
            format!("magnet:?xt=urn:btih:{hash}&dn=Obra&x.pe=127.0.0.1:{puerto}"),
        )
    }

    /// Al bajar el límite, lo que esperaba por el de antes no sigue pasando a su ritmo.
    #[tokio::test(flavor = "multi_thread")]
    async fn los_torrents_que_esperan_siguen_con_el_limite_nuevo() {
        use librqbit::limits::{Limits, LimitsConfig};
        use std::sync::atomic::{AtomicU32, Ordering};
        const TROZO: NonZeroU32 = NonZeroU32::new(1_000).unwrap();
        let limites = Arc::new(Limits::new(LimitsConfig {
            upload_bps: None,
            download_bps: NonZeroU32::new(100_000),
        }));
        let pasado = Arc::new(AtomicU32::new(0));
        for _ in 0..300 {
            let (limites, pasado) = (limites.clone(), pasado.clone());
            tokio::spawn(async move {
                limites.prepare_for_download(TROZO).await.expect("turno");
                pasado.fetch_add(TROZO.get(), Ordering::Relaxed);
            });
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
        limites.set_download_bps(NonZeroU32::new(10_000));
        tokio::time::sleep(Duration::from_millis(50)).await;
        let (antes, desde) = (pasado.load(Ordering::Relaxed), Instant::now());
        tokio::time::sleep(Duration::from_secs(1)).await;
        let ritmo =
            f64::from(pasado.load(Ordering::Relaxed) - antes) / desde.elapsed().as_secs_f64();
        assert!((5_000.0..=15_000.0).contains(&ritmo), "{ritmo}");
        // Sin límite no se queda nadie esperando.
        limites.set_download_bps(None);
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert_eq!(pasado.load(Ordering::Relaxed), 300 * TROZO.get());
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn el_modo_tranquilo_frena_una_descarga_lo_que_dice() {
        let base = std::env::temp_dir().join(format!("undaload-mgr-ritmo-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).expect("base");
        let (_otro, magnet) = quien_da(&base, 96).await;
        let manager = gestor(&base.join("mia"));
        let id = manager.agregar(&magnet, None).await.expect("alta");

        let suelto = ritmo(&manager, &id, Duration::from_secs(3)).await;
        manager.modo_silencioso(true);
        let tope = f64::from(manager.limites_efectivos().0.expect("hay tope").get());
        let tranquilo = ritmo(&manager, &id, Duration::from_secs(3)).await;
        manager.modo_silencioso(false);
        let despues = ritmo(&manager, &id, Duration::from_secs(2)).await;

        let mib = |b: f64| b / f64::from(1 << 20);
        println!(
            "sin: {:.2} MiB/s · tranquilo: {:.2} MiB/s (tope {:.2}) · sin: {:.2} MiB/s",
            mib(suelto),
            mib(tranquilo),
            mib(tope),
            mib(despues)
        );
        assert!(tope < suelto * 0.75, "el tope sale de lo medido");
        assert!(tranquilo <= tope * 1.15, "no pasa del tope");
        assert!(tranquilo >= tope * 0.6, "frena, no para");
        assert!(despues > tope * 1.25, "al apagarlo vuelve");
        manager.cerrar().await;
        let _ = std::fs::remove_dir_all(&base);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn sin_nada_medido_el_modo_tranquilo_baja_a_medio_mib_por_segundo() {
        let base =
            std::env::temp_dir().join(format!("undaload-mgr-sinmedir-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).expect("base");
        let (_otro, magnet) = quien_da(&base, 16).await;
        let manager = gestor(&base.join("mia"));
        manager.modo_silencioso(true);
        let id = manager.agregar(&magnet, None).await.expect("alta");

        let tranquilo = ritmo(&manager, &id, Duration::from_secs(3)).await;
        println!(
            "sin medida previa: {:.2} MiB/s",
            tranquilo / f64::from(1 << 20)
        );
        assert!(tranquilo <= f64::from(512 << 10) * 1.15, "{tranquilo}");
        assert!(tranquilo >= f64::from(512 << 10) * 0.6, "{tranquilo}");
        manager.cerrar().await;
        let _ = std::fs::remove_dir_all(&base);
    }
}
