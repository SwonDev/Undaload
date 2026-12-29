//! Por dónde sale a Internet la propia app: sus piezas, sus listas, sus modelos y sus versiones nuevas.
//!
//! Si la persona ha elegido una VPN, por ella y por ninguna otra: con la VPN caída no se conecta, y los
//! nombres se preguntan por dentro para que tampoco los vea nadie de fuera.
//!
//! Lo que habla con alguien de fuera pasa por aquí. `tests/todo_por_la_salida.rs` falla si aparece otro camino.

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use reqwest::ClientBuilder;
use reqwest::dns::{Addrs, Name, Resolve, Resolving};
use tokio::sync::watch;
use undaload_sources::net::{
    ReqwestTransport, ip_es_local, resolver_ips_por_doh_en_interfaz, url_es_local,
};

const CONECTAR: Duration = Duration::from_secs(20);
/// Sin recibir nada en este rato, se da por cortada.
const SIN_DATOS: Duration = Duration::from_secs(30);
const TOPE_DNS: Duration = Duration::from_secs(10);

/// La interfaz elegida, compartida por todos los que la usan.
#[derive(Clone, Debug, Default)]
pub struct Salida(Arc<watch::Sender<Option<String>>>);

impl Salida {
    /// Una con la interfaz ya elegida.
    #[must_use]
    pub fn por(interfaz: Option<String>) -> Self {
        let salida = Self::default();
        salida.elegir(interfaz);
        salida
    }

    /// Una por la que no sale nada, ni se pregunta un nombre: la de las pruebas y las capturas. Ninguna interfaz puede
    /// llamarse así, que son más letras de las que admite macOS.
    #[must_use]
    pub fn cerrada() -> Self {
        Self::por(Some("undaload-sin-salida".to_owned()))
    }

    /// Cambia la interfaz; `None` es cualquiera. Lo que estuviera bajando por la de antes se corta.
    pub fn elegir(&self, interfaz: Option<String>) {
        let interfaz = interfaz
            .map(|i| i.trim().to_owned())
            .filter(|i| !i.is_empty());
        self.0.send_if_modified(|actual| {
            let cambia = *actual != interfaz;
            *actual = interfaz;
            cambia
        });
    }

    /// Para saber cuándo deja de valer lo que se abra ahora.
    #[must_use]
    pub fn cambio(&self) -> Cambio {
        Cambio(self.0.subscribe())
    }

    /// La elegida en cada momento, para quien se ata él: Tor.
    #[must_use]
    pub fn mirar(&self) -> watch::Receiver<Option<String>> {
        self.0.subscribe()
    }

    /// La interfaz elegida.
    #[must_use]
    pub fn interfaz(&self) -> Option<String> {
        self.0.borrow().clone()
    }

    /// Hace que lo que salga de `cliente` vaya por ella.
    pub fn aplicar(&self, cliente: ClientBuilder) -> ClientBuilder {
        let interfaz = self.interfaz();
        let cliente = cliente.dns_resolver(Arc::new(Publicas(interfaz.clone())));
        match interfaz {
            Some(por) => undaload_sources::net::proxy::atar(cliente, &por),
            None => cliente,
        }
    }

    /// Termina `cliente` para que salga por ella y no siga saltos hacia esta red. Lo que se abra con él deja de
    /// valer cuando lo diga el [`Cambio`].
    ///
    /// # Errors
    /// Si no se puede crear.
    pub fn abrir(&self, cliente: ClientBuilder) -> reqwest::Result<(reqwest::Client, Cambio)> {
        // Antes de mirar cuál es: un cambio entre las dos cosas también cuenta.
        let cambio = self.cambio();
        let cliente = self.aplicar(cliente.redirect(saltos_publicos())).build()?;
        Ok((cliente, cambio))
    }

    /// Para preguntar a algo de fuera de casa sin Tor.
    #[must_use]
    pub fn transporte(&self, plazo: Duration) -> ReqwestTransport {
        ReqwestTransport::new(plazo, None)
            .with_interface(self.interfaz())
            .solo_publico()
    }

    /// Un cliente que solo habla cifrado, por ella, y no sigue saltos: con la clave de la persona dentro, un
    /// salto se la llevaría a otro sitio.
    ///
    /// # Errors
    /// Si no se puede crear.
    pub fn cifrado(&self) -> reqwest::Result<reqwest::Client> {
        let cliente = reqwest::Client::builder()
            .connect_timeout(CONECTAR)
            .https_only(true)
            .redirect(reqwest::redirect::Policy::none());
        self.aplicar(cliente).build()
    }

    /// Lo que se ha elegido es un proxy, y no una red.
    #[must_use]
    pub fn va_por_proxy(&self) -> bool {
        self.interfaz()
            .is_some_and(|por| undaload_sources::net::proxy::lo_es(&por))
    }

    /// Las direcciones públicas de un nombre, preguntadas por ella.
    ///
    /// # Errors
    /// Si no tiene ninguna, o la red elegida no está.
    pub async fn direcciones(&self, nombre: &str) -> std::io::Result<Vec<std::net::IpAddr>> {
        let nombre: Name = nombre.parse().map_err(std::io::Error::other)?;
        let suyas = Publicas(self.interfaz()).resolve(nombre).await;
        let suyas = suyas.map_err(|e| {
            // Lo que dice macOS de un nombre que no encuentra va al diario; lo demás ya es una frase.
            std::io::Error::other(match e.downcast::<std::io::Error>() {
                Ok(e) => {
                    crate::fallos::ajeno(&crate::salud::Percance::NoSeEncuentra.para_ahora(), e)
                }
                Err(e) => crate::fallos::en_frase(e).into(),
            })
        })?;
        Ok(suyas.map(|a| a.ip()).collect())
    }

    /// Una conexión con ese servidor, que sale por ella y por ningún otro sitio.
    ///
    /// # Errors
    /// Si no contesta, o la red elegida no está.
    pub async fn conectar(
        &self,
        nombre: &str,
        puerto: u16,
    ) -> std::io::Result<tokio::net::TcpStream> {
        let por = self.interfaz();
        let mut fallo = std::io::ErrorKind::HostUnreachable.into();
        for ip in self.direcciones(nombre).await? {
            let a = SocketAddr::new(ip, puerto);
            let conecta = undaload_sources::net::conectar_por(a, por.as_deref());
            match tokio::time::timeout(CONECTAR, conecta).await {
                Ok(Ok(hilo)) => return Ok(hilo),
                Ok(Err(e)) => fallo = e,
                Err(_) => fallo = std::io::ErrorKind::TimedOut.into(),
            }
        }
        Err(fallo)
    }

    /// Un enchufe UDP en la dirección por la que se sale: la de la red elegida o, sin elegir ninguna, la que use macOS. Una
    /// de IPv4 y otra de IPv6, las que haya. Atado a ella: si se cae, no sale por otra.
    ///
    /// # Errors
    /// Si no hay ninguna.
    pub fn enchufes(&self) -> std::io::Result<Vec<tokio::net::UdpSocket>> {
        if crate::rqbit::solo_en_este_mac() {
            return Ok(vec![enchufe(([127, 0, 0, 1], 0).into(), None)?]);
        }
        let por = self.interfaz();
        let por = por.as_deref();
        // Solo le pregunta a macOS qué dirección usaría: no se manda nada.
        let mia = |a: SocketAddr, de: SocketAddr| -> std::io::Result<_> {
            let uno = suelto(a, por)?;
            uno.connect(&de.into())?;
            let mia = uno.local_addr()?.as_socket();
            Ok(mia.ok_or(std::io::ErrorKind::AddrNotAvailable)?.ip())
        };
        let familias = [
            (([0; 4], 0).into(), ([1, 1, 1, 1], 53).into()),
            (
                ([0_u16; 8], 0).into(),
                ([0x2606, 0x4700, 0x4700, 0, 0, 0, 0, 0x1111], 53).into(),
            ),
        ];
        let todos: Vec<_> = familias
            .into_iter()
            .filter_map(|(a, de)| enchufe(SocketAddr::new(mia(a, de).ok()?, 0), por).ok())
            .collect();
        if todos.is_empty() {
            return Err(std::io::ErrorKind::NetworkUnreachable.into());
        }
        Ok(todos)
    }

    /// Pide `url` por ella, siempre cifrado. La espera de cada trozo de la respuesta es de quien la lee.
    ///
    /// # Errors
    /// Si no contesta o lleva a un sitio sin cifrar.
    pub async fn pedir(
        &self,
        url: &str,
        cabeceras: &[(String, String)],
    ) -> crate::Result<reqwest::Response> {
        self.pedir_con(reqwest::Client::builder(), url, cabeceras)
            .await
    }

    /// Aparte, para que las pruebas pongan quién contesta sin quitar ninguna de las comprobaciones.
    async fn pedir_con(
        &self,
        cliente: ClientBuilder,
        url: &str,
        cabeceras: &[(String, String)],
    ) -> crate::Result<reqwest::Response> {
        let cliente = cliente
            .connect_timeout(CONECTAR)
            .read_timeout(SIN_DATOS)
            .https_only(true)
            .redirect(saltos_publicos());
        if url_es_local(url) {
            return Err("dirección local o privada bloqueada".into());
        }
        let mut pedido = self.aplicar(cliente).build()?.get(url);
        for (nombre, valor) in cabeceras {
            pedido = pedido.header(nombre, valor);
        }
        Ok(pedido.send().await?)
    }
}

/// ¿Va a este mismo Mac? La lee la misma biblioteca que luego conecta: cortándola a mano, en
/// `http://127.0.0.1:80@otro.example` parece este Mac y es el usuario de otro. Con usuario o contraseña no vale, y
/// «localhost» tampoco: ese nombre lo puede cambiar cualquiera.
#[must_use]
pub fn es_de_este_mac(direccion: &str) -> bool {
    let Ok(url) = reqwest::Url::parse(direccion) else {
        return false;
    };
    let numero = url
        .host_str()
        .map(|h| h.trim_start_matches('[').trim_end_matches(']'));
    matches!(url.scheme(), "http" | "https")
        && url.username().is_empty()
        && url.password().is_none()
        && numero.is_some_and(|n| {
            n.parse::<std::net::IpAddr>()
                .is_ok_and(|ip| ip.is_loopback())
        })
}

/// Un cliente para un servidor de este mismo Mac: no pasa por ninguna VPN ni por ningún intermediario, y no
/// sigue saltos hacia fuera.
///
/// # Errors
/// Si no se puede crear.
pub fn a_este_mac() -> reqwest::Result<reqwest::Client> {
    reqwest::Client::builder()
        .connect_timeout(CONECTAR)
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .build()
}

/// Un enchufe UDP en esa dirección, atado a la interfaz si se dice.
fn suelto(en: SocketAddr, por: Option<&str>) -> std::io::Result<socket2::Socket> {
    use socket2::{Domain, Protocol, Socket, Type};
    let s = Socket::new(Domain::for_address(en), Type::DGRAM, Some(Protocol::UDP))?;
    if let Some(por) = por {
        let nombre = std::ffi::CString::new(por)?;
        // SAFETY: es una cadena terminada en cero que vive durante la llamada.
        let indice = std::num::NonZeroU32::new(unsafe { libc::if_nametoindex(nombre.as_ptr()) })
            .ok_or(std::io::ErrorKind::NetworkUnreachable)?;
        if en.is_ipv4() {
            s.bind_device_by_index_v4(Some(indice))?;
        } else {
            s.bind_device_by_index_v6(Some(indice))?;
        }
    }
    s.bind(&en.into())?;
    s.set_nonblocking(true)?;
    Ok(s)
}

fn enchufe(en: SocketAddr, por: Option<&str>) -> std::io::Result<tokio::net::UdpSocket> {
    tokio::net::UdpSocket::from_std(suelto(en, por)?.into())
}

/// Vigila que no se cambie de red.
#[derive(Debug)]
pub struct Cambio(watch::Receiver<Option<String>>);

impl Cambio {
    /// Espera a que se elija otra.
    pub async fn llega(mut self) {
        let _ = self.mientras(std::future::pending::<()>()).await;
    }

    /// Lo que dé `tarea`, o nada si antes se elige otra red: entonces se suelta a medias.
    pub async fn mientras<T>(&mut self, tarea: impl Future<Output = T>) -> Option<T> {
        tokio::select! {
            biased;
            // Sin nadie que pueda cambiarla, no cambia.
            () = async {
                if self.0.changed().await.is_err() {
                    std::future::pending::<()>().await;
                }
            } => None,
            hecho = tarea => Some(hecho),
        }
    }
}

/// Sigue hasta cinco saltos, ninguno hacia esta red.
pub(crate) fn saltos_publicos() -> reqwest::redirect::Policy {
    reqwest::redirect::Policy::custom(|salto| {
        if salto.previous().len() > 5 {
            salto.error("demasiados saltos")
        } else if url_es_local(salto.url().as_str()) {
            salto.error("salto a una red local o privada bloqueado")
        } else {
            salto.follow()
        }
    })
}

/// Solo da direcciones públicas: nadie de fuera puede llevar a la app a algo de esta red.
struct Publicas(Option<String>);

impl Resolve for Publicas {
    fn resolve(&self, nombre: Name) -> Resolving {
        let interfaz = self.0.clone();
        Box::pin(async move {
            let mut ips = match interfaz {
                Some(interfaz) => {
                    resolver_ips_por_doh_en_interfaz(nombre.as_str(), &interfaz, TOPE_DNS).await?
                }
                None => tokio::net::lookup_host((nombre.as_str(), 0))
                    .await?
                    .map(|a| a.ip())
                    .collect(),
            };
            ips.retain(|ip| !ip_es_local(*ip));
            if ips.is_empty() {
                return Err("el nombre no lleva a ninguna dirección pública".into());
            }
            let direcciones: Addrs = Box::new(ips.into_iter().map(|ip| SocketAddr::new(ip, 0)));
            Ok(direcciones)
        })
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn de_este_mac_solo_es_lo_que_lee_asi_quien_conecta() {
        for si in [
            "http://127.0.0.1:8080/mcp",
            "http://[::1]:8080/",
            "http://127.0.0.1",
        ] {
            assert!(es_de_este_mac(si), "{si}");
        }
        for no in [
            "http://127.0.0.1:80@malo.example/mcp",
            "http://[::1]:80@malo.example/mcp",
            "http://malo.example#@127.0.0.1/",
            "http://malo.example\\@127.0.0.1/",
            "http://127.0.0.1.malo.example/",
            "http://ana:secreta@127.0.0.1/",
            "http://localhost:80/",
            "http://192.168.1.5/",
            "127.0.0.1:80",
            "",
        ] {
            assert!(!es_de_este_mac(no), "{no}");
        }
    }

    /// Una publicación de GitHub de verdad: dos saltos y los dos cifrados.
    #[tokio::test]
    #[ignore = "usa la red"]
    async fn en_vivo_llega_a_una_publicacion() {
        let url = "https://github.com/yt-dlp/yt-dlp/releases/latest/download/SHA2-256SUMS";
        let salida = Salida::default();
        let respuesta = salida.pedir(url, &[]).await.expect("respuesta");
        assert_eq!(respuesta.status().as_u16(), 200);
        assert!(
            respuesta
                .text()
                .await
                .expect("texto")
                .contains("yt-dlp_macos.zip")
        );
        assert!(salida.pedir("http://example.com", &[]).await.is_err());
    }

    #[tokio::test]
    async fn nada_lleva_a_esta_red() {
        let salida = Salida::default();
        for url in [
            "https://127.0.0.1/a",
            "https://localhost/a",
            "https://192.168.1.1/a",
        ] {
            assert!(salida.pedir(url, &[]).await.is_err(), "{url}");
        }
        let nombre: Name = "localhost".parse().expect("nombre");
        assert!(Publicas(None).resolve(nombre).await.is_err());
    }

    /// Las publicaciones contestan con un salto a otro sitio. Vale si es público, va cifrado y demuestra quién es; y a él no
    /// se le cuentan las claves del primero.
    #[tokio::test]
    async fn los_saltos_van_cifrados_a_sitios_de_fiar_y_sin_las_claves() {
        use std::sync::Mutex;
        use std::sync::atomic::Ordering;
        use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
        use tokio::net::TcpListener;

        type Pedidos = Arc<Mutex<Vec<String>>>;
        /// Sirve en `puerta` lo que diga `contestar` a cada ruta, y apunta lo que le piden.
        fn servir(
            puerta: TcpListener,
            tls: tokio_rustls::TlsAcceptor,
            contestar: impl Fn(&str) -> String + Send + 'static,
        ) -> Pedidos {
            let pedidos = Pedidos::default();
            let suyos = pedidos.clone();
            tokio::spawn(async move {
                while let Ok((toma, _)) = puerta.accept().await {
                    let Ok(mut toma) = tls.accept(toma).await else {
                        continue;
                    };
                    let mut pedido = Vec::new();
                    while !pedido.ends_with(b"\r\n\r\n") {
                        let Ok(b) = toma.read_u8().await else { break };
                        pedido.push(b);
                    }
                    let pedido = String::from_utf8_lossy(&pedido).to_ascii_lowercase();
                    let ruta = pedido.split(' ').nth(1).unwrap_or_default().to_owned();
                    suyos.lock().expect("pedidos").push(pedido);
                    let _ = toma.write_all(contestar(&ruta).as_bytes()).await;
                    let _ = toma.shutdown().await;
                }
            });
            pedidos
        }

        let carpeta = std::env::temp_dir().join(format!("undaload-saltos-{}", std::process::id()));
        std::fs::create_dir_all(&carpeta).expect("carpeta");
        let (config, certificado) =
            crate::pruebas::tls::certificado(&carpeta, "DNS:uno.example,DNS:otro.example");
        let (falso, _, al_falso) = crate::pruebas::tls::de_mentira(&carpeta).await;
        std::fs::remove_dir_all(&carpeta).expect("recoger");
        let tls = tokio_rustls::TlsAcceptor::from(Arc::new(config));
        let escuchar = async || TcpListener::bind("127.0.0.1:0").await.expect("puerto");
        let puerto = |p: &TcpListener| p.local_addr().expect("dirección").port();
        let (uno, otro, en_claro) = (escuchar().await, escuchar().await, escuchar().await);
        let (de_uno, de_otro, de_claro) = (puerto(&uno), puerto(&otro), puerto(&en_claro));
        let al_otro = servir(otro, tls.clone(), |_| {
            "HTTP/1.1 200 OK\r\nContent-Length: 4\r\nConnection: close\r\n\r\nhola".to_owned()
        });
        let al_uno = servir(uno, tls, move |ruta| {
            let a = match ruta {
                "/bien" => format!("https://otro.example:{de_otro}/paquete"),
                "/sin-cifrar" => format!("http://otro.example:{de_claro}/paquete"),
                "/a-casa" => format!("https://127.0.0.1:{de_otro}/paquete"),
                "/a-un-falso" => format!("https://falso.example:{falso}/paquete"),
                _ => format!("https://uno.example:{de_uno}/vueltas"),
            };
            format!(
                "HTTP/1.1 302 Found\r\nLocation: {a}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
            )
        });

        let salida = Salida::default();
        let claves = [
            ("authorization", "Bearer secreta"),
            ("cookie", "sesion=secreta"),
        ]
        .map(|(n, v)| (n.to_owned(), v.to_owned()));
        let pedir = async |ruta: &str| {
            let raiz = reqwest::Certificate::from_der(&certificado).expect("certificado");
            let aqui = SocketAddr::from(([127, 0, 0, 1], 0));
            let cliente = ["uno.example", "otro.example", "falso.example"]
                .iter()
                .fold(reqwest::Client::builder(), |c, n| c.resolve(n, aqui))
                .tls_certs_only([raiz]);
            let url = format!("https://uno.example:{de_uno}{ruta}");
            salida.pedir_con(cliente, &url, &claves).await
        };
        let bien = pedir("/bien").await.expect("sigue el salto");
        assert_eq!(bien.text().await.expect("texto"), "hola");
        assert!(al_uno.lock().expect("pedidos")[0].contains("secreta"));
        let llega = al_otro.lock().expect("pedidos").clone();
        assert_eq!(llega.len(), 1);
        assert!(!llega[0].contains("secreta"), "{}", llega[0]);

        for ruta in ["/sin-cifrar", "/a-casa", "/a-un-falso", "/vueltas"] {
            assert!(pedir(ruta).await.is_err(), "{ruta}");
        }
        assert_eq!(al_otro.lock().expect("pedidos").len(), 1, "va a esta red");
        assert_eq!(al_falso.load(Ordering::SeqCst), 0, "se fía del falso");
        let pedidos = al_uno.lock().expect("pedidos").clone();
        let vueltas = pedidos.iter().filter(|p| p.contains("/vueltas")).count();
        assert!((2..=6).contains(&vueltas), "{vueltas}");
        let llaman = tokio::time::timeout(Duration::from_millis(200), en_claro.accept());
        assert!(llaman.await.is_err(), "sale sin cifrar");
    }

    #[tokio::test]
    async fn lo_abierto_caduca_al_elegir_otra_y_no_antes() {
        let salida = Salida::default();
        let (_, cambio) = salida.abrir(reqwest::Client::builder()).expect("cliente");
        let espera = tokio::spawn(cambio.llega());
        tokio::task::yield_now().await;
        salida.elegir(None);
        tokio::task::yield_now().await;
        assert!(!espera.is_finished(), "sigue siendo la misma");
        salida.elegir(Some("utun9".to_owned()));
        tokio::time::timeout(Duration::from_secs(2), espera)
            .await
            .expect("caduca")
            .expect("tarea");
    }

    /// Lo que pide la propia app, con `lo0` de VPN y cada conexión apuntada desde fuera del programa: ninguna va
    /// suelta y ningún nombre se le pregunta al sistema. La lanza `scripts/banco/fugas.sh`.
    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "la lanza scripts/banco/fugas.sh, que apunta las conexiones"]
    async fn con_una_interfaz_la_app_no_sale_por_otra() {
        use crate::directa::PoliticaRed;
        use crate::tunel::{self, Paso};
        use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
        use tokio::net::TcpStream;
        use undaload_sources::net::{HttpTransport as _, Request};
        let apuntes = std::env::var_os("UNDALOAD_FUGAS").expect("lánzala con fugas.sh");
        let (web, plazo) = ("https://example.org/a", Duration::from_secs(4));
        let salida = Salida::por(Some("lo0".to_owned()));
        assert!(salida.pedir(web, &[]).await.is_err());
        // Por este hablan los servidores de herramientas del asistente.
        let cifrado = salida.cifrado().expect("cliente");
        for a in [web, "https://1.0.0.1/a"] {
            assert!(cifrado.post(a).body("{}").send().await.is_err());
        }
        assert!(cifrado.get("http://example.org/a").send().await.is_err());
        for red in [
            salida.transporte(plazo),
            ReqwestTransport::new(plazo, None).with_interface(salida.interfaz()),
        ] {
            assert!(red.get(Request::get(web, Vec::new())).await.is_err());
            let escrita = Request::get("https://1.0.0.1/a", Vec::new());
            assert!(red.get_no_redirect(escrita).await.is_err());
        }
        let nada = std::env::temp_dir().join(format!("undaload-fugas-{}", std::process::id()));
        let lista = crate::rastreadores::renovar(&nada, web, &salida).await;
        assert!(lista.is_err());
        // El intermediario de `freshclam`, con un nombre y con una dirección.
        let nombres = Arc::new(salida.transporte(plazo));
        let paso = Arc::new(Paso::nuevo(true));
        let tunel = tunel::abrir(nombres, PoliticaRed::PRODUCCION, paso, salida.interfaz())
            .await
            .expect("intermediario");
        for a in ["example.org:443", "1.0.0.1:443"] {
            let mut c = TcpStream::connect(tunel.donde()).await.expect("conectar");
            let pide = tunel.con_clave(&format!("CONNECT {a} HTTP/1.1\r\n\r\n"));
            c.write_all(pide.as_bytes()).await.expect("pedir");
            let mut dice = String::new();
            c.read_to_string(&mut dice).await.expect("contesta");
            assert!(dice.starts_with("HTTP/1.1 502"), "{dice}");
        }
        let vistas = std::fs::read_to_string(apuntes).expect("apuntes");
        println!("{vistas}");
        let nuestro = format!("SIN-ATAR connect 127.0.0.1 {}", tunel.puerto());
        let sueltas: Vec<&str> = vistas
            .lines()
            .filter(|l| !l.starts_with("lo0 ") && *l != nuestro)
            .collect();
        assert!(sueltas.is_empty(), "{sueltas:#?}");
        for a in ["lo0 connect 1.1.1.1 443", "lo0 connect 1.0.0.1 443"] {
            assert!(vistas.lines().any(|l| l == a), "se ha intentado: {a}");
        }
    }

    /// Con la VPN elegida y caída no se prueba por otro sitio.
    #[tokio::test]
    async fn sin_la_interfaz_elegida_no_sale_nada() {
        let salida = Salida::por(Some("utun-que-no-existe".to_owned()));
        let cliente = salida
            .aplicar(reqwest::Client::builder().timeout(Duration::from_secs(5)))
            .build();
        // Según el sistema, falla al crearlo o al conectar.
        if let Ok(cliente) = cliente {
            assert!(cliente.get("https://example.com").send().await.is_err());
        }
        salida.elegir(Some("  ".to_owned()));
        assert_eq!(salida.interfaz(), None);
    }

    /// Lo que se le dice a un programa de este Mac no acaba en otro sitio porque él lo mande.
    #[tokio::test]
    async fn el_cliente_de_este_mac_no_sigue_saltos() {
        use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
        let fuera = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let suyo = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let (a, de) = (fuera.local_addr().unwrap(), suyo.local_addr().unwrap());
        let servidor = tokio::spawn(async move {
            let (mut c, _) = suyo.accept().await.unwrap();
            let mut pedido = [0; 1024];
            let _ = c.read(&mut pedido).await;
            let salto =
                format!("HTTP/1.1 302 Found\r\nLocation: http://{a}/\r\nContent-Length: 0\r\n\r\n");
            c.write_all(salto.as_bytes()).await.unwrap();
        });
        let r = a_este_mac()
            .unwrap()
            .get(format!("http://{de}/"))
            .send()
            .await
            .unwrap();
        assert_eq!(r.status().as_u16(), 302);
        servidor.await.unwrap();
        let llega = tokio::time::timeout(std::time::Duration::from_millis(200), fuera.accept());
        assert!(llega.await.is_err(), "ha seguido el salto");
    }
}
