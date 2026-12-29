//! Con un i2pd de mentira, que no para de hablar por donde le dejan, y un proxy de este Mac. Con el de verdad, las que
//! piden `UNDALOAD_I2PD`: el paquete que deja `scripts/i2pd.sh`.

use std::net::SocketAddr;
use std::os::unix::fs::PermissionsExt as _;
use std::sync::atomic::{AtomicUsize, Ordering};

use tokio::io::AsyncReadExt as _;
use tokio::net::{TcpListener, TcpStream};
use undaload_sources::net::proxy;

use super::*;
use crate::componentes::Componente;
use crate::componentes::pruebas::artefacto_local;
use crate::directa::pruebas::dir_temporal;
use crate::pruebas::proxy::{DeMentira, por};

/// Quien está al otro lado: cuenta lo que le llega.
async fn otro_lado() -> (SocketAddr, Arc<AtomicUsize>) {
    let escucha = TcpListener::bind("127.0.0.1:0").await.expect("puerto");
    let (donde, llega) = (
        escucha.local_addr().expect("dirección"),
        Arc::new(AtomicUsize::new(0)),
    );
    let suyo = llega.clone();
    tokio::spawn(async move {
        while let Ok((mut c, _)) = escucha.accept().await {
            let suyo = suyo.clone();
            tokio::spawn(async move {
                let mut trozo = [0; 4096];
                while let Ok(n @ 1..) = c.read(&mut trozo).await {
                    suyo.fetch_add(n, Ordering::SeqCst);
                }
            });
        }
    });
    (donde, llega)
}

/// Un paquete como los que hace `scripts/i2pd.sh`, con el programa de mentira.
pub(crate) fn paquete(base: &Path, por_fuera: u16) -> Vec<u8> {
    let dentro = base.join("paquete/i2pd-0");
    for carpeta in ["certificados/reseed", "licencias"] {
        std::fs::create_dir_all(dentro.join(carpeta)).expect("carpeta");
    }
    let guion = include_str!("i2pd.pl").replace("POR_FUERA", &por_fuera.to_string());
    std::fs::write(dentro.join("i2pd"), guion).expect("guion");
    std::fs::write(dentro.join("licencias/i2pd.txt"), "BSD").expect("licencia");
    std::fs::write(dentro.join("LEEME.txt"), "i2pd 9.0.0 para macOS\n").expect("léeme");
    let hecho = std::process::Command::new("/usr/bin/tar")
        .args(["-c", "-z", "-f"])
        .arg(base.join("i2pd.tar.gz"))
        .arg("-C")
        .arg(base.join("paquete"))
        .arg("i2pd-0")
        .status();
    assert!(hecho.is_ok_and(|s| s.success()));
    std::fs::read(base.join("i2pd.tar.gz")).expect("paquete")
}

struct Banco {
    base: PathBuf,
    proxy: Option<DeMentira>,
    por: String,
    /// Lo que ha llegado al otro lado, en bytes.
    llega: Arc<AtomicUsize>,
    /// Lo que ha llegado sin pasar por el proxy.
    por_fuera: Arc<AtomicUsize>,
    gestor: GestorComponentes,
}

impl Banco {
    async fn nuevo(nombre: &str) -> Self {
        let base = dir_temporal(nombre);
        std::fs::create_dir_all(&base).expect("base");
        let ((alli, llega), (fuera, por_fuera)) = (otro_lado().await, otro_lado().await);
        let proxy = DeMentira::abrir(0, move |a| (a.port() == 4444).then_some(alli)).await;
        let gestor = GestorComponentes::nuevo(base.join("datos"))
            .solo_en_carpeta(true)
            .con_artefacto(
                Componente::I2p,
                artefacto_local(paquete(&base, fuera.port())),
            );
        Self {
            por: por(proxy.puerto),
            proxy: Some(proxy),
            base,
            llega,
            por_fuera,
            gestor,
        }
    }

    fn router(&self, corte: &CancellationToken) -> Router {
        let politica = PoliticaRed::PRODUCCION;
        let por = Some(self.por.clone());
        Router::abrir(self.gestor.clone(), por, politica, corte, Arc::default()).expect("router")
    }

    fn llevado(&self) -> usize {
        self.llega.load(Ordering::SeqCst)
    }

    /// ¿Ha dejado de llegar nada al otro lado?
    async fn callado(&self) -> bool {
        // Lo que ya iba por el camino.
        tokio::time::sleep(Duration::from_millis(500)).await;
        let antes = self.llevado();
        tokio::time::sleep(Duration::from_secs(1)).await;
        self.llevado() == antes && self.por_fuera.load(Ordering::SeqCst) == 0
    }
}

impl Drop for Banco {
    fn drop(&mut self) {
        proxy::quitar(&self.por);
        let _ = std::fs::remove_dir_all(&self.base);
    }
}

async fn hasta(que: &str, se_cumple: impl AsyncFn() -> bool) {
    let limite = Instant::now() + Duration::from_secs(120);
    while !se_cumple().await {
        assert!(Instant::now() < limite, "{que}");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

async fn escucha(puerto: u16) -> bool {
    TcpStream::connect(("127.0.0.1", puerto)).await.is_ok()
}

#[test]
fn ni_se_publica_ni_reparte_ni_atiende_a_nadie_mas() {
    let dice = ajustes(4_321, "http://undaload:clave@127.0.0.1:1234");
    let de = |seccion: &str| {
        let (_, resto) = dice.split_once(&format!("[{seccion}]\n")).expect(seccion);
        resto.split('[').next().unwrap_or_default().to_owned()
    };
    for linea in ["notransit = true\n", "floodfill = false\n", "nat = false\n"] {
        assert!(dice.contains(linea), "{linea}");
    }
    assert!(de("ntcp2").contains("published = false\n"));
    // Por UDP no sabe ir por un intermediario.
    assert!(de("ssu2").contains("enabled = false\n"));
    for con_salida in ["ntcp2", "reseed"] {
        assert!(de(con_salida).contains("proxy = http://undaload:clave@127.0.0.1:1234\n"));
    }
    for apagado in [
        "http",
        "httpproxy",
        "socksproxy",
        "i2cp",
        "i2pcontrol",
        "upnp",
        "addressbook",
    ] {
        assert!(de(apagado).starts_with("enabled = false\n"), "{apagado}");
    }
    assert!(de("sam").contains("address = 127.0.0.1\n"));
}

/// Con el proxy caído no sale nada, ni por él ni por otro lado, y al volver sigue solo.
#[tokio::test(flavor = "multi_thread")]
async fn si_se_cae_el_proxy_i2p_se_corta_con_el() {
    let mut b = Banco::nuevo("i2p-proxy").await;
    let router = b.router(&CancellationToken::new());
    hasta("sale por el proxy", async || b.llevado() > 0).await;
    let pedidos = b.proxy.as_ref().expect("proxy").pedidos();
    assert!(pedidos.iter().all(|p| p == "9.9.9.9:4444"), "{pedidos:?}");
    hasta("entra", async || router.estado() == EstadoI2p::Entrando).await;

    let puerto = b.proxy.take().expect("proxy").puerto;
    assert!(b.callado().await, "con el proxy caído sigue saliendo");

    let alli = {
        let (alli, llega) = otro_lado().await;
        b.llega = llega;
        alli
    };
    b.proxy = Some(DeMentira::abrir(puerto, move |_| Some(alli)).await);
    hasta("vuelve con él", async || b.llevado() > 0).await;
}

/// Al elegir otra red, o al caerse la VPN, lo de antes se corta en el acto: el router deja de existir.
#[tokio::test(flavor = "multi_thread")]
async fn al_cortar_la_red_el_router_muere() {
    let b = Banco::nuevo("i2p-corte").await;
    let corte = CancellationToken::new();
    let router = b.router(&corte);
    hasta("sale", async || b.llevado() > 0).await;
    let puerto = router.puerto();
    assert!(escucha(puerto).await);
    corte.cancel();
    assert!(b.callado().await, "sigue saliendo");
    hasta("se cierra", async || !escucha(puerto).await).await;
    // Y no vuelve a levantarse solo.
    tokio::time::sleep(PRIMERA_ESPERA * 2).await;
    assert!(!escucha(puerto).await && b.callado().await);
}

/// Con la VPN elegida caída no hay por dónde salir, y no se busca otro sitio.
#[tokio::test(flavor = "multi_thread")]
async fn sin_su_vpn_no_sale_por_otro_lado() {
    let mut b = Banco::nuevo("i2p-sin-vpn").await;
    proxy::quitar(&b.por);
    b.por = "utun-que-no-hay".to_owned();
    let router = b.router(&CancellationToken::new());
    hasta("arranca", async || router.estado() == EstadoI2p::Entrando).await;
    assert!(b.callado().await);
    assert_eq!(b.llevado(), 0);
}

/// Si se cae, vuelve solo y en el mismo puerto: la sesión no se entera. Y su clave no la ve nadie más.
#[tokio::test(flavor = "multi_thread")]
async fn si_se_cierra_vuelve_al_mismo_puerto() {
    let b = Banco::nuevo("i2p-vuelve").await;
    let router = b.router(&CancellationToken::new());
    hasta("anda", async || router.estado() == EstadoI2p::Entrando).await;
    let suyos = b.gestor.carpeta().join("i2p/i2pd.conf");
    let modo = std::fs::metadata(&suyos).expect("ajustes").permissions();
    assert_eq!(modo.mode() & 0o777, 0o600);
    let clave = std::fs::read_to_string(&suyos).expect("ajustes");

    let suyo = b.base.canonicalize().expect("base").display().to_string();
    let listado = || {
        let salida = std::process::Command::new("/bin/ps")
            .args(["-axo", "pid=,command="])
            .output()
            .expect("ps");
        let todo = String::from_utf8_lossy(&salida.stdout).into_owned();
        let linea = todo
            .lines()
            .find(|l| l.contains(&suyo) && l.contains("--conf="));
        linea.map(|l| l.trim().to_owned())
    };
    let orden = listado().expect("en marcha");
    assert!(
        !orden.contains("undaload:"),
        "la clave, a la vista: {orden}"
    );
    let pid = orden.split(' ').next().expect("pid").to_owned();
    let muerto = std::process::Command::new("/bin/kill")
        .args(["-KILL", &pid])
        .status();
    assert!(muerto.is_ok_and(|s| s.success()));
    hasta("vuelve", async || {
        listado().is_some_and(|l| !l.starts_with(&format!("{pid} ")))
            && escucha(router.puerto()).await
    })
    .await;
    let otra = std::fs::read_to_string(&suyos).expect("ajustes");
    assert_ne!(clave, otra, "otra clave cada vez");
    drop(router);
    hasta("al soltarlo se cierra", async || listado().is_none()).await;
}

/// El de verdad, tal como sale de `scripts/i2pd.sh`: se instala, pasa su muestra y entra en I2P.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "pide el paquete en UNDALOAD_I2PD, y sale a Internet"]
async fn en_vivo_el_de_verdad_entra_en_i2p() {
    let paquete = std::env::var_os("UNDALOAD_I2PD").expect("UNDALOAD_I2PD");
    let base = dir_temporal("i2p-vivo");
    let gestor = GestorComponentes::nuevo(&base)
        .solo_en_carpeta(true)
        .con_artefacto(
            Componente::I2p,
            artefacto_local(std::fs::read(paquete).expect("paquete")),
        );
    let empieza = Instant::now();
    let corte = CancellationToken::new();
    let turno = Arc::default();
    let router =
        Router::abrir(gestor, None, PoliticaRed::PRODUCCION, &corte, turno).expect("router");
    hasta("arranca", async || router.estado() == EstadoI2p::Entrando).await;
    println!("arranca a los {:?}", empieza.elapsed());
    let sam = librqbit::i2p::I2pOptions {
        sam_port: router.puerto(),
        ..librqbit::i2p::I2pOptions::default()
    };
    let sesion = librqbit::Session::new_with_opts(
        base.join("bajadas"),
        librqbit::SessionOptions {
            dht: None,
            i2p: Some(sam),
            ..librqbit::SessionOptions::default()
        },
    )
    .await
    .expect("sesión");
    let dentro = || sesion.i2p_status().is_some_and(|e| e.connected);
    let limite = Instant::now() + Duration::from_secs(300);
    while !dentro() {
        assert!(Instant::now() < limite, "{:?}", sesion.i2p_status());
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    println!("dentro a los {:?}", empieza.elapsed());
    corte.cancel();
    hasta("se corta", async || !escucha(router.puerto()).await).await;
    sesion.stop().await;
    let _ = std::fs::remove_dir_all(base);
}
