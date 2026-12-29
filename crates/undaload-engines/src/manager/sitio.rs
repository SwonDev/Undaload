//! Lo que se para porque su disco se ha llenado, y cuándo sigue. Las directas y los vídeos llevan su
//! propia cuenta; aquí van los torrents y eD2k, cuyos motores solo saben de pausas.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{MutexGuard, PoisonError};

use super::EngineManager;
use crate::engine::{EngineKind, EstadoDescarga, Transferencia};
use crate::salud::{Arreglo, Averia, CausaFallo, ESPACIO_MINIMO_BYTES};

/// Cuántos bytes quedan donde está una carpeta; `None` si no se sabe.
pub(super) type Medidor = fn(&Path) -> Option<u64>;

impl EngineManager {
    fn esperan_sitio(&self) -> MutexGuard<'_, HashSet<String>> {
        self.inner
            .sin_sitio
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    fn lleno(&self, carpeta: &Path) -> bool {
        (self.inner.medir_sitio)(carpeta).is_some_and(|libre| libre < ESPACIO_MINIMO_BYTES)
    }

    /// Dónde escribe una descarga. eD2k junta los trozos en su carpeta y los entrega en la de descargas,
    /// que puede estar en otro disco.
    fn carpetas_de(&self, motor: EngineKind, infohash: &str) -> Vec<PathBuf> {
        match motor {
            EngineKind::Rqbit => self
                .rqbit_actual()
                .and_then(|m| m.carpeta_de(infohash))
                .into_iter()
                .collect(),
            EngineKind::Amule => self
                .carpeta_de_ed2k()
                .into_iter()
                .chain(self.inner.amule_propio_carpeta.clone())
                .collect(),
            EngineKind::Directa | EngineKind::Video => Vec::new(),
        }
    }

    /// La carpeta de una descarga cuyo disco está lleno, si lo está.
    fn donde_no_cabe(&self, motor: EngineKind, infohash: &str) -> Option<PathBuf> {
        self.carpetas_de(motor, infohash)
            .into_iter()
            .find(|c| self.lleno(c))
    }

    /// ¿Puede empezar? Lo que no se sepa no la retiene.
    pub(super) fn hay_sitio_para(&self, infohash: &str) -> bool {
        self.inner
            .store
            .obtener(infohash)
            .ok()
            .flatten()
            .is_none_or(|d| self.donde_no_cabe(d.motor, infohash).is_none())
    }

    /// ¿Consta que ya hay sitio? Con el disco desconectado o el motor sin abrir no se sabe, y retomarla la
    /// daría por resuelta.
    fn vuelve_a_caber(&self, motor: EngineKind, infohash: &str) -> bool {
        let carpetas = self.carpetas_de(motor, infohash);
        let cabe = |c: &PathBuf| {
            (self.inner.medir_sitio)(c).is_some_and(|libre| libre >= ESPACIO_MINIMO_BYTES)
        };
        !carpetas.is_empty() && carpetas.iter().all(cabe)
    }

    /// Deja de seguir sola cuando haya sitio: la persona ha decidido otra cosa o ya no está.
    pub(super) fn ya_no_espera_sitio(&self, infohash: &str) {
        if self.esperan_sitio().remove(infohash) {
            // Si no se apunta, al volver a abrir seguiría sola: no se pierde nada de lo bajado.
            let _ = self.inner.store.espera_sitio(infohash, false);
        }
    }

    /// Por qué está parada, si es por falta de sitio.
    pub(super) fn motivo_sin_sitio(&self, infohash: &str) -> Option<String> {
        if !self.esperan_sitio().contains(infohash) {
            return None;
        }
        let motor = self.inner.store.obtener(infohash).ok()??.motor;
        let carpetas = self.carpetas_de(motor, infohash);
        let cual = carpetas.iter().find(|c| self.lleno(c));
        Some(
            CausaFallo::DiscoLleno.mensaje_usuario(cual.or(carpetas.first()).map(PathBuf::as_path)),
        )
    }

    /// Para su motor están en pausa; para la persona, paradas por algo que se arregla, como las directas.
    pub(super) fn senalar_sin_sitio(&self, filas: &mut [Transferencia]) {
        let esperan = self.esperan_sitio();
        for fila in filas {
            if fila.estado == EstadoDescarga::Pausada && esperan.contains(&fila.infohash) {
                fila.estado = EstadoDescarga::Error;
            }
        }
    }

    /// Para lo que escribe en un disco lleno y retoma lo que se paró por eso donde ya hay sitio.
    pub(super) async fn revisar_sitio(&self, arreglar: bool) -> Vec<Averia> {
        let mut llenas: Vec<PathBuf> = self
            .inner
            .rqbit_carpeta
            .iter()
            .filter(|c| self.lleno(c))
            .cloned()
            .collect();
        let mut bajando = Vec::new();
        if let Some(m) = self.rqbit_actual() {
            bajando.extend(m.listar());
        }
        if let Ok(amule) = self.amule_cliente().await {
            bajando.extend(amule.listar().await.unwrap_or_default());
        }
        bajando.retain(|t| t.estado == EstadoDescarga::Descargando);
        let mut activas = bajando.len();
        let mut resueltas = true;
        for fila in &bajando {
            let Some(carpeta) = self.donde_no_cabe(fila.motor, &fila.infohash) else {
                continue;
            };
            if !llenas.contains(&carpeta) {
                llenas.push(carpeta);
            }
            if !arreglar {
                continue;
            }
            // Se apunta antes: si la app se cierra en medio, seguirá igualmente.
            let _ = self.inner.store.espera_sitio(&fila.infohash, true);
            self.esperan_sitio().insert(fila.infohash.clone());
            if self.pausar_en_motor(&fila.infohash).await.is_ok() {
                activas -= 1;
            } else {
                self.ya_no_espera_sitio(&fila.infohash);
                resueltas = false;
            }
        }
        if arreglar {
            for carpeta in &llenas {
                if let Some(directas) = self.directas_instancia() {
                    directas.pausar_por_disco(carpeta);
                }
                if let Some(videos) = self.videos_instancia() {
                    videos.pausar_por_disco(carpeta);
                }
            }
        }
        let mut averias: Vec<Averia> = Vec::new();
        for carpeta in &llenas {
            let que = CausaFallo::DiscoLleno.mensaje_usuario(Some(carpeta));
            if averias.iter().all(|a| a.que != que) {
                averias.push(Averia {
                    que,
                    arreglada: arreglar && resueltas,
                    accion: Some(Arreglo::PausarPorDiscoLleno),
                });
            }
        }
        averias.extend(self.seguir_donde_cabe(arreglar, activas).await);
        averias
    }

    async fn seguir_donde_cabe(&self, arreglar: bool, mut activas: usize) -> Option<Averia> {
        let mut listas: Vec<String> = Vec::new();
        let esperan: Vec<String> = self.esperan_sitio().iter().cloned().collect();
        for hash in esperan {
            match self.inner.store.obtener(&hash) {
                Ok(Some(d)) if self.vuelve_a_caber(d.motor, &hash) => listas.push(hash),
                Ok(None) => self.ya_no_espera_sitio(&hash),
                _ => {}
            }
        }
        if listas.is_empty() {
            return None;
        }
        // Un conjunto no guarda orden; así dos arranques iguales hacen lo mismo.
        listas.sort_unstable();
        let mut todas = arreglar;
        if arreglar {
            for hash in listas {
                let maximo = self.cola().caben();
                if maximo.is_some_and(|max| activas >= max as usize) {
                    // Mientras tanto han empezado otras: le toca en cuanto acabe una.
                    self.poner_en_cola(&hash);
                    self.primera(&hash);
                    // Si no se apunta aquí, lo apunta `sincronizar` en la siguiente vuelta.
                    let _ = self.anotar_estado(&hash, EstadoDescarga::EnCola);
                } else if self.retomar_en_motor(&hash).await.is_ok() {
                    activas += 1;
                } else {
                    todas = false;
                    continue;
                }
                self.ya_no_espera_sitio(&hash);
            }
        }
        Some(Averia {
            que: "hay descargas pausadas esperando espacio en disco".to_string(),
            arreglada: todas,
            accion: Some(Arreglo::ReanudarTrasEspacio),
        })
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use crate::manager::pruebas::una_y_otra_esperando;
    use crate::salud;
    use crate::store::Store;
    use std::time::{Duration, Instant};

    const DE_SOBRA: u64 = 10 * ESPACIO_MINIMO_BYTES;

    /// Lo que quede en una carpeta lo dice un archivo suyo: cada una hace de disco aparte.
    fn segun_su_archivo(carpeta: &Path) -> Option<u64> {
        match std::fs::read_to_string(carpeta.join(".libre")) {
            Ok(n) => n.parse().ok(),
            Err(_) => Some(DE_SOBRA),
        }
    }

    fn quedan(carpeta: &Path, bytes: u64) {
        std::fs::create_dir_all(carpeta).expect("carpeta");
        std::fs::write(carpeta.join(".libre"), bytes.to_string()).expect("sitio");
    }

    /// Dos carpetas que hacen de dos discos, y la app con torrents que nadie comparte.
    struct Banco {
        base: PathBuf,
        general: PathBuf,
        otro: PathBuf,
        app: EngineManager,
    }

    impl Banco {
        async fn nuevo(caso: &str) -> Self {
            let base =
                std::env::temp_dir().join(format!("undaload-sitio-{caso}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&base);
            let (general, otro) = (base.join("descargas"), base.join("otro"));
            for carpeta in [&general, &otro] {
                quedan(carpeta, DE_SOBRA);
            }
            let app = Self::abrir(&base).await;
            Self {
                base,
                general,
                otro,
                app,
            }
        }

        async fn abrir(base: &Path) -> EngineManager {
            let store = Store::abrir(&base.join("undaload.db")).expect("base");
            let mut app = EngineManager::nueva(store)
                .con_rqbit_persistente(&base.join("descargas"), &base.join("sesion"));
            app.editar_interno(|m| m.medir_sitio = segun_su_archivo);
            app
        }

        async fn anadir(&self, nombre: &str, destino: &Path) -> String {
            let origen = self.base.join(nombre);
            std::fs::write(&origen, nombre.repeat(9_000)).expect("origen");
            let datos =
                crate::importar::ejemplo::torrent_de(&origen, librqbit::TorrentFormat::V1).await;
            let torrent = self.base.join(format!("{nombre}.torrent"));
            std::fs::write(&torrent, datos).expect("torrent");
            let id = self
                .app
                .agregar_archivo_en(&torrent, Some(destino))
                .await
                .expect("añadir");
            if !self.app.turnos().contains(&id) {
                self.queda(&id, EstadoDescarga::Descargando).await;
            }
            id
        }

        async fn estado(&self, id: &str) -> EstadoDescarga {
            let panorama = self.app.panorama().await.expect("panorama");
            let fila = panorama.filas.iter().find(|f| f.infohash == id);
            fila.expect("sigue en la lista").estado
        }

        async fn queda(&self, id: &str, estado: EstadoDescarga) {
            let limite = Instant::now() + Duration::from_secs(20);
            while self.estado(id).await != estado {
                assert!(Instant::now() < limite, "no llega a {estado:?}");
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        }

        async fn acabar(self) {
            self.app.cerrar().await;
            let _ = std::fs::remove_dir_all(&self.base);
        }
    }

    #[tokio::test]
    async fn sin_sitio_un_torrent_dice_por_que_se_ha_parado() {
        let b = Banco::nuevo("motivo").await;
        let id = b.anadir("uno", &b.general).await;
        quedan(&b.general, 1_000);
        b.app.reparar().await;
        assert_eq!(b.estado(&id).await, EstadoDescarga::Error);
        let motivo = b.app.motivo_fallo(&id).expect("motivo");
        assert_eq!(
            motivo,
            CausaFallo::DiscoLleno.mensaje_usuario(Some(&b.general)),
            "lo mismo que las directas"
        );
        assert!(salud::falta_sitio(&motivo) && salud::sigue_sola(&motivo));
        b.acabar().await;
    }

    #[tokio::test]
    async fn sin_sitio_sigue_solo_tambien_tras_reabrir() {
        let mut b = Banco::nuevo("reabrir").await;
        let id = b.anadir("uno", &b.general).await;
        quedan(&b.general, 1_000);
        b.app.reparar().await;
        b.app.cerrar().await;
        b.app = Banco::abrir(&b.base).await;
        assert_eq!(b.estado(&id).await, EstadoDescarga::Error);
        assert!(b.app.motivo_fallo(&id).is_some(), "se sigue sabiendo");
        quedan(&b.general, DE_SOBRA);
        b.app.reparar().await;
        b.queda(&id, EstadoDescarga::Descargando).await;
        assert_eq!(b.app.motivo_fallo(&id), None);
        b.acabar().await;
    }

    /// Al abrir, la revisión puede llegar antes que la sesión de torrents; y un disco externo, no estar.
    #[tokio::test]
    async fn sin_saber_si_hay_sitio_no_se_retoma_ni_se_olvida() {
        let mut b = Banco::nuevo("sin-saber").await;
        let id = b.anadir("uno", &b.general).await;
        quedan(&b.general, 1_000);
        b.app.reparar().await;
        b.app.cerrar().await;
        b.app = Banco::abrir(&b.base).await;
        b.app.reparar().await;
        assert_eq!(b.estado(&id).await, EstadoDescarga::Error, "sigue lleno");

        std::fs::write(b.general.join(".libre"), "no está").expect("desconectar");
        b.app.reparar().await;
        assert_eq!(b.estado(&id).await, EstadoDescarga::Error, "no se sabe");

        quedan(&b.general, DE_SOBRA);
        b.app.reparar().await;
        b.queda(&id, EstadoDescarga::Descargando).await;
        b.acabar().await;
    }

    /// Lo que tiene malware no se continúa: tampoco puede dejar sin turno a las demás.
    #[tokio::test]
    async fn la_que_tiene_malware_no_tapa_la_cola() {
        let b = Banco::nuevo("cola-malware").await;
        b.app.maximo_activas(Some(1));
        b.anadir("uno", &b.general).await;
        let mala = b.anadir("dos", &b.general).await;
        let buena = b.anadir("tres", &b.general).await;
        b.app
            .store()
            .alta_veredicto(&crate::store::Veredicto {
                infohash: mala.clone(),
                archivo: "dos.bin".into(),
                resultado: crate::store::VeredictoMalware::Malware,
                escaner: "clamscan".into(),
            })
            .expect("veredicto");
        b.app.maximo_activas(Some(2));
        b.queda(&buena, EstadoDescarga::Descargando).await;
        assert_eq!(b.app.turnos(), [mala.as_str()]);
        b.acabar().await;
    }

    #[tokio::test]
    async fn sin_sitio_la_cola_no_arranca_otras() {
        let b = Banco::nuevo("cola").await;
        b.app.maximo_activas(Some(1));
        let una = b.anadir("uno", &b.general).await;
        let otra = b.anadir("dos", &b.general).await;
        assert_eq!(b.app.turnos(), [otra.as_str()]);
        quedan(&b.general, 1_000);
        b.app.reparar().await;
        for _ in 0..3 {
            assert_eq!(b.estado(&otra).await, EstadoDescarga::EnCola);
        }
        assert_eq!(b.app.turnos(), [otra.as_str()]);

        // Con sitio sigue la que iba, y la otra conserva su turno.
        quedan(&b.general, DE_SOBRA);
        b.app.reparar().await;
        b.queda(&una, EstadoDescarga::Descargando).await;
        assert_eq!(b.estado(&otra).await, EstadoDescarga::EnCola);
        b.acabar().await;
    }

    #[tokio::test]
    async fn quitar_la_que_esperaba_sitio_se_lleva_el_aviso() {
        let b = Banco::nuevo("quitar").await;
        let id = b.anadir("uno", &b.general).await;
        quedan(&b.general, 1_000);
        b.app.reparar().await;
        b.app.quitar(&id).await.expect("quitar");
        quedan(&b.general, DE_SOBRA);
        for averias in [b.app.salud().await, b.app.reparar().await] {
            let esperando = |a: &Averia| a.accion == Some(Arreglo::ReanudarTrasEspacio);
            assert!(!averias.iter().any(esperando), "{averias:?}");
        }
        b.acabar().await;
    }

    #[tokio::test]
    async fn la_que_pausa_la_persona_no_sigue_sola_al_haber_sitio() {
        let b = Banco::nuevo("pausar").await;
        let id = b.anadir("uno", &b.general).await;
        quedan(&b.general, 1_000);
        b.app.reparar().await;
        b.app.pausar(&id).await.expect("pausar");
        assert_eq!(b.estado(&id).await, EstadoDescarga::Pausada);
        quedan(&b.general, DE_SOBRA);
        b.app.reparar().await;
        assert_eq!(b.estado(&id).await, EstadoDescarga::Pausada);
        b.acabar().await;
    }

    #[tokio::test]
    async fn solo_se_para_lo_que_va_al_disco_lleno() {
        let b = Banco::nuevo("discos").await;
        let aqui = b.anadir("uno", &b.general).await;
        let alli = b.anadir("dos", &b.otro).await;
        quedan(&b.general, 1_000);
        b.app.reparar().await;
        assert_eq!(b.estado(&aqui).await, EstadoDescarga::Error);
        assert_eq!(b.estado(&alli).await, EstadoDescarga::Descargando);

        quedan(&b.general, DE_SOBRA);
        quedan(&b.otro, 1_000);
        b.app.reparar().await;
        b.queda(&aqui, EstadoDescarga::Descargando).await;
        assert_eq!(b.estado(&alli).await, EstadoDescarga::Error);
        b.acabar().await;
    }

    #[tokio::test]
    async fn sin_sitio_en_la_carpeta_de_ed2k_tambien_se_paran() {
        let base = std::env::temp_dir().join(format!("undaload-sitio-ed2k-{}", std::process::id()));
        let (descargas, suya) = (base.join("descargas"), base.join("ed2k"));
        quedan(&descargas, DE_SOBRA);
        quedan(&suya, 1_000);
        let (mut app, amule) = una_y_otra_esperando().await;
        app.editar_interno(|m| {
            m.medir_sitio = segun_su_archivo;
            m.rqbit_carpeta = Some(descargas.clone()).into();
            m.amule_propio_carpeta = Some(suya.clone());
        });
        amule
            .no_pausa
            .store(false, std::sync::atomic::Ordering::SeqCst);
        let averias = app.revisar_sitio(true).await;
        assert_eq!(averias.len(), 1, "{averias:?}");
        assert_eq!(amule.ordenes(), ["pausar una", "pausar otra"]);
        assert!(app.revisar_sitio(true).await[0].arreglada);
        amule.ordenes();
        app.maximo_activas(None);
        quedan(&suya, DE_SOBRA);
        app.revisar_sitio(true).await;
        assert_eq!(amule.ordenes(), ["retomar una", "retomar otra"]);
        let _ = std::fs::remove_dir_all(&base);
    }

    /// Cambiar de carpeta es una forma de hacer sitio: lo que se lleva a un disco con hueco sigue solo, y
    /// lo nuevo ya no depende del lleno.
    #[tokio::test]
    async fn lo_que_espera_sitio_sigue_al_llevarlo_a_un_disco_que_lo_tiene() {
        let b = Banco::nuevo("mudar").await;
        let id = b.anadir("uno", &b.general).await;
        let otra = b.anadir("dos", &b.general).await;
        // Mientras se comprueba lo que ya hay en el disco, no se mueve.
        let limite = Instant::now() + Duration::from_secs(20);
        while b
            .app
            .panorama()
            .await
            .expect("panorama")
            .filas
            .iter()
            .any(|f| f.comprobando)
        {
            assert!(Instant::now() < limite, "no acaba de comprobar");
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        b.app.pausar(&otra).await.expect("pausar");
        quedan(&b.general, 1_000);
        b.app.reparar().await;
        assert_eq!(b.estado(&id).await, EstadoDescarga::Error);

        b.app.cambiar_carpeta(&b.otro).await.expect("cambiar");
        b.app.reparar().await;
        assert_eq!(
            b.estado(&id).await,
            EstadoDescarga::Error,
            "sigue en el disco lleno"
        );
        let nueva = b.anadir("tres", &b.otro).await;
        assert_eq!(b.estado(&nueva).await, EstadoDescarga::Descargando);

        let hecho = b
            .app
            .mudar(&b.general, &b.otro, &std::sync::Arc::default(), |_, _| {})
            .await;
        let hecho = hecho.expect("mudar");
        assert_eq!((hecho.movidas, &hecho.quedan[..]), (2, &[][..]));
        b.app.reparar().await;
        b.queda(&id, EstadoDescarga::Descargando).await;
        assert_eq!(b.app.motivo_fallo(&id), None);
        assert_eq!(
            b.estado(&otra).await,
            EstadoDescarga::Pausada,
            "la que paró la persona sigue parada"
        );
        b.acabar().await;
    }
}
