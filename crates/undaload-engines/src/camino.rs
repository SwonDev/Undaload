//! Por donde sale el navegador: un intermediario que solo escucha en este Mac y que pide una clave.
//!
//! WebKit conecta desde un proceso suyo, así que no se le puede atar a una interfaz ni a Tor: se le dice que
//! todo pase por aquí ([`undaload_navega::dicho::Camino`]). Aquí se pregunta cada nombre por la VPN elegida, se
//! comprueba que lleve a una dirección pública y se conecta por esa misma interfaz. Por Tor el nombre va tal
//! cual. Al elegir otra red se corta lo que hubiera.
//!
//! Solo deja pasar lo cifrado. No es por lo que diga la página: mira si lo que se manda empieza como TLS.

use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::io;
use std::net::{Ipv4Addr, SocketAddr};
use std::pin::Pin;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use base64::Engine as _;
use tokio::io::{AsyncRead, AsyncReadExt as _, AsyncWrite, AsyncWriteExt as _, copy_bidirectional};
use tokio::net::{TcpListener, TcpStream};
use tokio::task::AbortHandle;
use undaload_sources::cierre::Cierre;
use undaload_sources::net::{HttpTransport as _, TransportError};
use undaload_sources::red_privada::Via;

use crate::salida::Salida;

const PLAZO: Duration = Duration::from_secs(20);
/// Por Tor se tarda más.
const PLAZO_TOR: Duration = Duration::from_secs(60);
/// Lo que vale un nombre ya preguntado: una página abre decenas de conexiones a los mismos.
const VALE: Duration = Duration::from_secs(60);
const MAX_CABECERAS: usize = 16 * 1024;
/// Con lo que empieza un saludo de TLS.
pub(crate) const TLS: u8 = 0x16;

/// Quién dice ser la sesión que solo habla con el router de casa. Ninguna otra llega a él, ni ella a otro sitio.
pub const ROUTER: &str = "router";
/// Por dónde tienen su página los routers.
const DEL_ROUTER: [u16; 4] = [80, 443, 8080, 8443];
/// Los nombres con los que algunos se llaman a sí mismos: mandan ahí a quien entra por su dirección. No se
/// preguntan a nadie, son el router.
pub const NOMBRES_DEL_ROUTER: [&str; 11] = [
    "fritz.box",
    "www.fritz.box",
    "router.asus.com",
    "asusrouter.com",
    "www.asusrouter.com",
    "tplinkwifi.net",
    "www.tplinkwifi.net",
    "tplinkmodem.net",
    "www.tplinkmodem.net",
    "livebox",
    "livebox.home",
];

/// Quién dice ser la sesión que se abre cuando Tor no puede y ya se ha avisado: nueva y vacía. Es la única que va por la
/// conexión normal; la que haya ido por Tor no sale nunca por otro sitio, que uniría lo de antes con la dirección de la
/// persona.
pub const SIN_TOR: &str = "sin-tor";

/// Con lo que empieza el nombre de la sesión de una página que la persona ha abierto por su conexión aunque el navegador vaya
/// por Tor. Detrás lleva su número, y solo vale mientras se la deje: ver [`Camino::dejar_por_la_normal`].
pub const POR_MI_CONEXION: &str = "mia-";

/// Lo que la persona ha cambiado de por dónde va Tor.
#[derive(Clone, Debug, Default)]
struct Salidas {
    /// Las veces que ha pedido una identidad nueva: lo abierto antes se corta.
    identidad: u32,
    /// Las webs de las que ha pedido otra salida, y cuántas veces.
    por_sitio: HashMap<String, u32>,
    /// Las sesiones que van por su conexión.
    mias: HashSet<String>,
}

impl Salidas {
    /// Con quién va por Tor lo que `quien` pide a ese servidor.
    fn etiqueta(&self, quien: &str, servidor: &str) -> String {
        let suya = self.por_sitio.iter().find(|(sitio, _)| {
            servidor
                .strip_suffix(sitio.as_str())
                .is_some_and(|antes| antes.is_empty() || antes.ends_with('.'))
        });
        match suya {
            Some((sitio, n)) => format!("navegador-{quien} {sitio} {n}"),
            None => format!("navegador-{quien}"),
        }
    }
}

/// Con lo que empieza el nombre de la sesión de una web que corta el operador: va por Tor aunque lo demás no. Va nueva y
/// vacía, y detrás lleva un número para que no la compartan una ventana privada y las demás.
pub const CORTADA: &str = "cortada-";

/// Una conexión, vaya por donde vaya.
pub trait Flujo: AsyncRead + AsyncWrite + Send + Unpin {}
impl<T: AsyncRead + AsyncWrite + Send + Unpin> Flujo for T {}

/// Una conexión que se está abriendo.
pub type Abriendo = Pin<Box<dyn Future<Output = io::Result<Box<dyn Flujo>>> + Send>>;

/// Conecta con un servidor por Tor. Recibe quién lo pide (cada sesión lleva sus circuitos), el nombre sin
/// resolver, el puerto y el plazo.
pub type PorTor = Arc<dyn Fn(String, String, u16, Duration) -> Abriendo + Send + Sync>;

struct Dentro {
    salida: Salida,
    /// Con ella puesta no se sale de otra manera.
    tor: Option<PorTor>,
    /// Lo que se ha decidido si Tor no puede.
    via: Option<tokio::sync::watch::Receiver<Via>>,
    salidas: tokio::sync::watch::Sender<Salidas>,
    credencial: String,
    sin_cifrar: Mutex<HashSet<String>>,
    nombres: Mutex<HashMap<(String, u16), (SocketAddr, Instant)>>,
    /// Con él puesto, al encender la búsqueda privada se corta todo y no pasa nada más.
    cierre: std::sync::OnceLock<Cierre>,
    /// Por dónde van las sesiones [`CORTADA`], si la persona lo quiere.
    rodeo: std::sync::OnceLock<PorTor>,
    /// El router de casa, mientras la persona lo tiene abierto.
    router: Mutex<Option<Ipv4Addr>>,
    /// Las webs de mentira de las pruebas están en este Mac.
    #[cfg(test)]
    de_prueba: Option<SocketAddr>,
}

/// El intermediario abierto. Al soltarlo se cierra y se corta lo que lleve.
pub struct Camino {
    puerto: u16,
    clave: String,
    dentro: Arc<Dentro>,
    tarea: AbortHandle,
}

impl std::fmt::Debug for Camino {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Camino")
            .field("puerto", &self.puerto)
            .finish_non_exhaustive()
    }
}

impl Drop for Camino {
    fn drop(&mut self) {
        self.tarea.abort();
    }
}

impl Camino {
    /// Lo abre. Con `tor`, todo va por ahí o no va; sin él, por la `salida`.
    ///
    /// # Errors
    /// Si no hay ningún puerto libre o no se puede hacer la clave.
    pub async fn abrir(salida: Salida, tor: Option<PorTor>) -> crate::Result<Self> {
        Self::abrir_con(salida, tor, None).await
    }

    /// Lo mismo, y con `via` deja ir por la `salida` a la sesión [`SIN_TOR`] mientras se siga por la normal.
    ///
    /// # Errors
    /// Los mismos.
    pub async fn abrir_con(
        salida: Salida,
        tor: Option<PorTor>,
        via: Option<tokio::sync::watch::Receiver<Via>>,
    ) -> crate::Result<Self> {
        let clave = crate::emision::token_aleatorio()?;
        Self::con(Dentro {
            salida,
            tor,
            via,
            salidas: tokio::sync::watch::Sender::default(),
            credencial: clave.clone(),
            sin_cifrar: Mutex::default(),
            nombres: Mutex::default(),
            cierre: std::sync::OnceLock::new(),
            rodeo: std::sync::OnceLock::new(),
            router: Mutex::default(),
            #[cfg(test)]
            de_prueba: None,
        })
        .await
        .map(|(puerto, dentro, tarea)| Self {
            puerto,
            clave,
            dentro,
            tarea,
        })
    }

    async fn con(dentro: Dentro) -> crate::Result<(u16, Arc<Dentro>, AbortHandle)> {
        let escucha = TcpListener::bind("127.0.0.1:0").await?;
        let puerto = escucha.local_addr()?.port();
        let dentro = Arc::new(dentro);
        let suyo = dentro.clone();
        let tarea = tokio::spawn(async move {
            // Se van con la tarea: al cerrar el camino no queda ninguna.
            let mut abiertas = tokio::task::JoinSet::new();
            loop {
                tokio::select! {
                    llega = escucha.accept() => {
                        let Ok((cliente, _)) = llega else {
                            // Sin descriptores libres falla al momento: se espera a que haya.
                            tokio::time::sleep(Duration::from_millis(200)).await;
                            continue;
                        };
                        let suyo = suyo.clone();
                        let mut cambio = suyo.salida.cambio();
                        abiertas.spawn(async move {
                            let atender = cambio.mientras(suyo.atender(cliente));
                            if let Some(cierre) = suyo.cierre.get() {
                                cierre.mientras(atender).await;
                            } else {
                                atender.await;
                            }
                        });
                    }
                    Some(_) = abiertas.join_next() => {}
                }
            }
        });
        Ok((puerto, dentro, tarea.abort_handle()))
    }

    /// Vale hasta que se encienda la búsqueda privada: lo que lleve se corta, y no pasa nada más.
    #[must_use]
    pub fn hasta_lo_privado(self, cierre: Option<Cierre>) -> Self {
        if let Some(cierre) = cierre {
            let _ = self.dentro.cierre.set(cierre);
        }
        self
    }

    /// Con por dónde ir a las webs que corta el operador. Solo lo usan las sesiones [`CORTADA`].
    #[must_use]
    pub fn con_rodeo(self, rodeo: Option<PorTor>) -> Self {
        if let Some(rodeo) = rodeo {
            let _ = self.dentro.rodeo.set(rodeo);
        }
        self
    }

    /// En qué puerto de este Mac escucha.
    #[must_use]
    pub fn puerto(&self) -> u16 {
        self.puerto
    }

    /// Lo que hay que decirle para que deje pasar.
    #[must_use]
    pub fn clave(&self) -> &str {
        &self.clave
    }

    /// Para que la app traiga algo por el mismo sitio.
    #[must_use]
    pub fn recado(&self) -> Recado {
        Recado {
            puerto: self.puerto,
            clave: self.clave.clone(),
        }
    }

    /// Lo que se pida desde ahora a ese sitio va por otra salida de Tor. Lo que tuviera abierto se corta: si no, seguiría por
    /// la de antes.
    pub fn otra_salida(&self, sitio: &str) {
        let sitio = sitio.trim_start_matches("www.").to_ascii_lowercase();
        if !sitio.is_empty() {
            let salidas = &self.dentro.salidas;
            salidas.send_modify(|s| *s.por_sitio.entry(sitio).or_default() += 1);
        }
    }

    /// Corta todo lo que lleva abierto. Quien da los caminos de Tor ya los ha olvidado, así que lo siguiente va por otros.
    pub fn identidad_nueva(&self) {
        self.dentro.salidas.send_modify(|s| {
            s.identidad += 1;
            s.por_sitio.clear();
            s.mias.clear();
        });
    }

    /// Una página que la persona ha pedido abrir por su conexión. Da el nombre con el que tiene que presentarse su sesión.
    #[must_use]
    pub fn dejar_por_la_normal(&self, numero: u64) -> String {
        let quien = format!("{POR_MI_CONEXION}{numero}");
        let suyo = quien.clone();
        self.dentro.salidas.send_modify(|s| {
            s.mias.insert(suyo);
        });
        quien
    }

    /// La persona quiere entrar sin cifrar en ese servidor. Por Tor no: quien lleva la salida lo leería todo.
    /// Dice si se ha hecho.
    pub fn dejar_sin_cifrar(&self, servidor: &str) -> bool {
        if self.dentro.tor.is_some() {
            return false;
        }
        let mut suyos = self
            .dentro
            .sin_cifrar
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        suyos.insert(servidor.to_ascii_lowercase());
        true
    }
}

impl Camino {
    /// Deja que la sesión [`ROUTER`] entre en el router de casa, o se lo quita. Con Tor no: ahí no hay red de casa
    /// que valga. Dice si queda como se ha pedido.
    pub fn dejar_router(&self, cual: Option<Ipv4Addr>) -> bool {
        if cual.is_some_and(|ip| self.dentro.tor.is_some() || !ip.is_private()) {
            return false;
        }
        let mut suyo = self
            .dentro
            .router
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        *suyo = cual;
        true
    }

    /// El router en el que deja entrar.
    #[must_use]
    pub fn router(&self) -> Option<Ipv4Addr> {
        *self
            .dentro
            .router
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }
}

/// Con qué pide la app algo por el camino del navegador.
#[derive(Clone)]
pub struct Recado {
    puerto: u16,
    clave: String,
}

impl std::fmt::Debug for Recado {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Recado")
    }
}

impl Recado {
    /// Trae un texto de una dirección cifrada, por donde vaya el navegador.
    ///
    /// # Errors
    /// Si no contesta bien o pasa de `tope` bytes.
    pub async fn traer(&self, url: &str, tope: usize) -> crate::Result<String> {
        let paso = reqwest::Proxy::all(format!("http://127.0.0.1:{}", self.puerto))?
            .basic_auth("app", &self.clave);
        let cliente = reqwest::Client::builder()
            .proxy(paso)
            .https_only(true)
            .connect_timeout(PLAZO_TOR)
            .read_timeout(PLAZO_TOR)
            .build()?;
        let mut llega = cliente.get(url).send().await?.error_for_status()?;
        let mut todo = Vec::new();
        while let Some(trozo) = llega.chunk().await? {
            if todo.len() + trozo.len() > tope {
                return Err("lo que llega es demasiado grande".into());
            }
            todo.extend_from_slice(&trozo);
        }
        String::from_utf8(todo).map_err(|_| "lo que llega no es un texto".into())
    }
}

impl Dentro {
    async fn atender(&self, mut cliente: TcpStream) {
        let Ok(Some(pide)) = tokio::time::timeout(PLAZO, leer_cabeceras(&mut cliente)).await else {
            return;
        };
        let decir = |estado: &str, mas: &str| {
            format!("HTTP/1.1 {estado}\r\n{mas}Content-Length: 0\r\nConnection: close\r\n\r\n")
        };
        let Some(quien) = self.quien(&pide) else {
            let mas = "Proxy-Authenticate: Basic realm=\"Undaload\"\r\n";
            let dicho = decir("407 Proxy Authentication Required", mas);
            let _ = cliente.write_all(dicho.as_bytes()).await;
            return;
        };
        let Some((servidor, puerto)) = destino(&pide) else {
            let _ = cliente
                .write_all(decir("400 Bad Request", "").as_bytes())
                .await;
            return;
        };
        let del_router = quien == ROUTER;
        let mut salidas = self.salidas.subscribe();
        let como = |s: &Salidas| {
            let suya = !quien.starts_with(POR_MI_CONEXION) || s.mias.contains(&quien);
            (s.identidad, s.etiqueta(&quien, &servidor), suya)
        };
        let era = como(&salidas.borrow_and_update());
        let abierta = if del_router {
            self.al_router(&servidor, puerto).await
        } else {
            self.conectar(quien.clone(), &servidor, puerto).await
        };
        let mut fuera = match abierta {
            Ok(fuera) => fuera,
            Err(e) => {
                let estado = if e.kind() == io::ErrorKind::PermissionDenied {
                    "403 Forbidden"
                } else {
                    "502 Bad Gateway"
                };
                let _ = cliente.write_all(decir(estado, "").as_bytes()).await;
                return;
            }
        };
        let hecho = b"HTTP/1.1 200 Connection established\r\n\r\n";
        if cliente.write_all(hecho).await.is_err() {
            return;
        }
        let mut primero = vec![0_u8; 16 * 1024];
        let Ok(n) = cliente.read(&mut primero).await else {
            return;
        };
        // A casi todos los routers solo se entra sin cifrar, y no sale de casa.
        let vale = primero[0] == TLS || del_router || self.puede_ir_sin_cifrar(&servidor);
        if n == 0 || !vale {
            return;
        }
        // Una conexión por Tor guarda lo que se le escribe hasta que se le dice que lo mande, y copiar de un lado a otro solo
        // se lo dice de lo suyo: sin esto, el saludo no sale y la web no contesta nunca.
        let sale = async {
            fuera.write_all(&primero[..n]).await?;
            fuera.flush().await
        };
        if sale.await.is_ok() {
            drop(primero);
            tokio::select! {
                _ = copy_bidirectional(&mut cliente, &mut fuera) => {}
                // Ha pedido otra salida o una identidad nueva: por esta no va nada más.
                _ = salidas.wait_for(|s| como(s) != era) => {}
            }
        }
    }

    /// Un servicio de Tor va cifrado por dentro, de punta a punta.
    fn puede_ir_sin_cifrar(&self, servidor: &str) -> bool {
        (self.tor.is_some() && servidor.ends_with(".onion"))
            || self
                .sin_cifrar
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .contains(servidor)
    }

    /// Quién llama, si trae la clave.
    fn quien(&self, cabeceras: &str) -> Option<String> {
        let (quien, clave) = credencial(cabeceras)?;
        (clave == self.credencial).then_some(quien)
    }

    async fn conectar(
        &self,
        quien: String,
        servidor: &str,
        puerto: u16,
    ) -> io::Result<Box<dyn Flujo>> {
        #[cfg(test)]
        if let Some(suya) = self.de_prueba.filter(|_| servidor.ends_with(".prueba")) {
            return Ok(Box::new(TcpStream::connect(suya).await?));
        }
        if quien == SIN_TOR {
            let normal = self
                .via
                .as_ref()
                .is_some_and(|v| *v.borrow() == Via::Normal);
            if !normal {
                return Err(io::ErrorKind::PermissionDenied.into());
            }
        } else if quien.starts_with(POR_MI_CONEXION) {
            if !self.salidas.borrow().mias.contains(&quien) {
                return Err(io::ErrorKind::PermissionDenied.into());
            }
        } else if let Some(tor) = self.tor_de(&quien)? {
            let escrito = if servidor.contains(':') {
                format!("https://[{servidor}]/")
            } else {
                format!("https://{servidor}/")
            };
            if undaload_sources::net::url_es_local(&escrito) {
                return Err(io::ErrorKind::PermissionDenied.into());
            }
            let etiqueta = self.salidas.borrow().etiqueta(&quien, servidor);
            return tor(etiqueta, servidor.to_owned(), puerto, PLAZO_TOR).await;
        }
        // Fuera de Tor no existe, y preguntarlo diría a quien lleva los nombres qué se quería visitar.
        if servidor.ends_with(".onion") {
            return Err(io::ErrorKind::NotFound.into());
        }
        let abrir = async {
            let a = self.donde_esta(servidor, puerto).await?;
            let interfaz = self.salida.interfaz();
            undaload_sources::net::conectar_por(a, interfaz.as_deref()).await
        };
        let conexion = tokio::time::timeout(PLAZO, abrir)
            .await
            .map_err(|_| io::Error::from(io::ErrorKind::TimedOut))??;
        let _ = conexion.set_nodelay(true);
        Ok(Box::new(conexion))
    }

    /// El Tor por el que va esa sesión, si va por él. Una [`CORTADA`] no sale nunca por otro sitio.
    fn tor_de(&self, quien: &str) -> io::Result<Option<&PorTor>> {
        if self.tor.is_none() && quien.starts_with(CORTADA) {
            let suyo = self.rodeo.get().ok_or(io::ErrorKind::PermissionDenied)?;
            return Ok(Some(suyo));
        }
        Ok(self.tor.as_ref())
    }

    /// Va derecho por la red de casa, aunque haya una VPN: es la única manera de llegar.
    async fn al_router(&self, servidor: &str, puerto: u16) -> io::Result<Box<dyn Flujo>> {
        let suyo = *self.router.lock().unwrap_or_else(PoisonError::into_inner);
        let es_el =
            |ip: &Ipv4Addr| servidor.parse() == Ok(*ip) || NOMBRES_DEL_ROUTER.contains(&servidor);
        let ip = suyo
            .filter(|ip| es_el(ip) && DEL_ROUTER.contains(&puerto))
            .ok_or(io::ErrorKind::PermissionDenied)?;
        let a = SocketAddr::from((ip, puerto));
        // Las pruebas no llegan nunca a la red de casa.
        #[cfg(test)]
        let a = self.de_prueba.unwrap_or(a);
        let conexion = tokio::time::timeout(PLAZO, undaload_sources::net::conectar_por(a, None))
            .await
            .map_err(|_| io::Error::from(io::ErrorKind::TimedOut))??;
        Ok(Box::new(conexion))
    }

    /// La dirección de un nombre, comprobada. Se conecta con esa misma: que el nombre cambie después no lleva a
    /// otro sitio.
    async fn donde_esta(&self, servidor: &str, puerto: u16) -> io::Result<SocketAddr> {
        let cual = (servidor.to_owned(), puerto);
        let guardada = self
            .nombres
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&cual)
            .filter(|(_, cuando)| cuando.elapsed() < VALE)
            .map(|(a, _)| *a);
        if let Some(a) = guardada {
            return Ok(a);
        }
        let hallada = self
            .salida
            .transporte(PLAZO)
            .resolver_y_verificar_publico(servidor, puerto)
            .await
            .map_err(|e| match e {
                // Con cualquier otra cosa es que el nombre no se ha encontrado.
                TransportError::Other(_) => io::ErrorKind::PermissionDenied,
                _ => io::ErrorKind::NotFound,
            })?
            .ok_or(io::ErrorKind::PermissionDenied)?;
        let mut nombres = self.nombres.lock().unwrap_or_else(PoisonError::into_inner);
        if nombres.len() > 2_000 {
            nombres.retain(|_, (_, cuando)| cuando.elapsed() < VALE);
        }
        nombres.insert(cual, (hallada, Instant::now()));
        Ok(hallada)
    }
}

/// Lee hasta la línea en blanco. Detrás no puede haber llegado nada: quien pregunta espera la respuesta.
/// El usuario y la clave que trae una petición a un intermediario.
pub(crate) fn credencial(cabeceras: &str) -> Option<(String, String)> {
    let trae = cabeceras.split("\r\n").find_map(|l| {
        let (nombre, valor) = l.split_once(':')?;
        nombre
            .eq_ignore_ascii_case("proxy-authorization")
            .then(|| valor.trim())
    })?;
    let (como, dicho) = trae.split_once(' ')?;
    let dicho = como
        .eq_ignore_ascii_case("basic")
        .then(|| base64::engine::general_purpose::STANDARD.decode(dicho.trim()))?
        .ok()?;
    let dicho = String::from_utf8(dicho).ok()?;
    let (quien, clave) = dicho.split_once(':')?;
    Some((quien.to_owned(), clave.to_owned()))
}

async fn leer_cabeceras(cliente: &mut TcpStream) -> Option<String> {
    let mut leido = Vec::new();
    let mut trozo = [0_u8; 2048];
    loop {
        let n = cliente.read(&mut trozo).await.ok().filter(|n| *n > 0)?;
        leido.extend_from_slice(&trozo[..n]);
        if leido.ends_with(b"\r\n\r\n") {
            return String::from_utf8(leido).ok();
        }
        if leido.len() > MAX_CABECERAS {
            return None;
        }
    }
}

/// Con quién quiere hablar: `CONNECT servidor:puerto`. WebKit no pide de otra manera.
fn destino(cabeceras: &str) -> Option<(String, u16)> {
    let mut primera = cabeceras.split("\r\n").next()?.split(' ');
    if primera.next()? != "CONNECT" {
        return None;
    }
    let (servidor, puerto) = primera.next()?.rsplit_once(':')?;
    let servidor = servidor
        .trim_start_matches('[')
        .trim_end_matches(']')
        .trim_end_matches('.')
        .to_ascii_lowercase();
    (!servidor.is_empty()).then_some((servidor, puerto.parse().ok()?))
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOLA_TLS: &[u8] = &[TLS, 3, 1, 0, 1, 1];

    /// Un servidor de este Mac que devuelve lo que le digan.
    async fn eco() -> SocketAddr {
        let escucha = TcpListener::bind("127.0.0.1:0").await.expect("puerto");
        let a = escucha.local_addr().expect("dirección");
        tokio::spawn(async move {
            while let Ok((mut c, _)) = escucha.accept().await {
                tokio::spawn(async move {
                    let (mut lee, mut escribe) = c.split();
                    let _ = tokio::io::copy(&mut lee, &mut escribe).await;
                });
            }
        });
        a
    }

    async fn de_prueba(salida: Salida, tor: Option<PorTor>) -> Camino {
        de_prueba_con(salida, tor, None).await
    }

    async fn de_prueba_con(
        salida: Salida,
        tor: Option<PorTor>,
        via: Option<tokio::sync::watch::Receiver<Via>>,
    ) -> Camino {
        let (puerto, dentro, tarea) = Camino::con(Dentro {
            salida,
            tor,
            via,
            salidas: tokio::sync::watch::Sender::default(),
            credencial: "abrete".to_owned(),
            sin_cifrar: Mutex::default(),
            nombres: Mutex::default(),
            cierre: std::sync::OnceLock::new(),
            rodeo: std::sync::OnceLock::new(),
            router: Mutex::default(),
            de_prueba: Some(eco().await),
        })
        .await
        .expect("abre");
        Camino {
            puerto,
            clave: "abrete".to_owned(),
            dentro,
            tarea,
        }
    }

    async fn pedir(c: &Camino, destino: &str, clave: &str) -> (TcpStream, String) {
        pedir_como(c, "v0", destino, clave).await
    }

    async fn pedir_como(
        c: &Camino,
        quien: &str,
        destino: &str,
        clave: &str,
    ) -> (TcpStream, String) {
        let mut s = TcpStream::connect(("127.0.0.1", c.puerto()))
            .await
            .expect("conecta");
        let credencial =
            base64::engine::general_purpose::STANDARD.encode(format!("{quien}:{clave}"));
        let pide = format!(
            "CONNECT {destino} HTTP/1.1\r\nHost: {destino}\r\nProxy-Authorization: Basic {credencial}\r\n\r\n"
        );
        s.write_all(pide.as_bytes()).await.expect("pide");
        let mut dicho = Vec::new();
        let mut uno = [0_u8; 1];
        while !dicho.ends_with(b"\r\n\r\n") && s.read(&mut uno).await.expect("lee") > 0 {
            dicho.push(uno[0]);
        }
        let primera = String::from_utf8_lossy(&dicho);
        let estado = primera.split(' ').nth(1).unwrap_or_default().to_owned();
        (s, estado)
    }

    /// Manda algo y dice si vuelve.
    async fn vuelve(s: &mut TcpStream, que: &[u8]) -> bool {
        let _ = s.write_all(que).await;
        let mut leido = vec![0; que.len()];
        tokio::time::timeout(Duration::from_secs(5), s.read_exact(&mut leido))
            .await
            .is_ok_and(|r| r.is_ok())
            && leido == que
    }

    #[tokio::test]
    async fn sin_la_clave_no_pasa_nadie() {
        let c = de_prueba(Salida::default(), None).await;
        assert_eq!(pedir(&c, "web.prueba:443", "otra").await.1, "407");
        let (mut s, estado) = pedir(&c, "web.prueba:443", "abrete").await;
        assert_eq!(estado, "200");
        assert!(vuelve(&mut s, HOLA_TLS).await);
    }

    /// Lo que se está leyendo de una web por la conexión de siempre se corta al encender la búsqueda privada.
    #[tokio::test]
    async fn al_cerrarse_se_corta_lo_que_lleva_y_no_pasa_nada_mas() {
        let cierre = Cierre::default();
        let c = de_prueba(Salida::default(), None).await;
        let c = c.hasta_lo_privado(Some(cierre.clone()));
        let (mut s, estado) = pedir(&c, "web.prueba:443", "abrete").await;
        assert_eq!(estado, "200");
        assert!(vuelve(&mut s, HOLA_TLS).await);
        cierre.cerrar(true);
        assert!(!vuelve(&mut s, HOLA_TLS).await);
        let mut otra = TcpStream::connect(("127.0.0.1", c.puerto()))
            .await
            .expect("conecta");
        let _ = otra
            .write_all(b"CONNECT web.prueba:443 HTTP/1.1\r\n\r\n")
            .await;
        let dicho = otra.read(&mut [0; 64]).await;
        assert!(matches!(dicho, Ok(0) | Err(_)), "{dicho:?}");
    }

    #[tokio::test]
    async fn solo_pasa_lo_cifrado_salvo_donde_diga_la_persona() {
        let c = de_prueba(Salida::default(), None).await;
        let (mut s, _) = pedir(&c, "web.prueba:80", "abrete").await;
        assert!(!vuelve(&mut s, b"GET / HTTP/1.1\r\n\r\n").await);
        assert!(c.dejar_sin_cifrar("Web.prueba"));
        let (mut s, _) = pedir(&c, "web.prueba:80", "abrete").await;
        assert!(vuelve(&mut s, b"GET / HTTP/1.1\r\n\r\n").await);
        let (mut s, _) = pedir(&c, "otra.prueba:80", "abrete").await;
        assert!(!vuelve(&mut s, b"GET / HTTP/1.1\r\n\r\n").await);
    }

    #[tokio::test]
    async fn no_lleva_a_este_mac_ni_a_la_red_de_casa() {
        let c = de_prueba(Salida::default(), None).await;
        for casa in [
            "127.0.0.1:443",
            "localhost:443",
            "192.168.1.1:443",
            "[::1]:443",
            "169.254.169.254:443",
        ] {
            assert_eq!(pedir(&c, casa, "abrete").await.1, "403", "{casa}");
        }
        // Un servicio de Tor sin Tor: ni se pregunta.
        assert_eq!(pedir(&c, "abc.onion:443", "abrete").await.1, "502");
    }

    /// Solo la sesión del router llega a él, y a nada más. Quien esté en otra pestaña no, tampoco mientras dure.
    #[tokio::test]
    async fn al_router_solo_llega_su_sesion_y_no_va_a_otro_sitio() {
        const PIDE: &[u8] = b"GET / HTTP/1.1\r\n\r\n";
        let c = de_prueba(Salida::default(), None).await;
        let como = async |quien: &str, a: &str| pedir_como(&c, quien, a, "abrete").await;
        assert_eq!(
            como(ROUTER, "10.255.77.1:80").await.1,
            "403",
            "aún no se ha dejado"
        );
        assert!(
            !c.dejar_router(Some(Ipv4Addr::new(192, 0, 2, 1))),
            "no es de casa"
        );
        assert!(c.dejar_router(Some(Ipv4Addr::new(10, 255, 77, 1))));
        for suyo in [
            "10.255.77.1:80",
            "10.255.77.1:8080",
            "fritz.box:80",
            "router.asus.com:8443",
        ] {
            let (mut s, estado) = como(ROUTER, suyo).await;
            assert_eq!(estado, "200", "{suyo}");
            assert!(vuelve(&mut s, PIDE).await, "{suyo}");
        }
        for ajeno in [
            "10.255.77.2:80",
            "10.255.77.1:22",
            "web.prueba:443",
            "example.org:443",
            "127.0.0.1:80",
            "fritz.box.example.org:80",
        ] {
            assert_eq!(como(ROUTER, ajeno).await.1, "403", "{ajeno}");
        }
        for quien in ["v0", "v1", "app", "Router", ""] {
            assert_eq!(como(quien, "10.255.77.1:80").await.1, "403", "{quien}");
        }
        assert_eq!(
            pedir_como(&c, ROUTER, "10.255.77.1:80", "otra").await.1,
            "407"
        );
        assert!(c.dejar_router(None));
        assert_eq!(
            como(ROUTER, "10.255.77.1:80").await.1,
            "403",
            "ya se ha quitado"
        );
        let tor: PorTor = Arc::new(|_, _, _, _| Box::pin(async { panic!("no va por Tor") }));
        let c = de_prueba(Salida::default(), Some(tor)).await;
        assert!(!c.dejar_router(Some(Ipv4Addr::new(10, 255, 77, 1))));
        assert_eq!(
            pedir_como(&c, ROUTER, "10.255.77.1:80", "abrete").await.1,
            "403"
        );
    }

    #[tokio::test]
    async fn al_elegir_otra_red_se_corta_y_al_soltarlo_tambien() {
        let salida = Salida::default();
        let c = de_prueba(salida.clone(), None).await;
        let (mut s, _) = pedir(&c, "web.prueba:443", "abrete").await;
        assert!(vuelve(&mut s, HOLA_TLS).await);
        salida.elegir(Some("utun-que-no-existe".to_owned()));
        assert!(!vuelve(&mut s, HOLA_TLS).await, "sigue por la de antes");
        // Con la VPN caída no se prueba por otro sitio.
        assert_eq!(pedir(&c, "1.1.1.1:443", "abrete").await.1, "502");
        let (mut s, _) = pedir(&c, "web.prueba:443", "abrete").await;
        assert!(vuelve(&mut s, HOLA_TLS).await);
        drop(c);
        assert!(!vuelve(&mut s, HOLA_TLS).await, "sigue tras cerrarlo");
    }

    /// Las conexiones de Tor guardan lo que se les escribe hasta que se les dice que lo manden. Con una así el saludo se
    /// quedaba dentro, y ninguna página llegaba con la búsqueda privada puesta.
    #[tokio::test]
    async fn lo_primero_que_dice_la_pagina_sale_aunque_la_conexion_se_lo_guarde() {
        let a = eco().await;
        let tor: PorTor = Arc::new(move |_, _, _, _| {
            Box::pin(async move {
                let suya = tokio::io::BufWriter::new(TcpStream::connect(a).await?);
                let c: Box<dyn Flujo> = Box::new(suya);
                Ok(c)
            })
        });
        let c = de_prueba(Salida::default(), Some(tor)).await;
        let (mut s, estado) = pedir(&c, "example.org:443", "abrete").await;
        assert_eq!(estado, "200");
        assert!(vuelve(&mut s, HOLA_TLS).await, "el saludo no ha salido");
        assert!(vuelve(&mut s, b"y lo demas").await);
    }

    /// Con Tor, el nombre va sin resolver, cada sesión por lo suyo y nada sale por otro lado.
    #[tokio::test]
    async fn por_tor_va_todo_y_el_nombre_tal_cual() {
        let pedidos: Arc<Mutex<Vec<String>>> = Arc::default();
        let (suyos, a) = (pedidos.clone(), eco().await);
        let tor: PorTor = Arc::new(move |quien, servidor, puerto, _| {
            suyos
                .lock()
                .expect("candado")
                .push(format!("{quien} {servidor}:{puerto}"));
            Box::pin(async move {
                let c: Box<dyn Flujo> = Box::new(TcpStream::connect(a).await?);
                Ok(c)
            })
        });
        let c = de_prueba(Salida::default(), Some(tor)).await;
        let (mut s, estado) = pedir(&c, "example.org:443", "abrete").await;
        assert_eq!(estado, "200");
        assert!(vuelve(&mut s, HOLA_TLS).await);
        let (mut s, _) = pedir(&c, "abc.onion:80", "abrete").await;
        assert!(vuelve(&mut s, b"GET / HTTP/1.1\r\n\r\n").await);
        assert!(!c.dejar_sin_cifrar("example.org"));
        let (mut s, _) = pedir(&c, "example.org:80", "abrete").await;
        assert!(!vuelve(&mut s, b"GET / HTTP/1.1\r\n\r\n").await);
        assert_eq!(pedir(&c, "192.168.1.1:443", "abrete").await.1, "403");
        assert_eq!(
            *pedidos.lock().expect("candado"),
            [
                "navegador-v0 example.org:443",
                "navegador-v0 abc.onion:80",
                "navegador-v0 example.org:80",
            ]
        );
    }

    /// Al pasar a la conexión normal solo sale por ella la sesión nueva, y solo mientras dure. La que iba por Tor no sale
    /// nunca por otro sitio.
    #[tokio::test]
    async fn sin_tor_solo_sale_la_sesion_nueva_y_despues_de_avisar() {
        let tor: PorTor = Arc::new(|_, _, _, _| {
            Box::pin(async { Err(io::Error::from(io::ErrorKind::HostUnreachable)) })
        });
        let via = tokio::sync::watch::Sender::new(Via::Tor);
        let c = de_prueba_con(Salida::cerrada(), Some(tor), Some(via.subscribe())).await;
        let como = async |quien: &str, a: &str| pedir_como(&c, quien, a, "abrete").await;
        for no in [Via::Tor, Via::Avisando, Via::Esperando] {
            via.send_replace(no);
            assert_eq!(como(SIN_TOR, "example.org:443").await.1, "403", "{no:?}");
        }
        via.send_replace(Via::Normal);
        assert_eq!(
            como("tor", "example.org:443").await.1,
            "502",
            "por Tor o nada"
        );
        assert_eq!(como("v1", "example.org:443").await.1, "502");
        assert_eq!(
            como(SIN_TOR, "abc.onion:443").await.1,
            "502",
            "no se pregunta"
        );
        // La de este Mac es de la prueba y se mira antes: llega hasta preguntar el nombre, por una salida cerrada.
        assert_eq!(como(SIN_TOR, "example.org:443").await.1, "502");
        assert_eq!(como(SIN_TOR, "192.168.1.1:443").await.1, "403");
    }

    /// «Otra salida» cambia el camino de esa web y de sus servidores, y corta lo que tuviera abierto. Las demás siguen por el
    /// suyo. Una identidad nueva lo corta todo.
    #[tokio::test]
    async fn otra_salida_es_solo_para_esa_web_y_la_identidad_para_todas() {
        let pedidos: Arc<Mutex<Vec<String>>> = Arc::default();
        let (suyos, a) = (pedidos.clone(), eco().await);
        let tor: PorTor = Arc::new(move |quien, servidor, _, _| {
            suyos
                .lock()
                .expect("candado")
                .push(format!("{quien}|{servidor}"));
            Box::pin(async move {
                let c: Box<dyn Flujo> = Box::new(TcpStream::connect(a).await?);
                Ok(c)
            })
        });
        let c = de_prueba(Salida::cerrada(), Some(tor)).await;
        let (mut faro, _) = pedir_como(&c, "tor", "faro.example:443", "abrete").await;
        let (mut cabo, _) = pedir_como(&c, "tor", "cabo.example:443", "abrete").await;
        assert!(vuelve(&mut faro, HOLA_TLS).await && vuelve(&mut cabo, HOLA_TLS).await);
        c.otra_salida("www.Faro.example");
        assert!(
            !vuelve(&mut faro, b"sigue").await,
            "por la de antes no va nada más"
        );
        assert!(
            vuelve(&mut cabo, b"sigue").await,
            "la otra web no se entera"
        );
        for destino in [
            "faro.example:443",
            "imagen.faro.example:443",
            "elfaro.example:443",
        ] {
            let _ = pedir_como(&c, "tor", destino, "abrete").await;
        }
        c.otra_salida("faro.example");
        let _ = pedir_como(&c, "tor", "faro.example:443", "abrete").await;
        assert_eq!(
            pedidos.lock().expect("candado")[2..],
            [
                "navegador-tor faro.example 1|faro.example",
                "navegador-tor faro.example 1|imagen.faro.example",
                "navegador-tor|elfaro.example",
                "navegador-tor faro.example 2|faro.example",
            ]
        );
        c.identidad_nueva();
        assert!(!vuelve(&mut cabo, b"sigue").await);
        let _ = pedir_como(&c, "tor", "faro.example:443", "abrete").await;
        let ultimo = pedidos.lock().expect("candado").last().cloned();
        assert_eq!(ultimo.as_deref(), Some("navegador-tor|faro.example"));
    }

    /// Por la conexión de la persona solo va la página que ha dicho ella, hasta que se cambia de identidad.
    #[tokio::test]
    async fn por_su_conexion_solo_va_la_que_se_ha_dejado() {
        let tor: PorTor = Arc::new(|_, _, _, _| {
            Box::pin(async { Err(io::Error::from(io::ErrorKind::HostUnreachable)) })
        });
        let c = de_prueba(Salida::cerrada(), Some(tor)).await;
        let como = async |quien: &str, a: &str| pedir_como(&c, quien, a, "abrete").await.1;
        assert_eq!(
            como("mia-1", "example.org:443").await,
            "403",
            "nadie la ha dejado"
        );
        assert_eq!(c.dejar_por_la_normal(1), "mia-1");
        // Dejada, llega hasta preguntar el nombre, por una salida cerrada.
        assert_eq!(como("mia-1", "example.org:443").await, "502");
        assert_eq!(como("mia-2", "example.org:443").await, "403");
        assert_eq!(como("mia-1", "192.168.1.1:443").await, "403");
        c.identidad_nueva();
        assert_eq!(como("mia-1", "example.org:443").await, "403");
    }

    /// La web que corta el operador va por Tor, y solo ella: las demás siguen por donde iban. Sin permiso no va por ningún
    /// lado.
    #[tokio::test]
    async fn solo_la_sesion_de_una_cortada_va_por_el_rodeo() {
        let pedidos: Arc<Mutex<Vec<String>>> = Arc::default();
        let (suyos, a) = (pedidos.clone(), eco().await);
        let rodeo: PorTor = Arc::new(move |quien, servidor, _, _| {
            suyos
                .lock()
                .expect("candado")
                .push(format!("{quien}|{servidor}"));
            Box::pin(async move {
                let c: Box<dyn Flujo> = Box::new(TcpStream::connect(a).await?);
                Ok(c)
            })
        });
        let c = de_prueba(Salida::cerrada(), None).await;
        assert_eq!(
            pedir_como(&c, "cortada-0", "faro.example:443", "abrete")
                .await
                .1,
            "403"
        );
        let c = c.con_rodeo(Some(rodeo));
        let (mut s, estado) = pedir_como(&c, "cortada-0", "faro.example:443", "abrete").await;
        assert_eq!(estado, "200");
        assert!(vuelve(&mut s, HOLA_TLS).await);
        // Lo de casa, tampoco por ahí; y otra sesión no lo usa.
        assert_eq!(
            pedir_como(&c, "cortada-0", "192.168.1.1:443", "abrete")
                .await
                .1,
            "403"
        );
        assert_eq!(
            pedir_como(&c, "v0", "faro.example:443", "abrete").await.1,
            "502"
        );
        let pedidos = pedidos.lock().expect("candado").clone();
        assert_eq!(pedidos, ["navegador-cortada-0|faro.example"]);
    }
}
