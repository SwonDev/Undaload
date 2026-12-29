//! Tor por la interfaz que ha elegido la persona.
//!
//! Arti abre sus conexiones por donde diga el sistema: con una VPN elegida saldría por fuera de ella, y con la
//! VPN caída seguiría saliendo. Aquí cada una se ata a la interfaz, y al elegir otra se cortan en el acto: Arti
//! vuelve a entrar solo por la nueva.

use std::io;
use std::net::SocketAddr;
use std::pin::Pin;
use std::task::{Context, Poll};

use futures::io::{AsyncRead, AsyncWrite};
use futures::stream;
use tokio::sync::watch;
use tor_rtcompat::{
    CompoundRuntime, NetStreamListener, NetStreamProvider, PreferredRuntime, RuntimeSubstExt as _,
    StreamOps,
};

use crate::net::conectar_por;

/// La interfaz elegida en cada momento; `None` es cualquiera.
pub type Donde = watch::Receiver<Option<String>>;

/// Lo que necesita Arti para andar, con sus conexiones atadas.
pub type Motor = CompoundRuntime<
    PreferredRuntime,
    PreferredRuntime,
    PreferredRuntime,
    Atada,
    PreferredRuntime,
    PreferredRuntime,
    PreferredRuntime,
>;

/// El motor de Tor que sale por `donde`.
///
/// # Errors
/// Fuera de un motor asíncrono.
pub fn motor(donde: Donde) -> io::Result<Motor> {
    let normal = PreferredRuntime::current()?;
    let atada = Atada {
        normal: normal.clone(),
        donde,
    };
    Ok(normal.with_tcp_provider(atada))
}

/// Siempre cualquiera, para quien no tiene ajustes que mirar.
#[must_use]
pub fn cualquiera() -> Donde {
    watch::channel(None).1
}

/// Abre las conexiones de Tor.
#[derive(Clone)]
pub struct Atada {
    normal: PreferredRuntime,
    donde: Donde,
}

type DeSiempre = <PreferredRuntime as NetStreamProvider>::Stream;

#[async_trait::async_trait]
impl NetStreamProvider for Atada {
    type Stream = Hilo;
    type Listener = Ninguno;
    type ConnectOptions = <PreferredRuntime as NetStreamProvider>::ConnectOptions;
    type ListenOptions = <PreferredRuntime as NetStreamProvider>::ListenOptions;

    async fn connect(&self, a: &SocketAddr, opciones: &Self::ConnectOptions) -> io::Result<Hilo> {
        let de = self.donde.borrow().clone();
        let (mut mira, era) = (self.donde.clone(), de.clone());
        let mut caduca: Caduca = Box::pin(async move {
            if mira.wait_for(|ahora| *ahora != era).await.is_err() {
                // Sin nadie que pueda cambiarla, no cambia.
                std::future::pending::<()>().await;
            }
        });
        let abrir = async {
            match de.as_deref() {
                None => self.normal.connect(a, opciones).await,
                por => conectar_por(*a, por).await.map(DeSiempre::from),
            }
        };
        let hilo = tokio::select! {
            biased;
            () = &mut caduca => return Err(otra_red()),
            hilo = abrir => hilo?,
        };
        Ok(Hilo {
            hilo,
            caduca,
            donde: self.donde.clone(),
            de,
        })
    }

    async fn listen(&self, _: &SocketAddr, _: &Self::ListenOptions) -> io::Result<Ninguno> {
        // Ni buscar ni ofrecer una carpeta abren puertos: todo lo llama este Mac.
        Err(io::ErrorKind::Unsupported.into())
    }
}

type Caduca = Pin<Box<dyn Future<Output = ()> + Send + Sync>>;

fn otra_red() -> io::Error {
    io::Error::new(io::ErrorKind::ConnectionAborted, "se ha elegido otra red")
}

/// Una conexión que se corta en cuanto se elige otra red.
pub struct Hilo {
    hilo: DeSiempre,
    /// Despierta a quien esté leyendo.
    caduca: Caduca,
    donde: Donde,
    de: Option<String>,
}

impl Hilo {
    fn vale(&self) -> io::Result<()> {
        if *self.donde.borrow() == self.de {
            Ok(())
        } else {
            Err(otra_red())
        }
    }
}

impl AsyncRead for Hilo {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        en: &mut [u8],
    ) -> Poll<io::Result<usize>> {
        self.vale()?;
        if self.caduca.as_mut().poll(cx).is_ready() {
            return Poll::Ready(Err(otra_red()));
        }
        Pin::new(&mut self.hilo).poll_read(cx, en)
    }
}

impl AsyncWrite for Hilo {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        que: &[u8],
    ) -> Poll<io::Result<usize>> {
        self.vale()?;
        Pin::new(&mut self.hilo).poll_write(cx, que)
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.hilo).poll_flush(cx)
    }

    fn poll_close(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.hilo).poll_close(cx)
    }
}

impl StreamOps for Hilo {
    fn set_tcp_notsent_lowat(&self, bytes: u32) -> io::Result<()> {
        self.hilo.set_tcp_notsent_lowat(bytes)
    }

    fn new_handle(&self) -> Box<dyn StreamOps + Send + Unpin> {
        self.hilo.new_handle()
    }
}

/// No se escucha nunca.
pub enum Ninguno {}

impl NetStreamListener for Ninguno {
    type Stream = Hilo;
    type Incoming = stream::Empty<io::Result<(Hilo, SocketAddr)>>;

    fn incoming(self) -> Self::Incoming {
        match self {}
    }

    fn local_addr(&self) -> io::Result<SocketAddr> {
        match *self {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures::AsyncReadExt as _;
    use std::time::Duration;

    #[tokio::test]
    async fn tor_va_por_la_interfaz_elegida_o_no_va_y_se_corta_al_cambiarla() {
        let escucha = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("puerto");
        let a = escucha.local_addr().expect("dirección");
        let (elige, donde) = watch::channel(Some("utun-que-no-existe".to_owned()));
        let motor = motor(donde).expect("motor");
        assert!(motor.connect(&a, &Default::default()).await.is_err());
        for otra in [Some("lo0".to_owned()), None] {
            elige.send_replace(otra.clone());
            let mut hilo = motor
                .connect(&a, &Default::default())
                .await
                .expect("por ella sí");
            let espera = tokio::spawn(async move { hilo.read(&mut [0; 8]).await });
            tokio::time::sleep(Duration::from_millis(50)).await;
            // Volver a poner la misma no corta nada.
            elige.send_replace(otra);
            tokio::time::sleep(Duration::from_millis(50)).await;
            assert!(!espera.is_finished());
            elige.send_replace(Some("utun9".to_owned()));
            let fin = tokio::time::timeout(Duration::from_secs(2), espera).await;
            assert!(fin.expect("se corta").expect("tarea").is_err());
        }
    }

    /// Tor entrando de verdad, con `lo0` de VPN y cada conexión apuntada desde fuera del programa: prueba con sus
    /// servidores uno tras otro y ninguna va suelta.
    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "la lanza scripts/banco/fugas.sh, que apunta las conexiones"]
    async fn con_una_interfaz_tor_no_sale_por_otra() {
        let apuntes = std::env::var_os("UNDALOAD_FUGAS").expect("lánzala con fugas.sh");
        let carpeta =
            std::env::temp_dir().join(format!("undaload-fugas-tor-{}", std::process::id()));
        let (_elige, donde) = watch::channel(Some("lo0".to_owned()));
        let tor = crate::RedPrivada::nueva(&carpeta).por(donde);
        let entra = tokio::time::timeout(Duration::from_secs(8), tor.encender(|_| {})).await;
        assert!(!matches!(entra, Ok(Ok(()))));
        tor.apagar();
        let _ = std::fs::remove_dir_all(&carpeta);
        let vistas = std::fs::read_to_string(apuntes).expect("Tor lo ha intentado");
        println!("{vistas}");
        assert!(vistas.lines().any(|l| l.starts_with("lo0 connect ")));
        let sueltas: Vec<&str> = vistas.lines().filter(|l| !l.starts_with("lo0 ")).collect();
        assert!(sueltas.is_empty(), "{sueltas:#?}");
    }

    /// Lo mismo con un proxy: Tor va por dentro de él, y con él caído no va por ningún otro sitio.
    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "la lanza scripts/banco/fugas.sh, que apunta las conexiones"]
    async fn con_un_proxy_tor_va_por_dentro_y_no_sale_por_otra() {
        use crate::net::proxy::{self, Clase, pruebas};
        let apuntes = std::env::var_os("UNDALOAD_FUGAS").expect("lánzala con fugas.sh");
        for caido in [false, true] {
            let antes = std::fs::read_to_string(&apuntes).unwrap_or_default().len();
            let suyo = pruebas::DeMentira::abrir(pruebas::Como::NoDeja, |_| None).await;
            let por = proxy::poner(suyo.como(Clase::Socks5, None), None);
            let puerto = suyo.puerto;
            let suyo = (!caido).then_some(suyo);
            let carpeta = std::env::temp_dir().join(format!(
                "undaload-fugas-tor-proxy-{}-{caido}",
                std::process::id()
            ));
            let (_elige, donde) = watch::channel(Some(por.clone()));
            let tor = crate::RedPrivada::nueva(&carpeta).por(donde);
            let entra = tokio::time::timeout(Duration::from_secs(8), tor.encender(|_| {})).await;
            assert!(!matches!(entra, Ok(Ok(()))));
            tor.apagar();
            let _ = std::fs::remove_dir_all(&carpeta);
            let vistas =
                std::fs::read_to_string(&apuntes).expect("Tor lo ha intentado")[antes..].to_owned();
            let nuestra = format!("SIN-ATAR connect 127.0.0.1 {puerto}");
            let sueltas: Vec<&str> = vistas.lines().filter(|l| *l != nuestra).collect();
            assert!(!vistas.is_empty(), "se ha intentado");
            assert!(sueltas.is_empty(), "caído: {caido}. {sueltas:#?}");
            if let Some(suyo) = suyo {
                assert!(!suyo.pedidos().is_empty(), "Tor se lo pide al proxy");
            }
            proxy::quitar(&por);
        }
    }

    /// Tor de verdad: sin nada elegido, por la interfaz de `UNDALOAD_INTERFAZ` y cambiando a ella en marcha.
    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "usa la red Tor; UNDALOAD_INTERFAZ es la de salida de este Mac"]
    async fn en_vivo_tor_va_por_la_interfaz_y_vuelve_a_entrar_al_cambiarla() {
        use crate::net::{HttpTransport as _, Request};
        let cual = std::env::var("UNDALOAD_INTERFAZ").expect("UNDALOAD_INTERFAZ");
        let carpeta =
            std::env::temp_dir().join(format!("undaload-tor-atado-{}", std::process::id()));
        let (elige, donde) = watch::channel(None);
        let tor = crate::RedPrivada::nueva(&carpeta).por(donde);
        let pide = async |etiqueta: &str| {
            let desde = std::time::Instant::now();
            let red = tor.transporte_aislado(etiqueta, Duration::from_secs(60));
            let r = red
                .get(Request::get("https://check.torproject.org/api/ip", vec![]))
                .await;
            println!(
                "{etiqueta}: {:?} en {:.1?}",
                r.as_ref().map(|r| r.status),
                desde.elapsed()
            );
            r.is_ok_and(|r| r.body_text().contains("\"IsTor\":true"))
        };
        tor.encender(|_| {}).await.expect("entra sin nada elegido");
        assert!(pide("sin elegir").await);
        elige.send_replace(Some(cual));
        assert!(pide("al cambiar en marcha").await);
        elige.send_replace(Some("utun-que-no-existe".to_owned()));
        assert!(!pide("con la vpn caida").await);
        elige.send_replace(std::env::var("UNDALOAD_INTERFAZ").ok());
        assert!(pide("al volver").await);
        tor.apagar();
        tor.encender(|_| {})
            .await
            .expect("entra atado desde el principio");
        assert!(pide("atado desde el principio").await);
        tor.apagar();
        let _ = std::fs::remove_dir_all(&carpeta);
    }
}
