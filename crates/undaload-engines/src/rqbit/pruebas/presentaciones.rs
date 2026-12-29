//! Llegar a quien no tiene puertos abiertos (BEP 55), con los motores como los abre la app y un router de
//! mentira delante de cada uno. No sale nada de este Mac.

mod internet;

use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use librqbit::{ConnectionKind, PeerStats, PeerStatsFilterState};
use librqbit_utp::UtpSocketUdp;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

use self::internet::{Internet, Router};
use crate::directa::pruebas::dir_temporal;
use crate::rqbit::*;

const LARGO: usize = 6 << 20;

fn datos(largo: usize) -> Vec<u8> {
    let mut x = 0x2545_f491_u32;
    std::iter::repeat_with(|| {
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        x.to_le_bytes()[0]
    })
    .take(largo)
    .collect()
}

async fn torrent_de(carpeta: &Path, largo: usize) -> Vec<u8> {
    std::fs::create_dir_all(carpeta).expect("carpeta");
    std::fs::write(carpeta.join("dato.bin"), datos(largo)).expect("dato");
    crate::importar::ejemplo::torrent_de(&carpeta.join("dato.bin"), librqbit::TorrentFormat::V1)
        .await
}

/// Uno que descarga o comparte, y la dirección que se le ve desde fuera.
struct Alguien {
    motor: RqbitEngine,
    fuera: SocketAddr,
    id: String,
}

impl Alguien {
    async fn con(
        red: &Arc<Internet>,
        router: Router,
        motor: RqbitEngine,
        torrent: &[u8],
        carpeta: &Path,
        conoce_a: &[SocketAddr],
    ) -> Self {
        let fuera = Internet::direccion().await;
        Self::en(red, router, fuera, motor, torrent, carpeta, conoce_a).await
    }

    async fn en(
        red: &Arc<Internet>,
        router: Router,
        fuera: tokio::net::UdpSocket,
        motor: RqbitEngine,
        torrent: &[u8],
        carpeta: &Path,
        conoce_a: &[SocketAddr],
    ) -> Self {
        let dentro = SocketAddr::from(([127, 0, 0, 1], motor.puerto_escucha().expect("puerto")));
        let fuera = red.casa_en(fuera, dentro, router);
        let id = motor
            .agregar_bytes_en(
                torrent.to_vec(),
                Some(carpeta),
                carpeta.join("dato.bin").exists(),
                Some(conoce_a.to_vec()),
            )
            .await
            .expect("alta");
        Self { motor, fuera, id }
    }

    fn bajado(&self) -> u64 {
        let torrent = self
            .motor
            .session()
            .get(hash_o_id(&self.id).expect("id"))
            .expect("en la sesión");
        let estado = torrent.stats();
        // Mientras mira el disco, lo que cuenta es lo mirado.
        if matches!(estado.state, TorrentStatsState::Initializing { .. }) {
            return 0;
        }
        estado.progress_bytes
    }

    /// Lo que se sabe de quien está en `direccion`.
    fn con_quien(&self, direccion: SocketAddr) -> Option<PeerStats> {
        let torrent = self.motor.session().get(hash_o_id(&self.id).ok()?)?;
        let mut gente = torrent
            .live()?
            .per_peer_stats_snapshot(PeerStatsFilter {
                state: PeerStatsFilterState::All,
            })
            .peers;
        gente.remove(&direccion.to_string())
    }
}

async fn motor(carpeta: PathBuf, red: OpcionesRed) -> RqbitEngine {
    RqbitEngine::nueva_con_red(carpeta, red)
        .await
        .expect("motor")
}

async fn hasta(segundos: u64, mut listo: impl FnMut() -> bool) -> bool {
    let limite = Instant::now() + Duration::from_secs(segundos);
    while !listo() {
        if Instant::now() > limite {
            return false;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    true
}

/// Casi como la app, para lo que ella no deja elegir.
fn a_mano(presenta: bool, cifrado: EncryptionMode) -> SessionOptions {
    SessionOptions {
        listen: Some(ListenerOptions {
            mode: ListenerMode::TcpAndUtp,
            listen_addr: SocketAddr::from(([127, 0, 0, 1], 0)),
            ipv4_only: true,
            ..ListenerOptions::default()
        }),
        dht: None,
        disable_trackers: true,
        disable_local_service_discovery: true,
        ipv4_only: true,
        introductions: presenta,
        encryption: cifrado,
        ..SessionOptions::default()
    }
}

#[derive(Clone, Copy)]
struct Caso {
    nombre: &'static str,
    tiene: Router,
    quiere: Router,
    presenta: bool,
    cifrado: bool,
}

/// Los dos con el router más corriente, y alguien que los presenta.
const CORRIENTE: Caso = Caso {
    nombre: "presentados",
    tiene: Router::Cerrado,
    quiere: Router::Cerrado,
    presenta: true,
    cifrado: false,
};

/// Quien lo tiene entero y quien lo quiere están cada uno detrás de su router, y solo conocen a un tercero
/// que casi no baja nada. Si ese no `presenta`, el que lo quiere sabe desde el principio la dirección del
/// otro. Dice si lo ha conseguido.
async fn entre_dos_routers(caso: Caso) -> bool {
    let Caso {
        nombre,
        tiene,
        quiere,
        presenta,
        cifrado,
    } = caso;
    let base = dir_temporal(nombre);
    let torrent = torrent_de(&base.join("tiene"), LARGO).await;
    let internet = Arc::new(Internet::default());

    let abrir = async |carpeta: &str, presenta: bool| {
        if presenta && !cifrado {
            return motor(base.join(carpeta), OpcionesRed::default()).await;
        }
        let cifrado = if cifrado {
            EncryptionMode::Require
        } else {
            EncryptionMode::Prefer
        };
        RqbitEngine::nueva_con_opciones(base.join(carpeta), a_mano(presenta, cifrado))
            .await
            .expect("motor")
    };
    let en_medio = abrir("medio", presenta).await;
    // Que no pueda ser él quien se lo dé.
    let poco = std::num::NonZeroU32::new(16 << 10);
    en_medio.session().ratelimits.set_download_bps(poco);
    en_medio.session().ratelimits.set_upload_bps(poco);
    let medio = Alguien::con(
        &internet,
        Router::Abierto,
        en_medio,
        &torrent,
        &base.join("medio"),
        &[],
    )
    .await;
    let tiene = Alguien::con(
        &internet,
        tiene,
        abrir("tiene", true).await,
        &torrent,
        &base.join("tiene"),
        &[medio.fuera],
    )
    .await;
    assert!(
        hasta(20, || medio
            .con_quien(tiene.fuera)
            .is_some_and(|p| p.conn_kind.is_some()))
        .await,
        "el que lo tiene llama al de en medio"
    );
    // A cada uno se le cuenta quién hay a los diez segundos de llegar y luego cada minuto. Si se enteraran a
    // la vez, sus llamadas coincidirían por casualidad y no haría falta presentarlos.
    tokio::time::sleep(Duration::from_secs(11)).await;
    // Que dé tiempo a verlos.
    let despacio = std::num::NonZeroU32::new(4 << 20);
    tiene.motor.session().ratelimits.set_upload_bps(despacio);
    let conoce_a = [medio.fuera, tiene.fuera];
    let quiere = Alguien::con(
        &internet,
        quiere,
        abrir("quiere", true).await,
        &torrent,
        &base.join("quiere"),
        &conoce_a[..if presenta { 1 } else { 2 }],
    )
    .await;

    // Presentados, y por uTP, lo ven los dos.
    let mut presentados = [false; 2];
    let mut pasos = [Vec::new(), Vec::new()];
    let entero = hasta(25, || {
        for (lado, (uno, otro)) in [(&quiere, &tiene), (&tiene, &quiere)]
            .into_iter()
            .enumerate()
        {
            let suyo = uno.con_quien(otro.fuera);
            let paso = suyo.as_ref().map(|p| {
                format!(
                    "{} {:?} presentado={} llamadas={}",
                    p.state, p.conn_kind, p.introduced, p.counters.incoming_connections
                )
            });
            if pasos[lado].last() != Some(&paso) {
                pasos[lado].push(paso);
            }
            presentados[lado] |= suyo.is_some_and(|p| {
                p.introduced
                    && matches!(p.conn_kind, Some(ConnectionKind::Utp))
                    && (p.encrypted || !cifrado)
            });
        }
        quiere.bajado() == LARGO as u64
    })
    .await;
    if entero {
        let visto = std::fs::read(base.join("quiere/dato.bin")).expect("lo bajado");
        assert!(visto == datos(LARGO), "no es lo mismo");
        assert!(
            medio.bajado() < LARGO as u64 / 2,
            "se lo ha podido dar el de en medio: {}",
            medio.bajado()
        );
        let suyo = quiere.con_quien(tiene.fuera).expect("se conocen");
        assert!(suyo.counters.fetched_bytes > LARGO as u64 / 2);
        assert_eq!(suyo.counters.incoming_tcp_connections, 0);
        // Si la llamada del otro llega antes que el aviso de quien los presenta, ese lado no sabe que lo es.
        assert!(
            presentados.contains(&true),
            "por uTP y presentados: {pasos:#?}"
        );
        for uno in [&quiere, &tiene] {
            assert!(!uno.motor.entra_gente(), "nadie tiene el puerto abierto");
        }
        let del_medio = quiere.con_quien(medio.fuera).expect("se conocen");
        assert!(!del_medio.introduced);
    }
    println!(
        "{nombre}: entero {entero}, {} paquetes parados por los routers",
        internet.parados()
    );
    for a in [medio, tiene, quiere] {
        a.motor.session().stop().await;
    }
    let _ = std::fs::remove_dir_all(&base);
    entero
}

#[tokio::test(flavor = "multi_thread")]
async fn dos_sin_puertos_abiertos_se_encuentran_y_se_lo_bajan_entero() {
    assert!(entre_dos_routers(CORRIENTE).await);
}

/// Lo mismo, sabiendo uno dónde está el otro pero sin nadie que los presente: los routers no dejan.
#[tokio::test(flavor = "multi_thread")]
async fn sin_nadie_que_los_presente_no_se_encuentran() {
    let caso = Caso {
        nombre: "sin-presentar",
        presenta: false,
        ..CORRIENTE
    };
    assert!(!entre_dos_routers(caso).await);
}

/// De las dos llamadas a la vez, basta con que llegue una, sea la que sea.
#[tokio::test(flavor = "multi_thread")]
async fn basta_con_que_llegue_una_de_las_dos_llamadas() {
    let uno = Caso {
        nombre: "calla-quien-lo-tiene",
        tiene: Router::CerradoYSinLlamar,
        ..CORRIENTE
    };
    let otro = Caso {
        nombre: "calla-quien-lo-quiere",
        quiere: Router::CerradoYSinLlamar,
        ..CORRIENTE
    };
    let (uno, otro) = tokio::join!(entre_dos_routers(uno), entre_dos_routers(otro));
    assert!(uno && otro);
}

#[tokio::test(flavor = "multi_thread")]
async fn si_solo_se_habla_cifrado_los_presentados_tambien() {
    let caso = Caso {
        nombre: "presentados-cifrado",
        cifrado: true,
        ..CORRIENTE
    };
    assert!(entre_dos_routers(caso).await);
}

/// Alguien que habla a mano con el motor. Se le conoce por la dirección de su puerto.
pub(super) struct Falso {
    lee: Box<dyn AsyncRead + Unpin + Send>,
    escribe: Box<dyn AsyncWrite + Unpin + Send>,
    direccion: SocketAddr,
    /// El número que el motor da a las presentaciones, si las admite.
    numero: Option<u8>,
    /// Y el que da a los metadatos.
    metadatos: Option<u8>,
}

/// El que les da el falso.
const EL_SUYO: u8 = 7;
const SUS_METADATOS: u8 = 5;
const PIDE: u8 = 0;
const LLAMA: u8 = 1;
const FALLA: u8 = 2;

fn presentacion(que: u8, a: SocketAddr) -> Vec<u8> {
    let IpAddr::V4(ip) = a.ip() else {
        panic!("solo IPv4")
    };
    [&[que, 0][..], &ip.octets(), &a.port().to_be_bytes()].concat()
}

impl Falso {
    /// `por`: la interfaz a la que se ata.
    pub(super) async fn por_utp(
        motor: &RqbitEngine,
        id: &str,
        admite: bool,
        por: Option<&str>,
    ) -> Self {
        let por = por.map(|n| librqbit_utp::BindDevice::new_from_name(n).expect("interfaz"));
        let puerto = UtpSocketUdp::new_udp_with_opts(
            SocketAddr::from(([127, 0, 0, 1], 0)),
            // El falso tampoco cuelga por estar callado.
            librqbit_utp::SocketOpts {
                remote_inactivity_timeout: Some(Duration::from_secs(60)),
                ..Default::default()
            },
            librqbit_utp::UtpSocketUdpOpts {
                bind_device: por.as_ref(),
            },
        )
        .await
        .expect("puerto");
        let direccion = puerto.bind_addr();
        let (lee, escribe) = puerto
            .connect(Self::del_motor(motor))
            .await
            .expect("conecta")
            .split();
        Self::saludar(Box::new(lee), Box::new(escribe), direccion, id, admite).await
    }

    async fn por_tcp(motor: &RqbitEngine, id: &str) -> Self {
        let c = tokio::net::TcpStream::connect(Self::del_motor(motor))
            .await
            .expect("conecta");
        let direccion = c.local_addr().expect("dirección");
        let (lee, escribe) = c.into_split();
        Self::saludar(Box::new(lee), Box::new(escribe), direccion, id, true).await
    }

    fn del_motor(motor: &RqbitEngine) -> SocketAddr {
        ([127, 0, 0, 1], motor.puerto_escucha().expect("puerto")).into()
    }

    async fn saludar(
        lee: Box<dyn AsyncRead + Unpin + Send>,
        escribe: Box<dyn AsyncWrite + Unpin + Send>,
        direccion: SocketAddr,
        id: &str,
        admite: bool,
    ) -> Self {
        let mut yo = Self {
            lee,
            escribe,
            direccion,
            numero: None,
            metadatos: None,
        };
        let huella: librqbit::dht::Id20 = id.parse().expect("huella");
        let mut saludo = b"\x13BitTorrent protocol\0\0\0\0\0\x10\0\0".to_vec();
        saludo.extend_from_slice(&huella.0);
        saludo.extend_from_slice(format!("-XX0001-{:012}", direccion.port()).as_bytes());
        yo.escribe.write_all(&saludo).await.expect("saludo");
        yo.lee.read_exact(&mut [0; 68]).await.expect("su saludo");
        let presentaciones = if admite {
            format!("12:ut_holepunchi{EL_SUYO}e")
        } else {
            String::new()
        };
        let admito = format!("d1:md{presentaciones}11:ut_metadatai{SUS_METADATOS}eee");
        yo.mandar(0, admito.as_bytes()).await;
        let suyo = yo.oir(0).await.expect("lo que admite");
        let el_de = |clave: &[u8]| {
            let donde = suyo.windows(clave.len()).position(|v| v == clave)?;
            Some(suyo[donde + clave.len()] - b'0')
        };
        yo.numero = el_de(b"12:ut_holepunchi");
        yo.metadatos = el_de(b"11:ut_metadatai");
        yo
    }

    async fn mandar(&mut self, numero: u8, cuerpo: &[u8]) {
        let largo = u32::try_from(cuerpo.len() + 2).expect("corto");
        let mensaje = [&largo.to_be_bytes()[..], &[20, numero], cuerpo].concat();
        self.escribe.write_all(&mensaje).await.expect("mandar");
    }

    /// Le dice al motor que `a` le está llamando.
    pub(super) async fn presenta(&mut self, a: SocketAddr) {
        self.presentar(LLAMA, a).await;
    }

    async fn presentar(&mut self, que: u8, a: SocketAddr) {
        self.mandar(self.numero.expect("admite"), &presentacion(que, a))
            .await;
    }

    /// El siguiente mensaje de esos. Nada, si en un segundo no llega.
    async fn oir(&mut self, numero: u8) -> Option<Vec<u8>> {
        let siguiente = async {
            loop {
                let largo = self.lee.read_u32().await.expect("sigue abierta");
                let mut mensaje = vec![0; largo as usize];
                self.lee.read_exact(&mut mensaje).await.expect("entero");
                if mensaje.starts_with(&[20, numero]) {
                    return mensaje.split_off(2);
                }
            }
        };
        tokio::time::timeout(Duration::from_secs(1), siguiente)
            .await
            .ok()
    }

    /// Qué le dicen, de quién y con qué error.
    async fn le_dicen(&mut self) -> Option<(u8, SocketAddr, u8)> {
        let m = self.oir(EL_SUYO).await?;
        assert_eq!((m.len(), m[1]), (12, 0), "IPv4 y con su código");
        let ip = Ipv4Addr::new(m[2], m[3], m[4], m[5]);
        let a = SocketAddr::from((ip, u16::from_be_bytes([m[6], m[7]])));
        Some((m[0], a, m[11]))
    }
}

/// Un motor que lo tiene entero, con las opciones de la app.
async fn con_todo(nombre: &str) -> (PathBuf, RqbitEngine, String) {
    let base = dir_temporal(nombre);
    let torrent = torrent_de(&base, 40_000).await;
    let motor = motor(base.clone(), OpcionesRed::default()).await;
    let id = motor
        .agregar_bytes_en(torrent, Some(&base), true, None)
        .await
        .expect("alta");
    let torrent = motor.session().get(hash_o_id(&id).expect("id"));
    let torrent = torrent.expect("en la sesión");
    assert!(hasta(10, || torrent.live().is_some()).await);
    (base, motor, id)
}

/// rqbit se caía con esto hasta la 9.1.0: listas dentro de listas, y un trozo de los metadatos justo detrás del último.
#[tokio::test(flavor = "multi_thread")]
async fn lo_que_mandan_otros_no_tira_el_motor() {
    static CAIDAS: AtomicUsize = AtomicUsize::new(0);
    let de_antes = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |caida| {
        // Cortar los metadatos por donde no hay se cae en `bytes`, que es de donde los toma.
        let del_motor =
            |l: &std::panic::Location| ["librqbit", "/bytes-"].iter().any(|d| l.file().contains(d));
        if caida.location().is_some_and(del_motor) {
            CAIDAS.fetch_add(1, Ordering::Relaxed);
        }
        de_antes(caida);
    }));
    let (base, motor, id) = con_todo("hostil").await;
    // Espera a que lo haya leído: contesta colgando.
    let hasta_que_cuelgue = async |malo: &mut Falso| {
        let mut resto = Vec::new();
        let _ =
            tokio::time::timeout(Duration::from_secs(2), malo.lee.read_to_end(&mut resto)).await;
    };
    let hondo = [&b"d1:v"[..], &[b'l'; 15_000]].concat();
    for numero in [0, 1, 3] {
        let mut malo = Falso::por_tcp(&motor, &id).await;
        malo.mandar(numero, &hondo).await;
        hasta_que_cuelgue(&mut malo).await;
    }
    // Sus metadatos caben en un trozo, el cero.
    let mut malo = Falso::por_tcp(&motor, &id).await;
    let numero = malo.metadatos.expect("da metadatos");
    malo.mandar(numero, b"d8:msg_typei0e5:piecei1ee").await;
    hasta_que_cuelgue(&mut malo).await;

    // A los demás se les sigue atendiendo.
    let mut bueno = Falso::por_tcp(&motor, &id).await;
    bueno.mandar(numero, b"d8:msg_typei0e5:piecei0ee").await;
    let trozo = bueno.oir(SUS_METADATOS).await.expect("sus metadatos");
    assert!(trozo.windows(8).any(|v| v == b"dato.bin"));
    assert_eq!(CAIDAS.load(Ordering::Relaxed), 0);
    motor.session().stop().await;
    let _ = std::fs::remove_dir_all(&base);
}

#[tokio::test(flavor = "multi_thread")]
async fn presenta_a_quien_lo_pide_con_medida_y_no_a_cualquiera() {
    let (base, motor, id) = con_todo("presenta").await;
    let mut ana = Falso::por_utp(&motor, &id, true, None).await;
    let mut blas = Falso::por_utp(&motor, &id, true, None).await;
    let mudo = Falso::por_utp(&motor, &id, false, None).await;
    let por_tcp = Falso::por_tcp(&motor, &id).await;

    // A cada uno, dónde está el otro.
    ana.presentar(PIDE, blas.direccion).await;
    assert_eq!(ana.le_dicen().await, Some((LLAMA, blas.direccion, 0)));
    assert_eq!(blas.le_dicen().await, Some((LLAMA, ana.direccion, 0)));

    // Aunque lleven un rato callados: librqbit-utp cortaba a los diez segundos.
    tokio::time::sleep(Duration::from_secs(12)).await;

    // A los demás no se les molesta, y a quien pide se le dice por qué no.
    let desconocido = SocketAddr::from(([198, 51, 100, 7], 6881));
    for (a, codigo) in [
        (desconocido, 2),
        (mudo.direccion, 3),
        (por_tcp.direccion, 3),
        (ana.direccion, 4),
    ] {
        ana.presentar(PIDE, a).await;
        assert_eq!(ana.le_dicen().await, Some((FALLA, a, codigo)));
    }

    // Lo que no se entiende no molesta a nadie ni corta la conexión.
    let numero = ana.numero.expect("admite");
    for roto in [&b""[..], b"\0", b"\0\x05abcdef", b"\x09\0abcdef", &[0; 300]] {
        ana.mandar(numero, roto).await;
    }
    ana.presentar(PIDE, blas.direccion).await;
    assert_eq!(ana.le_dicen().await, Some((LLAMA, blas.direccion, 0)));
    assert_eq!(blas.le_dicen().await, Some((LLAMA, ana.direccion, 0)));

    // Van seis en este minuto desde esta dirección: a una avalancha no se le contesta ni se le pasa.
    for _ in 0..200 {
        ana.presentar(PIDE, blas.direccion).await;
    }
    assert_eq!(ana.le_dicen().await, None);
    assert_eq!(blas.le_dicen().await, None);
    motor.session().stop().await;
    let _ = std::fs::remove_dir_all(&base);
}

/// Decirle a la app que llame a alguien es gratis, y la dirección puede ser de quien no tiene nada que ver.
#[tokio::test(flavor = "multi_thread")]
async fn no_se_la_puede_usar_para_molestar_a_otros() {
    let (base, motor, id) = con_todo("no-molesta").await;
    let llamadas = || motor.session().stats_snapshot().connections.utp.v4.attempts;
    let mut victimas = Vec::new();
    for _ in 0..10 {
        let v = tokio::net::UdpSocket::bind("127.0.0.1:0").await;
        victimas.push(v.expect("víctima"));
    }
    let direccion = |i: usize| victimas[i].local_addr().expect("dirección");

    // Quien no ha dicho que admite presentaciones no manda nada.
    let mut mudo = Falso::por_utp(&motor, &id, false, None).await;
    mudo.presentar(LLAMA, direccion(0)).await;
    // Ni a lo reservado, ni a los puertos de otros servicios, ni a ningún sitio.
    let mut malo = Falso::por_utp(&motor, &id, true, None).await;
    for a in [
        "240.0.0.1:6881",
        "0.0.0.0:6881",
        "127.0.0.1:53",
        "127.0.0.1:0",
    ] {
        malo.presentar(LLAMA, a.parse().expect("dirección")).await;
    }
    tokio::time::sleep(Duration::from_millis(700)).await;
    assert_eq!(llamadas(), 0);

    // Muchas veces y a muchos puertos de un mismo equipo: tres, y de cada una cuatro paquetes sin nada.
    for _ in 0..20 {
        for i in 0..victimas.len() {
            malo.presentar(LLAMA, direccion(i)).await;
        }
    }
    tokio::time::sleep(Duration::from_secs(8)).await;
    assert_eq!(llamadas(), 12);
    let (mut paquetes, mut bytes) = (0, 0);
    for v in &victimas {
        while let Ok(n) = v.try_recv(&mut [0; 2048]) {
            paquetes += 1;
            bytes += n;
        }
    }
    assert_eq!((paquetes, bytes), (12, 12 * 20));
    // Y no se queda con la dirección para volver luego.
    let torrent = motor.session().get(hash_o_id(&id).expect("id"));
    let conocidos = torrent
        .expect("en la sesión")
        .live()
        .expect("en marcha")
        .per_peer_stats_snapshot(PeerStatsFilter {
            state: PeerStatsFilterState::All,
        })
        .peers;
    assert_eq!(conocidos.len(), 2, "solo los dos que llamaron");
    motor.session().stop().await;
    let _ = std::fs::remove_dir_all(&base);
}

/// Quien escucha por TCP y por uTP en el mismo puerto. El que da macOS para TCP puede tenerlo otra prueba por UDP: se
/// pide otro.
async fn por_los_dos() -> (tokio::net::TcpListener, Arc<UtpSocketUdp>, SocketAddr) {
    let mut no = None;
    for _ in 0..50 {
        let tcp = tokio::net::TcpListener::bind("127.0.0.1:0").await;
        let tcp = tcp.expect("puerto");
        let direccion = tcp.local_addr().expect("dirección");
        match UtpSocketUdp::new_udp(direccion).await {
            Ok(utp) => return (tcp, utp, direccion),
            Err(e) => no = Some(e),
        }
    }
    panic!("ningún puerto libre por los dos: {no:?}");
}

/// Quien sirve para bajar pero no sabe presentar no se queda con las llamadas: por TCP va mejor.
#[tokio::test(flavor = "multi_thread")]
async fn con_quien_no_sabe_presentar_casi_todo_va_por_tcp() {
    const CUANTOS: usize = 16;
    /// Contesta al saludo sin decir que presenta, y se queda.
    async fn atender(
        mut lee: impl AsyncRead + Unpin,
        mut escribe: impl AsyncWrite + Unpin,
        yo: u16,
    ) -> std::io::Result<()> {
        let mut saludo = [0; 68];
        lee.read_exact(&mut saludo[..20]).await?;
        // El motor prueba antes cifrado: se le cuelga y vuelve sin cifrar.
        if saludo[0] != 0x13 {
            return Ok(());
        }
        lee.read_exact(&mut saludo[20..]).await?;
        saludo[48..].copy_from_slice(format!("-XX0001-{yo:012}").as_bytes());
        escribe.write_all(&saludo).await?;
        // Nueve bytes: el mensaje de las extensiones, su número cero y que no hay ninguna.
        escribe.write_all(b"\0\0\0\x09\x14\0d1:mdee").await?;
        tokio::io::copy(&mut lee, &mut tokio::io::sink()).await?;
        Ok(())
    }

    let base = dir_temporal("no-saben");
    let torrent = torrent_de(&base.join("obra"), 40_000).await;
    let mut gente = Vec::new();
    for _ in 0..CUANTOS {
        let (tcp, utp, direccion) = por_los_dos().await;
        gente.push(direccion);
        tokio::spawn(async move {
            while let Ok((c, _)) = tcp.accept().await {
                let (lee, escribe) = c.into_split();
                tokio::spawn(atender(lee, escribe, direccion.port()));
            }
        });
        tokio::spawn(async move {
            while let Ok(c) = utp.accept().await {
                let (lee, escribe) = c.split();
                tokio::spawn(atender(lee, escribe, direccion.port()));
            }
        });
    }
    let motor = motor(base.join("baja"), OpcionesRed::default()).await;
    let id = motor
        .agregar_bytes_en(torrent, Some(&base.join("baja")), false, None)
        .await
        .expect("alta");
    let por = || {
        let torrent = motor.session().get(hash_o_id(&id).expect("id"));
        let vivos = torrent.and_then(|t| t.live()).map(|v| {
            v.per_peer_stats_snapshot(PeerStatsFilter::default())
                .peers
                .into_values()
                .filter_map(|p| p.conn_kind)
                .collect::<Vec<_>>()
        });
        let vivos = vivos.unwrap_or_default();
        let utp = vivos.iter().filter(|k| matches!(k, ConnectionKind::Utp));
        (utp.count(), vivos.len())
    };
    let torrent = motor.session().get(hash_o_id(&id).expect("id"));
    let torrent = torrent.expect("en la sesión");
    assert!(hasta(10, || torrent.live().is_some()).await);
    // De uno en uno: así, cada vez que uno dice que no sabe, hay otro por llamar.
    for (i, direccion) in gente.into_iter().enumerate() {
        let vivo = torrent.live().expect("en marcha");
        vivo.add_peer_if_not_seen(direccion).expect("en marcha");
        assert!(hasta(10, || por().1 == i + 1).await, "{:?}", por());
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    let (utp, _) = por();
    assert!((1..=6).contains(&utp), "{utp} de {CUANTOS} por uTP");
    motor.session().stop().await;
    let _ = std::fs::remove_dir_all(&base);
}

/// Por donde no puede ir, no se hace; y a quien solo quiere a la gente de sus rastreadores no se le presenta
/// a nadie.
#[tokio::test(flavor = "multi_thread")]
async fn se_presenta_solo_por_donde_se_puede() {
    let base = dir_temporal("por-donde");
    let proxy = crate::pruebas::proxy::por(9);
    let con = |interfaz: Option<&str>, solo_rastreadores| OpcionesRed {
        interfaz: interfaz.map(str::to_owned),
        solo_rastreadores,
        ..OpcionesRed::default()
    };
    for (red, si) in [
        (con(None, false), true),
        // Una VPN: el puerto va atado a ella.
        (con(Some("lo0"), false), true),
        (con(Some(&proxy), false), false),
        (con(None, true), false),
    ] {
        let motor = motor(base.clone(), red).await;
        assert_eq!(motor.session().introductions_on(), si);
        motor.session().stop().await;
    }

    // En uno privado ni se ofrece.
    let publico = torrent_de(&base, 40_000).await;
    let mut privado = publico.clone();
    let donde = publico
        .windows(8)
        .position(|v| v == b"6:pieces")
        .expect("info");
    // Las claves van por orden: «private» sigue a «pieces».
    let largo = publico[donde + 8..].iter().position(|b| *b == b':');
    let largo = largo.expect("largo de las huellas");
    let cuantas = std::str::from_utf8(&publico[donde + 8..donde + 8 + largo]).expect("cifras");
    let sigue = donde + 8 + largo + 1 + cuantas.parse::<usize>().expect("cifras");
    privado.splice(sigue..sigue, b"7:privatei1e".iter().copied());
    assert!(crate::bencode::es_privado(&privado));
    let motor = motor(base.clone(), OpcionesRed::default()).await;
    for (torrent, ofrece) in [(publico, true), (privado, false)] {
        let id = motor
            .agregar_bytes_en(torrent, Some(&base), true, None)
            .await
            .expect("alta");
        let falso = Falso::por_utp(&motor, &id, true, None).await;
        assert_eq!(falso.numero.is_some_and(|n| n > 0), ofrece);
    }
    motor.session().stop().await;
    let _ = std::fs::remove_dir_all(&base);
}

/// Un libtorrent, que es el motor de qBittorrent. Con `nada` no baja ni un trozo.
const LIBTORRENT: &str = r#"
import sys, time, libtorrent as lt
torrent, carpeta, papel, conoce = sys.argv[1:5]
s = lt.session({"listen_interfaces": "127.0.0.1:0", "enable_dht": False, "enable_lsd": False, "enable_upnp": False,
    "enable_natpmp": False, "allow_multiple_connections_per_ip": True, "close_redundant_connections": False,
    "alert_mask": 0})
while not s.listen_port(): time.sleep(0.05)
p = lt.add_torrent_params()
p.ti, p.save_path = lt.torrent_info(torrent), carpeta
p.flags &= ~(lt.torrent_flags.auto_managed | lt.torrent_flags.paused)
if papel == "nada": p.file_priorities = [0] * p.ti.num_files()
t = s.add_torrent(p)
while t.status().state < 3: time.sleep(0.05)
print(s.listen_port(), flush=True)
sys.stdin.readline()
if conoce != "-":
    ip, puerto = conoce.split(":")
    t.connect_peer((ip, int(puerto)))
while True:
    time.sleep(0.2)
    x = t.status()
    print(x.total_wanted_done, int(x.is_seeding), x.num_peers, flush=True)
"#;

struct Libtorrent {
    _proceso: tokio::process::Child,
    fuera: SocketAddr,
    /// Bajado, si lo tiene entero y con cuántos habla.
    dice: Arc<Mutex<Vec<u64>>>,
}

impl Libtorrent {
    async fn abrir(
        red: &Arc<Internet>,
        router: Router,
        torrent: &Path,
        carpeta: &Path,
        papel: &str,
        conoce: Option<SocketAddr>,
    ) -> Self {
        use tokio::io::AsyncBufReadExt as _;
        std::fs::create_dir_all(carpeta).expect("carpeta");
        let python = std::env::var("UNDALOAD_LIBTORRENT").expect("UNDALOAD_LIBTORRENT");
        let mut proceso = tokio::process::Command::new(python)
            .args(["-I", "-B", "-c", LIBTORRENT])
            .args([torrent, carpeta])
            .arg(papel)
            .arg(conoce.map_or("-".to_owned(), |a| a.to_string()))
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .expect("libtorrent");
        let mut lineas = tokio::io::BufReader::new(proceso.stdout.take().expect("salida")).lines();
        let puerto = lineas.next_line().await.expect("salida").expect("puerto");
        let dentro = SocketAddr::from(([127, 0, 0, 1], puerto.parse().expect("puerto")));
        let fuera = red.casa(dentro, router).await;
        let mut entrada = proceso.stdin.take().expect("entrada");
        entrada.write_all(b"ya\n").await.expect("entrada");
        let dice: Arc<Mutex<Vec<u64>>> = Arc::default();
        let suyo = dice.clone();
        tokio::spawn(async move {
            let _entrada = entrada;
            while let Ok(Some(linea)) = lineas.next_line().await {
                *candado(&suyo) = linea.split(' ').filter_map(|n| n.parse().ok()).collect();
            }
        });
        Self {
            _proceso: proceso,
            fuera,
            dice,
        }
    }

    fn habla_con(&self) -> u64 {
        candado(&self.dice).get(2).copied().unwrap_or(0)
    }
}

/// Un Undaload y un libtorrent, los dos cerrados, y en medio un libtorrent o un Undaload.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "necesita libtorrent: UNDALOAD_LIBTORRENT=…/python"]
async fn se_entiende_con_libtorrent_en_los_tres_papeles() {
    use Router::{Abierto, Cerrado};
    let base = dir_temporal("libtorrent");
    let torrent = torrent_de(&base.join("tiene"), LARGO).await;
    let archivo = base.join("dato.torrent");
    std::fs::write(&archivo, &torrent).expect("torrent");
    let entero = |a: &Alguien| a.bajado() == LARGO as u64;
    let abrir = async |carpeta: &str| motor(base.join(carpeta), OpcionesRed::default()).await;
    let poco = std::num::NonZeroU32::new(16 << 10);

    // Presenta él a dos Undaload.
    {
        let internet = Arc::new(Internet::default());
        let medio =
            Libtorrent::abrir(&internet, Abierto, &archivo, &base.join("m1"), "nada", None).await;
        // Libtorrent cuenta el puerto que le dicen, no el que ve: aquí los routers lo respetan, como casi
        // todos.
        let abrir = async |carpeta: &str| {
            let fuera = Internet::direccion().await;
            let mut opciones = a_mano(true, EncryptionMode::Prefer);
            if let Some(escucha) = &mut opciones.listen {
                escucha.announce_port = fuera.local_addr().ok().map(|a| a.port());
            }
            let motor = RqbitEngine::nueva_con_opciones(base.join(carpeta), opciones).await;
            let (motor, carpeta) = (motor.expect("motor"), base.join(carpeta));
            let conoce_a = [medio.fuera];
            Alguien::en(
                &internet, Cerrado, fuera, motor, &torrent, &carpeta, &conoce_a,
            )
            .await
        };
        let tiene = abrir("tiene").await;
        assert!(hasta(20, || medio.habla_con() == 1).await);
        // Ya no llama a nadie más por su cuenta: si lo hiciera cuando el otro, sus llamadas coincidirían y
        // no haría falta presentarlos.
        tiene
            .motor
            .session()
            .set_peer_rules(librqbit::PeerRulesConfig {
                seeding_outgoing: false,
                ..librqbit::PeerRulesConfig::default()
            });
        let quiere = abrir("q1").await;
        let mut presentado = false;
        assert!(
            hasta(150, || {
                presentado |= quiere.con_quien(tiene.fuera).is_some_and(|p| p.introduced);
                entero(&quiere)
            })
            .await,
            "con libtorrent en medio"
        );
        assert!(presentado, "por libtorrent");
        println!("libtorrent en medio: entero, presentado {presentado}");
        quiere.motor.session().stop().await;
        tiene.motor.session().stop().await;
    }

    // Presenta Undaload: a uno que quiere lo que tiene libtorrent, y al revés.
    for quiere_el in [false, true] {
        let internet = Arc::new(Internet::default());
        let nombre = if quiere_el { "m3" } else { "m2" };
        let (medio, carpeta) = (abrir(nombre).await, base.join(nombre));
        medio.session().ratelimits.set_download_bps(poco);
        let medio = Alguien::con(&internet, Abierto, medio, &torrent, &carpeta, &[]).await;
        let hablan = |a: SocketAddr| medio.con_quien(a).is_some_and(|p| p.conn_kind.is_some());
        let del_medio = Some(medio.fuera);
        let tiene = base.join("tiene");
        let espera = Duration::from_secs(11);
        let mut presentado = false;
        if quiere_el {
            let motor = abrir("tiene").await;
            let tiene =
                Alguien::con(&internet, Cerrado, motor, &torrent, &tiene, &[medio.fuera]).await;
            assert!(hasta(20, || hablan(tiene.fuera)).await);
            tokio::time::sleep(espera).await;
            let carpeta = base.join("q3");
            let el =
                Libtorrent::abrir(&internet, Cerrado, &archivo, &carpeta, "baja", del_medio).await;
            let listo = hasta(150, || {
                presentado |= tiene.con_quien(el.fuera).is_some_and(|p| p.introduced);
                candado(&el.dice).get(1) == Some(&1)
            });
            assert!(listo.await, "libtorrent lo quiere: {:?}", candado(&el.dice));
            tiene.motor.session().stop().await;
        } else {
            let el =
                Libtorrent::abrir(&internet, Cerrado, &archivo, &tiene, "tiene", del_medio).await;
            assert!(hasta(20, || hablan(el.fuera)).await);
            tokio::time::sleep(espera).await;
            let (motor, carpeta) = (abrir("q2").await, base.join("q2"));
            let quiere = Alguien::con(
                &internet,
                Cerrado,
                motor,
                &torrent,
                &carpeta,
                &[medio.fuera],
            )
            .await;
            let listo = hasta(150, || {
                presentado |= quiere.con_quien(el.fuera).is_some_and(|p| p.introduced);
                entero(&quiere)
            });
            assert!(listo.await, "libtorrent lo tiene");
            quiere.motor.session().stop().await;
        }
        assert!(presentado, "con libtorrent a un lado");
        println!(
            "Undaload en medio, lo quiere libtorrent {quiere_el}: entero, presentado {presentado}"
        );
        medio.motor.session().stop().await;
    }
    let _ = std::fs::remove_dir_all(&base);
}
