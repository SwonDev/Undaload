//! Los torrents y eD2k arrancan cuando hay algo que bajar o compartir. Hasta entonces Undaload no llama a nadie ni
//! escucha en ningún puerto. Lo de eD2k pone en marcha los dos; un torrent, solo los torrents. Con la app escondida, cuando
//! ya no queda nada, vuelven a esperar.

use std::io::ErrorKind;
use std::path::Path;
use std::sync::{MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use super::EngineManager;
use super::llegada::CARPETA_ED2K;
use crate::Result;
use crate::amule::AmlueapiClient;
use crate::amuled;
use crate::engine::EngineKind;

/// Qué espera a tener algo que hacer.
#[derive(Debug, Default)]
pub(super) struct Espera {
    dormidos: bool,
    /// No hay nada de eD2k que bajar ni compartir. Si están los dos parados, también.
    ed2k_dormido: bool,
    /// aMule está instalado y se quiere, y aún no ha arrancado. Sigue puesto mientras arranca.
    ed2k: bool,
    /// Cuándo hicieron falta por última vez: al buscar, al añadir o al abrir Añadir.
    usados: Option<Instant>,
}

/// Al soltarlo, aMule ya no espera: o está en marcha o ha dicho por qué no.
pub(super) struct Arrancando<'a>(&'a EngineManager);

impl Drop for Arrancando<'_> {
    fn drop(&mut self) {
        self.0.no_aplazar_ed2k();
    }
}

impl EngineManager {
    fn espera(&self) -> MutexGuard<'_, Espera> {
        self.inner
            .espera
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// Si no hay nada que bajar ni que compartir, la sesión de torrents y eD2k esperan a que lo haya. Va antes de
    /// abrir ninguno de los dos y con la red ya elegida: sin su VPN no se espera, para que se diga que falta.
    #[must_use]
    pub fn esperando_a_tener_algo(self) -> Self {
        let con_su_vpn = !self.falta_su_vpn();
        let de_ed2k = self.hay_algo_en_ed2k();
        let hay_algo = de_ed2k || self.hay_torrents();
        let dormidos = con_su_vpn && !hay_algo;
        if hay_algo {
            self.red_en_uso();
        }
        {
            let mut espera = self.espera();
            espera.dormidos = dormidos;
            espera.ed2k_dormido = con_su_vpn && !de_ed2k;
        }
        self
    }

    /// ¿Siguen los torrents parados porque no hay nada que hacer?
    #[must_use]
    pub fn en_espera(&self) -> bool {
        self.espera().dormidos
    }

    /// Hay algo que hacer, o lo va a haber enseguida: que se pongan en marcha los dos. Dice si alguno estaba parado.
    pub fn despertar(&self) -> bool {
        let estaban = {
            let mut espera = self.espera();
            espera.usados = Some(Instant::now());
            let ed2k = std::mem::take(&mut espera.ed2k_dormido);
            std::mem::take(&mut espera.dormidos) || ed2k
        };
        if estaban {
            self.hay_algo_nuevo();
        }
        estaban
    }

    /// Hay un torrent que bajar o compartir: a eD2k no le hace falta arrancar por eso.
    pub(super) fn despertar_torrents(&self) {
        let estaban = std::mem::take(&mut self.espera().dormidos);
        if estaban {
            self.hay_algo_nuevo();
        }
    }

    /// ¿Está en marcha alguno de los dos?
    #[must_use]
    pub fn alguno_despierto(&self) -> bool {
        let ed2k = self.inner.amule_propio.try_lock();
        self.rqbit_actual().is_some() || ed2k.is_ok_and(|a| a.is_some())
    }

    /// Los que ya no tengan nada que bajar ni compartir, y no hayan hecho falta desde hace `rato`, se paran y vuelven a
    /// esperar, como al abrir la app. Dice si se ha parado alguno.
    pub async fn volver_a_esperar(&self, rato: Duration) -> bool {
        let hace_poco = self.espera().usados.is_some_and(|u| u.elapsed() < rato);
        if hace_poco || self.hay_algo_en_ed2k() {
            return false;
        }
        let mut paran = false;
        if self.inner.amule_propio.lock().await.is_some() {
            let _turno = self.inner.ed2k_turno.lock().await;
            self.espera().ed2k_dormido = true;
            self.detener_amule().await;
            let sigue_dormido = {
                let mut espera = self.espera();
                espera.ed2k = true;
                espera.ed2k_dormido
            };
            if !sigue_dormido {
                // Lo han pedido mientras se paraba. Si no arranca, lo cuenta la lista, como siempre.
                let _ = self.activar_amule(|_| {}).await;
            }
            paran = true;
        }
        if !self.hay_torrents() && self.rqbit_actual().is_some() {
            self.espera().dormidos = true;
            // Esperando no abre otra: solo la para.
            let _ = self.reiniciar_rqbit().await;
            if self.hay_torrents() {
                // Ha entrado uno mientras se paraba: al abrirla se repone.
                self.despertar_torrents();
                let _ = self.rqbit().await;
            }
            paran = true;
        }
        paran
    }

    /// eD2k podría arrancar ya. Si no hay nada suyo que hacer, espera, y contesta que sí.
    pub fn aplazar_ed2k(&self) -> bool {
        let mut espera = self.espera();
        espera.ed2k |= espera.ed2k_dormido;
        espera.ed2k_dormido
    }

    /// Se ha apagado: que no arranque al haber algo.
    pub(super) fn no_aplazar_ed2k(&self) {
        self.espera().ed2k = false;
    }

    /// ¿Contestará eD2k en cuanto se le pida algo, aunque ahora no esté en marcha?
    #[must_use]
    pub fn ed2k_aplazado(&self) -> bool {
        self.espera().ed2k
    }

    /// Pone en marcha eD2k si estaba esperando, y aguarda a que conteste.
    pub(super) async fn despertar_ed2k(&self) -> Result<()> {
        self.despertar();
        if self.ed2k_aplazado() {
            self.activar_amule(|_| {}).await?;
        }
        Ok(())
    }

    /// Como [`Self::despertar_ed2k`], y da por dónde hablarle.
    pub(super) async fn ed2k_despierto(&self) -> Result<AmlueapiClient> {
        self.despertar_ed2k().await?;
        self.amule_cliente().await
    }

    /// Los pone en marcha y aguarda a que escuchen. Si alguno no puede, lo cuenta la lista, como siempre.
    pub async fn despiertos(&self) {
        let _ = tokio::join!(self.rqbit(), self.despertar_ed2k());
    }

    pub(super) fn arrancando_ed2k(&self) -> Arrancando<'_> {
        self.despertar();
        Arrancando(self)
    }

    fn falta_su_vpn(&self) -> bool {
        self.interfaz_vpn().is_some_and(|i| {
            !undaload_sources::net::proxy::lo_es(&i) && !crate::rqbit::conectada(&i)
        })
    }

    /// ¿Hay algún torrent que bajar, que compartir o que se quedara a medias? Si no se puede saber, sí.
    fn hay_torrents(&self) -> bool {
        let store = &self.inner.store;
        self.hay_de(EngineKind::Rqbit)
            || store.por_quitar().map_or(true, |v| !v.is_empty())
            || store.cambios_a_medias().map_or(true, |v| !v.is_empty())
            || store.compartidos_propios().map_or(true, |v| !v.is_empty())
            || self.inner.rqbit_sesion.as_deref().is_some_and(|sesion| {
                hay_en(sesion, |n| {
                    Path::new(n).extension().is_some_and(|e| e == "torrent")
                })
            })
    }

    /// ¿Hay en la lista algo de ese motor? Si no se puede leer, puede que sí.
    fn hay_de(&self, motor: EngineKind) -> bool {
        let lista = self.inner.store.listar();
        lista.map_or(true, |d| d.iter().any(|d| d.motor == motor))
    }

    /// ¿Hay algo que bajar o compartir por eD2k? Está en la lista, o lo tiene aMule a medias o lo comparte sin que conste.
    fn hay_algo_en_ed2k(&self) -> bool {
        if self.hay_de(EngineKind::Amule) {
            return true;
        }
        let Some(suya) = self.inner.amule_propio_carpeta.as_deref() else {
            return false;
        };
        let config = suya.join("config");
        let a_la_vista = |n: &str| !n.starts_with('.');
        !amuled::carpetas_mias(&config).is_empty()
            || hay_en(&suya.join("temp"), |n| n.ends_with(".part.met"))
            || hay_en(&suya.join("compartidos"), a_la_vista)
            || self
                .carpeta_de_ed2k_que_se_mira()
                .is_some_and(|terminadas| hay_en(&terminadas, a_la_vista))
            // Las que la persona ha elegido para bajar: lo que ya ha llegado a ellas también se comparte.
            || amuled::carpetas_permitidas(&config)
                .iter()
                .any(|c| c.ends_with(CARPETA_ED2K) && hay_en(c, a_la_vista))
    }
}

/// ¿Hay en `carpeta` algo que se llame así? Si no se puede leer, puede que sí.
fn hay_en(carpeta: &Path, vale: impl Fn(&str) -> bool) -> bool {
    match std::fs::read_dir(carpeta) {
        Ok(mut dentro) => {
            dentro.any(|e| e.map_or(true, |e| vale(&e.file_name().to_string_lossy())))
        }
        Err(e) => e.kind() != ErrorKind::NotFound,
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;
    use crate::engine::EstadoDescarga;
    use crate::manager::pruebas::quien_comparte;
    use crate::store::{Descarga, Store};

    struct Aqui(PathBuf);

    impl Aqui {
        fn nuevo(nombre: &str) -> Self {
            let base = format!("undaload-espera-{nombre}-{}", std::process::id());
            let base = std::env::temp_dir().join(base);
            let _ = std::fs::remove_dir_all(&base);
            std::fs::create_dir_all(&base).expect("carpeta");
            Self(base)
        }

        /// El gestor de la app, con lo que haya en su carpeta.
        fn abrir(&self, store: Store) -> EngineManager {
            EngineManager::nueva(store)
                .con_rqbit_persistente(&self.0.join("bajadas"), &self.0.join("sesion"))
                .con_amule_propio(&self.0.join("amule"))
                .esperando_a_tener_algo()
        }

        fn poner(&self, archivo: &str) {
            let ruta = self.0.join(archivo);
            std::fs::create_dir_all(ruta.parent().expect("carpeta")).expect("carpeta");
            std::fs::write(ruta, b"algo").expect("archivo");
        }
    }

    impl Drop for Aqui {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn con_una(motor: EngineKind) -> Store {
        let store = Store::en_memoria().expect("store");
        let ficha = Descarga {
            infohash: "08ada5a7a6183aae1e09d831df6748d566095a10".into(),
            nombre: "Obra".into(),
            motor,
            estado: EstadoDescarga::Completada,
            progreso: 100.0,
            tamano: Some(4),
            ruta: None,
        };
        store.alta(&ficha).expect("alta");
        store
    }

    #[tokio::test]
    async fn sin_nada_que_hacer_no_escucha_nadie_hasta_que_lo_hay() {
        let aqui = Aqui::nuevo("nada");
        let m = aqui.abrir(Store::en_memoria().expect("store"));
        let avisos = Arc::new(AtomicUsize::new(0));
        let suyos = Arc::clone(&avisos);
        m.al_haber_algo_nuevo(move || {
            suyos.fetch_add(1, Ordering::SeqCst);
        });
        // Lo que hace la app sola: mirar la lista, poner los límites, repasar que todo siga en pie y seguir a la red.
        for _ in 0..2 {
            let p = m.panorama().await.expect("panorama");
            assert!(p.motores.contains(&EngineKind::Rqbit), "{:?}", p.motores);
            assert!(p.fallos.is_empty() && p.filas.is_empty());
        }
        m.aplicar_limites(None, None).await.expect("límites");
        m.reparar().await;
        m.aplicar_red().await.expect("red");
        m.fijar_solo_rastreadores(true).await.expect("rastreadores");
        assert!(m.en_espera());
        assert_eq!(m.puerto_escucha(), None);
        assert_eq!(avisos.load(Ordering::SeqCst), 0);

        let (otro, hash, magnet) = quien_comparte(&aqui.0).await;
        assert_eq!(m.agregar(&magnet, None).await.expect("alta"), hash);
        assert!(!m.en_espera());
        assert!(m.puerto_escucha().is_some());
        assert_eq!(avisos.load(Ordering::SeqCst), 1);
        assert_eq!(m.panorama().await.expect("panorama").filas.len(), 1);
        assert!(m.aplazar_ed2k(), "por un torrent, eD2k no arranca");
        m.cerrar().await;
        otro.session().stop().await;
    }

    #[test]
    fn cada_uno_espera_si_no_queda_nada_suyo() {
        let vacio = || Store::en_memoria().expect("store");
        let casos = [
            ("nada", vacio(), None, true, true),
            ("directa", con_una(EngineKind::Directa), None, true, true),
            ("video", con_una(EngineKind::Video), None, true, true),
            ("torrent", con_una(EngineKind::Rqbit), None, false, true),
            ("ed2k", con_una(EngineKind::Amule), None, false, false),
            (
                "en-la-sesion",
                vacio(),
                Some("sesion/08ada5a7.torrent"),
                false,
                true,
            ),
            (
                "sesion-vacia",
                vacio(),
                Some("sesion/session.json"),
                true,
                true,
            ),
            (
                "a-medias",
                vacio(),
                Some("amule/temp/001.part.met"),
                false,
                false,
            ),
            (
                "terminada",
                vacio(),
                Some("bajadas/eD2k/obra.avi"),
                false,
                false,
            ),
            (
                "compartida",
                vacio(),
                Some("amule/compartidos/08ad/obra.avi"),
                false,
                false,
            ),
            (
                "del-finder",
                vacio(),
                Some("bajadas/eD2k/.DS_Store"),
                true,
                true,
            ),
            ("suya", vacio(), Some("bajadas/obra.avi"), true, true),
        ];
        for (caso, store, archivo, espera, espera_ed2k) in casos {
            let aqui = Aqui::nuevo(&format!("con-{caso}"));
            if let Some(archivo) = archivo {
                aqui.poner(archivo);
            }
            let m = aqui.abrir(store);
            assert_eq!(m.en_espera(), espera, "{caso}");
            assert_eq!(m.aplazar_ed2k(), espera_ed2k, "eD2k: {caso}");
        }
    }

    #[tokio::test]
    async fn sin_su_vpn_se_dice_aunque_no_haya_nada_que_hacer() {
        let aqui = Aqui::nuevo("vpn");
        let m = EngineManager::nueva(Store::en_memoria().expect("store"))
            .con_rqbit_persistente(&aqui.0.join("bajadas"), &aqui.0.join("sesion"))
            .con_opciones_red(crate::rqbit::OpcionesRed {
                interfaz: Some("utun99".into()),
                ..Default::default()
            })
            .esperando_a_tener_algo();
        let p = m.panorama().await.expect("panorama");
        assert_eq!(p.fallos.len(), 1, "{:?}", p.fallos);
        assert!(p.fallos[0].1.contains("VPN"), "{:?}", p.fallos);
    }

    #[tokio::test]
    async fn lo_que_se_le_pide_a_ed2k_lo_arranca() {
        let aqui = Aqui::nuevo("ed2k");
        // Con una VPN elegida no llega a arrancar, y dice por qué: basta para saber que se ha intentado.
        let m = aqui
            .abrir(Store::en_memoria().expect("store"))
            .con_salida_propia(Some("utun99".into()));
        assert!(m.aplazar_ed2k() && m.ed2k_aplazado());
        let error = m.red_ed2k().await.expect_err("con VPN").to_string();
        assert!(error.contains("utun99"), "{error}");
        assert!(!m.en_espera() && !m.ed2k_aplazado());
        // Despierto, no se aplaza nada más: se arranca al momento.
        assert!(!m.aplazar_ed2k() && !m.ed2k_aplazado());

        // Buscando, se dice por qué no ha arrancado: aquí, que donde va su carpeta hay un archivo.
        let aqui = Aqui::nuevo("ed2k-roto");
        let m = aqui.abrir(Store::en_memoria().expect("store"));
        assert!(m.aplazar_ed2k());
        aqui.poner("amule");
        let error = m.buscar_ed2k("ubuntu", &[], |_| {}).await;
        let error = error.expect_err("sin carpeta").to_string();
        assert!(!error.starts_with("eD2k"), "{error}");
        assert!(!m.en_espera() && !m.ed2k_aplazado());

        let aqui = Aqui::nuevo("ed2k-apagado");
        let m = aqui.abrir(Store::en_memoria().expect("store"));
        assert!(m.aplazar_ed2k());
        m.detener_amule().await;
        assert!(!m.ed2k_aplazado(), "apagado, no arranca al haber algo");
    }

    /// Con buscar una vez se quedaban en marcha hasta cerrar la app, sin nada que hacer.
    #[tokio::test]
    async fn cuando_no_queda_nada_vuelven_a_esperar() {
        let aqui = Aqui::nuevo("vuelven");
        let m = aqui.abrir(Store::en_memoria().expect("store"));
        assert!(!m.alguno_despierto());
        assert!(!m.volver_a_esperar(Duration::ZERO).await, "ya esperaban");

        m.despertar();
        m.despiertos().await;
        assert!(m.alguno_despierto() && m.puerto_escucha().is_some());
        let rato = Duration::from_secs(600);
        assert!(!m.volver_a_esperar(rato).await, "se acaban de usar");
        assert!(m.puerto_escucha().is_some());
        assert!(m.volver_a_esperar(Duration::ZERO).await);
        assert!(m.en_espera() && !m.alguno_despierto());
        assert_eq!(m.puerto_escucha(), None);

        // Al haber algo se ponen en marcha otra vez, y mientras lo haya siguen.
        let (otro, hash, magnet) = quien_comparte(&aqui.0).await;
        assert_eq!(m.agregar(&magnet, None).await.expect("alta"), hash);
        assert!(!m.volver_a_esperar(Duration::ZERO).await);
        assert!(!m.en_espera() && m.puerto_escucha().is_some());
        assert_eq!(m.panorama().await.expect("panorama").filas.len(), 1);
        m.cerrar().await;
        otro.session().stop().await;
    }

    #[test]
    fn con_un_torrent_ed2k_espera_a_que_la_persona_busque_o_anada() {
        let aqui = Aqui::nuevo("solo-torrent");
        let m = aqui.abrir(con_una(EngineKind::Rqbit));
        assert!(!m.en_espera() && m.aplazar_ed2k());
        m.despertar_torrents();
        assert!(m.aplazar_ed2k() && m.ed2k_aplazado());
        assert!(m.despertar(), "alguno seguía parado");
        assert!(!m.aplazar_ed2k() && !m.despertar());
    }

    #[test]
    fn lo_que_llego_a_una_carpeta_elegida_se_sigue_compartiendo_por_ed2k() {
        let aqui = Aqui::nuevo("elegida");
        aqui.poner("amule/config/amule.conf");
        aqui.poner("otra/eD2k/obra.avi");
        let (config, otra) = (aqui.0.join("amule/config"), aqui.0.join("otra/eD2k"));
        amuled::permitir_carpeta(&config, &otra).expect("permitida");
        let abrir = || aqui.abrir(Store::en_memoria().expect("store"));
        assert!(!abrir().aplazar_ed2k());
        std::fs::remove_file(otra.join("obra.avi")).expect("borrar");
        assert!(abrir().aplazar_ed2k());
    }
}
