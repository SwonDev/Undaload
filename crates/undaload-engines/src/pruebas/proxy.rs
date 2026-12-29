//! Los motores con un proxy puesto: por él va todo lo que tiene que ir, y con él caído no sale nada por otro lado.

use std::collections::BTreeSet;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _, copy_bidirectional};
use tokio::net::{TcpListener, TcpStream};
use undaload_sources::net::proxy::{self, Clase, Proxy};
use undaload_sources::net::{HttpTransport as _, Request};

use crate::directa::pruebas::dir_temporal;
use crate::directa::{Directas, PoliticaRed};
use crate::engine::EstadoDescarga;
use crate::rqbit::{OpcionesRed, RqbitEngine};
use crate::salida::Salida;

/// Un SOCKS5 de este Mac. Apunta adónde le piden ir y lleva a donde diga `lleva`.
pub(crate) struct DeMentira {
    pub(crate) puerto: u16,
    pedidos: Arc<Mutex<Vec<String>>>,
    tarea: tokio::task::JoinHandle<()>,
}

impl Drop for DeMentira {
    fn drop(&mut self) {
        self.tarea.abort();
    }
}

impl DeMentira {
    pub(crate) async fn abrir(
        puerto: u16,
        lleva: impl Fn(SocketAddr) -> Option<SocketAddr> + Send + Sync + 'static,
    ) -> Self {
        let escucha = TcpListener::bind(("127.0.0.1", puerto))
            .await
            .expect("puerto");
        let puerto = escucha.local_addr().expect("dirección").port();
        let pedidos: Arc<Mutex<Vec<String>>> = Arc::default();
        let (suyos, lleva) = (pedidos.clone(), Arc::new(lleva));
        let tarea = tokio::spawn(async move {
            let mut abiertas = tokio::task::JoinSet::new();
            while let Ok((c, _)) = escucha.accept().await {
                let (suyos, lleva) = (suyos.clone(), lleva.clone());
                abiertas.spawn(async move {
                    let _ = atender(c, &suyos, &*lleva).await;
                });
            }
        });
        Self {
            puerto,
            pedidos,
            tarea,
        }
    }

    pub(crate) fn pedidos(&self) -> Vec<String> {
        self.pedidos.lock().expect("pedidos").clone()
    }
}

async fn atender(
    mut c: TcpStream,
    pedidos: &Mutex<Vec<String>>,
    lleva: &(impl Fn(SocketAddr) -> Option<SocketAddr> + ?Sized),
) -> std::io::Result<()> {
    let formas = usize::from(c.read_u16().await? & 0xff);
    c.read_exact(&mut vec![0; formas]).await?;
    c.write_all(&[5, 0]).await?;
    let mut orden = [0; 4];
    c.read_exact(&mut orden).await?;
    assert_eq!(
        orden[1], 1,
        "solo conectar: ni escuchar ni paquetes sueltos"
    );
    assert_eq!(
        orden[3], 1,
        "nunca un nombre: los pregunta la app por dentro"
    );
    let mut ip = [0; 4];
    c.read_exact(&mut ip).await?;
    let a = SocketAddr::new(IpAddr::V4(Ipv4Addr::from(ip)), c.read_u16().await?);
    pedidos.lock().expect("pedidos").push(a.to_string());
    let Some(hasta) = lleva(a) else {
        return c.write_all(&[5, 4, 0, 1, 0, 0, 0, 0, 0, 0]).await;
    };
    let mut s = TcpStream::connect(hasta).await?;
    c.write_all(&[5, 0, 0, 1, 0, 0, 0, 0, 0, 0]).await?;
    copy_bidirectional(&mut c, &mut s).await?;
    Ok(())
}

/// La salida por un SOCKS5 de este Mac.
pub(crate) fn por(puerto: u16) -> String {
    let proxy = Proxy {
        clase: Clase::Socks5,
        servidor: "127.0.0.1".to_owned(),
        puerto,
        cuenta: None,
    };
    proxy::poner(proxy, None)
}

/// Espera a que se cumpla, sin pasarse de `plazo`.
async fn hasta(plazo: u64, se_cumple: impl Fn() -> bool) -> bool {
    let limite = Instant::now() + Duration::from_secs(plazo);
    while !se_cumple() {
        if Instant::now() > limite {
            return false;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    true
}

/// Un rastreador que siempre da el mismo par: 203.0.113.9:51413.
async fn rastreador() -> SocketAddr {
    let escucha = TcpListener::bind("127.0.0.1:0").await.expect("puerto");
    let a = escucha.local_addr().expect("dirección");
    tokio::spawn(async move {
        while let Ok((mut c, _)) = escucha.accept().await {
            let _ = c.read(&mut [0; 4096]).await;
            let mut va = b"d8:intervali1800e5:peers6:".to_vec();
            va.extend([203, 0, 113, 9]);
            va.extend(51_413_u16.to_be_bytes());
            va.push(b'e');
            let cabecera = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                va.len()
            );
            let _ = c.write_all(cabecera.as_bytes()).await;
            let _ = c.write_all(&va).await;
        }
    });
    a
}

/// Un torrent sin bajar, con rastreadores de todas las clases y una semilla web, por la salida que se diga.
async fn con_un_torrent(base: &Path, interfaz: String) -> RqbitEngine {
    std::fs::create_dir_all(base).expect("base");
    std::fs::write(base.join("dato.bin"), vec![3; 40_000]).expect("dato");
    let torrent =
        crate::importar::ejemplo::torrent_de(&base.join("dato.bin"), librqbit::TorrentFormat::V1)
            .await;
    let lista = [
        "http://203.0.113.7/announce",
        "https://203.0.113.7/announce",
        "udp://203.0.113.7:6969/announce",
        "http://rastreador.example/announce",
        "udp://rastreador.example:6969/announce",
    ]
    .map(str::to_owned);
    let torrent = crate::bencode::con_rastreadores(&torrent, &lista).expect("rastreadores");
    // Todo lo que habla con cualquiera, encendido: con un proxy se tiene que apagar solo.
    let red = OpcionesRed {
        interfaz: Some(interfaz),
        i2p: true,
        upnp: true,
        ..OpcionesRed::default()
    };
    let motor = RqbitEngine::nueva_con_red(base.join("bajadas"), red)
        .await
        .expect("motor");
    motor
        .agregar_bytes_en(torrent, None, false, None)
        .await
        .expect("alta");
    motor
}

/// Los rastreadores de webs y los pares, por el proxy; lo que no sabe ir por él, a ningún sitio.
#[tokio::test(flavor = "multi_thread")]
async fn los_torrents_van_por_el_y_solo_con_lo_que_puede_llevar() {
    let web = rastreador().await;
    let suyo = DeMentira::abrir(0, move |a| (a.port() == 80).then_some(web)).await;
    let (por, base) = (por(suyo.puerto), dir_temporal("torrents-proxy"));
    let motor = con_un_torrent(&base, por.clone()).await;
    let pide = |que: &str| suyo.pedidos().iter().any(|p| p == que);
    let todo = [
        "203.0.113.7:80",
        "203.0.113.7:443",
        "203.0.113.9:51413",
        "1.1.1.1:443",
    ];
    assert!(
        hasta(20, || todo.iter().all(|p| pide(p))).await,
        "rastreadores, par y nombres: {:?}",
        suyo.pedidos()
    );
    assert!(!suyo.pedidos().iter().any(|p| p.ends_with(":6969")));
    assert_eq!(
        motor.puerto_escucha(),
        None,
        "nadie puede llamar a este Mac"
    );
    motor.session().stop().await;
    proxy::quitar(&por);
    let _ = std::fs::remove_dir_all(&base);
}

/// Un servidor de archivos que da `cuerpo` despacio y admite seguir por donde iba.
async fn servidor_lento(cuerpo: Arc<Vec<u8>>) -> (SocketAddr, Arc<AtomicUsize>) {
    let escucha = TcpListener::bind("127.0.0.1:0").await.expect("puerto");
    let a = escucha.local_addr().expect("dirección");
    let llegan = Arc::new(AtomicUsize::new(0));
    let suyas = llegan.clone();
    tokio::spawn(async move {
        while let Ok((mut c, _)) = escucha.accept().await {
            suyas.fetch_add(1, Ordering::SeqCst);
            let cuerpo = cuerpo.clone();
            tokio::spawn(async move {
                let mut pide = Vec::new();
                while !pide.ends_with(b"\r\n\r\n") {
                    let Ok(b) = c.read_u8().await else { return };
                    pide.push(b);
                }
                let pide = String::from_utf8_lossy(&pide).to_lowercase();
                let desde = pide
                    .split_once("range: bytes=")
                    .and_then(|(_, r)| r.split('-').next()?.parse::<usize>().ok());
                let total = cuerpo.len();
                let (estado, desde) = match desde {
                    Some(n) => (
                        format!(
                            "206 Partial Content\r\nContent-Range: bytes {n}-{}/{total}",
                            total - 1
                        ),
                        n,
                    ),
                    None => ("200 OK".to_owned(), 0),
                };
                let cabecera = format!(
                    "HTTP/1.1 {estado}\r\nETag: \"uno\"\r\nAccept-Ranges: bytes\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    total - desde
                );
                if c.write_all(cabecera.as_bytes()).await.is_err() {
                    return;
                }
                for trozo in cuerpo[desde..].chunks(20_000) {
                    if c.write_all(trozo).await.is_err() {
                        return;
                    }
                    tokio::time::sleep(Duration::from_millis(40)).await;
                }
            });
        }
    });
    (a, llegan)
}

/// Contesta a las preguntas de nombres con `ip`, sean las que sean.
async fn nombres(ip: [u8; 4]) -> SocketAddr {
    let escucha = TcpListener::bind("127.0.0.1:0").await.expect("puerto");
    let a = escucha.local_addr().expect("dirección");
    tokio::spawn(async move {
        while let Ok((mut c, _)) = escucha.accept().await {
            tokio::spawn(async move {
                let mut pide = Vec::new();
                while !pide.ends_with(b"\r\n\r\n") {
                    let Ok(b) = c.read_u8().await else { return };
                    pide.push(b);
                }
                let pide = String::from_utf8_lossy(&pide).to_lowercase();
                let largo = pide
                    .split_once("content-length:")
                    .and_then(|(_, r)| r.lines().next()?.trim().parse::<usize>().ok())
                    .expect("largo");
                let mut dice = vec![0; largo];
                c.read_exact(&mut dice).await.expect("pregunta");
                dice[2] |= 0x80;
                dice[7] = 1;
                dice.extend([0xc0, 12, 0, 1, 0, 1, 0, 0, 0, 60, 0, 4]);
                dice.extend(ip);
                let cabecera = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    dice.len()
                );
                let _ = c.write_all(cabecera.as_bytes()).await;
                let _ = c.write_all(&dice).await;
            });
        }
    });
    a
}

/// El Jellyfin de casa va directo, pero su nombre no se pregunta por fuera: por el proxy, y solo vale si lleva a casa.
#[tokio::test(flavor = "multi_thread")]
async fn el_servidor_de_casa_va_directo_y_su_nombre_se_pregunta_dentro() {
    use crate::servidores::de_mentira::{DeMentira as Servidor, Dialecto};
    use crate::servidores::{Cliente, Fallo};
    let suyo = Servidor::nuevo(Dialecto::Jellyfin, Vec::new(), Vec::new());
    let puerto = suyo
        .direccion()
        .rsplit(':')
        .next()
        .expect("puerto")
        .to_owned();
    for (ip, entra) in [([127, 0, 0, 1], true), ([203, 0, 113, 7], false)] {
        let dns = nombres(ip).await;
        let proxy = DeMentira::abrir(0, move |a| (a.port() == 80).then_some(dns)).await;
        let por = proxy::poner_con_doh(
            Proxy {
                clase: Clase::Socks5,
                servidor: "127.0.0.1".to_owned(),
                puerto: proxy.puerto,
                cuenta: None,
            },
            None,
            vec!["http://9.9.9.9/dns-query".to_owned()],
        );
        let fin = Cliente::mirar(&format!("jellyfin.example:{puerto}"), Some(&por)).await;
        let bien = match &fin {
            Ok(_) => entra,
            Err(Fallo::Otro(dicho)) => !entra && dicho.contains("en números"),
            Err(_) => false,
        };
        assert!(bien, "{ip:?}: {fin:?}");
        assert!(!proxy.pedidos().is_empty(), "se pregunta por él");
        assert!(
            proxy.pedidos().iter().all(|p| p == "9.9.9.9:80"),
            "por él solo va la pregunta: {:?}",
            proxy.pedidos()
        );
        // Por su dirección no hay nada que preguntar.
        let antes = proxy.pedidos().len();
        assert!(Cliente::mirar(&suyo.direccion(), Some(&por)).await.is_ok());
        assert_eq!(proxy.pedidos().len(), antes);
        proxy::quitar(&por);
        // Y si el proxy no está, no se le pregunta a otro.
        let fin = Cliente::mirar(&format!("jellyfin.example:{puerto}"), Some(&por)).await;
        assert!(fin.is_err());
    }
}

/// El proxy se cae a mitad de una descarga: no se prueba por otro lado, y al volver sigue por donde iba.
#[tokio::test(flavor = "multi_thread")]
async fn si_se_cae_a_mitad_de_una_descarga_se_espera_y_luego_sigue() {
    let cuerpo: Arc<Vec<u8>> = Arc::new((0..900_000_u32).map(|i| (i % 251) as u8).collect());
    let (web, llegan) = servidor_lento(cuerpo.clone()).await;
    let suyo = DeMentira::abrir(0, move |_| Some(web)).await;
    let puerto = suyo.puerto;
    let por = por(puerto);
    let (estado, destino) = (
        dir_temporal("directa-proxy"),
        dir_temporal("directa-proxy-dest"),
    );
    let d = Directas::con_politica(&estado, PoliticaRed::PRODUCCION).en_claro(true);
    d.con_interfaz(Some(por.clone()));
    let id = d
        .agregar("http://203.0.113.5/un-archivo.bin", None, destino.clone())
        .expect("alta");
    let va = |quiere: f64| {
        d.transferencias()
            .iter()
            .any(|t| t.infohash == id && t.progreso >= quiere)
    };
    assert!(hasta(10, || va(15.0)).await, "{:?}", d.transferencias());
    drop(suyo);
    let antes = llegan.load(Ordering::SeqCst);
    assert!(
        hasta(10, || proxy::fallo(&por) == Some(proxy::Fallo::NoContesta)).await,
        "se sabe que es el proxy"
    );
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(
        llegan.load(Ordering::SeqCst),
        antes,
        "nadie llega por fuera"
    );
    let suyo = DeMentira::abrir(puerto, move |_| Some(web)).await;
    let acaba = || {
        d.transferencias()
            .iter()
            .any(|t| t.infohash == id && t.estado == EstadoDescarga::Completada)
    };
    assert!(hasta(30, acaba).await, "{:?}", d.transferencias());
    assert!(std::fs::read(destino.join("un-archivo.bin")).expect("está") == *cuerpo);
    assert!(suyo.pedidos().iter().all(|p| p == "203.0.113.5:80"));
    assert_eq!(proxy::fallo(&por), None);
    proxy::quitar(&por);
    let _ = std::fs::remove_dir_all(&estado);
    let _ = std::fs::remove_dir_all(&destino);
}

/// Todo lo que sale de los motores, con el proxy bien y con él caído, y cada conexión apuntada desde fuera del
/// programa: las únicas son las del propio proxy y las de este Mac. Ningún nombre se le pregunta al sistema y no
/// se manda ni un paquete suelto. La lanza `scripts/banco/fugas.sh`.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "la lanza scripts/banco/fugas.sh, que apunta las conexiones"]
async fn con_un_proxy_no_sale_nada_por_otro_sitio() {
    let apuntes = std::env::var_os("UNDALOAD_FUGAS").expect("lánzala con fugas.sh");
    // Primero, que de verdad se ven.
    let _ = tokio::net::lookup_host("localhost:9").await;
    let suelto = tokio::net::UdpSocket::bind("127.0.0.1:0")
        .await
        .expect("udp");
    suelto.send_to(b"x", "127.0.0.1:9").await.expect("enviar");
    let control = std::fs::read_to_string(&apuntes).expect("apuntes");
    assert!(control.contains("dns localhost") && control.contains("sendto 127.0.0.1 9"));
    for caido in [false, true] {
        let antes = std::fs::read_to_string(&apuntes).expect("apuntes").len();
        let web = rastreador().await;
        let suyo = DeMentira::abrir(0, move |a| (a.port() == 80).then_some(web)).await;
        let por = por(suyo.puerto);
        let mut nuestros = BTreeSet::from([suyo.puerto, web.port()]);
        let paso = proxy::para_torrents(&por).expect("pasarela");
        nuestros.insert(
            paso.rsplit(':')
                .next()
                .and_then(|p| p.parse().ok())
                .expect("puerto"),
        );
        let suyo = (!caido).then_some(suyo);
        let base = dir_temporal("fugas-proxy");
        let motor = con_un_torrent(&base, por.clone()).await;
        let magnet = format!(
            "magnet:?xt=urn:btih:{}&tr=udp%3A%2F%2Frastreador.example%3A6969&tr=http%3A%2F%2F203.0.113.7%2Fa\
             &x.pe=203.0.113.8:6881&ws=https%3A%2F%2Fsemilla.example%2F",
            "ab".repeat(20)
        );
        let _ = tokio::time::timeout(Duration::from_secs(8), motor.metadatos(&magnet)).await;
        nuestros.append(&mut lo_de_la_app(&por, &base).await);
        motor.session().stop().await;
        let visto = std::fs::read_to_string(&apuntes).expect("apuntes")[antes..].to_owned();
        let fuera: Vec<&str> = visto
            .lines()
            .filter(|l| {
                let puerto = l.strip_prefix("SIN-ATAR connect 127.0.0.1 ");
                !puerto.is_some_and(|p| p.parse().is_ok_and(|p| nuestros.contains(&p)))
            })
            .collect();
        assert!(
            fuera.is_empty(),
            "caído: {caido}. Salen por su cuenta: {fuera:#?}"
        );
        // Y no porque no se haya intentado.
        assert!(visto.lines().count() > 10, "{visto}");
        if let Some(suyo) = &suyo {
            for a in [
                "203.0.113.7:80",
                "203.0.113.9:51413",
                "203.0.113.5:21",
                "1.0.0.1:443",
                "1.1.1.1:443",
            ] {
                assert!(
                    suyo.pedidos().iter().any(|p| p == a),
                    "falta {a}: {:?}",
                    suyo.pedidos()
                );
            }
        } else {
            assert_eq!(proxy::fallo(&por), Some(proxy::Fallo::NoContesta));
        }
        println!(
            "caído: {caido}. {} conexiones, todas con el proxy",
            visto.lines().count()
        );
        proxy::quitar(&por);
        let _ = std::fs::remove_dir_all(&base);
    }
}

/// Lo que piden la app, las descargas directas, las semillas web, el navegador y las firmas. Da los puertos que
/// abre en este Mac.
async fn lo_de_la_app(por: &str, base: &Path) -> BTreeSet<u16> {
    let plazo = Duration::from_secs(4);
    let salida = Salida::por(Some(por.to_owned()));
    for web in ["https://example.org/a", "https://1.0.0.1/a"] {
        assert!(salida.pedir(web, &[]).await.is_err());
        let cifrado = salida.cifrado().expect("cliente");
        assert!(cifrado.post(web).body("{}").send().await.is_err());
        let red = salida.transporte(plazo);
        assert!(red.get(Request::get(web, Vec::new())).await.is_err());
        let semillas = crate::webseeds::SemillasWeb::nuevas(Some(por.to_owned()));
        assert!(
            semillas
                .pedir(web.parse().expect("url"), Some((0, 9)))
                .await
                .is_err()
        );
    }
    let directas =
        Directas::con_politica(&base.join("directas"), PoliticaRed::PRODUCCION).en_claro(true);
    directas.con_interfaz(Some(por.to_owned()));
    for url in [
        "ftp://203.0.113.5/a.bin",
        "ftp://ftp.example/a.bin",
        "https://example.org/a.bin",
    ] {
        assert!(directas.mirar_archivo(url).await.is_err(), "{url}");
    }
    // El de casa: su nombre tampoco se le pregunta al sistema.
    let casa = crate::servidores::Cliente::mirar("servidor.example", Some(por)).await;
    assert!(casa.is_err());
    let camino = crate::camino::Camino::abrir(salida.clone(), None)
        .await
        .expect("navegador");
    assert!(
        camino
            .recado()
            .traer("https://example.org/lista.txt", 1_000)
            .await
            .is_err()
    );
    let tunel = crate::tunel::abrir(
        Arc::new(salida.transporte(plazo)),
        PoliticaRed::PRODUCCION,
        Arc::new(crate::tunel::Paso::nuevo(true)),
        salida.interfaz(),
    )
    .await
    .expect("firmas");
    for a in ["example.org:443", "1.0.0.1:443"] {
        let mut c = TcpStream::connect(tunel.donde()).await.expect("conectar");
        let pide = tunel.con_clave(&format!("CONNECT {a} HTTP/1.1\r\n\r\n"));
        c.write_all(pide.as_bytes()).await.expect("pedir");
        let mut dice = String::new();
        c.read_to_string(&mut dice).await.expect("contesta");
        assert!(dice.starts_with("HTTP/1.1 502"), "{dice}");
    }
    BTreeSet::from([tunel.puerto(), camino.puerto()])
}
