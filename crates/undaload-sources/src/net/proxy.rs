//! Salir por el proxy de la persona, y solo por él.
//!
//! En toda la app, por dónde se sale es un nombre: el de la interfaz elegida. Un proxy es otro nombre más, que no puede
//! ser el de ninguna interfaz y que solo se entiende aquí. Quien no sepa de proxys intenta atarse a esa interfaz, no la
//! encuentra y no sale: olvidarse de uno falla en cerrado.
//!
//! La regla cuando hay varias cosas puestas es una: se suman. Al proxy se llega por la VPN elegida, y Tor va por dentro
//! del proxy. El proxy y la VPN no se saltan: si falla una, no sale nada. Si falla Tor, decide `red_privada/relevo.rs`.
//!
//! Los nombres se preguntan por dentro del proxy ([`super::doh`]) y a él se le pide la dirección ya comprobada: así
//! ninguna web puede llevar a la app a la red de casa, tampoco cuando el proxy está en ella. La única pregunta que puede
//! ir por fuera es la del nombre del propio proxy, si no se escribió su dirección.
//!
//! A lo que no sabe ir por un proxy, o iría preguntando nombres por su cuenta, se le da la [`Pasarela`]: escucha solo en
//! este Mac y pide una clave que solo sabe la app.

use std::collections::HashMap;
use std::fmt;
use std::io;
use std::net::{IpAddr, SocketAddr};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock, PoisonError, RwLock};
use std::time::{Duration, Instant};

use base64::Engine as _;
use tokio::io::{AsyncRead, AsyncReadExt as _, AsyncWriteExt as _, copy_bidirectional};
use tokio::net::TcpStream;
use tokio::sync::watch;

use super::client::ip_es_local;
use super::doh;
use super::por_donde::por_interfaz;

/// Cómo empiezan los nombres de estas salidas. macOS no admite interfaces con más de quince letras.
const PREFIJO: &str = "proxy-de-la-app-";
/// El de una que aún no se puede usar, porque falta su contraseña. No existe: con él no sale nada.
pub const SIN_LISTO: &str = "proxy-de-la-app-sin-listo";
const PLAZO: Duration = Duration::from_secs(if cfg!(test) { 6 } else { 20 });
/// Lo que vale una dirección ya preguntada.
const VALE: Duration = Duration::from_secs(60);
const MAX_NOMBRES: usize = 1_000;
const MAX_CABECERAS: usize = 16 * 1024;

/// En qué idioma habla.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Clase {
    #[default]
    Http,
    Socks5,
}

/// El proxy de la persona.
#[derive(Clone, PartialEq, Eq)]
pub struct Proxy {
    pub clase: Clase,
    pub servidor: String,
    pub puerto: u16,
    /// Usuario y contraseña, si los pide.
    pub cuenta: Option<(String, String)>,
}

impl fmt::Debug for Proxy {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Proxy")
            .field("clase", &self.clase)
            .field("con_cuenta", &self.cuenta.is_some())
            .finish_non_exhaustive()
    }
}

/// Por qué no se puede salir por él.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fallo {
    NoContesta,
    NoSeEncuentra,
    PideCuenta,
    MalaCuenta,
    /// Lo que hay ahí no es un proxy de esa clase.
    NoLoEs,
    /// Con una VPN elegida, uno que está en casa o en este Mac saldría por su cuenta.
    DeCasaConVpn,
}

impl Fallo {
    /// Para la persona.
    #[must_use]
    pub fn dicho(self) -> &'static str {
        match self {
            Self::NoContesta => "el proxy no contesta",
            Self::NoSeEncuentra => "no se encuentra el servidor del proxy",
            Self::PideCuenta => "el proxy pide usuario y contraseña",
            Self::MalaCuenta => "el proxy no acepta ese usuario o esa contraseña",
            Self::NoLoEs => "en esa dirección no hay un proxy de esa clase",
            Self::DeCasaConVpn => {
                "con una VPN elegida, el proxy tiene que estar en Internet: uno de tu red saldría por fuera de ella"
            }
        }
    }
}

impl fmt::Display for Fallo {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.dicho())
    }
}

impl std::error::Error for Fallo {}

/// Lo que ha pasado al pedirle una conexión.
#[derive(Debug)]
enum Nada {
    /// Es cosa del proxy: no saldrá ninguna.
    Suyo(Fallo),
    /// Él va; ese servidor no contesta o no lo deja.
    DelOtro(&'static str),
}

impl From<io::Error> for Nada {
    fn from(_: io::Error) -> Self {
        // Contesta y cuelga a mitad del saludo.
        Self::Suyo(Fallo::NoLoEs)
    }
}

struct Ruta {
    proxy: Proxy,
    /// La VPN elegida, si la hay: a él se llega por ella.
    interfaz: Option<String>,
    doh: Vec<String>,
    fallo: watch::Sender<Option<Fallo>>,
    /// Alguna vez ha dado una conexión.
    ha_ido: AtomicBool,
    nombres: Mutex<HashMap<String, (Vec<IpAddr>, Instant)>>,
    pasarela: OnceLock<Option<Pasarela>>,
    /// Al quitarla se corta lo que lleve.
    cerrada: watch::Sender<bool>,
}

fn rutas() -> &'static RwLock<HashMap<String, Arc<Ruta>>> {
    static RUTAS: OnceLock<RwLock<HashMap<String, Arc<Ruta>>>> = OnceLock::new();
    RUTAS.get_or_init(RwLock::default)
}

fn ruta(por: &str) -> Option<Arc<Ruta>> {
    let rutas = rutas().read().unwrap_or_else(PoisonError::into_inner);
    rutas.get(por.trim()).cloned()
}

/// ¿Es el nombre de una salida por proxy, y no el de una interfaz? También el de una que ya se quitó.
#[must_use]
pub fn lo_es(por: &str) -> bool {
    por.trim().starts_with(PREFIJO)
}

/// Prepara la salida por `proxy`, al que se llega por `interfaz`, y da su nombre. No conecta. La misma dos veces es la
/// misma: no se corta lo que lleve.
#[must_use]
pub fn poner(proxy: Proxy, interfaz: Option<String>) -> String {
    let fijas = doh::DOH_IPS_FIJAS.iter().map(|s| (*s).to_owned());
    poner_con_doh(proxy, interfaz, fijas.collect())
}

/// Como [`poner`], preguntando los nombres a otros servidores: para probarlo sin salir de este Mac.
#[doc(hidden)]
#[must_use]
pub fn poner_con_doh(proxy: Proxy, interfaz: Option<String>, doh: Vec<String>) -> String {
    static NUMERO: AtomicU64 = AtomicU64::new(1);
    let interfaz = interfaz.filter(|i| !i.trim().is_empty());
    let mut rutas = rutas().write().unwrap_or_else(PoisonError::into_inner);
    let ya = rutas
        .iter()
        .find(|(_, r)| r.proxy == proxy && r.interfaz == interfaz && r.doh == doh);
    if let Some((nombre, _)) = ya {
        return nombre.clone();
    }
    let nombre = format!("{PREFIJO}{}", NUMERO.fetch_add(1, Ordering::Relaxed));
    let nueva = Ruta {
        proxy,
        interfaz,
        doh,
        fallo: watch::Sender::new(None),
        ha_ido: AtomicBool::new(false),
        nombres: Mutex::default(),
        pasarela: OnceLock::new(),
        cerrada: watch::Sender::new(false),
    };
    rutas.insert(nombre.clone(), Arc::new(nueva));
    nombre
}

/// Quita una salida. Lo que iba por ella se corta, y con su nombre ya no sale nada más.
pub fn quitar(por: &str) {
    let fuera = rutas()
        .write()
        .unwrap_or_else(PoisonError::into_inner)
        .remove(por.trim());
    if let Some(ruta) = fuera {
        ruta.cerrada.send_replace(true);
    }
}

/// Por qué no sale nada por ella ahora, si es cosa del proxy.
#[must_use]
pub fn fallo(por: &str) -> Option<Fallo> {
    *ruta(por)?.fallo.borrow()
}

/// Para enterarse de cuándo falla y de cuándo vuelve. Se acaba al quitarla.
#[must_use]
pub fn mirar(por: &str) -> Option<watch::Receiver<Option<Fallo>>> {
    Some(ruta(por)?.fallo.subscribe())
}

/// Comprueba que se llega a Internet por ella: pregunta un nombre por dentro.
///
/// # Errors
/// Con el motivo, para la persona.
pub async fn comprobar(por: &str) -> Result<(), String> {
    let ruta = ruta(por).ok_or("El proxy ya no está puesto")?;
    ruta.nombres
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clear();
    let mut mira = ruta.fallo.subscribe();
    let falla = async {
        while mira.changed().await.is_ok() {
            if mira.borrow_and_update().is_some() {
                return;
            }
        }
    };
    // Con más plazo que una conexión: si no, se acabaría antes de saber que es cosa del proxy.
    let hecho = tokio::select! {
        biased;
        () = falla => Err("no se llega".into()),
        hecho = doh::resolver_ips_por_doh_en_interfaz("example.org", por, PLAZO * 2) => hecho,
    };
    let suyo = *ruta.fallo.borrow();
    match (hecho, suyo) {
        (Ok(_), _) => Ok(()),
        (Err(_), Some(fallo)) => Err(fallo.dicho().to_owned()),
        (Err(e), None) => {
            undaload_sistema::diario::anotar("proxy", e);
            Err(
                "el proxy contesta, pero no deja llegar a Internet para preguntar los nombres"
                    .to_owned(),
            )
        }
    }
}

/// Los servidores a los que se preguntan los nombres por `por`.
pub(super) fn doh_de(por: &str) -> Vec<String> {
    ruta(por).map_or_else(
        || doh::DOH_IPS_FIJAS.iter().map(|s| (*s).to_owned()).collect(),
        |r| r.doh.clone(),
    )
}

/// Las direcciones ya preguntadas por dentro de `por`.
pub(super) fn sabidas(por: &str, servidor: &str) -> Option<Vec<IpAddr>> {
    let ruta = ruta(por)?;
    let nombres = ruta.nombres.lock().unwrap_or_else(PoisonError::into_inner);
    let (ips, cuando) = nombres.get(&servidor.to_ascii_lowercase())?;
    (cuando.elapsed() < VALE).then(|| ips.clone())
}

pub(super) fn recordar(por: &str, servidor: &str, ips: &[IpAddr]) {
    let Some(ruta) = ruta(por) else {
        return;
    };
    let mut nombres = ruta.nombres.lock().unwrap_or_else(PoisonError::into_inner);
    if nombres.len() >= MAX_NOMBRES {
        nombres.clear();
    }
    nombres.insert(
        servidor.to_ascii_lowercase(),
        (ips.to_vec(), Instant::now()),
    );
}

/// Hace que lo de `cliente` salga por `por`, sea una interfaz o un proxy, y por ningún otro sitio.
pub fn atar(cliente: reqwest::ClientBuilder, por: &str) -> reqwest::ClientBuilder {
    if !lo_es(por) {
        return cliente.interface(por);
    }
    let paso = ruta(por)
        .and_then(|r| r.pasarela().map(|p| (p.puerto, p.clave.clone())))
        .and_then(|(puerto, clave)| {
            let paso = reqwest::Proxy::all(format!("http://127.0.0.1:{puerto}")).ok()?;
            Some(paso.basic_auth(USUARIO, &clave))
        });
    match paso {
        Some(paso) => cliente.proxy(paso),
        // No existe: el cliente no se puede crear, o no conecta.
        None => cliente.interface(SIN_LISTO),
    }
}

/// La pasarela de `por`, en la forma que la entienden los torrents. Nada si no es un proxy o ya no está.
#[must_use]
pub fn para_torrents(por: &str) -> Option<String> {
    let ruta = ruta(por)?;
    let paso = ruta.pasarela()?;
    Some(format!(
        "socks5h://{USUARIO}:{}@127.0.0.1:{}",
        paso.clave, paso.puerto
    ))
}

/// Conecta con `a` por el proxy `por`.
pub(super) async fn conectar(a: SocketAddr, por: &str) -> io::Result<TcpStream> {
    let ruta = ruta(por).ok_or(io::ErrorKind::NetworkUnreachable)?;
    ruta.conectar(a).await
}

impl Ruta {
    async fn conectar(&self, a: SocketAddr) -> io::Result<TcpStream> {
        if ip_es_local(a.ip()) {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "dirección local o privada bloqueada",
            ));
        }
        let mut cerrada = self.cerrada.subscribe();
        let hecho = tokio::select! {
            biased;
            _ = cerrada.wait_for(|c| *c) => return Err(io::ErrorKind::ConnectionAborted.into()),
            hecho = tokio::time::timeout(PLAZO, self.abrir(a)) => hecho,
        };
        match hecho {
            Ok(Ok(conexion)) => {
                self.va(None);
                Ok(conexion)
            }
            Ok(Err(Nada::DelOtro(que))) => {
                self.va(None);
                Err(io::Error::new(io::ErrorKind::HostUnreachable, que))
            }
            // Uno que ya ha ido no ha dejado de ser un proxy: está cayéndose.
            Ok(Err(Nada::Suyo(Fallo::NoLoEs))) if self.ha_ido.load(Ordering::Relaxed) => {
                Err(self.no_va(Fallo::NoContesta))
            }
            Ok(Err(Nada::Suyo(fallo))) => Err(self.no_va(fallo)),
            // Con uno que ya ha ido, lo que tarda es el otro servidor.
            Err(_) if self.ha_ido.load(Ordering::Relaxed) => Err(io::ErrorKind::TimedOut.into()),
            Err(_) => Err(self.no_va(Fallo::NoContesta)),
        }
    }

    fn va(&self, fallo: Option<Fallo>) {
        self.ha_ido.fetch_or(fallo.is_none(), Ordering::Relaxed);
        self.fallo.send_if_modified(|antes| {
            let cambia = *antes != fallo;
            *antes = fallo;
            cambia
        });
    }

    fn no_va(&self, fallo: Fallo) -> io::Error {
        self.va(Some(fallo));
        io::Error::new(io::ErrorKind::NetworkUnreachable, fallo)
    }

    async fn abrir(&self, a: SocketAddr) -> Result<TcpStream, Nada> {
        let mut c = self.hasta_el().await.map_err(Nada::Suyo)?;
        let _ = c.set_nodelay(true);
        match self.proxy.clase {
            Clase::Http => self.pedir_http(&mut c, a).await?,
            Clase::Socks5 => self.pedir_socks(&mut c, a).await?,
        }
        Ok(c)
    }

    /// Una conexión con el propio proxy.
    async fn hasta_el(&self) -> Result<TcpStream, Fallo> {
        let servidor = self.proxy.servidor.trim_matches(['[', ']']);
        let ips: Vec<IpAddr> = match (servidor.parse::<IpAddr>(), &self.interfaz) {
            (Ok(ip), _) => vec![ip],
            (Err(_), Some(interfaz)) => {
                doh::resolver_ips_por_doh_en_interfaz(servidor, interfaz, PLAZO / 2)
                    .await
                    .map_err(|_| Fallo::NoSeEncuentra)?
            }
            (Err(_), None) => tokio::net::lookup_host((servidor, self.proxy.puerto))
                .await
                .map_err(|_| Fallo::NoSeEncuentra)?
                .map(|a| a.ip())
                .collect(),
        };
        if self.interfaz.is_some() && ips.iter().any(|ip| ip_es_local(*ip)) {
            return Err(Fallo::DeCasaConVpn);
        }
        for ip in ips.into_iter().take(3) {
            let a = SocketAddr::new(ip, self.proxy.puerto);
            let intento = por_interfaz(a, self.interfaz.as_deref());
            if let Ok(Ok(c)) = tokio::time::timeout(PLAZO / 4, intento).await {
                return Ok(c);
            }
        }
        Err(Fallo::NoContesta)
    }

    async fn pedir_http(&self, c: &mut TcpStream, a: SocketAddr) -> Result<(), Nada> {
        let mut pide = format!("CONNECT {a} HTTP/1.1\r\nHost: {a}\r\n");
        if let Some((usuario, clave)) = &self.proxy.cuenta {
            pide.push_str(&format!(
                "Proxy-Authorization: Basic {}\r\n",
                basica(usuario, clave)
            ));
        }
        pide.push_str("\r\n");
        c.write_all(pide.as_bytes()).await?;
        let dice = cabeceras(c).await?.ok_or(Nada::Suyo(Fallo::NoLoEs))?;
        let estado = dice
            .strip_prefix("HTTP/1.")
            .and_then(|r| r.split(' ').nth(1)?.parse::<u16>().ok())
            .ok_or(Nada::Suyo(Fallo::NoLoEs))?;
        match estado {
            200..=299 => Ok(()),
            407 => Err(Nada::Suyo(self.por_la_cuenta())),
            400 | 404 | 405 | 501 => Err(Nada::Suyo(Fallo::NoLoEs)),
            403 => Err(Nada::DelOtro("el proxy no deja ir a ese servidor")),
            _ => Err(Nada::DelOtro("el proxy no llega a ese servidor")),
        }
    }

    async fn pedir_socks(&self, c: &mut TcpStream, a: SocketAddr) -> Result<(), Nada> {
        const SIN_CUENTA: u8 = 0;
        const CON_CUENTA: u8 = 2;
        let no_lo_es = || Nada::Suyo(Fallo::NoLoEs);
        let saludo: &[u8] = if self.proxy.cuenta.is_some() {
            &[5, 2, SIN_CUENTA, CON_CUENTA]
        } else {
            &[5, 1, SIN_CUENTA]
        };
        c.write_all(saludo).await?;
        let mut elige = [0_u8; 2];
        // Uno de HTTP se queda esperando a que se le pregunte a su manera.
        let contesta = tokio::time::timeout(PLAZO / 4, c.read_exact(&mut elige)).await;
        if !matches!(contesta, Ok(Ok(_))) {
            return Err(no_lo_es());
        }
        match (elige, &self.proxy.cuenta) {
            ([5, SIN_CUENTA], _) => {}
            ([5, CON_CUENTA], Some((usuario, clave))) => {
                let corto = |t: &str| {
                    let n = u8::try_from(t.len()).ok().filter(|n| *n > 0);
                    n.ok_or(Nada::Suyo(Fallo::MalaCuenta))
                };
                let mut va = vec![1, corto(usuario)?];
                va.extend(usuario.as_bytes());
                va.push(corto(clave)?);
                va.extend(clave.as_bytes());
                c.write_all(&va).await?;
                let mut vale = [0_u8; 2];
                let leido = c.read_exact(&mut vale).await;
                if leido.is_err() || vale[1] != 0 {
                    return Err(Nada::Suyo(Fallo::MalaCuenta));
                }
            }
            ([5, 0xff], _) => return Err(Nada::Suyo(self.por_la_cuenta())),
            _ => return Err(no_lo_es()),
        }
        let mut va = vec![5, 1, 0];
        match a.ip() {
            IpAddr::V4(ip) => {
                va.push(1);
                va.extend(ip.octets());
            }
            IpAddr::V6(ip) => {
                va.push(4);
                va.extend(ip.octets());
            }
        }
        va.extend(a.port().to_be_bytes());
        c.write_all(&va).await?;
        let mut dice = [0_u8; 4];
        // Ya nos ha dejado entrar: si aquí cuelga, es que no llega.
        c.read_exact(&mut dice)
            .await
            .map_err(|_| Nada::DelOtro("el proxy no llega a ese servidor"))?;
        if dice[0] != 5 {
            return Err(no_lo_es());
        }
        match dice[1] {
            0 => {}
            2 => return Err(Nada::DelOtro("el proxy no deja ir a ese servidor")),
            _ => return Err(Nada::DelOtro("el proxy no llega a ese servidor")),
        }
        // Desde dónde sale él: no hace falta, pero va delante de lo demás.
        let largo = match dice[3] {
            1 => 4,
            4 => 16,
            3 => usize::from(c.read_u8().await?),
            _ => return Err(no_lo_es()),
        };
        let mut sobra = vec![0_u8; largo + 2];
        c.read_exact(&mut sobra).await?;
        Ok(())
    }

    fn por_la_cuenta(&self) -> Fallo {
        if self.proxy.cuenta.is_some() {
            Fallo::MalaCuenta
        } else {
            Fallo::PideCuenta
        }
    }

    fn pasarela(self: &Arc<Self>) -> Option<&Pasarela> {
        self.pasarela
            .get_or_init(|| {
                Pasarela::abrir(self)
                    .inspect_err(|e| undaload_sistema::diario::anotar("proxy", e))
                    .ok()
            })
            .as_ref()
    }
}

fn basica(usuario: &str, clave: &str) -> String {
    base64::engine::general_purpose::STANDARD.encode(format!("{usuario}:{clave}"))
}

/// Lee hasta la línea en blanco sin pasarse: lo que venga detrás ya es del otro servidor. Nada si no son cabeceras.
async fn cabeceras(c: &mut (impl AsyncRead + Unpin)) -> io::Result<Option<String>> {
    let mut leido = Vec::new();
    while !leido.ends_with(b"\r\n\r\n") {
        if leido.len() >= MAX_CABECERAS {
            return Ok(None);
        }
        match c.read_u8().await {
            Ok(b) => leido.push(b),
            // Cuelga sin contestar a lo que se le ha pedido.
            Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => return Ok(None),
            Err(e) => return Err(e),
        }
    }
    Ok(String::from_utf8(leido).ok())
}

const USUARIO: &str = "app";

/// Por donde entra lo que no sabe usar un proxy a nuestra manera: `reqwest` y los torrents. Habla HTTP y SOCKS5.
struct Pasarela {
    puerto: u16,
    clave: String,
}

impl Pasarela {
    /// En un hilo suyo: la usan clientes que se crean fuera del motor asíncrono.
    fn abrir(ruta: &Arc<Ruta>) -> io::Result<Self> {
        let clave = clave_nueva()?;
        let escucha = std::net::TcpListener::bind("127.0.0.1:0")?;
        escucha.set_nonblocking(true)?;
        let puerto = escucha.local_addr()?.port();
        let motor = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()?;
        let debil = Arc::downgrade(ruta);
        let (mut cerrada, suya) = (ruta.cerrada.subscribe(), clave.clone());
        std::thread::Builder::new()
            .name("proxy".to_owned())
            .spawn(move || {
                motor.block_on(async move {
                    let Ok(escucha) = tokio::net::TcpListener::from_std(escucha) else {
                        return;
                    };
                    let mut abiertas = tokio::task::JoinSet::new();
                    loop {
                        tokio::select! {
                            biased;
                            // También si ya no la tiene nadie. Con ella se van las que haya abiertas.
                            _ = cerrada.wait_for(|c| *c) => return,
                            Some(_) = abiertas.join_next() => {}
                            llega = escucha.accept() => {
                                let (Ok((cliente, _)), Some(ruta)) = (llega, debil.upgrade()) else {
                                    // Sin descriptores libres falla al momento: se espera a que haya.
                                    tokio::time::sleep(Duration::from_millis(200)).await;
                                    continue;
                                };
                                let clave = suya.clone();
                                abiertas.spawn(async move { ruta.atender(cliente, &clave).await });
                            }
                        }
                    }
                });
            })?;
        Ok(Self { puerto, clave })
    }
}

fn clave_nueva() -> io::Result<String> {
    let mut azar = [0_u8; 32];
    // SAFETY: escribe treinta y dos bytes en una tabla que los tiene.
    unsafe { libc::arc4random_buf(azar.as_mut_ptr().cast(), azar.len()) };
    Ok(azar.iter().map(|b| format!("{b:02x}")).collect())
}

/// Lo que se le contesta a quien no puede pasar.
enum No {
    Clave,
    Prohibido,
    SinConexion,
}

impl Ruta {
    async fn atender(self: Arc<Self>, cliente: TcpStream, clave: &str) {
        let _ = cliente.set_nodelay(true);
        let mut primero = [0_u8; 1];
        let Ok(Ok(1)) = tokio::time::timeout(PLAZO, cliente.peek(&mut primero)).await else {
            return;
        };
        if primero[0] == 5 {
            self.atender_socks(cliente, clave).await;
        } else {
            self.atender_http(cliente, clave).await;
        }
    }

    /// Un servidor, por su nombre o su dirección, ya comprobado.
    async fn a_un_servidor(&self, servidor: &str, puerto: u16) -> Result<TcpStream, No> {
        let servidor = servidor.trim_matches(['[', ']']);
        let ips = match servidor.parse::<IpAddr>() {
            Ok(ip) => vec![ip],
            Err(_) if super::client::es_host_local(servidor) => return Err(No::Prohibido),
            Err(_) => {
                let por = self.nombre().ok_or(No::SinConexion)?;
                doh::resolver_ips_por_doh_en_interfaz(servidor, &por, PLAZO)
                    .await
                    .map_err(|_| No::SinConexion)?
            }
        };
        if ips.iter().any(|ip| ip_es_local(*ip)) {
            return Err(No::Prohibido);
        }
        for ip in ips.into_iter().take(3) {
            if let Ok(c) = self.conectar(SocketAddr::new(ip, puerto)).await {
                return Ok(c);
            }
        }
        Err(No::SinConexion)
    }

    fn nombre(&self) -> Option<String> {
        let rutas = rutas().read().unwrap_or_else(PoisonError::into_inner);
        let suyo = rutas
            .iter()
            .find(|(_, r)| std::ptr::eq(Arc::as_ptr(r), self));
        suyo.map(|(nombre, _)| nombre.clone())
    }

    async fn atender_http(&self, mut cliente: TcpStream, clave: &str) {
        let Ok(Ok(Some(pide))) = tokio::time::timeout(PLAZO, cabeceras(&mut cliente)).await else {
            return;
        };
        let Some(pedido) = Pedido::leer(&pide) else {
            let _ = cliente
                .write_all(
                    b"HTTP/1.1 400 Bad Request\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                )
                .await;
            return;
        };
        let fin = if pedido.credencial.as_deref() == Some(&*basica(USUARIO, clave)) {
            self.a_un_servidor(&pedido.servidor, pedido.puerto).await
        } else {
            Err(No::Clave)
        };
        match (fin, pedido.reenviar) {
            (Ok(mut servidor), reenviar) => {
                let listo = match reenviar {
                    Some(suyo) => servidor.write_all(suyo.as_bytes()).await,
                    None => {
                        cliente
                            .write_all(b"HTTP/1.1 200 Connection established\r\n\r\n")
                            .await
                    }
                };
                if listo.is_ok() {
                    let _ = copy_bidirectional(&mut cliente, &mut servidor).await;
                }
            }
            (Err(No::Clave), _) => {
                let _ = cliente
                    .write_all(b"HTTP/1.1 407 Proxy Authentication Required\r\nProxy-Authenticate: Basic realm=\"app\"\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
                    .await;
            }
            (Err(que), None) => {
                let estado = match que {
                    No::Prohibido => "403 Forbidden",
                    _ => "502 Bad Gateway",
                };
                let dice =
                    format!("HTTP/1.1 {estado}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
                let _ = cliente.write_all(dice.as_bytes()).await;
            }
            // Sin cifrar, lo que se conteste parecería del otro servidor: se cuelga.
            (Err(_), Some(_)) => {}
        }
    }

    async fn atender_socks(&self, mut c: TcpStream, clave: &str) {
        let hecho = async {
            let saludo = c.read_u16().await? & 0xff;
            let mut formas = vec![0_u8; usize::from(saludo)];
            c.read_exact(&mut formas).await?;
            if !formas.contains(&2) {
                c.write_all(&[5, 0xff]).await?;
                return Ok(None);
            }
            c.write_all(&[5, 2]).await?;
            c.read_u8().await?;
            let mut dicho = Vec::new();
            for _ in 0..2 {
                let mut texto = vec![0_u8; usize::from(c.read_u8().await?)];
                c.read_exact(&mut texto).await?;
                dicho.push(texto);
            }
            let vale = dicho[0] == USUARIO.as_bytes() && dicho[1] == clave.as_bytes();
            c.write_all(&[1, u8::from(!vale)]).await?;
            if !vale {
                return Ok(None);
            }
            let mut orden = [0_u8; 4];
            c.read_exact(&mut orden).await?;
            let servidor = match orden[3] {
                1 => {
                    let mut ip = [0_u8; 4];
                    c.read_exact(&mut ip).await?;
                    IpAddr::from(ip).to_string()
                }
                4 => {
                    let mut ip = [0_u8; 16];
                    c.read_exact(&mut ip).await?;
                    IpAddr::from(ip).to_string()
                }
                _ => {
                    let mut nombre = vec![0_u8; usize::from(c.read_u8().await?)];
                    c.read_exact(&mut nombre).await?;
                    String::from_utf8_lossy(&nombre).into_owned()
                }
            };
            let puerto = c.read_u16().await?;
            // Solo conectar: ni escuchar ni mandar paquetes sueltos.
            Ok::<_, io::Error>((orden[1] == 1).then_some((servidor, puerto)))
        };
        let Ok(Ok(Some((servidor, puerto)))) = tokio::time::timeout(PLAZO, hecho).await else {
            return;
        };
        let (estado, hasta) = match self.a_un_servidor(&servidor, puerto).await {
            Ok(hasta) => (0, Some(hasta)),
            Err(No::Prohibido) => (2, None),
            Err(_) => (4, None),
        };
        let dicho = c.write_all(&[5, estado, 0, 1, 0, 0, 0, 0, 0, 0]).await;
        if let (Ok(()), Some(mut servidor)) = (dicho, hasta) {
            let _ = copy_bidirectional(&mut c, &mut servidor).await;
        }
    }
}

struct Pedido {
    servidor: String,
    puerto: u16,
    credencial: Option<String>,
    /// Lo que se le manda al servidor, si va sin cifrar.
    reenviar: Option<String>,
}

impl Pedido {
    fn leer(cabeceras: &str) -> Option<Self> {
        let mut lineas = cabeceras.trim_end().split("\r\n");
        let mut primera = lineas.next()?.split(' ');
        let (metodo, destino, version) = (primera.next()?, primera.next()?, primera.next()?);
        let (mut credencial, mut suyas) = (None, String::new());
        for linea in lineas {
            let (nombre, valor) = linea.split_once(':')?;
            match nombre.trim().to_ascii_lowercase().as_str() {
                "proxy-authorization" => {
                    credencial = valor.trim().strip_prefix("Basic ").map(str::to_owned);
                }
                // Cada conexión lleva una sola petición: la siguiente puede ir a otro servidor.
                "connection" | "proxy-connection" => {}
                _ => {
                    suyas.push_str(linea);
                    suyas.push_str("\r\n");
                }
            }
        }
        if metodo == "CONNECT" {
            let (servidor, puerto) = destino.rsplit_once(':')?;
            return Some(Self {
                servidor: servidor.to_ascii_lowercase(),
                puerto: puerto.parse().ok()?,
                credencial,
                reenviar: None,
            });
        }
        let url = reqwest::Url::parse(destino)
            .ok()
            .filter(|u| u.scheme() == "http")?;
        let consulta = url.query().map(|q| format!("?{q}")).unwrap_or_default();
        Some(Self {
            servidor: url.host_str()?.to_ascii_lowercase(),
            puerto: url.port_or_known_default()?,
            credencial,
            reenviar: Some(format!(
                "{metodo} {}{consulta} {version}\r\n{suyas}Connection: close\r\n\r\n",
                url.path()
            )),
        })
    }
}

#[cfg(test)]
pub(crate) mod pruebas {
    use super::*;
    use crate::net::{HttpTransport as _, Request, ReqwestTransport, TransportError};
    use tokio::net::TcpListener;

    /// Un proxy de mentira. Apunta lo que le piden y lo lleva todo a servidores de este Mac.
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

    /// Lo que hace con quien entra.
    #[derive(Clone, Copy, PartialEq, Eq)]
    pub(crate) enum Como {
        Bien,
        /// Pide «ana» y «secreta».
        ConCuenta,
        Calla,
        Cuelga,
        Web,
        NoDeja,
    }

    impl DeMentira {
        pub(crate) async fn abrir(
            como: Como,
            a: impl Fn(&str) -> Option<SocketAddr> + Send + Sync + 'static,
        ) -> Self {
            let escucha = TcpListener::bind("127.0.0.1:0").await.expect("puerto");
            let puerto = escucha.local_addr().expect("dirección").port();
            let pedidos = Arc::new(Mutex::new(Vec::new()));
            let (suyos, a) = (pedidos.clone(), Arc::new(a));
            let tarea = tokio::spawn(async move {
                let mut abiertas = tokio::task::JoinSet::new();
                while let Ok((c, _)) = escucha.accept().await {
                    let (suyos, a) = (suyos.clone(), a.clone());
                    abiertas.spawn(async move {
                        let _ = servir(c, como, &suyos, &*a).await;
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

        pub(crate) fn como(&self, clase: Clase, cuenta: Option<(&str, &str)>) -> Proxy {
            Proxy {
                clase,
                servidor: "127.0.0.1".to_owned(),
                puerto: self.puerto,
                cuenta: cuenta.map(|(u, c)| (u.to_owned(), c.to_owned())),
            }
        }
    }

    async fn servir(
        mut c: TcpStream,
        como: Como,
        pedidos: &Mutex<Vec<String>>,
        a: &(impl Fn(&str) -> Option<SocketAddr> + ?Sized),
    ) -> io::Result<()> {
        match como {
            Como::Calla => std::future::pending::<()>().await,
            // Con algo leído: si no, a veces cuelga antes de que haya terminado de conectar.
            Como::Cuelga => return c.read_u8().await.map(drop),
            Como::Web => {
                let _ = cabeceras(&mut c).await;
                return c.write_all(b"HTTP/1.1 400 Bad Request\r\n\r\n").await;
            }
            _ => {}
        }
        let mut primero = [0_u8; 1];
        c.peek(&mut primero).await?;
        let socks = primero[0] == 5;
        let destino = if socks {
            let cuantas = usize::from(c.read_u16().await? & 0xff);
            let mut formas = vec![0; cuantas];
            c.read_exact(&mut formas).await?;
            if como == Como::ConCuenta {
                if !formas.contains(&2) {
                    return c.write_all(&[5, 0xff]).await;
                }
                c.write_all(&[5, 2]).await?;
                c.read_u8().await?;
                let mut dicho = Vec::new();
                for _ in 0..2 {
                    let mut t = vec![0; usize::from(c.read_u8().await?)];
                    c.read_exact(&mut t).await?;
                    dicho.push(String::from_utf8(t).expect("texto"));
                }
                let vale = dicho == ["ana", "secreta"];
                c.write_all(&[1, u8::from(!vale)]).await?;
                if !vale {
                    return Ok(());
                }
            } else {
                c.write_all(&[5, 0]).await?;
            }
            let mut orden = [0; 4];
            c.read_exact(&mut orden).await?;
            assert_ne!(
                orden[3], 3,
                "nunca un nombre: los pregunta la app por dentro"
            );
            let mut ip = vec![0; if orden[3] == 1 { 4 } else { 16 }];
            c.read_exact(&mut ip).await?;
            let ip = <[u8; 4]>::try_from(&*ip).map_or_else(
                |_| IpAddr::from(<[u8; 16]>::try_from(&*ip).expect("v6")),
                IpAddr::from,
            );
            SocketAddr::new(ip, c.read_u16().await?).to_string()
        } else {
            let pide = cabeceras(&mut c).await?.expect("cabeceras");
            let vale = format!("Proxy-Authorization: Basic {}", basica("ana", "secreta"));
            if como == Como::ConCuenta && !pide.contains(&vale) {
                return c.write_all(b"HTTP/1.1 407 No\r\n\r\n").await;
            }
            let destino = pide.strip_prefix("CONNECT ").expect("solo conecta");
            destino.split(' ').next().expect("destino").to_owned()
        };
        pedidos.lock().expect("pedidos").push(destino.clone());
        let hasta = a(&destino).filter(|_| como != Como::NoDeja);
        let Some(hasta) = hasta else {
            let no: &[u8] = if socks {
                &[5, 2, 0, 1, 0, 0, 0, 0, 0, 0]
            } else {
                b"HTTP/1.1 403 No\r\n\r\n"
            };
            return c.write_all(no).await;
        };
        let mut s = TcpStream::connect(hasta).await?;
        let si: &[u8] = if socks {
            &[5, 0, 0, 1, 0, 0, 0, 0, 0, 0]
        } else {
            b"HTTP/1.1 200 Vale\r\n\r\n"
        };
        c.write_all(si).await?;
        copy_bidirectional(&mut c, &mut s).await?;
        Ok(())
    }

    /// Una web de mentira: contesta según la ruta y apunta quién llega.
    pub(crate) async fn web(
        contesta: impl Fn(&str) -> String + Send + Sync + 'static,
    ) -> (SocketAddr, Arc<Mutex<Vec<String>>>) {
        let escucha = TcpListener::bind("127.0.0.1:0").await.expect("puerto");
        let donde = escucha.local_addr().expect("dirección");
        let llegan = Arc::new(Mutex::new(Vec::new()));
        let suyos = llegan.clone();
        tokio::spawn(async move {
            let contesta = Arc::new(contesta);
            while let Ok((mut c, _)) = escucha.accept().await {
                let (suyos, contesta) = (suyos.clone(), contesta.clone());
                tokio::spawn(async move {
                    let Ok(Some(pide)) = cabeceras(&mut c).await else {
                        return;
                    };
                    let primera = pide.lines().next().unwrap_or_default().to_owned();
                    suyos.lock().expect("llegan").push(pide);
                    let _ = c.write_all(contesta(&primera).as_bytes()).await;
                });
            }
        });
        (donde, llegan)
    }

    /// Contesta a las preguntas de nombres: todos llevan a `ip`, menos «casa», que lleva a la red de casa.
    pub(crate) async fn nombres(ip: [u8; 4]) -> (SocketAddr, Arc<Mutex<Vec<String>>>) {
        let escucha = TcpListener::bind("127.0.0.1:0").await.expect("puerto");
        let donde = escucha.local_addr().expect("dirección");
        let preguntas = Arc::new(Mutex::new(Vec::new()));
        let suyas = preguntas.clone();
        tokio::spawn(async move {
            while let Ok((mut c, _)) = escucha.accept().await {
                let suyas = suyas.clone();
                tokio::spawn(async move {
                    while let Ok(Some(pide)) = cabeceras(&mut c).await {
                        let largo = pide.lines().find_map(|l| {
                            let (n, v) = l.split_once(':')?;
                            n.eq_ignore_ascii_case("content-length")
                                .then(|| v.trim().parse().ok())?
                        });
                        let mut pregunta: Vec<u8> = vec![0; largo.expect("largo")];
                        c.read_exact(&mut pregunta).await.expect("pregunta");
                        let (mut nombre, mut i) = (Vec::new(), 12);
                        while pregunta[i] > 0 {
                            let n = usize::from(pregunta[i]);
                            nombre.push(
                                String::from_utf8(pregunta[i + 1..=i + n].to_vec()).expect("texto"),
                            );
                            i += n + 1;
                        }
                        let nombre = nombre.join(".");
                        let ip = if nombre.starts_with("casa") {
                            [192, 168, 1, 1]
                        } else {
                            ip
                        };
                        suyas.lock().expect("preguntas").push(nombre);
                        pregunta[2] |= 0x80;
                        pregunta[7] = 1;
                        pregunta.extend([0xc0, 12, 0, 1, 0, 1, 0, 0, 0, 60, 0, 4]);
                        pregunta.extend(ip);
                        let dice = format!(
                            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n",
                            pregunta.len()
                        );
                        c.write_all(dice.as_bytes()).await.expect("contesta");
                        c.write_all(&pregunta).await.expect("contesta");
                    }
                });
            }
        });
        (donde, preguntas)
    }

    pub(crate) fn doh_de_mentira() -> Vec<String> {
        vec!["http://9.9.9.9/dns-query".to_owned()]
    }

    fn bien(cuerpo: &str) -> String {
        format!(
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{cuerpo}",
            cuerpo.len()
        )
    }

    /// Todo va por el proxy, con su dirección ya preguntada por dentro, en los dos idiomas y con cuenta o sin ella.
    #[tokio::test]
    async fn se_llega_por_el_y_los_nombres_se_preguntan_dentro() {
        for (clase, como) in [
            (Clase::Http, Como::Bien),
            (Clase::Http, Como::ConCuenta),
            (Clase::Socks5, Como::Bien),
            (Clase::Socks5, Como::ConCuenta),
        ] {
            let (web, llegan) = web(|pide| {
                if pide.contains("/salta") {
                    "HTTP/1.1 302 No\r\nLocation: http://otra.ejemplo/fin\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_owned()
                } else {
                    bien("hola")
                }
            })
            .await;
            let (dns, preguntas) = nombres([203, 0, 113, 7]).await;
            let proxy = DeMentira::abrir(como, move |a| {
                Some(if a == "9.9.9.9:80" { dns } else { web })
            })
            .await;
            let cuenta = (como == Como::ConCuenta).then_some(("ana", "secreta"));
            let por = poner_con_doh(proxy.como(clase, cuenta), None, doh_de_mentira());
            for red in [
                ReqwestTransport::new(Duration::from_secs(10), None)
                    .with_interface(Some(por.clone()))
                    .solo_publico(),
                ReqwestTransport::new(Duration::from_secs(10), None)
                    .with_interface(Some(por.clone())),
            ] {
                let r = red
                    .get(Request::get("http://una.ejemplo/salta?q=a%20b", Vec::new()))
                    .await
                    .expect("llega");
                assert_eq!((r.status, r.body_text().as_str()), (200, "hola"));
            }
            let pedidos = proxy.pedidos();
            assert!(!pedidos.is_empty());
            assert!(
                pedidos
                    .iter()
                    .all(|p| p == "9.9.9.9:80" || p == "203.0.113.7:80"),
                "{pedidos:?}"
            );
            let preguntas = preguntas.lock().expect("preguntas").clone();
            assert_eq!(
                preguntas.iter().filter(|p| *p == "una.ejemplo").count(),
                1,
                "{preguntas:?}"
            );
            assert!(preguntas.iter().any(|p| p == "otra.ejemplo"));
            let llegan = llegan.lock().expect("llegan").clone();
            assert!(
                llegan[0].starts_with("GET /salta?q=a%20b HTTP/1.1"),
                "{llegan:?}"
            );
            assert!(
                llegan.iter().all(|l| !l.to_lowercase().contains("proxy-")),
                "la clave no sale: {llegan:?}"
            );
            assert_eq!(fallo(&por), None);
            assert_eq!(comprobar(&por).await, Ok(()));
            quitar(&por);
        }
    }

    /// Lo contrario, que es lo que importa: si no va, no llega nada a nadie y se dice por qué.
    #[tokio::test]
    async fn si_falla_no_sale_nada_y_se_dice_por_que() {
        for clase in [Clase::Http, Clase::Socks5] {
            for (como, cuenta, motivo) in [
                (Como::Cuelga, None, Fallo::NoLoEs),
                (Como::Web, None, Fallo::NoLoEs),
                (Como::ConCuenta, None, Fallo::PideCuenta),
                (Como::ConCuenta, Some(("ana", "otra")), Fallo::MalaCuenta),
            ] {
                let (web, llegan) = web(|_| bien("no debería")).await;
                let proxy = DeMentira::abrir(como, move |_| Some(web)).await;
                let por = poner_con_doh(proxy.como(clase, cuenta), None, doh_de_mentira());
                let red = ReqwestTransport::new(Duration::from_secs(10), None)
                    .with_interface(Some(por.clone()));
                for url in [
                    format!("http://{web}/"),
                    "http://203.0.113.7/".to_owned(),
                    "https://203.0.113.7/".to_owned(),
                    "http://una.ejemplo/".to_owned(),
                ] {
                    let fin = red.get(Request::get(&url, Vec::new())).await;
                    let fin = fin.expect_err(&url);
                    if !url.contains("127.0.0.1") {
                        assert_eq!(
                            fin,
                            TransportError::SinSalida(motivo.dicho()),
                            "{url} {clase:?}"
                        );
                    }
                }
                assert_eq!(fallo(&por), Some(motivo));
                assert_eq!(comprobar(&por).await, Err(motivo.dicho().to_owned()));
                assert!(
                    llegan.lock().expect("llegan").is_empty(),
                    "nada llega por fuera"
                );
                quitar(&por);
                assert!(
                    red.get(Request::get("http://203.0.113.7/", Vec::new()))
                        .await
                        .is_err()
                );
            }
        }
        // Uno que acepta y se calla.
        let mudo = DeMentira::abrir(Como::Calla, |_| None).await;
        let por = poner_con_doh(mudo.como(Clase::Http, None), None, doh_de_mentira());
        assert_eq!(
            comprobar(&por).await,
            Err(Fallo::NoContesta.dicho().to_owned())
        );
        quitar(&por);
        // Uno que no está.
        let nadie = TcpListener::bind("127.0.0.1:0")
            .await
            .expect("puerto")
            .local_addr()
            .expect("a")
            .port();
        let proxy = Proxy {
            clase: Clase::Socks5,
            servidor: "127.0.0.1".into(),
            puerto: nadie,
            cuenta: None,
        };
        let por = poner_con_doh(proxy, None, doh_de_mentira());
        assert_eq!(
            comprobar(&por).await,
            Err(Fallo::NoContesta.dicho().to_owned())
        );
        quitar(&por);
    }

    /// Que un servidor no conteste, o que el proxy no lo deje, no es un fallo del proxy.
    #[tokio::test]
    async fn lo_que_no_deja_no_es_que_este_caido() {
        for clase in [Clase::Http, Clase::Socks5] {
            let proxy = DeMentira::abrir(Como::NoDeja, |_| None).await;
            let por = poner_con_doh(proxy.como(clase, None), None, doh_de_mentira());
            let a = SocketAddr::from(([203, 0, 113, 7], 443));
            assert!(crate::net::conectar_por(a, Some(&por)).await.is_err());
            assert_eq!(fallo(&por), None);
            assert!(
                comprobar(&por)
                    .await
                    .is_err_and(|m| m.contains("no deja llegar a Internet"))
            );
            quitar(&por);
        }
    }

    /// Ni una dirección de casa ni un nombre que lleve a ella, aunque el proxy esté en casa y pudiera llegar.
    #[tokio::test]
    async fn por_el_no_se_entra_en_la_red_de_casa() {
        let (dns, _) = nombres([203, 0, 113, 7]).await;
        let proxy = DeMentira::abrir(Como::Bien, move |_| Some(dns)).await;
        let por = poner_con_doh(proxy.como(Clase::Socks5, None), None, doh_de_mentira());
        for a in [
            "192.168.1.1:80",
            "127.0.0.1:80",
            "[::1]:80",
            "100.64.0.1:80",
        ] {
            assert!(
                crate::net::conectar_por(a.parse().expect("a"), Some(&por))
                    .await
                    .is_err(),
                "{a}"
            );
        }
        let red =
            ReqwestTransport::new(Duration::from_secs(5), None).with_interface(Some(por.clone()));
        for url in [
            "http://casa.ejemplo/",
            "http://localhost/",
            "http://192.168.1.1/",
            "https://casa.ejemplo/",
        ] {
            assert!(
                red.get(Request::get(url, Vec::new())).await.is_err(),
                "{url}"
            );
        }
        assert!(
            proxy.pedidos().iter().all(|p| p == "9.9.9.9:80"),
            "{:?}",
            proxy.pedidos()
        );
        quitar(&por);
    }

    /// Con una VPN, al proxy se llega por ella; y uno de casa o de este Mac no vale, porque saldría por su cuenta.
    #[tokio::test]
    async fn con_vpn_se_llega_por_ella_o_no_se_llega() {
        let proxy = DeMentira::abrir(Como::Bien, |_| None).await;
        let por = poner_con_doh(
            proxy.como(Clase::Http, None),
            Some("lo0".into()),
            doh_de_mentira(),
        );
        assert_eq!(
            comprobar(&por).await,
            Err(Fallo::DeCasaConVpn.dicho().to_owned())
        );
        assert!(proxy.pedidos().is_empty());
        quitar(&por);
        // La VPN no está: no se prueba por otro sitio.
        let fuera = Proxy {
            clase: Clase::Http,
            servidor: "203.0.113.9".into(),
            puerto: 1,
            cuenta: None,
        };
        let por = poner_con_doh(fuera, Some("utun-que-no-hay".into()), doh_de_mentira());
        assert_eq!(
            comprobar(&por).await,
            Err(Fallo::NoContesta.dicho().to_owned())
        );
        quitar(&por);
    }

    /// Lo que no sabe de proxys, si se le da su nombre, no sale.
    #[tokio::test]
    async fn quien_no_lo_conoce_falla_en_cerrado() {
        let (web, llegan) = web(|_| bien("no")).await;
        let proxy = DeMentira::abrir(Como::Bien, move |_| Some(web)).await;
        let por = poner_con_doh(proxy.como(Clase::Http, None), None, doh_de_mentira());
        for nombre in [por.as_str(), SIN_LISTO] {
            assert!(nombre.len() > 15, "no puede ser el de una interfaz");
            let suelto = reqwest::Client::builder()
                .no_proxy()
                .interface(nombre)
                .build();
            if let Ok(suelto) = suelto {
                assert!(suelto.get(format!("http://{web}/")).send().await.is_err());
            }
        }
        assert!(
            crate::net::conectar_por(web, Some(SIN_LISTO))
                .await
                .is_err()
        );
        let sin = ReqwestTransport::new(Duration::from_secs(3), None)
            .with_interface(Some(SIN_LISTO.into()));
        assert!(
            sin.get(Request::get(format!("http://{web}/"), Vec::new()))
                .await
                .is_err()
        );
        assert!(llegan.lock().expect("llegan").is_empty());
        quitar(&por);
    }

    /// La pasarela es de la app: otro programa de este Mac no puede usarla. Y al quitar el proxy se corta lo que lleve.
    #[tokio::test]
    async fn la_pasarela_pide_su_clave_y_se_cierra_con_el() {
        let (web, llegan) = web(|_| bien("x")).await;
        let proxy = DeMentira::abrir(Como::Bien, move |_| Some(web)).await;
        let por = poner_con_doh(proxy.como(Clase::Http, None), None, doh_de_mentira());
        let paso = para_torrents(&por).expect("pasarela");
        let (clave, puerto) = paso
            .strip_prefix("socks5h://app:")
            .and_then(|r| r.split_once("@127.0.0.1:"))
            .expect("forma");
        let puerto: u16 = puerto.parse().expect("puerto");
        for pide in [
            "CONNECT 203.0.113.7:80 HTTP/1.1\r\n\r\n".to_owned(),
            format!(
                "GET http://203.0.113.7/ HTTP/1.1\r\nProxy-Authorization: Basic {}\r\n\r\n",
                basica("app", "otra")
            ),
        ] {
            let mut c = TcpStream::connect(("127.0.0.1", puerto))
                .await
                .expect("conecta");
            c.write_all(pide.as_bytes()).await.expect("pide");
            let mut dice = String::new();
            c.read_to_string(&mut dice).await.expect("contesta");
            assert!(dice.starts_with("HTTP/1.1 407"), "{dice}");
        }
        assert!(proxy.pedidos().is_empty() && llegan.lock().expect("llegan").is_empty());
        let mut c = TcpStream::connect(("127.0.0.1", puerto))
            .await
            .expect("conecta");
        let pide = format!(
            "CONNECT 203.0.113.7:80 HTTP/1.1\r\nProxy-Authorization: Basic {}\r\n\r\n",
            basica("app", clave)
        );
        c.write_all(pide.as_bytes()).await.expect("pide");
        assert!(
            cabeceras(&mut c)
                .await
                .expect("contesta")
                .expect("cabeceras")
                .starts_with("HTTP/1.1 200")
        );
        quitar(&por);
        let mut resto = Vec::new();
        let fin = tokio::time::timeout(Duration::from_secs(3), c.read_to_end(&mut resto)).await;
        assert!(fin.is_ok() && resto.is_empty(), "se corta");
        assert!(TcpStream::connect(("127.0.0.1", puerto)).await.is_err());
    }

    #[test]
    fn el_mismo_es_el_mismo_y_nada_ensena_la_clave() {
        let uno = Proxy {
            clase: Clase::Http,
            servidor: "proxy.ejemplo".into(),
            puerto: 8080,
            cuenta: Some(("ana".into(), "secreta".into())),
        };
        let por = poner(uno.clone(), None);
        assert_eq!(poner(uno.clone(), Some("  ".into())), por);
        let otra = Proxy {
            cuenta: None,
            ..uno.clone()
        };
        let otro = poner(otra, None);
        assert_ne!(otro, por);
        let dicho = format!("{uno:?}");
        assert!(
            !dicho.contains("secreta") && !dicho.contains("ana") && !dicho.contains("ejemplo"),
            "{dicho}"
        );
        quitar(&por);
        quitar(&otro);
    }
}
