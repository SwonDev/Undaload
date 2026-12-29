//! Salida a Internet de los programas de vídeo: un intermediario que solo escucha en este equipo.
//!
//! `yt-dlp` resuelve nombres y sigue redirecciones por su cuenta, así que comprobar la primera
//! dirección no basta: una página puede mandarlo después al router o a otro equipo de casa. Aquí
//! se comprueba cada conexión y se usa la misma IP que se ha comprobado.
//!
//! Pide una clave, nueva cada vez que se abre: sin ella, cualquier otro programa de este Mac saldría a Internet por
//! la VPN de la persona. Se la damos a cada uno sin escribirla en sus argumentos, que los ve cualquiera con `ps`.
//!
//! También sirve a `freshclam`, que tampoco sabe atarse a una interfaz: con una VPN elegida sale por aquí.
//!
//! Como todo pasa por aquí, aquí se cumplen también el límite de velocidad y la VPN: al elegir una se
//! corta en el acto, sin esperar a que el programa acabe de cerrarse.

use std::net::SocketAddr;
use std::num::NonZeroU32;
use std::path::Path;
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::watch;
use tokio_util::sync::CancellationToken;
use undaload_sources::net::{HttpTransport, ReqwestTransport};

use crate::camino::Flujo;
use crate::directa::{LimitadorBajada, PoliticaRed, esperar_turno};
use crate::linea::Linea;
use crate::por_tor::{self, Tor};

/// Cabeceras más largas no son de un programa que se porte bien.
const MAX_CABECERAS: usize = 64 * 1024;
const ESPERA: Duration = Duration::from_secs(20);
const PROHIBIDO: &str = "403 Forbidden";
const SIN_CONEXION: &str = "502 Bad Gateway";
const MAL_PEDIDO: &str = "400 Bad Request";
const SIN_CLAVE: &str =
    "407 Proxy Authentication Required\r\nProxy-Authenticate: Basic realm=\"Undaload\"";
/// Quién dicen ser los programas que lo usan.
pub(crate) const USUARIO: &str = "undaload";

/// Lo que deja pasar el intermediario.
pub(crate) struct Paso {
    abierto: watch::Sender<bool>,
    limite: Mutex<Option<NonZeroU32>>,
    limitador: Mutex<LimitadorBajada>,
    /// Quien mira que no se llene la línea.
    linea: OnceLock<Linea>,
}

impl Paso {
    pub(crate) fn nuevo(abierto: bool) -> Self {
        Self {
            abierto: watch::Sender::new(abierto),
            limite: Mutex::default(),
            limitador: Mutex::new(LimitadorBajada::nuevo()),
            linea: OnceLock::new(),
        }
    }

    /// Con quien mira que no se llene la línea. Solo cuenta el primero.
    pub(crate) fn con_linea(&self, linea: Linea) {
        let _ = self.linea.set(linea);
    }

    /// Lo abre o lo cierra. Al cerrarlo se cortan las conexiones que haya.
    pub(crate) fn abrir(&self, abierto: bool) {
        self.abierto.send_replace(abierto);
    }

    /// Lo que puede entrar entre todas las conexiones, en bytes por segundo.
    pub(crate) fn limitar(&self, bajada: Option<NonZeroU32>) {
        *self.limite.lock().unwrap_or_else(PoisonError::into_inner) = bajada;
    }

    fn limite(&self) -> Option<NonZeroU32> {
        *self.limite.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// El intermediario abierto: dónde escucha y con qué deja pasar.
#[derive(Clone)]
pub(crate) struct Tunel {
    donde: SocketAddr,
    clave: Arc<str>,
}

impl std::fmt::Debug for Tunel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Tunel({})", self.donde)
    }
}

impl Tunel {
    #[cfg(test)]
    pub(crate) fn donde(&self) -> SocketAddr {
        self.donde
    }

    /// La petición, con la clave puesta.
    #[cfg(test)]
    pub(crate) fn con_clave(&self, peticion: &str) -> String {
        use base64::Engine as _;
        let credencial = format!("{USUARIO}:{}", self.clave);
        let credencial = base64::engine::general_purpose::STANDARD.encode(credencial);
        let (primera, resto) = peticion.split_once("\r\n").expect("una petición");
        format!("{primera}\r\nProxy-Authorization: Basic {credencial}\r\n{resto}")
    }

    pub(crate) fn puerto(&self) -> u16 {
        self.donde.port()
    }

    pub(crate) fn clave(&self) -> &str {
        &self.clave
    }

    /// Como la entienden los programas, con la clave dentro: va en su entorno o en un archivo, nunca en sus argumentos.
    pub(crate) fn direccion(&self) -> String {
        format!("http://{USUARIO}:{}@{}", self.clave, self.donde)
    }

    /// Escribe en `ruta` lo que le dice a un programa por dónde salir. Solo lo lee la persona. Lo piden varios a la vez:
    /// cada uno escribe el suyo aparte, y el que ya está vale.
    pub(crate) fn apuntar(
        &self,
        ruta: &Path,
        como: impl FnOnce(&str) -> String,
    ) -> crate::Result<()> {
        use std::io::Write as _;
        use std::os::unix::fs::OpenOptionsExt as _;
        let dicho = como(&self.direccion());
        if std::fs::read_to_string(ruta).is_ok_and(|hay| hay == dicho) {
            return Ok(());
        }
        let aparte = ruta.with_extension(crate::emision::token_aleatorio()?);
        let mut archivo = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&aparte)?;
        archivo.write_all(dicho.as_bytes())?;
        std::fs::rename(&aparte, ruta)?;
        Ok(())
    }
}

/// Por dónde sale lo que lleva.
enum PorDonde {
    /// Por `interfaz` o por ninguna; `resolutor` pregunta los nombres por la misma.
    Red {
        resolutor: Arc<ReqwestTransport>,
        politica: PoliticaRed,
        interfaz: Option<String>,
    },
    /// Por Tor o por ningún sitio. No se pregunta ningún nombre: se le dice a él.
    Tor(Tor),
}

/// Abre el intermediario y devuelve dónde escucha. Vive lo que viva el motor asíncrono. Con `interfaz`, lo que
/// lleva sale por ella o no sale; `resolutor` tiene que preguntar los nombres por la misma.
pub(crate) async fn abrir(
    resolutor: Arc<ReqwestTransport>,
    politica: PoliticaRed,
    paso: Arc<Paso>,
    interfaz: Option<String>,
) -> std::io::Result<Tunel> {
    let nunca = CancellationToken::new();
    abrir_hasta(nunca, resolutor, politica, paso, interfaz).await
}

/// Como [`abrir`], hasta que se cancele `corte`: entonces deja de escuchar y corta lo que lleve.
pub(crate) async fn abrir_hasta(
    corte: CancellationToken,
    resolutor: Arc<ReqwestTransport>,
    politica: PoliticaRed,
    paso: Arc<Paso>,
    interfaz: Option<String>,
) -> std::io::Result<Tunel> {
    let por = PorDonde::Red {
        resolutor,
        politica,
        interfaz,
    };
    abrir_por(corte, por, paso).await
}

/// Uno que lleva a Tor, y solo a él. Solo pasa lo cifrado, salvo a un servicio de Tor.
pub(crate) async fn abrir_por_tor(tor: Tor, paso: Arc<Paso>) -> std::io::Result<Tunel> {
    abrir_por(CancellationToken::new(), PorDonde::Tor(tor), paso).await
}

async fn abrir_por(
    corte: CancellationToken,
    por: PorDonde,
    paso: Arc<Paso>,
) -> std::io::Result<Tunel> {
    let escucha = TcpListener::bind("127.0.0.1:0").await?;
    let clave = crate::emision::token_aleatorio().map_err(std::io::Error::other)?;
    let tunel = Tunel {
        donde: escucha.local_addr()?,
        clave: clave.into(),
    };
    let clave = tunel.clave.clone();
    let por = Arc::new(por);
    tokio::spawn(async move {
        loop {
            let llega = tokio::select! {
                biased;
                () = corte.cancelled() => return,
                llega = escucha.accept() => llega,
            };
            let Ok((cliente, _)) = llega else {
                // Sin descriptores libres `accept` falla al momento: se espera a que haya.
                tokio::time::sleep(Duration::from_millis(200)).await;
                continue;
            };
            let (por, paso) = (por.clone(), paso.clone());
            let (clave, corte) = (clave.clone(), corte.clone());
            tokio::spawn(async move {
                let mut abierto = paso.abierto.subscribe();
                tokio::select! {
                    biased;
                    () = corte.cancelled() => {}
                    _ = abierto.wait_for(|abierto| !abierto) => {}
                    () = atender(cliente, &clave, &por, &paso) => {}
                }
            });
        }
    });
    Ok(tunel)
}

/// Un paso a un solo sitio, para un programa que no sabe usar un intermediario: dónde escucha, y la tarea que lo
/// tiene abierto.
pub(crate) async fn hasta(
    servidor: &str,
    puerto: u16,
    resolutor: Arc<ReqwestTransport>,
    politica: PoliticaRed,
    paso: Arc<Paso>,
) -> crate::Result<(u16, tokio::task::JoinHandle<()>)> {
    let pedido = Pedido {
        servidor: servidor.trim_matches(['[', ']']).to_ascii_lowercase(),
        puerto,
        reenviar: None,
    };
    // Antes de abrir nada se sabe si se puede llegar: quien lo usa no entendería el porqué.
    let primera = conectar(&pedido, &resolutor, politica, None).await;
    let primera = primera.map_err(|no| match no {
        PROHIBIDO => "Esa dirección es de una red local o privada",
        _ => "Esa dirección no contesta: mira que esté bien escrita o prueba más tarde",
    })?;
    let escucha = TcpListener::bind("127.0.0.1:0").await?;
    let local = escucha.local_addr()?.port();
    let tarea = tokio::spawn(async move {
        let mut abierto = paso.abierto.subscribe();
        let sirve = async {
            // Un programa, una conexión.
            if let Ok((cliente, _)) = escucha.accept().await {
                cruzar(cliente, primera, &paso).await;
            }
        };
        tokio::select! {
            biased;
            _ = abierto.wait_for(|abierto| !abierto) => {}
            () = sirve => {}
        }
    });
    Ok((local, tarea))
}

async fn atender(mut cliente: TcpStream, clave: &str, por: &PorDonde, paso: &Paso) {
    let Ok(Some((cabeceras, resto))) =
        tokio::time::timeout(ESPERA, leer_cabeceras(&mut cliente)).await
    else {
        return;
    };
    let suya = crate::camino::credencial(&cabeceras).is_some_and(|(_, suya)| suya == clave);
    let fin = match Pedido::leer(&cabeceras) {
        // Antes de mirar adónde quiere ir: a quien no la trae no se le dice nada más.
        _ if !suya => Err(SIN_CLAVE),
        Some(pedido) => por
            .conectar(&pedido)
            .await
            .map(|servidor| (pedido, servidor)),
        None => Err(MAL_PEDIDO),
    };
    let (pedido, mut servidor) = match fin {
        Ok(fin) => fin,
        Err(estado) => {
            let respuesta =
                format!("HTTP/1.1 {estado}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
            let _ = cliente.write_all(respuesta.as_bytes()).await;
            return;
        }
    };
    let listo = match &pedido.reenviar {
        Some(cabeceras) => servidor.write_all(cabeceras.as_bytes()).await,
        None => {
            cliente
                .write_all(b"HTTP/1.1 200 Connection established\r\n\r\n")
                .await
        }
    };
    if listo.is_err() {
        return;
    }
    let mut resto = resto;
    if matches!(por, PorDonde::Tor(_))
        && pedido.reenviar.is_none()
        && !por_tor::es_onion(&pedido.servidor)
    {
        // Quien pide un túnel puede mandar por él lo que quiera. Lo que no empiece como un saludo de TLS no va cifrado.
        if resto.is_empty() {
            let mut primero = vec![0_u8; 16 * 1024];
            let Ok(Ok(n)) = tokio::time::timeout(ESPERA, cliente.read(&mut primero)).await else {
                return;
            };
            primero.truncate(n);
            resto = primero;
        }
        if resto.first() != Some(&crate::camino::TLS) {
            return;
        }
    }
    let sale = async {
        servidor.write_all(&resto).await?;
        // Una conexión de Tor guarda lo que se le escribe hasta que se le dice que lo mande.
        servidor.flush().await
    };
    if sale.await.is_ok() {
        cruzar(cliente, servidor, paso).await;
    }
}

impl PorDonde {
    async fn conectar(&self, pedido: &Pedido) -> Result<Box<dyn Flujo>, &'static str> {
        let tor = match self {
            Self::Red {
                resolutor,
                politica,
                interfaz,
            } => {
                let c = conectar(pedido, resolutor, *politica, interfaz.as_deref()).await?;
                return Ok(Box::new(c));
            }
            Self::Tor(tor) => tor,
        };
        let escrito = if pedido.servidor.contains(':') {
            format!("https://[{}]/", pedido.servidor)
        } else {
            format!("https://{}/", pedido.servidor)
        };
        let en_claro = pedido.reenviar.is_some() && !por_tor::es_onion(&pedido.servidor);
        if en_claro || undaload_sources::net::url_es_local(&escrito) {
            return Err(PROHIBIDO);
        }
        let abre = tor.abrir(&pedido.servidor, pedido.puerto);
        abre.await.map_err(|_| SIN_CONEXION)
    }
}

/// Lleva lo de cada lado al otro hasta que acaban los dos. Lo que llega de fuera, al ritmo permitido.
async fn cruzar(mut cliente: TcpStream, servidor: impl Flujo, paso: &Paso) {
    let (mut del_cliente, mut al_cliente) = cliente.split();
    let (mut del_servidor, mut al_servidor) = tokio::io::split(servidor);
    let sube = async {
        tokio::io::copy(&mut del_cliente, &mut al_servidor).await?;
        al_servidor.shutdown().await
    };
    let baja = async {
        let mut trozo = vec![0_u8; 16 * 1024];
        loop {
            let n = del_servidor.read(&mut trozo).await?;
            if n == 0 {
                return al_cliente.shutdown().await;
            }
            al_cliente.write_all(&trozo[..n]).await?;
            let espera = esperar_turno(&paso.limitador, n as u64, || paso.limite()).await;
            if let Some(linea) = paso.linea.get() {
                linea.pasar(n as u64, espera).await;
            }
        }
    };
    let _ = tokio::try_join!(sube, baja);
}

/// Lee hasta la línea en blanco; devuelve también lo que haya llegado detrás.
pub(crate) async fn leer_cabeceras(cliente: &mut TcpStream) -> Option<(String, Vec<u8>)> {
    let mut leido = Vec::new();
    let mut trozo = [0_u8; 4096];
    loop {
        let n = cliente.read(&mut trozo).await.ok().filter(|n| *n > 0)?;
        leido.extend_from_slice(&trozo[..n]);
        if let Some(fin) = leido.windows(4).position(|v| v == b"\r\n\r\n") {
            let resto = leido.split_off(fin + 4);
            return Some((String::from_utf8(leido).ok()?, resto));
        }
        if leido.len() > MAX_CABECERAS {
            return None;
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
struct Pedido {
    servidor: String,
    puerto: u16,
    /// Cabeceras que se mandan al servidor; ninguna si el programa cifra de extremo a extremo.
    reenviar: Option<String>,
}

impl Pedido {
    fn leer(cabeceras: &str) -> Option<Self> {
        let mut lineas = cabeceras.trim_end().split("\r\n");
        let mut primera = lineas.next()?.split(' ');
        let (metodo, destino, version) = (primera.next()?, primera.next()?, primera.next()?);
        let limpio = |s: &str| {
            s.trim_start_matches('[')
                .trim_end_matches(']')
                .to_ascii_lowercase()
        };
        if metodo == "CONNECT" {
            let (servidor, puerto) = destino.rsplit_once(':')?;
            return Some(Self {
                servidor: limpio(servidor),
                puerto: puerto.parse().ok()?,
                reenviar: None,
            });
        }
        let url = reqwest::Url::parse(destino).ok()?;
        if url.scheme() != "http" {
            return None;
        }
        let ruta = url.query().map_or_else(
            || url.path().to_owned(),
            |consulta| format!("{}?{consulta}", url.path()),
        );
        let mut reenviar = format!("{metodo} {ruta} {version}\r\n");
        for linea in lineas {
            let nombre = linea.split(':').next().unwrap_or_default();
            // Cada conexión lleva una sola petición: la siguiente puede ir a otro servidor.
            if !["connection", "proxy-connection", "proxy-authorization"]
                .contains(&nombre.trim().to_ascii_lowercase().as_str())
            {
                reenviar.push_str(linea);
                reenviar.push_str("\r\n");
            }
        }
        reenviar.push_str("Connection: close\r\n\r\n");
        Some(Self {
            servidor: limpio(url.host_str()?),
            puerto: url.port_or_known_default()?,
            reenviar: Some(reenviar),
        })
    }
}

async fn conectar(
    pedido: &Pedido,
    resolutor: &ReqwestTransport,
    politica: PoliticaRed,
    interfaz: Option<&str>,
) -> Result<TcpStream, &'static str> {
    let abrir = async {
        if politica.es_servidor_de_pruebas(&pedido.servidor) {
            return TcpStream::connect((pedido.servidor.as_str(), pedido.puerto))
                .await
                .map_err(|_| SIN_CONEXION);
        }
        let ip = resolutor
            .resolver_y_verificar_publico(&pedido.servidor, pedido.puerto)
            .await
            .map_err(|e| {
                let motivo = e.to_string();
                if motivo.contains("local") || motivo.contains("privada") {
                    PROHIBIDO
                } else {
                    SIN_CONEXION
                }
            })?
            .ok_or(PROHIBIDO)?;
        undaload_sources::net::conectar_por(ip, interfaz)
            .await
            .map_err(|_| SIN_CONEXION)
    };
    tokio::time::timeout(ESPERA, abrir)
        .await
        .unwrap_or(Err(SIN_CONEXION))
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn preguntar(tunel: &Tunel, peticion: &str) -> String {
        preguntar_tal_cual(tunel, &tunel.con_clave(peticion)).await
    }

    async fn preguntar_tal_cual(tunel: &Tunel, peticion: &str) -> String {
        let mut c = TcpStream::connect(tunel.donde()).await.expect("conectar");
        c.write_all(peticion.as_bytes()).await.expect("escribir");
        let mut leido = Vec::new();
        let _ = c.read_to_end(&mut leido).await;
        String::from_utf8_lossy(&leido).into_owned()
    }

    fn resolutor() -> Arc<ReqwestTransport> {
        Arc::new(ReqwestTransport::new(Duration::from_secs(5), None))
    }

    #[tokio::test]
    async fn no_deja_llegar_a_la_red_de_casa() {
        let tunel = abrir(
            resolutor(),
            PoliticaRed::PRODUCCION,
            Arc::new(Paso::nuevo(true)),
            None,
        )
        .await
        .expect("abrir");
        for peticion in [
            "CONNECT 192.168.1.1:443 HTTP/1.1\r\n\r\n",
            "CONNECT localhost:80 HTTP/1.1\r\n\r\n",
            "CONNECT [::1]:443 HTTP/1.1\r\n\r\n",
            "GET http://127.0.0.1:9/a HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n",
            "GET http://169.254.169.254/latest HTTP/1.1\r\n\r\n",
        ] {
            let respuesta = preguntar(&tunel, peticion).await;
            assert!(
                respuesta.starts_with("HTTP/1.1 403"),
                "{peticion}{respuesta}"
            );
        }
        for peticion in [
            "GET /a HTTP/1.1\r\n\r\n",
            "GET ftp://example.com/a HTTP/1.1\r\n\r\n",
        ] {
            let respuesta = preguntar(&tunel, peticion).await;
            assert!(
                respuesta.starts_with("HTTP/1.1 400"),
                "{peticion}{respuesta}"
            );
        }
    }

    /// Otro programa de este Mac saldría por la VPN de la persona. Sin la clave no se conecta con nadie ni se dice si se
    /// podría.
    #[tokio::test]
    async fn sin_la_clave_no_sale_nadie() {
        let servidor = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let puerto = servidor.local_addr().expect("puerto").port();
        let abre = || {
            abrir(
                resolutor(),
                PoliticaRed::PRUEBAS_LOCAL,
                Arc::new(Paso::nuevo(true)),
                None,
            )
        };
        let (tunel, otro) = (abre().await.expect("uno"), abre().await.expect("otro"));
        assert_ne!(tunel.clave(), otro.clave(), "una nueva cada vez");
        let pide = format!("CONNECT 127.0.0.1:{puerto} HTTP/1.1\r\n\r\n");
        for sin in [
            pide.clone(),
            otro.con_clave(&pide),
            format!("GET http://127.0.0.1:{puerto}/ HTTP/1.1\r\n\r\n"),
            "GET / HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n".to_owned(),
            "CONNECT 192.168.1.1:443 HTTP/1.1\r\n\r\n".to_owned(),
        ] {
            let dice = preguntar_tal_cual(&tunel, &sin).await;
            assert!(dice.starts_with("HTTP/1.1 407"), "{sin}{dice}");
            // Es lo que espera ffmpeg para volver con ella.
            assert!(dice.contains("Proxy-Authenticate: Basic "), "{dice}");
        }
        let llama = tokio::time::timeout(Duration::from_millis(200), servidor.accept()).await;
        assert!(llama.is_err(), "se ha conectado sin la clave");
        assert!(!format!("{tunel:?}").contains(tunel.clave()));
    }

    /// Un programa que está bajando se queda sin red en cuanto se cierra el paso, y mientras está abierto
    /// no baja más de lo que se le deja.
    #[tokio::test]
    async fn se_corta_al_cerrarlo_y_respeta_su_limite() {
        let servidor = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let puerto = servidor.local_addr().expect("puerto").port();
        tokio::spawn(async move {
            while let Ok((mut s, _)) = servidor.accept().await {
                tokio::spawn(async move { while s.write_all(&[7; 8192]).await.is_ok() {} });
            }
        });
        let paso = Arc::new(Paso::nuevo(true));
        paso.limitar(NonZeroU32::new(200_000));
        let tunel = abrir(resolutor(), PoliticaRed::PRUEBAS_LOCAL, paso.clone(), None)
            .await
            .expect("abrir");
        let pedido = tunel.con_clave(&format!("CONNECT 127.0.0.1:{puerto} HTTP/1.1\r\n\r\n"));
        let (mut uno, mut dos) = (
            TcpStream::connect(tunel.donde()).await.expect("uno"),
            TcpStream::connect(tunel.donde()).await.expect("dos"),
        );
        for c in [&mut uno, &mut dos] {
            c.write_all(pedido.as_bytes()).await.expect("pedir");
        }
        let leer = async |c: &mut TcpStream, cuanto| {
            let (mut leido, mut trozo) = (0, vec![0; 32 * 1024]);
            let fin = tokio::time::Instant::now() + Duration::from_millis(cuanto);
            while let Ok(Ok(n)) = tokio::time::timeout_at(fin, c.read(&mut trozo)).await {
                if n == 0 {
                    return (leido, true);
                }
                leido += n;
            }
            (leido, false)
        };
        let ((a, _), (b, _)) = tokio::join!(leer(&mut uno, 2_000), leer(&mut dos, 2_000));
        let entre_las_dos = a + b;
        assert!(
            (250_000..=520_000).contains(&entre_las_dos),
            "{entre_las_dos} en dos segundos"
        );
        paso.abrir(false);
        let (mas, cortada) = leer(&mut uno, 1_000).await;
        assert!(cortada && mas < 100_000, "{mas} después de cerrar");
        assert!(
            preguntar_tal_cual(&tunel, &pedido).await.is_empty(),
            "no pasa nadie más"
        );
        paso.abrir(true);
        let mut tres = TcpStream::connect(tunel.donde()).await.expect("tres");
        tres.write_all(pedido.as_bytes()).await.expect("pedir");
        assert!(leer(&mut tres, 500).await.0 > 0, "vuelve a pasar");
    }

    #[tokio::test]
    async fn pasa_lo_permitido_sin_las_cabeceras_del_intermediario() {
        let servidor = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let puerto = servidor.local_addr().expect("puerto").port();
        let visto = tokio::spawn(async move {
            let (mut s, _) = servidor.accept().await.expect("accept");
            let (cabeceras, _) = leer_cabeceras(&mut s).await.expect("cabeceras");
            s.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 4\r\n\r\nhola")
                .await
                .expect("responder");
            cabeceras
        });
        let tunel = abrir(
            resolutor(),
            PoliticaRed::PRUEBAS_LOCAL,
            Arc::new(Paso::nuevo(true)),
            None,
        )
        .await
        .expect("abrir");
        let respuesta = preguntar(
            &tunel,
            &format!(
                "GET http://127.0.0.1:{puerto}/a?b=1 HTTP/1.1\r\nHost: x\r\n\
                 Proxy-Connection: keep-alive\r\n\r\n"
            ),
        )
        .await;
        assert!(respuesta.ends_with("hola"), "{respuesta}");
        assert_eq!(
            visto.await.expect("servidor"),
            "GET /a?b=1 HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n"
        );
    }
}
