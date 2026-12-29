//! La carpeta de las descargas y la red de casa no se tocan hasta que hacen falta. A quien ya la usa esto no le afecta: nada
//! suyo está por estrenar.
//!
//! Por la red, macOS pregunta. Por la carpeta, no, si la crea la app y no se abre Descargas entera: una app puede usar lo que ha
//! creado ella, también si le niegan Descargas. Pregunta si la carpeta ya estaba y la hizo otra.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

use super::EngineManager;
use super::llegada::CARPETA_ED2K;
use crate::salud;

/// Lo que se va a usar por primera vez, y lo que ha contestado la persona.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Estrena {
    /// Se va a crear la carpeta de descargas.
    Carpeta,
    /// Se va a buscar en la red de casa y a llamar al router.
    Red,
    /// macOS no deja usar la carpeta.
    SinCarpeta,
}

type Avisa = Box<dyn Fn(Estrena) + Send + Sync>;

#[derive(Default)]
pub(super) struct Estreno {
    carpeta: AtomicBool,
    red: AtomicBool,
    /// Dos torrents a la vez no la estrenan dos veces, y el segundo espera a que esté.
    turno: tokio::sync::Mutex<()>,
    avisa: OnceLock<Avisa>,
}

impl EngineManager {
    /// Qué no se ha usado nunca en este Mac. Va antes de [`Self::esperando_a_tener_algo`].
    #[must_use]
    pub fn por_estrenar(self, carpeta: bool, red: bool) -> Self {
        self.inner.estreno.carpeta.store(carpeta, Ordering::Release);
        self.inner.estreno.red.store(red, Ordering::Release);
        self
    }

    /// Llama a `avisar` justo antes de estrenar algo: es cuando macOS va a preguntar.
    pub fn al_estrenar(&self, avisar: impl Fn(Estrena) + Send + Sync + 'static) {
        let _ = self.inner.estreno.avisa.set(Box::new(avisar));
    }

    fn se_estrena(&self, que: Estrena) {
        if let Some(avisar) = self.inner.estreno.avisa.get() {
            avisar(que);
        }
    }

    /// ¿Está la carpeta de descargas sin crear porque aún no se ha bajado nada?
    #[must_use]
    pub fn carpeta_por_estrenar(&self) -> bool {
        self.inner.estreno.carpeta.load(Ordering::Acquire)
    }

    /// ¿Sigue sin tocarse la red de casa?
    #[must_use]
    pub fn red_por_estrenar(&self) -> bool {
        self.inner.estreno.red.load(Ordering::Acquire)
    }

    /// La carpeta general, si se puede mirar lo que tiene sin que macOS pregunte.
    pub(super) fn carpeta_que_se_mira(&self) -> Option<PathBuf> {
        self.carpeta_general()
            .filter(|_| !self.carpeta_por_estrenar())
    }

    /// Lo mismo, con la de eD2k.
    pub(super) fn carpeta_de_ed2k_que_se_mira(&self) -> Option<PathBuf> {
        Some(self.carpeta_que_se_mira()?.join(CARPETA_ED2K))
    }

    /// Dónde se mide el sitio que queda: sin carpeta todavía, en la personal, que está en el mismo disco.
    #[must_use]
    pub fn donde_se_mide(&self) -> Option<PathBuf> {
        let general = self.carpeta_general()?;
        if self.carpeta_por_estrenar() {
            return general.ancestors().nth(2).map(Path::to_owned);
        }
        Some(general)
    }

    /// La persona ha elegido otra carpeta: la de siempre ya no se va a estrenar.
    pub(super) fn carpeta_elegida(&self) {
        self.inner.estreno.carpeta.store(false, Ordering::Release);
    }

    /// Ya se ha contado para qué es la red de casa, o hay torrents que la usan desde que se abre.
    pub(super) fn red_en_uso(&self) {
        self.inner.estreno.red.store(false, Ordering::Release);
    }

    /// Va a llegar algo a `destino`, o a la carpeta general si no se dice: si es la primera vez, se crea.
    pub fn estrenar_si_va_a(&self, destino: Option<&Path>) {
        let a_la_general = |d: &Path| self.carpeta_general().is_some_and(|g| d.starts_with(g));
        if destino.is_none_or(a_la_general) {
            self.estrenar_carpeta();
        }
    }

    /// Crea la carpeta de descargas si no se ha usado nunca. No espera a que la persona conteste a macOS: quien guarde en
    /// ella ya espera, y lo demás sigue.
    pub fn estrenar_carpeta(&self) {
        if !self.inner.estreno.carpeta.swap(false, Ordering::AcqRel) {
            return;
        }
        self.se_estrena(Estrena::Carpeta);
        let Some(general) = self.carpeta_general() else {
            return;
        };
        let creada = salud::crear_carpeta_segura(&general);
        let motores = self.clone();
        let abrir = move || {
            // La suya y nada más: abrir Descargas sacaría la pregunta. Si la hizo otra app, esto no vuelve hasta que se contesta.
            match creada.and_then(|()| std::fs::File::open(&general)) {
                Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => {
                    motores.se_estrena(Estrena::SinCarpeta);
                }
                Err(e) => undaload_sistema::diario::anotar("descargas", crate::fallos::causa(&e)),
                Ok(_) => {}
            }
            motores.hay_algo_nuevo();
        };
        let hilo = std::thread::Builder::new().name("estreno".into());
        if let Err(e) = hilo.spawn(abrir) {
            undaload_sistema::diario::anotar("descargas", crate::fallos::causa(&e));
        }
    }

    /// Hay un torrent que bajar o compartir, o lo ha pedido la persona: desde aquí se busca en la red de casa y se llama al
    /// router. La sesión que hubiera, que no lo hacía, se cierra; la siguiente ya nace con todo.
    pub async fn estrenar_red(&self) {
        let _turno = self.inner.estreno.turno.lock().await;
        if !self.inner.estreno.red.swap(false, Ordering::AcqRel) {
            return;
        }
        self.inner.apuntes_router.recien_estrenada();
        // Por una VPN o un proxy no se busca en casa ni se llama al router: macOS no va a preguntar.
        if self.interfaz_vpn().is_none() {
            self.se_estrena(Estrena::Red);
        }
        let _init = self.inner.rqbit_init.lock().await;
        self.parar_sesion().await;
    }

    /// Que los torrents se vayan preparando sin que macOS pregunte nada: solo hablan con Internet, y no escuchan.
    pub fn preparar_sin_avisos(&self) {
        self.despertar_torrents();
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex, PoisonError};
    use std::time::{Duration, Instant};

    use super::*;
    use crate::manager::pruebas::quien_comparte;
    use crate::store::Store;

    struct Aqui(PathBuf);

    impl Aqui {
        fn nuevo(nombre: &str) -> Self {
            let base = format!("undaload-estreno-{nombre}-{}", std::process::id());
            let base = std::env::temp_dir().join(base);
            let _ = std::fs::remove_dir_all(&base);
            std::fs::create_dir_all(base.join("Downloads")).expect("carpeta");
            Self(base)
        }

        fn suya(&self) -> PathBuf {
            self.0.join("Downloads/Undaload")
        }

        /// Recién instalada, con lo que va diciendo.
        fn abrir(&self) -> (EngineManager, Arc<Mutex<Vec<Estrena>>>) {
            let m = EngineManager::nueva(Store::en_memoria().expect("store"))
                .con_rqbit_persistente(&self.suya(), &self.0.join("sesion"))
                .con_amule_propio(&self.0.join("amule"))
                .por_estrenar(true, true)
                .esperando_a_tener_algo();
            let dichos = Arc::new(Mutex::new(Vec::new()));
            let suyos = Arc::clone(&dichos);
            m.al_estrenar(move |que| {
                let mut suyos = suyos.lock().unwrap_or_else(PoisonError::into_inner);
                suyos.push(que);
            });
            (m, dichos)
        }
    }

    impl Drop for Aqui {
        fn drop(&mut self) {
            use std::os::unix::fs::PermissionsExt as _;
            let abierta = std::fs::Permissions::from_mode(0o755);
            let _ = std::fs::set_permissions(self.0.join("Downloads"), abierta);
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn lista(dichos: &Mutex<Vec<Estrena>>) -> Vec<Estrena> {
        let suyos = dichos.lock().unwrap_or_else(PoisonError::into_inner);
        suyos.clone()
    }

    #[tokio::test]
    async fn sin_haber_bajado_nada_no_hay_carpeta_ni_se_toca_la_red_de_casa() {
        let aqui = Aqui::nuevo("nada");
        let (m, dichos) = aqui.abrir();
        // Lo que hace la app sola, y lo que hace al escribir en Buscar.
        for _ in 0..2 {
            m.panorama().await.expect("panorama");
            assert!(m.reparar().await.is_empty(), "no falta nada");
            assert!(m.carpetas_de_la_biblioteca().expect("carpetas").is_empty());
            m.preparar_sin_avisos();
        }
        let motor = m.rqbit_actual().expect("se prepara");
        assert_eq!(motor.puerto_escucha(), None);
        assert!(motor.session().get_dht().is_none() && !m.en_espera());
        assert!(m.aplazar_ed2k(), "eD2k usa la carpeta: espera");
        assert!(m.red_por_estrenar() && m.carpeta_por_estrenar());
        assert!(!aqui.suya().exists());
        assert_eq!(m.donde_se_mide().as_deref(), Some(&*aqui.0));
        assert!(lista(&dichos).is_empty());
        m.cerrar().await;
    }

    #[tokio::test]
    async fn el_primer_torrent_estrena_las_dos_cosas_y_lo_dice_una_vez() {
        let aqui = Aqui::nuevo("torrent");
        let (m, dichos) = aqui.abrir();
        m.preparar_sin_avisos();
        m.panorama().await.expect("panorama");
        let (otro, hash, magnet) = quien_comparte(&aqui.0).await;
        assert_eq!(m.agregar(&magnet, None).await.expect("alta"), hash);
        assert!(aqui.suya().is_dir());
        assert!(!m.red_por_estrenar() && !m.carpeta_por_estrenar());
        assert!(m.puerto_escucha().is_some(), "con el primero, sí escucha");
        assert_eq!(m.carpeta_que_se_mira(), Some(aqui.suya()));
        m.estrenar_red().await;
        m.estrenar_carpeta();
        assert_eq!(lista(&dichos), [Estrena::Carpeta, Estrena::Red]);
        assert_eq!(m.panorama().await.expect("panorama").filas.len(), 1);
        m.cerrar().await;
        otro.session().stop().await;
    }

    /// Lo que contesta cada rastreador de mentira.
    const COMPARTEN: [u32; 2] = [7, 31];
    /// Dónde están, para el proceso que pregunta.
    const RASTREADORES: &str = "UNDALOAD_ESTRENO_RASTREADORES";

    /// Dos rastreadores de este Mac, uno por HTTP y otro por UDP (BEP 15), que contestan a quien pregunte cuántos hay.
    fn rastreadores() -> [String; 2] {
        use std::io::{Read as _, Write as _};
        let http = std::net::TcpListener::bind("127.0.0.1:0").expect("puerto");
        let udp = std::net::UdpSocket::bind("127.0.0.1:0").expect("puerto");
        let direcciones = [
            format!("http://{}/announce", http.local_addr().expect("dirección")),
            format!("udp://{}/announce", udp.local_addr().expect("dirección")),
        ];
        std::thread::spawn(move || {
            for llega in http.incoming() {
                let mut llega = llega.expect("conexión");
                let _ = llega.read(&mut [0; 4096]);
                let mut cuerpo = b"d5:filesd20:".to_vec();
                cuerpo.extend([0xaa; 20]);
                let dice = format!("d8:completei{}e10:incompletei1eeee", COMPARTEN[0]);
                cuerpo.extend(dice.bytes());
                let largo = cuerpo.len();
                let cabecera = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {largo}\r\nConnection: close\r\n\r\n"
                );
                let _ = llega.write_all(&[cabecera.as_bytes(), &cuerpo].concat());
            }
        });
        std::thread::spawn(move || {
            let mut pide = [0; 2048];
            // Como los de verdad, solo atiende a quien llama desde donde pidió entrar.
            let mut entro = None;
            while let Ok((_, quien)) = udp.recv_from(&mut pide) {
                let (orden, clave) = (&pide[8..12], &pide[12..16]);
                let contesta = match orden[3] {
                    0 => {
                        entro = Some(quien);
                        [orden, clave, &[5; 8]].concat()
                    }
                    2 if entro == Some(quien) => {
                        let hay = COMPARTEN[1].to_be_bytes();
                        [orden, clave, &hay, &[0; 4], &[0; 4]].concat()
                    }
                    _ => continue,
                };
                let _ = udp.send_to(&contesta, quien);
            }
        });
        direcciones
    }

    /// Los puertos de este proceso a los que se podría llamar, según `lsof`.
    fn segun_lsof() -> Vec<String> {
        let yo = std::process::id().to_string();
        let dicho = std::process::Command::new("/usr/sbin/lsof")
            .args(["-nP", "-a", "-p", &yo, "-i"])
            .output()
            .expect("lsof");
        String::from_utf8_lossy(&dicho.stdout)
            .lines()
            .skip(1)
            .filter(|l| !l.contains("->") && !l.contains("(CLOSED)"))
            .map(str::to_owned)
            .collect()
    }

    /// Lo hace el otro proceso de [`al_buscar_recien_instalada_no_se_abre_ningun_puerto`]: en este, las demás pruebas abren
    /// los suyos.
    #[tokio::test(flavor = "multi_thread")]
    async fn una_que_busca_recien_instalada() {
        let Ok(suyos) = std::env::var(RASTREADORES) else {
            return;
        };
        crate::banco::EN_MARCHA.store(true, Ordering::Relaxed);
        let aqui = Aqui::nuevo("buscar");
        let (m, dichos) = aqui.abrir();
        // Con la interfaz de este Mac se pregunta a los rastreadores, que sin ella están apagados al desarrollar.
        let m = m.con_opciones_red(crate::rqbit::OpcionesRed {
            puerto: 27_183,
            interfaz: Some("lo0".into()),
            ..crate::rqbit::OpcionesRed::default()
        });
        m.preparar_sin_avisos();
        for (i, uno) in suyos.split(' ').enumerate() {
            let cual = crate::manager::PorContar {
                infohash: "aa".repeat(20),
                rastreadores: vec![uno.to_owned()],
            };
            m.inner.contados.lock().expect("contados").clear();
            let contados = m.contar_gente(std::slice::from_ref(&cual), |_| {}).await;
            let hay = contados.get(&cual.infohash).map(|c| c.semillas);
            assert_eq!(hay, Some(COMPARTEN[i]), "{uno}");
        }
        assert!(m.reparar().await.is_empty(), "no falta nada");
        assert!(m.red_por_estrenar() && lista(&dichos).is_empty());
        assert_eq!(undaload_encierro::puertos::abiertos(), []);
        assert_eq!(segun_lsof(), [""; 0]);
        // Desde el primer torrent, como siempre: escucha en su puerto.
        m.estrenar_red().await;
        m.rqbit().await.expect("sesión");
        let puerto = m.puerto_escucha().expect("escucha");
        let abiertos = undaload_encierro::puertos::abiertos();
        assert!(abiertos.iter().any(|a| a.port() == puerto), "{abiertos:?}");
        assert!(!segun_lsof().is_empty());
        m.cerrar().await;
    }

    /// Con un puerto abierto, el cortafuegos de macOS pregunta si se aceptan conexiones, y quien solo ha buscado no sabe a qué
    /// viene. Se pregunta igual cuánta gente comparte cada cosa.
    #[test]
    fn al_buscar_recien_instalada_no_se_abre_ningun_puerto() {
        let fin = std::process::Command::new(std::env::current_exe().expect("esta prueba"))
            .args(["--exact", "--nocapture"])
            .arg("manager::estreno::tests::una_que_busca_recien_instalada")
            .env(RASTREADORES, rastreadores().join(" "))
            .output()
            .expect("se lanza");
        let (dicho, quejas) = (
            String::from_utf8_lossy(&fin.stdout),
            String::from_utf8_lossy(&fin.stderr),
        );
        assert!(
            fin.status.success() && dicho.contains("1 passed"),
            "{dicho}\n{quejas}"
        );
    }

    /// Lo mismo con los rastreadores de verdad. Va sola: `UNDALOAD_SOLO_LOCAL=0` y su nombre entero con `--exact`.
    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "usa la red"]
    async fn en_vivo_al_buscar_recien_instalada_no_se_abre_ningun_puerto() {
        let aqui = Aqui::nuevo("en-vivo");
        let (m, _) = aqui.abrir();
        let m = m.con_rastreadores_publicos(true);
        // Sintel y Big Buck Bunny, de Blender: siempre los comparte alguien.
        let cuales = [
            "08ada5a7a6183aae1e09d831df6748d566095a10",
            "dd8255ecdc7ca55fb0bbf81323d87062db1f6d1c",
        ]
        .map(|h| crate::manager::PorContar {
            infohash: h.to_owned(),
            rastreadores: Vec::new(),
        });
        let empieza = Instant::now();
        let contados = m.contar_gente(&cuales, |_| {}).await;
        println!("{:.1?} {contados:?}", empieza.elapsed());
        println!(
            "callados: {:?}",
            m.inner.callados.lock().expect("callados").keys()
        );
        assert_eq!(undaload_encierro::puertos::abiertos(), []);
        assert_eq!(segun_lsof(), [""; 0]);
        assert!(cuales.iter().all(|c| contados[&c.infohash].semillas > 0));
        m.cerrar().await;
    }

    /// Mirar si el puerto está libre es escuchar en él un instante, y de momento no se va a usar.
    #[tokio::test]
    async fn sin_torrents_no_se_mira_si_el_puerto_esta_libre() {
        let aqui = Aqui::nuevo("libre");
        let (m, _) = aqui.abrir();
        let otra_app = std::net::TcpListener::bind("127.0.0.1:0").expect("puerto");
        let m = m.con_opciones_red(crate::rqbit::OpcionesRed {
            puerto: otra_app.local_addr().expect("dirección").port(),
            ..crate::rqbit::OpcionesRed::default()
        });
        assert!(m.salud().await.is_empty(), "no se ha mirado");
        m.red_en_uso();
        assert_eq!(m.salud().await.len(), 1, "con torrents, sí");
    }

    /// Elegir una VPN que hoy no está no es haber usado la red de casa.
    #[test]
    fn sin_su_vpn_la_red_sigue_por_estrenar() {
        let aqui = Aqui::nuevo("vpn");
        let m = EngineManager::nueva(Store::en_memoria().expect("store"))
            .con_rqbit_persistente(&aqui.suya(), &aqui.0.join("sesion"))
            .con_opciones_red(crate::rqbit::OpcionesRed {
                interfaz: Some("utun-que-no-esta".into()),
                ..crate::rqbit::OpcionesRed::default()
            })
            .por_estrenar(true, true)
            .esperando_a_tener_algo();
        assert!(!m.en_espera() && m.red_por_estrenar());
    }

    #[tokio::test]
    async fn lo_que_va_a_otra_carpeta_no_estrena_la_de_descargas() {
        let aqui = Aqui::nuevo("otra");
        let (m, dichos) = aqui.abrir();
        m.estrenar_si_va_a(Some(&aqui.0.join("Peliculas")));
        assert!(m.carpeta_por_estrenar() && lista(&dichos).is_empty());
        m.estrenar_si_va_a(Some(&aqui.suya().join("Series")));
        assert!(!m.carpeta_por_estrenar() && aqui.suya().is_dir());
        assert!(
            m.red_por_estrenar(),
            "por una directa no se toca la red de casa"
        );
    }

    #[test]
    fn si_macos_dice_que_no_se_cuenta_una_vez() {
        use std::os::unix::fs::PermissionsExt as _;
        let aqui = Aqui::nuevo("no");
        let (m, dichos) = aqui.abrir();
        let cerrada = std::fs::Permissions::from_mode(0o000);
        std::fs::set_permissions(aqui.0.join("Downloads"), cerrada).expect("permisos");
        m.estrenar_carpeta();
        m.estrenar_carpeta();
        let limite = Instant::now() + Duration::from_secs(20);
        while lista(&dichos).len() < 2 {
            assert!(Instant::now() < limite, "{:?}", lista(&dichos));
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(lista(&dichos), [Estrena::Carpeta, Estrena::SinCarpeta]);
    }

    /// Con un torrent a medias no hay nada por estrenar: al abrir se busca en casa y se llama al router, como siempre.
    #[test]
    fn con_torrents_la_red_de_casa_se_usa_desde_que_se_abre() {
        let aqui = Aqui::nuevo("a-medias");
        std::fs::create_dir_all(aqui.0.join("sesion")).expect("sesión");
        std::fs::write(aqui.0.join("sesion/08ada5a7.torrent"), b"algo").expect("torrent");
        let (m, _) = aqui.abrir();
        assert!(!m.en_espera() && !m.red_por_estrenar());
    }

    /// Sin permiso para Descargas, la carpeta que ha creado la app se puede usar igual: ni se mira la otra ni se dice que no se
    /// pueda guardar.
    #[test]
    fn para_guardar_en_la_suya_no_hace_falta_mirar_descargas() {
        use std::os::unix::fs::PermissionsExt as _;
        let aqui = Aqui::nuevo("la-suya");
        let (m, dichos) = aqui.abrir();
        // Se puede crear dentro y entrar, pero no ver lo que hay.
        let sin_mirar = std::fs::Permissions::from_mode(0o300);
        std::fs::set_permissions(aqui.0.join("Downloads"), sin_mirar).expect("permisos");
        assert!(std::fs::File::open(aqui.0.join("Downloads")).is_err());
        m.estrenar_carpeta();
        let suya = aqui.suya();
        let limite = Instant::now() + Duration::from_secs(20);
        while !suya.exists() {
            assert!(Instant::now() < limite, "no la crea");
            std::thread::sleep(Duration::from_millis(10));
        }
        std::thread::sleep(Duration::from_millis(500));
        assert_eq!(lista(&dichos), [Estrena::Carpeta]);
        std::fs::write(suya.join("algo"), "descargado").expect("se guarda");
    }
}
