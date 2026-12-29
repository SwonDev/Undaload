//! Apertura automática de puertos en el router y diagnóstico de red (sin interfaz).
//!
//! Orden de intento: **PCP → NAT-PMP → UPnP IGD**. Nunca delega en el UPnP interno del motor
//! (dos mapeos compiten entre sí). Cada paso tiene un límite de 5 segundos.
//!
//! Lo que se pide queda antes en los [`Apuntes`]: si la app muere de golpe, se cierra al volver a abrirla.
//!
//! [`abrir`] devuelve el [`Diagnostico`] y, si se abrió al menos un puerto, un [`Mapeo`] que
//! renueva las concesiones a mitad de su duración y las cierra al soltarlo.

mod apuntes;
mod dueno;

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, UdpSocket};
use std::num::NonZeroU16;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, SystemTime};

use crab_nat::{
    GatewayAddress, InternetProtocol, PortMapping, PortMappingOptions, TimeoutConfig, natpmp, pcp,
};
use igd_next::aio::Gateway;
use igd_next::aio::tokio::{Tokio, search_gateway};
use igd_next::{AddPortError, PortMappingProtocol, SearchOptions};
use serde::{Deserialize, Serialize};
use tokio::sync::oneshot;

pub use apuntes::Apuntes;
use dueno::{Dueno, Preguntas};

/// Tiempo máximo permitido para cada paso de red o consulta al sistema.
const ESPERA_PASO: Duration = Duration::from_secs(5);
/// Duración de concesión solicitada al router (2 horas, recomendada por RFC 6886).
const CONCESION_SEGUNDOS: u32 = 7200;
/// Mínimo y máximo intervalo entre renovaciones automáticas.
const RENOVACION_MIN: Duration = Duration::from_secs(30);
const RENOVACION_MAX: Duration = Duration::from_secs(3600);
/// Etiqueta visible en la tabla de mapeos UPnP del router.
const DESCRIPCION_UPNP: &str = "Undaload";

/// Protocolo de transporte del puerto a mapear.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Protocolo {
    /// TCP.
    Tcp,
    /// UDP.
    Udp,
}

impl Protocolo {
    fn a_crab(self) -> InternetProtocol {
        match self {
            Self::Tcp => InternetProtocol::Tcp,
            Self::Udp => InternetProtocol::Udp,
        }
    }

    fn de_crab(p: InternetProtocol) -> Self {
        match p {
            InternetProtocol::Tcp => Self::Tcp,
            InternetProtocol::Udp => Self::Udp,
        }
    }

    fn a_igd(self) -> PortMappingProtocol {
        match self {
            Self::Tcp => PortMappingProtocol::TCP,
            Self::Udp => PortMappingProtocol::UDP,
        }
    }

    /// Nombre corto en mayúsculas para mostrar en guías.
    #[must_use]
    pub fn nombre(self) -> &'static str {
        match self {
            Self::Tcp => "TCP",
            Self::Udp => "UDP",
        }
    }
}

/// Protocolo del router que aceptó los mapeos.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Metodo {
    /// UPnP IGD.
    Upnp,
    /// NAT-PMP (RFC 6886).
    NatPmp,
    /// PCP (RFC 6887).
    Pcp,
}

impl Metodo {
    /// Nombre legible para informes.
    #[must_use]
    pub fn nombre(self) -> &'static str {
        match self {
            Self::Upnp => "UPnP",
            Self::NatPmp => "NAT-PMP",
            Self::Pcp => "PCP",
        }
    }
}

/// Causa detectada cuando no se logra conectividad entrante.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Problema {
    /// No se pudo determinar la puerta de enlace por defecto.
    SinRouter,
    /// El router no responde ni a PCP, ni a NAT-PMP, ni a UPnP.
    RouterNoAdmite,
    /// La dirección externa del router está en 100.64.0.0/10 (CGNAT del operador).
    Cgnat,
    /// La dirección externa del router es privada (otro router delante).
    DobleNat,
    /// El router rechazó el mapeo por una razón concreta.
    Rechazado(String),
    /// En el router ese puerto ya es de otro aparato: hay que usar otro.
    Ocupado {
        /// Ha dicho de quién es, y no es de este Mac. Si no lo dice, puede ser una regla que puso aquí la persona.
        consta: bool,
    },
    /// El cortafuegos de macOS está bloqueando conexiones entrantes.
    CortafuegosMac,
    /// Los torrents salen por una VPN o un proxy: al router de casa no se le pide nada, que enseñaría la dirección que se
    /// quiere tapar.
    PorOtroLado,
    /// La persona no ha dejado que Undaload use la red local.
    SinPermiso,
}

/// Instantánea del diagnóstico de red y puertos.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Diagnostico {
    /// Dirección local usada para hablar con el router.
    pub ip_local: Option<IpAddr>,
    /// Dirección de la puerta de enlace por defecto.
    pub ip_router: Option<IpAddr>,
    /// Dirección externa declarada por el router, si la informó.
    pub ip_externa: Option<IpAddr>,
    /// Método que abrió los puertos, si alguno funcionó.
    pub metodo: Option<Metodo>,
    /// Puertos abiertos con éxito (externo == interno).
    pub abiertos: Vec<(u16, Protocolo)>,
    /// Problema principal detectado, si lo hay.
    pub problema: Option<Problema>,
}

impl Diagnostico {
    /// `true` si el router abrió puertos pero no devolvió una dirección IP externa confirmada
    /// (por lo que no se puede descartar CGNAT ni doble NAT).
    #[must_use]
    pub fn abierto_sin_ip_externa(&self) -> bool {
        !self.abiertos.is_empty() && self.ip_externa.is_none()
    }
}

/// Estado del cortafuegos integrado de macOS (solo lectura).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EstadoCortafuegos {
    /// El cortafuegos está encendido (`State = 1` o `State = 2`).
    pub activo: bool,
    /// «Bloquear todas las conexiones entrantes» está encendido.
    pub bloquear_todo: bool,
}

/// Lo que ha decidido la persona sobre las conexiones entrantes de un programa.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Permiso {
    /// Entran, o el cortafuegos está apagado.
    Concedido,
    /// Se eligió no dejarlas entrar.
    Denegado,
    /// macOS lo ha preguntado y nadie ha contestado: mientras tanto no entran.
    Pendiente,
}

/// Busca `programa` en la salida de `socketfilterfw --listapps`. `--getappblocked` no sirve: dice que
/// está permitido hasta lo que no existe.
fn permiso_en_lista(lista: &str, programa: &std::path::Path) -> Permiso {
    // macOS lo apunta por su sitio de verdad, y a `amuled` se puede llegar por un enlace.
    let programa = programa.canonicalize().unwrap_or_else(|_| programa.into());
    let mut lineas = lista.lines();
    while let Some(linea) = lineas.next() {
        let Some((numero, ruta)) = linea.split_once(" : ") else {
            continue;
        };
        if numero.trim().parse::<u32>().is_err() || std::path::Path::new(ruta.trim()) != programa {
            continue;
        }
        let bloqueado = lineas
            .next()
            .is_some_and(|l| l.to_ascii_lowercase().contains("block"));
        return if bloqueado {
            Permiso::Denegado
        } else {
            Permiso::Concedido
        };
    }
    Permiso::Pendiente
}

/// ¿Deja entrar macOS conexiones a este programa? Vale para los que no llevan firma de Apple: a los
/// firmados los admite sin apuntarlos. `None` si macOS no contesta: ni se culpa al cortafuegos ni
/// se da por abierto.
pub async fn permiso_entrante(programa: &std::path::Path) -> Option<Permiso> {
    if !estado_cortafuegos().await?.activo {
        return Some(Permiso::Concedido);
    }
    let lista = tokio::time::timeout(
        ESPERA_PASO,
        tokio::process::Command::new("/usr/libexec/ApplicationFirewall/socketfilterfw")
            .arg("--listapps")
            .kill_on_drop(true)
            .output(),
    )
    .await
    .ok()?
    .ok()?;
    let texto = String::from_utf8_lossy(&lista.stdout);
    // Sin la cabecera no es la lista: no estar en ella no significaría nada.
    (lista.status.success() && texto.contains("number of apps"))
        .then(|| permiso_en_lista(&texto, programa))
}

/// Concesión viva de puertos en el router.
///
/// Renueva automáticamente a mitad de la duración de concesión mientras vive y cierra todos los
/// mapeos al soltarlo (o de forma determinista con [`Mapeo::cerrar`]).
pub struct Mapeo {
    metodo: Metodo,
    abiertos: Vec<(u16, Protocolo)>,
    ip_externa: Option<IpAddr>,
    desde: SystemTime,
    perdido: Arc<AtomicBool>,
    cerrar_tx: Option<oneshot::Sender<()>>,
    hecho_rx: Option<oneshot::Receiver<()>>,
}

impl std::fmt::Debug for Mapeo {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Mapeo")
            .field("metodo", &self.metodo)
            .field("abiertos", &self.abiertos)
            .field("ip_externa", &self.ip_externa)
            .finish()
    }
}

impl Mapeo {
    /// Protocolo utilizado.
    #[must_use]
    pub fn metodo(&self) -> Metodo {
        self.metodo
    }

    /// Lista de puertos abiertos.
    #[must_use]
    pub fn abiertos(&self) -> &[(u16, Protocolo)] {
        &self.abiertos
    }

    /// Cuándo los abrió el router.
    #[must_use]
    pub fn desde(&self) -> SystemTime {
        self.desde
    }

    /// ¿Ha dejado alguno de ser suyo? El router se lo ha dado a otro aparato, y hay que volver a pedirlos.
    #[must_use]
    pub fn perdido(&self) -> bool {
        self.perdido.load(Ordering::Acquire)
    }

    /// Unos que no son de ningún router, para probar quien los tiene. Lo que devuelve además dice si se han
    /// cerrado.
    #[doc(hidden)]
    #[must_use]
    pub fn simulado(abiertos: Vec<(u16, Protocolo)>) -> (Self, oneshot::Receiver<()>) {
        let (cerrar_tx, cerrado) = oneshot::channel();
        let mapeo = Self {
            metodo: Metodo::Upnp,
            abiertos,
            ip_externa: None,
            desde: SystemTime::now(),
            perdido: Arc::default(),
            cerrar_tx: Some(cerrar_tx),
            hecho_rx: None,
        };
        (mapeo, cerrado)
    }

    /// Cierra los mapeos y espera brevemente a que el router confirme la baja.
    pub async fn cerrar(mut self) {
        if let Some(tx) = self.cerrar_tx.take() {
            let _ = tx.send(());
        }
        if let Some(rx) = self.hecho_rx.take() {
            let _ = tokio::time::timeout(ESPERA_PASO, rx).await;
        }
    }
}

impl Drop for Mapeo {
    fn drop(&mut self) {
        if let Some(tx) = self.cerrar_tx.take() {
            let _ = tx.send(());
        }
    }
}

/// Configuración de tiempos de `crab_nat` acotada para que cada operación termine en ≤ 5 s.
fn timeout_crab() -> TimeoutConfig {
    TimeoutConfig {
        initial_timeout: Duration::from_millis(500),
        max_retries: 2,
        max_retry_timeout: Some(Duration::from_millis(1500)),
    }
}

/// ¿Pertenece `ip` al rango CGNAT RFC 6598 (`100.64.0.0/10`)?
#[must_use]
pub fn es_cgnat(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            let octetos = v4.octets();
            octetos[0] == 100 && (octetos[1] & 0xC0) == 64
        }
        IpAddr::V6(_) => false,
    }
}

/// ¿Es `ip` una dirección no pública (privada, enlace local, bucle local, CGNAT, multicast…)?
#[must_use]
pub fn es_privada(ip: IpAddr) -> bool {
    undaload_sources::net::ip_es_local(ip)
}

/// Clasifica la IP externa devuelta por el router (CGNAT o doble NAT).
#[must_use]
pub fn clasificar_externa(ip: IpAddr) -> Option<Problema> {
    if es_cgnat(ip) {
        Some(Problema::Cgnat)
    } else if es_privada(ip) {
        Some(Problema::DobleNat)
    } else {
        None
    }
}

/// Extrae la IP de la puerta de enlace por defecto desde la salida de `route -n get default`.
fn parsear_gateway(salida: &str) -> Option<IpAddr> {
    salida.lines().find_map(|linea| {
        let resto = linea.trim().strip_prefix("gateway:")?;
        resto.trim().parse::<IpAddr>().ok()
    })
}

/// Descubre la puerta de enlace por defecto en macOS.
async fn descubrir_router() -> Option<IpAddr> {
    let salida = tokio::time::timeout(
        ESPERA_PASO,
        tokio::process::Command::new("/sbin/route")
            .args(["-n", "get", "default"])
            .output(),
    )
    .await
    .ok()?
    .ok()?;
    if !salida.status.success() {
        return None;
    }
    let texto = String::from_utf8_lossy(&salida.stdout);
    parsear_gateway(&texto)
}

/// La dirección de este Mac en la red de `router`. Sale de la lista de interfaces y no de conectar con él: para macOS,
/// conectar un socket con alguien de casa ya es usar la red local, aunque no se mande nada, y pregunta a la persona.
pub(crate) fn descubrir_ip_local(router: IpAddr) -> Option<IpAddr> {
    la_de_su_red(&interfaces(), router, por_donde_se_iria(FUERA))
}

/// De las que están en la red de `router`, por la que se sale a Internet; si se sale por otra, la primera.
fn la_de_su_red(todas: &[Interfaz], router: IpAddr, sale: Option<IpAddr>) -> Option<IpAddr> {
    let suyas = || todas.iter().filter(|i| i.llega_a(router)).map(|i| i.ip);
    suyas()
        .find(|ip| Some(*ip) == sale)
        .or_else(|| suyas().next())
        .or(sale)
}

/// Una de Internet: no se le envía nada, solo se mira por dónde se iría.
const FUERA: IpAddr = IpAddr::V4(Ipv4Addr::new(1, 1, 1, 1));

/// Con qué dirección saldría este Mac hacia `lejos`, que es de Internet, sin enviar nada.
pub(crate) fn por_donde_se_iria(lejos: IpAddr) -> Option<IpAddr> {
    let destino = SocketAddr::new(lejos, 80);
    let origen = match lejos {
        IpAddr::V4(_) => SocketAddr::from((Ipv4Addr::UNSPECIFIED, 0)),
        IpAddr::V6(_) => SocketAddr::new(IpAddr::V6(std::net::Ipv6Addr::UNSPECIFIED), 0),
    };
    let socket = UdpSocket::bind(origen).ok()?;
    socket.connect(destino).ok()?;
    Some(socket.local_addr().ok()?.ip())
}

/// A dónde se mira por dónde se iría: una dirección en cada mitad de Internet y otra de IPv6. Muchas VPN no tocan la ruta por
/// defecto, ponen una para cada mitad; y si dejan fuera IPv6, lo que vaya por él sale por la conexión de siempre. Ninguna es
/// de un servidor de nombres de los que se eligen a mano: a esos hay VPN que solo les ponen a ellos una ruta.
const LEJOS: [IpAddr; 3] = [
    IpAddr::V4(Ipv4Addr::new(93, 184, 215, 14)),
    IpAddr::V4(Ipv4Addr::new(198, 41, 0, 4)),
    IpAddr::V6(Ipv6Addr::new(0x2001, 0x503, 0xba3e, 0, 0, 0, 2, 0x30)),
];

/// ¿Va por `interfaz` lo que sale de este Mac, y no solo lo que la app ata a ella? Es lo que pasa con una VPN que lo lleva todo.
/// Lo dice la tabla de rutas: no se lanza ningún programa ni se manda nada.
#[must_use]
pub fn el_mac_sale_por(interfaz: &str) -> bool {
    let suyas = direcciones_de(interfaz);
    !suyas.is_empty() && todo_sale_de(&suyas, LEJOS.map(por_donde_se_iria))
}

/// ¿Salen de `suyas` todos los caminos que hay? Los que no llevan a ninguna parte no cuentan, pero alguno tiene que haber.
fn todo_sale_de(suyas: &[IpAddr], caminos: [Option<IpAddr>; LEJOS.len()]) -> bool {
    let mut hay = caminos.into_iter().flatten().peekable();
    hay.peek().is_some() && hay.all(|ip| suyas.contains(&ip))
}

/// Una dirección de este Mac.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Interfaz {
    nombre: String,
    ip: IpAddr,
    /// Qué parte de ella es la de su red.
    mascara: Option<IpAddr>,
}

impl Interfaz {
    /// ¿Está `ip` en su misma red?
    fn llega_a(&self, ip: IpAddr) -> bool {
        match (self.ip, self.mascara, ip) {
            (IpAddr::V4(mia), Some(IpAddr::V4(m)), IpAddr::V4(ip)) => {
                m.to_bits() != 0 && mia.to_bits() & m.to_bits() == ip.to_bits() & m.to_bits()
            }
            (IpAddr::V6(mia), Some(IpAddr::V6(m)), IpAddr::V6(ip)) => {
                m.to_bits() != 0 && mia.to_bits() & m.to_bits() == ip.to_bits() & m.to_bits()
            }
            _ => false,
        }
    }
}

/// Las direcciones que tiene ahora esa interfaz; ninguna si no está.
fn direcciones_de(interfaz: &str) -> Vec<IpAddr> {
    let suyas = interfaces().into_iter().filter(|i| i.nombre == interfaz);
    suyas.map(|i| i.ip).collect()
}

/// Las direcciones de este Mac. Lo dice macOS: no se habla con nadie.
fn interfaces() -> Vec<Interfaz> {
    /// Como de esa familia: la de la máscara a veces viene sin decir.
    ///
    /// # Safety
    /// `a` es nulo o apunta a una dirección de esa familia, de las de `getifaddrs`.
    unsafe fn leer(a: *const libc::sockaddr, familia: libc::c_int) -> Option<IpAddr> {
        if a.is_null() {
            return None;
        }
        // SAFETY: lo promete quien llama.
        unsafe {
            match familia {
                libc::AF_INET => {
                    let v4 = a.cast::<libc::sockaddr_in>().read_unaligned();
                    Some(Ipv4Addr::from_bits(u32::from_be(v4.sin_addr.s_addr)).into())
                }
                libc::AF_INET6 => {
                    let v6 = a.cast::<libc::sockaddr_in6>().read_unaligned();
                    Some(Ipv6Addr::from(v6.sin6_addr.s6_addr).into())
                }
                _ => None,
            }
        }
    }
    let mut todas = Vec::new();
    let mut lista = std::ptr::null_mut();
    // SAFETY: macOS deja en `lista` una lista suya, que se recorre sin tocarla y se le devuelve al acabar. Cada dirección se lee
    // como lo que dice ser su familia, y su máscara es de la misma.
    unsafe {
        if libc::getifaddrs(&mut lista) != 0 {
            return todas;
        }
        let mut una = lista;
        while !una.is_null() {
            let (nombre, a) = ((*una).ifa_name, (*una).ifa_addr);
            if !a.is_null() {
                let familia = libc::c_int::from((*a).sa_family);
                if let Some(ip) = leer(a, familia) {
                    todas.push(Interfaz {
                        nombre: std::ffi::CStr::from_ptr(nombre)
                            .to_string_lossy()
                            .into_owned(),
                        ip,
                        mascara: leer((*una).ifa_netmask, familia),
                    });
                }
            }
            una = (*una).ifa_next;
        }
        libc::freeifaddrs(lista);
    }
    todas
}

/// Lo que se le da a la persona para contestar a macOS la primera vez: mientras lo piensa, falla como si hubiera dicho que no.
pub(super) const POR_SI_PREGUNTA: Duration = Duration::from_secs(60);

/// ¿Deja macOS hablar con el router? Se le pregunta su dirección, que es lo primero que se le pide siempre. Si no, se vuelve a
/// probar durante `espera`.
async fn deja_la_red_local(router: IpAddr, espera: Duration) -> bool {
    let hasta = tokio::time::Instant::now() + espera;
    loop {
        let fin = preguntar_direccion(SocketAddr::new(router, crab_nat::GATEWAY_PORT)).await;
        if !fin.is_err_and(|e| es_que_no_deja(&e)) {
            return true;
        }
        if tokio::time::Instant::now() >= hasta {
            return false;
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
}

async fn preguntar_direccion(router: SocketAddr) -> std::io::Result<()> {
    /// «¿Con qué dirección sales?», en NAT-PMP.
    const PREGUNTA: [u8; 2] = [0, 0];
    let origen: IpAddr = match router {
        SocketAddr::V4(_) => Ipv4Addr::UNSPECIFIED.into(),
        SocketAddr::V6(_) => Ipv6Addr::UNSPECIFIED.into(),
    };
    let canal = tokio::net::UdpSocket::bind((origen, 0)).await?;
    canal.connect(router).await?;
    canal.send(&PREGUNTA).await.map(drop)
}

/// Sin el permiso de «Red local», macOS contesta que no hay camino hasta ningún aparato.
pub(crate) fn es_que_no_deja(e: &std::io::Error) -> bool {
    use std::io::ErrorKind;
    matches!(
        e.kind(),
        ErrorKind::HostUnreachable | ErrorKind::PermissionDenied
    )
}

/// El router y la dirección de este Mac en su red, si hay alguna. Cambian al cambiar de wifi. Con una
/// VPN puede no haber router.
pub async fn donde_estoy() -> Option<(Option<IpAddr>, IpAddr)> {
    let router = descubrir_router().await;
    let mia = router.map_or_else(|| por_donde_se_iria(FUERA), descubrir_ip_local);
    Some((router, mia?))
}

/// Con qué dirección se ve este Mac desde Internet cuando sale por el router de la red en la que está. Se lo pregunta a él y a
/// nadie más: no abre nada ni manda nada fuera. Nada si no lo dice, o si la que dice no es la que se ve.
pub async fn direccion_de_fuera() -> Option<IpAddr> {
    if crate::rqbit::solo_en_este_mac() {
        return None;
    }
    let router = descubrir_router().await?;
    if !deja_la_red_local(router, Duration::ZERO).await {
        return None;
    }
    let gw = buscar_upnp().await?;
    if gw.addr.ip() != router {
        return None;
    }
    let dice = tokio::time::timeout(ESPERA_PASO, gw.get_external_ip()).await;
    la_que_se_ve(dice.ok()?.ok()?)
}

/// Con dos routers seguidos, o compartida por el operador, la que da el router no es la que ven los demás.
fn la_que_se_ve(ip: IpAddr) -> Option<IpAddr> {
    clasificar_externa(ip).is_none().then_some(ip)
}

/// Interpreta las salidas de `socketfilterfw --getglobalstate` y `--getblockall`.
fn parsear_cortafuegos(estado_global: &str, bloquear_todo: &str) -> EstadoCortafuegos {
    let g = estado_global.to_ascii_lowercase();
    let activo = g.contains("state = 1") || g.contains("state = 2") || g.contains("enabled");
    let b = bloquear_todo.to_ascii_lowercase();
    let bloquear = b.contains("enabled") && !b.contains("disabled");
    EstadoCortafuegos {
        activo,
        bloquear_todo: bloquear,
    }
}

/// Consulta el estado del cortafuegos de macOS en modo solo lectura (sin privilegios). `None` si no contesta a las dos
/// preguntas: con una sola se daría por abierto lo que puede estar cerrado.
pub async fn estado_cortafuegos() -> Option<EstadoCortafuegos> {
    estado_segun("/usr/libexec/ApplicationFirewall/socketfilterfw").await
}

async fn estado_segun(programa: &str) -> Option<EstadoCortafuegos> {
    let global = preguntar(programa, "--getglobalstate").await?;
    let blockall = preguntar(programa, "--getblockall").await?;
    Some(parsear_cortafuegos(&global, &blockall))
}

async fn preguntar(programa: &str, que: &str) -> Option<String> {
    let orden = tokio::process::Command::new(programa)
        .arg(que)
        .kill_on_drop(true)
        .output();
    let salida = tokio::time::timeout(ESPERA_PASO, orden).await.ok()?.ok()?;
    let texto = String::from_utf8_lossy(&salida.stdout).into_owned();
    (salida.status.success() && !texto.trim().is_empty()).then_some(texto)
}

/// Abre los puertos indicados intentando PCP → NAT-PMP → UPnP (externo == interno).
///
/// Devuelve siempre un [`Diagnostico`] con la información obtenida y, si se logró mantener
/// mapeos abiertos, un [`Mapeo`] que los renueva y cierra al soltarlo.
pub async fn abrir(
    apuntes: &Apuntes,
    puertos: &[(u16, Protocolo)],
) -> (Diagnostico, Option<Mapeo>) {
    // Sin nada que abrir no se llama a nadie: puede que aún no se sepa por qué red se descarga.
    if puertos.is_empty() {
        return (Diagnostico::default(), None);
    }
    if apuntes.vetado() {
        return por_otro_lado();
    }
    let (diagnostico, mapeo) = pedir(apuntes, puertos).await;
    if !apuntes.vetado() {
        return (diagnostico, mapeo);
    }
    // Se ha elegido una VPN mientras se pedían.
    if let Some(mapeo) = mapeo {
        mapeo.cerrar().await;
    }
    por_otro_lado()
}

fn por_otro_lado() -> (Diagnostico, Option<Mapeo>) {
    let problema = Some(Problema::PorOtroLado);
    (
        Diagnostico {
            problema,
            ..Diagnostico::default()
        },
        None,
    )
}

async fn pedir(apuntes: &Apuntes, puertos: &[(u16, Protocolo)]) -> (Diagnostico, Option<Mapeo>) {
    if let Some(dichos) = apuntes.de_mentira() {
        return abrir_de_mentira(dichos, puertos);
    }
    #[cfg(test)]
    if let Some((aqui, gw)) = apuntes.de_prueba() {
        return abrir_en_la_prueba(apuntes, aqui, gw, puertos).await;
    }
    // Y al desarrollar no se toca el router de nadie.
    if crate::rqbit::solo_en_este_mac() {
        return (Diagnostico::default(), None);
    }
    apuntes.recoger().await;
    let ip_router = descubrir_router().await;
    let Some(router) = ip_router else {
        return (
            Diagnostico {
                ip_local: None,
                ip_router: None,
                ip_externa: None,
                metodo: None,
                abiertos: Vec::new(),
                problema: Some(Problema::SinRouter),
            },
            None,
        );
    };
    let ip_local = descubrir_ip_local(router);
    let Some(local) = ip_local else {
        return (
            Diagnostico {
                ip_local: None,
                ip_router: Some(router),
                ip_externa: None,
                metodo: None,
                abiertos: Vec::new(),
                problema: Some(Problema::SinRouter),
            },
            None,
        );
    };

    if !deja_la_red_local(router, apuntes.lo_que_se_espera()).await {
        return (
            Diagnostico {
                ip_local: Some(local),
                ip_router: Some(router),
                problema: Some(Problema::SinPermiso),
                ..Diagnostico::default()
            },
            None,
        );
    }

    let (diag, mapeo) = abrir_con_router(apuntes, router, local, None, puertos).await;
    (diag, mapeo)
}

/// Por dónde sale el Mac en una prueba: el router, su dirección, y con qué habla UPnP.
#[cfg(test)]
pub(crate) type DePrueba = ((IpAddr, IpAddr), Gateway<Tokio>);

/// Derecho a UPnP: en el puerto de NAT-PMP de este Mac puede estar contestando otra prueba.
#[cfg(test)]
async fn abrir_en_la_prueba(
    apuntes: &Apuntes,
    aqui: (IpAddr, IpAddr),
    gw: Gateway<Tokio>,
    puertos: &[(u16, Protocolo)],
) -> (Diagnostico, Option<Mapeo>) {
    let (externa, abiertos, (gw, local), duracion) =
        match intentar_upnp(apuntes, aqui, Arc::new(gw), puertos).await {
            ResultadoIntento::Abierto {
                externa,
                abiertos,
                concesiones,
                duracion,
            } => (externa, abiertos, concesiones, duracion),
            ResultadoIntento::Ocupado { consta, .. } => {
                let problema = Some(Problema::Ocupado { consta });
                let diagnostico = Diagnostico {
                    problema,
                    ..Diagnostico::default()
                };
                return (diagnostico, None);
            }
            _ => return (Diagnostico::default(), None),
        };
    let diagnostico = Diagnostico {
        ip_externa: externa,
        metodo: Some(Metodo::Upnp),
        abiertos: abiertos.clone(),
        ..Diagnostico::default()
    };
    let suyo = (apuntes.clone(), aqui);
    let mapeo = crear_mapeo_upnp(suyo, abiertos, externa, gw, local, duracion);
    (diagnostico, Some(mapeo))
}

/// Un puerto que en este Mac no usa nadie, para pedírselo al router. Por debajo de los que macOS reparte a conexiones
/// pasajeras: uno de esos podría estar ocupado mañana.
pub(crate) fn uno_libre() -> Option<u16> {
    use std::io::Read;
    let ip = crate::rqbit::anfitrion();
    let mut azar = std::fs::File::open("/dev/urandom").ok()?;
    (0..100).find_map(|_| {
        let mut dos = [0_u8; 2];
        azar.read_exact(&mut dos).ok()?;
        let puerto = 20_000 + u16::from_le_bytes(dos) % 25_000;
        let libre = std::net::TcpListener::bind((ip, puerto)).is_ok()
            && UdpSocket::bind((ip, puerto)).is_ok();
        libre.then_some(puerto)
    })
}

/// Lo que haría un router que abre todo lo que se le pide. Apunta cada cosa: «abre 36940 TCP», «cierra 36940 TCP».
fn abrir_de_mentira(
    dichos: &Arc<std::sync::Mutex<Vec<String>>>,
    puertos: &[(u16, Protocolo)],
) -> (Diagnostico, Option<Mapeo>) {
    // Los que la prueba ha dado a otro aparato: «de otro 36940», o «de otro todos».
    let de_otro = {
        let dichos = dichos
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        puertos
            .iter()
            .any(|(n, _)| dichos.contains(&format!("de otro {n}")))
            || dichos.iter().any(|d| d == "de otro todos")
    };
    if de_otro {
        let problema = Some(Problema::Ocupado { consta: true });
        let diagnostico = Diagnostico {
            problema,
            ..Diagnostico::default()
        };
        return (diagnostico, None);
    }
    let apunta = |que: &str, dichos: &std::sync::Mutex<Vec<String>>, suyos: &[(u16, Protocolo)]| {
        let mut dichos = dichos
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        dichos.extend(
            suyos
                .iter()
                .map(|(n, p)| format!("{que} {n} {}", p.nombre())),
        );
    };
    apunta("abre", dichos, puertos);
    let (mapeo, cerrado) = Mapeo::simulado(puertos.to_vec());
    let (dichos, suyos) = (dichos.clone(), puertos.to_vec());
    tokio::spawn(async move {
        let _ = cerrado.await;
        apunta("cierra", &dichos, &suyos);
    });
    let diagnostico = Diagnostico {
        ip_externa: Some(Ipv4Addr::new(203, 0, 113, 9).into()),
        metodo: Some(Metodo::Upnp),
        abiertos: puertos.to_vec(),
        ..Diagnostico::default()
    };
    (diagnostico, Some(mapeo))
}

/// Busca un gateway UPnP IGD con límite de 5 segundos.
async fn buscar_upnp() -> Option<Gateway<Tokio>> {
    let mut opciones = SearchOptions::default();
    opciones.timeout = Some(ESPERA_PASO);
    opciones.single_search_timeout = Some(ESPERA_PASO);
    tokio::time::timeout(ESPERA_PASO, search_gateway(opciones))
        .await
        .ok()?
        .ok()
}

/// Núcleo de apertura parameterizado (permite pruebas con routers falsos en loopback).
async fn abrir_con_router(
    apuntes: &Apuntes,
    router: IpAddr,
    local: IpAddr,
    gateway_upnp: Option<Gateway<Tokio>>,
    puertos: &[(u16, Protocolo)],
) -> (Diagnostico, Option<Mapeo>) {
    let mut ip_externa: Option<IpAddr> = None;
    let mut rechazo: Option<Problema> = None;

    let aqui = (router, local);
    let consta = |metodo, dura| apuntes.anotar(aqui, metodo, puertos, dura);

    // 1. PCP (RFC 6887)
    consta(Metodo::Pcp, Some(CONCESION_SEGUNDOS));
    match intentar_pcp(router, local, puertos).await {
        ResultadoIntento::Abierto {
            externa,
            abiertos,
            concesiones,
            duracion,
        } => {
            ip_externa = externa;
            let problema = ip_externa.and_then(clasificar_externa);
            let mapeo = crear_mapeo(
                (apuntes.clone(), aqui),
                Metodo::Pcp,
                abiertos.clone(),
                ip_externa,
                concesiones,
                duracion,
            );
            let diag = Diagnostico {
                ip_local: Some(local),
                ip_router: Some(router),
                ip_externa,
                metodo: Some(Metodo::Pcp),
                abiertos,
                problema,
            };
            return (diag, Some(mapeo));
        }
        ResultadoIntento::Rechazado { externa, motivo } => {
            if externa.is_some() {
                ip_externa = externa;
            }
            rechazo = Some(Problema::Rechazado(motivo));
        }
        ResultadoIntento::Ocupado { externa, consta } => {
            ip_externa = externa.or(ip_externa);
            rechazo = Some(Problema::Ocupado { consta });
        }
        ResultadoIntento::NoAdmitido => {}
    }

    if apuntes.vetado() {
        apuntes.borrar(router, puertos);
        return por_otro_lado();
    }

    // 2. NAT-PMP (RFC 6886)
    consta(Metodo::NatPmp, Some(CONCESION_SEGUNDOS));
    match intentar_natpmp(router, puertos).await {
        ResultadoIntento::Abierto {
            externa,
            abiertos,
            concesiones,
            duracion,
        } => {
            if externa.is_some() {
                ip_externa = externa;
            }
            let problema = ip_externa.and_then(clasificar_externa);
            let mapeo = crear_mapeo(
                (apuntes.clone(), aqui),
                Metodo::NatPmp,
                abiertos.clone(),
                ip_externa,
                concesiones,
                duracion,
            );
            let diag = Diagnostico {
                ip_local: Some(local),
                ip_router: Some(router),
                ip_externa,
                metodo: Some(Metodo::NatPmp),
                abiertos,
                problema,
            };
            return (diag, Some(mapeo));
        }
        ResultadoIntento::Rechazado { externa, motivo } => {
            if externa.is_some() {
                ip_externa = externa;
            }
            rechazo = Some(Problema::Rechazado(motivo));
        }
        ResultadoIntento::Ocupado { externa, consta } => {
            ip_externa = externa.or(ip_externa);
            rechazo = Some(Problema::Ocupado { consta });
        }
        ResultadoIntento::NoAdmitido => {}
    }

    apuntes.borrar(router, puertos);

    if apuntes.vetado() {
        return por_otro_lado();
    }

    // 3. UPnP IGD
    let gw = match gateway_upnp {
        Some(g) => Some(g),
        None => buscar_upnp().await,
    };
    if let Some(gw) = gw {
        match intentar_upnp(apuntes, aqui, Arc::new(gw), puertos).await {
            ResultadoIntento::Abierto {
                externa,
                abiertos,
                concesiones,
                duracion,
            } => {
                if externa.is_some() {
                    ip_externa = externa;
                }
                let problema = ip_externa.and_then(clasificar_externa);
                let mapeo = crear_mapeo_upnp(
                    (apuntes.clone(), aqui),
                    abiertos.clone(),
                    ip_externa,
                    concesiones.0,
                    concesiones.1,
                    duracion,
                );
                let diag = Diagnostico {
                    ip_local: Some(local),
                    ip_router: Some(router),
                    ip_externa,
                    metodo: Some(Metodo::Upnp),
                    abiertos,
                    problema,
                };
                return (diag, Some(mapeo));
            }
            ResultadoIntento::Rechazado { externa, motivo } => {
                if externa.is_some() {
                    ip_externa = externa;
                }
                rechazo = Some(Problema::Rechazado(motivo));
            }
            ResultadoIntento::Ocupado { externa, consta } => {
                ip_externa = externa.or(ip_externa);
                rechazo = Some(Problema::Ocupado { consta });
            }
            ResultadoIntento::NoAdmitido => {}
        }
    }

    let fw = estado_cortafuegos().await;
    let problema = ip_externa
        .and_then(clasificar_externa)
        .or(rechazo)
        .or(Some(Problema::RouterNoAdmite))
        .map(|p| {
            if matches!(p, Problema::RouterNoAdmite) && fw.is_some_and(|e| e.bloquear_todo) {
                Problema::CortafuegosMac
            } else {
                p
            }
        });

    (
        Diagnostico {
            ip_local: Some(local),
            ip_router: Some(router),
            ip_externa,
            metodo: None,
            abiertos: Vec::new(),
            problema,
        },
        None,
    )
}

enum ResultadoIntento<T> {
    Abierto {
        externa: Option<IpAddr>,
        abiertos: Vec<(u16, Protocolo)>,
        concesiones: T,
        duracion: u32,
    },
    Rechazado {
        externa: Option<IpAddr>,
        motivo: String,
    },
    /// Alguno lo tiene ya otro aparato. No se ha dejado ninguno abierto.
    Ocupado {
        externa: Option<IpAddr>,
        consta: bool,
    },
    NoAdmitido,
}

async fn intentar_pcp(
    router: IpAddr,
    local: IpAddr,
    puertos: &[(u16, Protocolo)],
) -> ResultadoIntento<Vec<PortMapping>> {
    let mut concesiones = Vec::with_capacity(puertos.len());
    let mut abiertos = Vec::with_capacity(puertos.len());
    let mut externa: Option<IpAddr> = None;
    let mut duracion = CONCESION_SEGUNDOS;

    for &(puerto, proto) in puertos {
        let Some(puerto_nz) = NonZeroU16::new(puerto) else {
            continue;
        };
        let base = pcp::BaseMapRequest::new(
            GatewayAddress::from(router),
            local,
            proto.a_crab(),
            puerto_nz,
        );
        let opciones = PortMappingOptions {
            external_port: Some(puerto_nz),
            lifetime_seconds: Some(CONCESION_SEGUNDOS),
            timeout_config: Some(timeout_crab()),
        };
        let res =
            tokio::time::timeout(ESPERA_PASO, pcp::port_mapping(base, None, None, opciones)).await;
        match res {
            Ok(Ok(m)) => {
                let ext = m.external_port().get();
                if ext != puerto {
                    let _ = tokio::time::timeout(ESPERA_PASO, m.try_drop()).await;
                    limpiar(concesiones).await;
                    // Da otro cuando ese ya lo tiene alguien.
                    return ResultadoIntento::Ocupado {
                        externa,
                        consta: false,
                    };
                }
                duracion = duracion.min(m.lifetime());
                concesiones.push(m);
                abiertos.push((puerto, proto));
            }
            Ok(Err(e)) => {
                limpiar(concesiones).await;
                if matches!(e, pcp::Failure::Timeout | pcp::Failure::Socket(_)) {
                    return ResultadoIntento::NoAdmitido;
                }
                return ResultadoIntento::Rechazado {
                    externa,
                    motivo: format!("PCP: {}", crate::fallos::causa(&e)),
                };
            }
            Err(_) => {
                limpiar(concesiones).await;
                return ResultadoIntento::NoAdmitido;
            }
        }
    }

    if abiertos.is_empty() {
        return ResultadoIntento::NoAdmitido;
    }

    // crab_nat::PortMapping no expone external_ip(); si el router admite NAT-PMP, la leemos.
    if let Ok(Ok(v4)) = tokio::time::timeout(
        ESPERA_PASO,
        natpmp::external_address(GatewayAddress::from(router), Some(timeout_crab())),
    )
    .await
    {
        externa = Some(IpAddr::V4(v4));
    }

    ResultadoIntento::Abierto {
        externa,
        abiertos,
        concesiones,
        duracion,
    }
}

/// Las cierra, y dice las que el router ha dado por cerradas.
async fn limpiar(concesiones: Vec<PortMapping>) -> Vec<(u16, Protocolo)> {
    let mut cerradas = Vec::new();
    for m in concesiones {
        let cual = (m.internal_port().get(), Protocolo::de_crab(m.protocol()));
        if let Ok(Ok(())) = tokio::time::timeout(ESPERA_PASO, m.try_drop()).await {
            cerradas.push(cual);
        }
    }
    cerradas
}

async fn intentar_natpmp(
    router: IpAddr,
    puertos: &[(u16, Protocolo)],
) -> ResultadoIntento<Vec<PortMapping>> {
    let gw = GatewayAddress::from(router);
    let externa = match tokio::time::timeout(
        ESPERA_PASO,
        natpmp::external_address(gw, Some(timeout_crab())),
    )
    .await
    {
        Ok(Ok(v4)) => Some(IpAddr::V4(v4)),
        Ok(Err(natpmp::Failure::Timeout | natpmp::Failure::Socket(_))) | Err(_) => {
            return ResultadoIntento::NoAdmitido;
        }
        Ok(Err(e)) => {
            return ResultadoIntento::Rechazado {
                externa: None,
                motivo: format!("NAT-PMP: {}", crate::fallos::causa(&e)),
            };
        }
    };

    let mut concesiones = Vec::with_capacity(puertos.len());
    let mut abiertos = Vec::with_capacity(puertos.len());
    let mut duracion = CONCESION_SEGUNDOS;

    for &(puerto, proto) in puertos {
        let Some(puerto_nz) = NonZeroU16::new(puerto) else {
            continue;
        };
        let opciones = PortMappingOptions {
            external_port: Some(puerto_nz),
            lifetime_seconds: Some(CONCESION_SEGUNDOS),
            timeout_config: Some(timeout_crab()),
        };
        let res = tokio::time::timeout(
            ESPERA_PASO,
            natpmp::port_mapping(gw, proto.a_crab(), puerto_nz, opciones),
        )
        .await;
        match res {
            Ok(Ok(m)) => {
                let ext = m.external_port().get();
                if ext != puerto {
                    let _ = tokio::time::timeout(ESPERA_PASO, m.try_drop()).await;
                    limpiar(concesiones).await;
                    // Da otro cuando ese ya lo tiene alguien.
                    return ResultadoIntento::Ocupado {
                        externa,
                        consta: false,
                    };
                }
                duracion = duracion.min(m.lifetime());
                concesiones.push(m);
                abiertos.push((puerto, proto));
            }
            Ok(Err(e)) => {
                limpiar(concesiones).await;
                return ResultadoIntento::Rechazado {
                    externa,
                    motivo: format!("NAT-PMP: {}", crate::fallos::causa(&e)),
                };
            }
            Err(_) => {
                limpiar(concesiones).await;
                return ResultadoIntento::NoAdmitido;
            }
        }
    }

    if abiertos.is_empty() {
        return ResultadoIntento::NoAdmitido;
    }

    ResultadoIntento::Abierto {
        externa,
        abiertos,
        concesiones,
        duracion,
    }
}

async fn intentar_upnp(
    apuntes: &Apuntes,
    (router, local): (IpAddr, IpAddr),
    gw: Arc<Gateway<Tokio>>,
    puertos: &[(u16, Protocolo)],
) -> ResultadoIntento<(Arc<Gateway<Tokio>>, IpAddr)> {
    let externa = match tokio::time::timeout(ESPERA_PASO, gw.get_external_ip()).await {
        Ok(Ok(ip)) => Some(ip),
        _ => None,
    };

    let mut preguntas = Preguntas::a(&gw, router, local);
    for que in puertos {
        // Hay routers que se lo darían a este Mac y dejarían sin puerto al otro.
        if preguntas.de_quien(*que).await == Dueno::DeOtro {
            return ResultadoIntento::Ocupado {
                externa,
                consta: true,
            };
        }
    }

    let mut abiertos = Vec::with_capacity(puertos.len());
    let mut duracion = CONCESION_SEGUNDOS;

    // Sin fecha: hay routers que solo los abren para siempre, y otros que no hacen caso del plazo.
    apuntes.anotar((router, local), Metodo::Upnp, puertos, None);
    for (i, &(puerto, proto)) in puertos.iter().enumerate() {
        let local_addr = SocketAddr::new(local, puerto);
        let mut res = tokio::time::timeout(
            ESPERA_PASO,
            gw.add_port(
                proto.a_igd(),
                puerto,
                local_addr,
                duracion,
                DESCRIPCION_UPNP,
            ),
        )
        .await;
        if let Ok(Err(AddPortError::OnlyPermanentLeasesSupported)) = res {
            duracion = 0;
            res = tokio::time::timeout(
                ESPERA_PASO,
                gw.add_port(proto.a_igd(), puerto, local_addr, 0, DESCRIPCION_UPNP),
            )
            .await;
        }
        match res {
            Ok(Ok(())) => abiertos.push((puerto, proto)),
            Ok(Err(e)) => {
                apuntes.borrar(router, &puertos[i..]);
                apuntes.borrar(router, &limpiar_upnp(&gw, router, local, &abiertos).await);
                // Si la regla es de este Mac, la puso la persona: con ella ya llegan, y cambiar de puerto la estropearía.
                if matches!(e, AddPortError::PortInUse)
                    && preguntas.de_quien((puerto, proto)).await != Dueno::DeAqui
                {
                    return ResultadoIntento::Ocupado {
                        externa,
                        consta: false,
                    };
                }
                return ResultadoIntento::Rechazado {
                    externa,
                    motivo: format!("UPnP: {}", crate::fallos::causa(&e)),
                };
            }
            Err(_) => {
                // Este no ha contestado, y puede haberlo abierto: se queda apuntado.
                apuntes.borrar(router, &puertos[i + 1..]);
                apuntes.borrar(router, &limpiar_upnp(&gw, router, local, &abiertos).await);
                return ResultadoIntento::NoAdmitido;
            }
        }
    }

    if abiertos.is_empty() {
        return ResultadoIntento::NoAdmitido;
    }

    ResultadoIntento::Abierto {
        externa,
        abiertos,
        concesiones: (gw, local),
        duracion,
    }
}

/// Las cierra, y dice las que ya no hay que recordar: el router las ha dado por cerradas, o ahora son de otro.
async fn limpiar_upnp(
    gw: &Gateway<Tokio>,
    router: IpAddr,
    local: IpAddr,
    abiertos: &[(u16, Protocolo)],
) -> Vec<(u16, Protocolo)> {
    let mut preguntas = Preguntas::a(gw, router, local);
    let mut cerradas = Vec::new();
    for &(puerto, proto) in abiertos {
        // Para quitarla basta con decir el puerto: el router no mira quién lo pide.
        if preguntas.de_quien((puerto, proto)).await == Dueno::DeOtro {
            cerradas.push((puerto, proto));
            continue;
        }
        let cerrar = gw.remove_port(proto.a_igd(), puerto);
        if let Ok(Ok(())) = tokio::time::timeout(ESPERA_PASO, cerrar).await {
            cerradas.push((puerto, proto));
        }
    }
    cerradas
}

fn intervalo_renovacion(duracion_segundos: u32) -> Option<Duration> {
    if duracion_segundos == 0 {
        return None;
    }
    let mitad = Duration::from_secs(u64::from(duracion_segundos) / 2);
    Some(mitad.clamp(RENOVACION_MIN, RENOVACION_MAX))
}

/// Los de PCP y NAT-PMP, que se renuevan y se cierran igual.
fn crear_mapeo(
    (apuntes, aqui): (Apuntes, (IpAddr, IpAddr)),
    metodo: Metodo,
    abiertos: Vec<(u16, Protocolo)>,
    ip_externa: Option<IpAddr>,
    mut concesiones: Vec<PortMapping>,
    duracion: u32,
) -> Mapeo {
    let (cerrar_tx, mut cerrar_rx) = oneshot::channel();
    let (hecho_tx, hecho_rx) = oneshot::channel();
    let intervalo = intervalo_renovacion(duracion);
    let (suyos, dura) = (abiertos.clone(), (duracion > 0).then_some(duracion));
    apuntes.anotar(aqui, metodo, &suyos, dura);
    let perdido = Arc::new(AtomicBool::new(false));
    let se_pierde = perdido.clone();

    tokio::spawn(async move {
        let vigila = apuntes.clone();
        let vetado = vigila.al_vetar();
        tokio::pin!(vetado);
        loop {
            match intervalo {
                Some(espera) => {
                    tokio::select! {
                        _ = &mut cerrar_rx => break,
                        () = &mut vetado => break,
                        () = tokio::time::sleep(espera) => {
                            apuntes.anotar(aqui, metodo, &suyos, dura);
                            for m in &mut concesiones {
                                let _ = tokio::time::timeout(ESPERA_PASO, m.renew()).await;
                                // Caducó, y mientras tanto se lo ha quedado otro.
                                if m.external_port() != m.internal_port() {
                                    se_pierde.store(true, Ordering::Release);
                                }
                            }
                        }
                    }
                }
                None => {
                    tokio::select! {
                        _ = &mut cerrar_rx => {}
                        () = &mut vetado => {}
                    }
                    break;
                }
            }
        }
        apuntes.borrar(aqui.0, &limpiar(concesiones).await);
        let _ = hecho_tx.send(());
    });

    Mapeo {
        metodo,
        abiertos,
        ip_externa,
        desde: SystemTime::now(),
        perdido,
        cerrar_tx: Some(cerrar_tx),
        hecho_rx: Some(hecho_rx),
    }
}

/// Los renueva, y dice los que ahora son de otro aparato: esos no se tocan.
async fn renovar_upnp(
    gw: &Gateway<Tokio>,
    router: IpAddr,
    local: IpAddr,
    suyos: &[(u16, Protocolo)],
    duracion: u32,
) -> Vec<(u16, Protocolo)> {
    let mut preguntas = Preguntas::a(gw, router, local);
    let mut ajenos = Vec::new();
    for &(puerto, proto) in suyos {
        if preguntas.de_quien((puerto, proto)).await == Dueno::DeOtro {
            ajenos.push((puerto, proto));
            continue;
        }
        let pedir = gw.add_port(
            proto.a_igd(),
            puerto,
            SocketAddr::new(local, puerto),
            duracion,
            DESCRIPCION_UPNP,
        );
        // Si se niega sin decir de quién es, puede ser por la que ya tiene este Mac: no se da por perdida.
        let _ = tokio::time::timeout(ESPERA_PASO, pedir).await;
    }
    ajenos
}

fn crear_mapeo_upnp(
    (apuntes, aqui): (Apuntes, (IpAddr, IpAddr)),
    abiertos: Vec<(u16, Protocolo)>,
    ip_externa: Option<IpAddr>,
    gw: Arc<Gateway<Tokio>>,
    local: IpAddr,
    duracion: u32,
) -> Mapeo {
    let (cerrar_tx, mut cerrar_rx) = oneshot::channel();
    let (hecho_tx, hecho_rx) = oneshot::channel();
    let mut suyos = abiertos.clone();
    let intervalo = intervalo_renovacion(duracion);
    let perdido = Arc::new(AtomicBool::new(false));
    let se_pierde = perdido.clone();

    tokio::spawn(async move {
        let vigila = apuntes.clone();
        let vetado = vigila.al_vetar();
        tokio::pin!(vetado);
        loop {
            match intervalo {
                Some(espera) => {
                    tokio::select! {
                        _ = &mut cerrar_rx => break,
                        () = &mut vetado => break,
                        () = tokio::time::sleep(espera) => {
                            let ajenos = renovar_upnp(&gw, aqui.0, local, &suyos, duracion).await;
                            if !ajenos.is_empty() {
                                // Ya no son de este Mac: ni se renuevan ni se cierran.
                                suyos.retain(|que| !ajenos.contains(que));
                                apuntes.borrar(aqui.0, &ajenos);
                                se_pierde.store(true, Ordering::Release);
                            }
                        }
                    }
                }
                None => {
                    tokio::select! {
                        _ = &mut cerrar_rx => {}
                        () = &mut vetado => {}
                    }
                    break;
                }
            }
        }
        apuntes.borrar(aqui.0, &limpiar_upnp(&gw, aqui.0, local, &suyos).await);
        let _ = hecho_tx.send(());
    });

    Mapeo {
        metodo: Metodo::Upnp,
        abiertos,
        ip_externa,
        desde: SystemTime::now(),
        perdido,
        cerrar_tx: Some(cerrar_tx),
        hecho_rx: Some(hecho_rx),
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::collections::HashMap;
    use std::sync::Mutex;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    #[test]
    fn distingue_un_permiso_dado_de_uno_que_nadie_ha_contestado() {
        let lista = "Total number of apps = 3 \n1 : /Applications/Undaload.app \n             \
                     (Allow incoming connections) \n2 : /a b/amuled \n             (Block incoming \
                     connections) \n3 : /c/amuled \n             (Allow incoming connections) \n";
        let de = |r: &str| permiso_en_lista(lista, std::path::Path::new(r));
        assert_eq!(de("/Applications/Undaload.app"), Permiso::Concedido);
        assert_eq!(de("/a b/amuled"), Permiso::Denegado);
        assert_eq!(de("/c/amuled"), Permiso::Concedido);
        assert_eq!(de("/otro/amuled"), Permiso::Pendiente);
    }

    #[test]
    fn el_permiso_es_del_programa_y_no_del_enlace_que_lleva_a_el() {
        let base = std::env::temp_dir().join(format!("undaload-permiso-{}", std::process::id()));
        std::fs::create_dir_all(base.join("antes")).expect("carpeta");
        let base = base.canonicalize().expect("ruta");
        let suyo = base.join("antes/amuled");
        std::fs::write(&suyo, "").expect("programa");
        std::os::unix::fs::symlink("antes", base.join("ahora")).expect("enlace");
        let lista = format!(
            "Total number of apps = 1 \n1 : {} \n             (Allow incoming connections) \n",
            suyo.display()
        );
        let de = |r: &str| permiso_en_lista(&lista, &base.join(r));
        assert_eq!(de("ahora/amuled"), Permiso::Concedido);
        assert_eq!(de("otro/amuled"), Permiso::Pendiente);
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn la_direccion_que_no_ve_nadie_no_se_ensena() {
        let ip = |t: &str| t.parse::<IpAddr>().expect("dirección");
        assert_eq!(la_que_se_ve(ip("198.51.100.4")), Some(ip("198.51.100.4")));
        for otra in ["192.168.0.2", "10.0.0.2", "100.64.3.9"] {
            assert_eq!(la_que_se_ve(ip(otra)), None, "{otra}");
        }
    }

    /// Una VPN que no lo lleva todo deja fuera a los demás programas, aunque sea por una sola de las salidas.
    #[test]
    fn el_mac_sale_por_la_vpn_solo_si_va_todo_por_ella() {
        let ip = |t: &str| t.parse::<IpAddr>().expect("dirección");
        let (vpn, vpn6) = (ip("10.8.0.2"), ip("fd00:8::2"));
        let (casa, casa6) = (ip("192.0.2.10"), ip("2001:db8::10"));
        let suyas = [vpn, vpn6];
        for (caminos, va) in [
            ([Some(vpn), Some(vpn), Some(vpn6)], true),
            ([Some(vpn), Some(vpn), None], true),
            ([None, None, Some(vpn6)], true),
            ([Some(casa), Some(casa), None], false),
            // Solo media Internet, y con IPv6 por fuera.
            ([Some(vpn), Some(casa), None], false),
            ([Some(vpn), Some(vpn), Some(casa6)], false),
            // Sin red no se sabe.
            ([None, None, None], false),
        ] {
            assert_eq!(todo_sale_de(&suyas, caminos), va, "{caminos:?}");
        }
        assert!(direcciones_de("lo0").contains(&Ipv4Addr::LOCALHOST.into()));
        assert!(direcciones_de("lo0").contains(&Ipv6Addr::LOCALHOST.into()));
        assert!(direcciones_de("no-existe9").is_empty());
        assert!(!el_mac_sale_por("no-existe9"));
    }

    /// Conectar un socket con el router, aunque no se mande nada, hace que macOS pregunte por la red local: al abrir la app se
    /// sabe la dirección de este Mac sin eso. Si alguien vuelve a hacerlo, `undaload-encierro` hace fallar este ejecutable.
    #[test]
    fn la_direccion_en_casa_se_sabe_sin_llamar_al_router() {
        let ip = |t: &str| t.parse::<IpAddr>().expect("dirección");
        let una = |nombre: &str, suya: &str, mascara: &str| Interfaz {
            nombre: nombre.to_owned(),
            ip: ip(suya),
            mascara: Some(ip(mascara)),
        };
        let router = ip("192.168.1.1");
        let (wifi, cable) = (ip("192.168.1.20"), ip("192.168.1.30"));
        let todas = [
            una("lo0", "127.0.0.1", "255.0.0.0"),
            una("utun4", "10.8.0.2", "255.255.255.255"),
            una("en0", "192.168.1.20", "255.255.255.0"),
            una("en7", "192.168.1.30", "255.255.255.0"),
        ];
        assert_eq!(la_de_su_red(&todas, router, Some(cable)), Some(cable));
        assert_eq!(la_de_su_red(&todas, router, None), Some(wifi));
        let vpn = Some(ip("10.8.0.2"));
        assert_eq!(
            la_de_su_red(&todas, router, vpn),
            Some(wifi),
            "todo va por la VPN"
        );
        let otra = ip("172.16.0.1");
        assert_eq!(
            la_de_su_red(&todas, otra, Some(wifi)),
            Some(wifi),
            "no está en ninguna"
        );
        assert_eq!(la_de_su_red(&todas[..2], router, None), None);

        // Con la red de este Mac, sea cual sea: el vecino de cada una de sus direcciones.
        assert_eq!(descubrir_ip_local(ip("127.0.0.1")), Some(ip("127.0.0.1")));
        for i in interfaces() {
            let IpAddr::V4(mia) = i.ip else { continue };
            let vecino = IpAddr::V4(Ipv4Addr::from_bits(mia.to_bits() ^ 1));
            if es_privada(i.ip) && i.llega_a(vecino) {
                assert!(descubrir_ip_local(vecino).is_some());
            }
        }
    }

    #[tokio::test]
    async fn que_macos_no_deje_no_es_que_el_router_no_abra() {
        use std::io::{Error, ErrorKind};
        for (clase, no_deja) in [
            (ErrorKind::HostUnreachable, true),
            (ErrorKind::PermissionDenied, true),
            (ErrorKind::ConnectionRefused, false),
            (ErrorKind::NetworkUnreachable, false),
        ] {
            assert_eq!(es_que_no_deja(&Error::from(clase)), no_deja, "{clase:?}");
        }
        // Aquí macOS sí deja, y no se espera nada.
        let antes = std::time::Instant::now();
        assert!(deja_la_red_local(Ipv4Addr::LOCALHOST.into(), POR_SI_PREGUNTA).await);
        assert!(antes.elapsed() < Duration::from_secs(5));
    }

    #[test]
    fn clasifica_cgnat_y_privada() {
        assert!(es_cgnat("100.64.0.1".parse().unwrap()));
        assert!(es_cgnat("100.127.255.254".parse().unwrap()));
        assert!(!es_cgnat("100.63.255.255".parse().unwrap()));
        assert!(!es_cgnat("100.128.0.0".parse().unwrap()));
        assert_eq!(
            clasificar_externa("100.100.10.1".parse().unwrap()),
            Some(Problema::Cgnat)
        );
        assert_eq!(
            clasificar_externa("192.168.1.1".parse().unwrap()),
            Some(Problema::DobleNat)
        );
        assert_eq!(
            clasificar_externa("10.0.0.1".parse().unwrap()),
            Some(Problema::DobleNat)
        );
        assert_eq!(clasificar_externa("8.8.8.8".parse().unwrap()), None);
    }

    #[test]
    fn parsea_route_y_socketfilterfw() {
        let salida_route = "\
   route to: default\n\
destination: default\n\
    gateway: 192.168.1.1\n\
  interface: en0\n";
        assert_eq!(
            parsear_gateway(salida_route),
            Some("192.168.1.1".parse().unwrap())
        );
        assert_eq!(parsear_gateway("route: writing to routing socket"), None);

        let fw = parsear_cortafuegos(
            "Firewall is enabled. (State = 1)",
            "Firewall has block all state set to disabled.",
        );
        assert!(fw.activo);
        assert!(!fw.bloquear_todo);

        let fw_bloqueo = parsear_cortafuegos(
            "Firewall is enabled. (State = 2)",
            "Firewall has block all state set to enabled.",
        );
        assert!(fw_bloqueo.activo);
        assert!(fw_bloqueo.bloquear_todo);
    }

    /// Servidor UPnP IGD mínimo en loopback que registra las acciones SOAP recibidas.
    async fn iniciar_router_upnp(
        ip_externa: &str,
        solo_permanentes: bool,
    ) -> (Gateway<Tokio>, Arc<Mutex<Vec<String>>>) {
        let (gw, acciones, _) = router_con_tabla(ip_externa, solo_permanentes, Vec::new()).await;
        (gw, acciones)
    }

    /// Una regla suya: protocolo, puerto, a quién lleva y cómo se llama.
    pub(crate) type Regla = (String, String, String, String);

    pub(crate) fn regla(protocolo: &str, puerto: u16, mac: &str, nombre: &str) -> Regla {
        let [a, b, c, d] = [protocolo, &puerto.to_string(), mac, nombre].map(str::to_owned);
        (a, b, c, d)
    }

    /// Lo que dice una petición de ese campo.
    fn campo(req: &str, cual: &str) -> String {
        let (abre, cierra) = (format!("<{cual}>"), format!("</{cual}>"));
        let dentro = req
            .split_once(&abre)
            .and_then(|(_, r)| r.split_once(&cierra));
        dentro.map_or(String::new(), |(v, _)| v.to_owned())
    }

    /// Que no, con ese número.
    fn falla(numero: u16) -> String {
        format!(
            r#"<?xml version="1.0"?><s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/"><s:Body><s:Fault><faultcode>s:Client</faultcode><faultstring>UPnPError</faultstring><detail><UPnPError xmlns="urn:schemas-upnp-org:control-1-0"><errorCode>{numero}</errorCode><errorDescription>No</errorDescription></UPnPError></detail></s:Fault></s:Body></s:Envelope>"#
        )
    }

    /// El mismo, con su tabla de reglas.
    pub(super) async fn router_con_tabla(
        ip_externa: &str,
        solo_permanentes: bool,
        reglas: Vec<Regla>,
    ) -> (
        Gateway<Tokio>,
        Arc<Mutex<Vec<String>>>,
        Arc<Mutex<Vec<Regla>>>,
    ) {
        let como = Como {
            solo_permanentes,
            ..Como::default()
        };
        router_como(ip_externa, como, reglas).await
    }

    /// De qué clase es. De fábrica le da el puerto al último que lo pide, sin decir nada, y dice de quién es cada regla.
    #[derive(Clone, Copy, Default)]
    pub(crate) struct Como {
        pub(crate) solo_permanentes: bool,
        /// No le da a uno lo que ya tiene otro, ni a uno mismo lo que puso a mano.
        pub(crate) se_niega: bool,
        /// No dice de quién es una regla.
        pub(crate) callado: bool,
    }

    pub(crate) async fn router_como(
        ip_externa: &str,
        como: Como,
        reglas: Vec<Regla>,
    ) -> (
        Gateway<Tokio>,
        Arc<Mutex<Vec<String>>>,
        Arc<Mutex<Vec<Regla>>>,
    ) {
        let reglas = Arc::new(Mutex::new(reglas));
        let suyas = reglas.clone();
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let addr = listener.local_addr().expect("addr");
        let acciones = Arc::new(Mutex::new(Vec::new()));
        let acciones_srv = acciones.clone();
        let ip_externa = ip_externa.to_string();

        tokio::spawn(async move {
            while let Ok((mut sock, _)) = listener.accept().await {
                let acciones_srv = acciones_srv.clone();
                let ip_externa = ip_externa.clone();
                let reglas = suyas.clone();
                tokio::spawn(async move {
                    let mut buf = vec![0u8; 8192];
                    let mut datos = Vec::new();
                    loop {
                        let Ok(n) = sock.read(&mut buf).await else {
                            return;
                        };
                        if n == 0 {
                            break;
                        }
                        datos.extend_from_slice(&buf[..n]);
                        let texto = String::from_utf8_lossy(&datos);
                        if let Some(pos) = texto.find("\r\n\r\n") {
                            let cl = texto[..pos]
                                .lines()
                                .find_map(|l| {
                                    let (k, v) = l.split_once(':')?;
                                    k.trim()
                                        .eq_ignore_ascii_case("content-length")
                                        .then(|| v.trim().parse::<usize>().ok())
                                        .flatten()
                                })
                                .unwrap_or(0);
                            if datos.len() >= pos + 4 + cl {
                                break;
                            }
                        }
                    }
                    let req = String::from_utf8_lossy(&datos).into_owned();
                    let soap_action = req
                        .lines()
                        .find_map(|l| {
                            let (k, v) = l.split_once(':')?;
                            k.trim()
                                .eq_ignore_ascii_case("soapaction")
                                .then(|| v.trim().trim_matches('"').to_string())
                        })
                        .unwrap_or_default();
                    let accion = soap_action.rsplit('#').next().unwrap_or("").to_string();
                    acciones_srv.lock().expect("lock").push(accion.clone());

                    let (status, cuerpo) = match accion.as_str() {
                        "GetExternalIPAddress" => (
                            "200 OK",
                            format!(
                                r#"<?xml version="1.0"?><s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/"><s:Body><u:GetExternalIPAddressResponse xmlns:u="urn:schemas-upnp-org:service:WANIPConnection:1"><NewExternalIPAddress>{ip_externa}</NewExternalIPAddress></u:GetExternalIPAddressResponse></s:Body></s:Envelope>"#
                            ),
                        ),
                        "AddPortMapping" => {
                            let es_permanente =
                                req.contains("<NewLeaseDuration>0</NewLeaseDuration>");
                            let [suyo, el] =
                                ["NewProtocol", "NewExternalPort"].map(|q| campo(&req, q));
                            let esta = |r: &Regla| (&r.0, &r.1) == (&suyo, &el);
                            let hay = reglas.lock().expect("lock").iter().any(esta);
                            if como.se_niega && hay {
                                ("500 Internal Server Error", falla(718))
                            } else if como.solo_permanentes && !es_permanente {
                                (
                                    "500 Internal Server Error",
                                    r#"<?xml version="1.0"?><s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/"><s:Body><s:Fault><faultcode>s:Client</faultcode><faultstring>UPnPError</faultstring><detail><UPnPError xmlns="urn:schemas-upnp-org:control-1-0"><errorCode>725</errorCode><errorDescription>OnlyPermanentLeasesSupported</errorDescription></UPnPError></detail></s:Fault></s:Body></s:Envelope>"#.to_string(),
                                )
                            } else {
                                let [p, n, c, d] = [
                                    "NewProtocol",
                                    "NewExternalPort",
                                    "NewInternalClient",
                                    "NewPortMappingDescription",
                                ]
                                .map(|que| campo(&req, que));
                                let mut reglas = reglas.lock().expect("lock");
                                reglas.retain(|r| !esta(r));
                                reglas.push((p, n, c, d));
                                (
                                    "200 OK",
                                    r#"<?xml version="1.0"?><s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/"><s:Body><u:AddPortMappingResponse xmlns:u="urn:schemas-upnp-org:service:WANIPConnection:1"></u:AddPortMappingResponse></s:Body></s:Envelope>"#.to_string(),
                                )
                            }
                        }
                        "DeletePortMapping" => {
                            let (p, n) =
                                (campo(&req, "NewProtocol"), campo(&req, "NewExternalPort"));
                            reglas
                                .lock()
                                .expect("lock")
                                .retain(|r| (&r.0, &r.1) != (&p, &n));
                            (
                                "200 OK",
                                r#"<?xml version="1.0"?><s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/"><s:Body><u:DeletePortMappingResponse xmlns:u="urn:schemas-upnp-org:service:WANIPConnection:1"></u:DeletePortMappingResponse></s:Body></s:Envelope>"#.to_string(),
                            )
                        }
                        "GetSpecificPortMappingEntry" => {
                            let [p, n] = ["NewProtocol", "NewExternalPort"].map(|q| campo(&req, q));
                            let reglas = reglas.lock().expect("lock");
                            match reglas.iter().find(|r| (&r.0, &r.1) == (&p, &n)) {
                                _ if como.callado => ("500 Internal Server Error", falla(401)),
                                None => ("500 Internal Server Error", falla(714)),
                                Some((_, n, c, d)) => (
                                    "200 OK",
                                    format!(
                                        r#"<?xml version="1.0"?><s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/"><s:Body><u:GetSpecificPortMappingEntryResponse xmlns:u="urn:schemas-upnp-org:service:WANIPConnection:1"><NewInternalPort>{n}</NewInternalPort><NewInternalClient>{c}</NewInternalClient><NewEnabled>1</NewEnabled><NewPortMappingDescription>{d}</NewPortMappingDescription><NewLeaseDuration>0</NewLeaseDuration></u:GetSpecificPortMappingEntryResponse></s:Body></s:Envelope>"#
                                    ),
                                ),
                            }
                        }
                        "GetGenericPortMappingEntry" => {
                            let cual = campo(&req, "NewPortMappingIndex")
                                .parse()
                                .unwrap_or(usize::MAX);
                            match reglas.lock().expect("lock").get(cual) {
                                Some((p, n, c, d)) => (
                                    "200 OK",
                                    format!(
                                        r#"<?xml version="1.0"?><s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/"><s:Body><u:GetGenericPortMappingEntryResponse xmlns:u="urn:schemas-upnp-org:service:WANIPConnection:1"><NewRemoteHost></NewRemoteHost><NewExternalPort>{n}</NewExternalPort><NewProtocol>{p}</NewProtocol><NewInternalPort>{n}</NewInternalPort><NewInternalClient>{c}</NewInternalClient><NewEnabled>1</NewEnabled><NewPortMappingDescription>{d}</NewPortMappingDescription><NewLeaseDuration>0</NewLeaseDuration></u:GetGenericPortMappingEntryResponse></s:Body></s:Envelope>"#
                                    ),
                                ),
                                None => (
                                    "500 Internal Server Error",
                                    r#"<?xml version="1.0"?><s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/"><s:Body><s:Fault><faultcode>s:Client</faultcode><faultstring>UPnPError</faultstring><detail><UPnPError xmlns="urn:schemas-upnp-org:control-1-0"><errorCode>713</errorCode><errorDescription>SpecifiedArrayIndexInvalid</errorDescription></UPnPError></detail></s:Fault></s:Body></s:Envelope>"#.to_string(),
                                ),
                            }
                        }
                        _ => ("404 Not Found", String::new()),
                    };
                    let resp = format!(
                        "HTTP/1.1 {status}\r\nContent-Type: text/xml; charset=\"utf-8\"\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{cuerpo}",
                        cuerpo.len()
                    );
                    let _ = sock.write_all(resp.as_bytes()).await;
                    let _ = sock.flush().await;
                });
            }
        });

        let mut control_schema = HashMap::new();
        control_schema.insert("GetExternalIPAddress".to_string(), Vec::new());
        control_schema.insert(
            "AddPortMapping".to_string(),
            vec![
                "NewRemoteHost".to_string(),
                "NewExternalPort".to_string(),
                "NewProtocol".to_string(),
                "NewInternalPort".to_string(),
                "NewInternalClient".to_string(),
                "NewEnabled".to_string(),
                "NewPortMappingDescription".to_string(),
                "NewLeaseDuration".to_string(),
            ],
        );
        control_schema.insert(
            "DeletePortMapping".to_string(),
            vec![
                "NewRemoteHost".to_string(),
                "NewExternalPort".to_string(),
                "NewProtocol".to_string(),
            ],
        );
        let gw = Gateway {
            addr,
            root_url: "/rootDesc.xml".to_string(),
            control_url: "/ctl/IPConn".to_string(),
            control_schema_url: "/WANIPCn.xml".to_string(),
            control_schema,
            service_type: "urn:schemas-upnp-org:service:WANIPConnection:1".to_string(),
            provider: Tokio,
        };
        (gw, acciones, reglas)
    }

    #[tokio::test]
    async fn sin_nada_que_abrir_no_se_busca_el_router() {
        let (diagnostico, mapeo) = abrir(&Apuntes::default(), &[]).await;
        assert_eq!(diagnostico, Diagnostico::default());
        assert!(mapeo.is_none());
    }

    /// La VPN elegida no es por donde sale el Mac: el router de casa sigue siendo la salida de siempre, y se le pedían los
    /// puertos igual. Lo que hubiera abierto se cierra al elegirla.
    #[tokio::test]
    async fn con_una_vpn_elegida_al_router_de_casa_no_se_le_pide_nada() {
        let (gw, acciones, reglas) = router_con_tabla("198.51.100.42", false, Vec::new()).await;
        let m =
            crate::manager::EngineManager::nueva(crate::store::Store::en_memoria().expect("store"));
        let aqui = ("127.0.0.1".parse().unwrap(), "127.0.0.1".parse().unwrap());
        m.apuntes_del_router().con_router((aqui, gw));
        let puertos = [(36_940, Protocolo::Tcp), (36_940, Protocolo::Udp)];
        let (diagnostico, mapeo) = abrir(m.apuntes_del_router(), &puertos).await;
        assert_eq!(diagnostico.abiertos, puertos);
        let hay = || reglas.lock().expect("lock").len();
        assert_eq!(hay(), 2);

        m.fijar_red(Some("utun9".to_owned()), None);
        let tope = std::time::Instant::now() + Duration::from_secs(10);
        while hay() > 0 {
            assert!(
                std::time::Instant::now() < tope,
                "siguen abiertos en el router"
            );
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        acciones.lock().expect("lock").clear();
        let (diagnostico, otro) = abrir(m.apuntes_del_router(), &puertos).await;
        assert!(otro.is_none() && diagnostico.abiertos.is_empty());
        assert_eq!(diagnostico.problema, Some(Problema::PorOtroLado));
        // Pasan las horas en las que se renovarían.
        tokio::time::pause();
        tokio::time::advance(Duration::from_secs(3 * 3600)).await;
        tokio::time::resume();
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert_eq!(*acciones.lock().expect("lock"), Vec::<String>::new());
        drop(mapeo);

        m.fijar_red(None, None);
        let (diagnostico, mapeo) = abrir(m.apuntes_del_router(), &puertos).await;
        assert!(
            mapeo.is_some() && diagnostico.problema.is_none(),
            "al quitarla, sí"
        );
        assert_eq!(hay(), 2);
    }

    #[tokio::test]
    async fn upnp_falso_abre_tres_puertos_y_los_cierra_al_soltar() {
        let (gw, acciones) = iniciar_router_upnp("198.51.100.42", false).await;
        let puertos = [
            (24662, Protocolo::Tcp),
            (24672, Protocolo::Udp),
            (24665, Protocolo::Udp),
        ];
        let aqui = ("127.0.0.1".parse().unwrap(), "127.0.0.1".parse().unwrap());
        let apuntes = Apuntes::default();
        let res = intentar_upnp(&apuntes, aqui, Arc::new(gw), &puertos).await;
        match res {
            ResultadoIntento::Abierto {
                externa,
                abiertos,
                concesiones,
                duracion,
            } => {
                assert_eq!(externa, Some("198.51.100.42".parse().unwrap()));
                assert_eq!(abiertos, puertos);
                assert_eq!(externa.and_then(clasificar_externa), None);
                let mapeo = crear_mapeo_upnp(
                    (apuntes, aqui),
                    abiertos,
                    externa,
                    concesiones.0,
                    concesiones.1,
                    duracion,
                );
                assert_eq!(mapeo.metodo(), Metodo::Upnp);
                mapeo.cerrar().await;
            }
            ResultadoIntento::Rechazado { motivo, .. } => panic!("UPnP rechazado: {motivo}"),
            _ => panic!("UPnP no admitido"),
        }

        let vistas = acciones.lock().expect("lock").clone();
        assert_eq!(vistas.iter().filter(|a| *a == "AddPortMapping").count(), 3);
        assert_eq!(
            vistas.iter().filter(|a| *a == "DeletePortMapping").count(),
            3
        );
    }

    #[tokio::test]
    async fn upnp_falso_reintenta_con_concesion_permanente_y_detecta_cgnat() {
        let (gw, acciones) = iniciar_router_upnp("100.64.55.1", true).await;
        let puertos = [(25000, Protocolo::Tcp)];
        let aqui = ("127.0.0.1".parse().unwrap(), "127.0.0.1".parse().unwrap());
        let apuntes = Apuntes::default();
        let res = intentar_upnp(&apuntes, aqui, Arc::new(gw), &puertos).await;
        match res {
            ResultadoIntento::Abierto {
                externa,
                abiertos,
                concesiones,
                duracion,
            } => {
                assert_eq!(duracion, 0);
                assert_eq!(externa.and_then(clasificar_externa), Some(Problema::Cgnat));
                assert_eq!(abiertos, puertos);
                let mapeo = crear_mapeo_upnp(
                    (apuntes, aqui),
                    abiertos,
                    externa,
                    concesiones.0,
                    concesiones.1,
                    duracion,
                );
                mapeo.cerrar().await;
            }
            ResultadoIntento::Rechazado { motivo, .. } => panic!("UPnP rechazado: {motivo}"),
            _ => panic!("UPnP no admitido"),
        }

        let vistas = acciones.lock().expect("lock").clone();
        // Dos AddPortMapping: primero con concesión > 0 (725), luego con concesión 0.
        assert_eq!(vistas.iter().filter(|a| *a == "AddPortMapping").count(), 2);
    }

    const OTRO: &str = "192.0.2.9";

    fn aqui() -> (IpAddr, IpAddr) {
        (Ipv4Addr::LOCALHOST.into(), Ipv4Addr::LOCALHOST.into())
    }

    /// Dos Mac con el mismo puerto en un router que se lo da al último que lo pide. Al abrir, al renovar y al cerrar, lo del
    /// otro se queda como está.
    #[tokio::test]
    async fn lo_que_es_de_otro_mac_ni_se_pisa_ni_se_renueva_ni_se_quita() {
        let puertos = [(36_940, Protocolo::Tcp), (36_940, Protocolo::Udp)];
        // Solo tiene uno de los dos: tampoco se abre el otro a medias.
        let ajena = vec![regla("UDP", 36_940, OTRO, "Undaload")];
        let (gw, acciones, tabla) =
            router_como("198.51.100.4", Como::default(), ajena.clone()).await;
        let gw = Arc::new(gw);
        let apuntes = Apuntes::default();
        let fin = intentar_upnp(&apuntes, aqui(), gw.clone(), &puertos).await;
        assert!(matches!(
            fin,
            ResultadoIntento::Ocupado { consta: true, .. }
        ));
        let pedidas = |cual: &str| {
            let acciones = acciones.lock().expect("lock");
            acciones.iter().filter(|a| *a == cual).count()
        };
        assert_eq!(pedidas("AddPortMapping"), 0);

        // Los abre él, y luego el router le da uno al otro.
        tabla.lock().expect("lock").clear();
        let fin = intentar_upnp(&apuntes, aqui(), gw.clone(), &puertos).await;
        assert!(matches!(fin, ResultadoIntento::Abierto { .. }));
        tabla.lock().expect("lock").retain(|r| r.0 == "TCP");
        tabla.lock().expect("lock").extend(ajena.clone());
        let (router, local) = aqui();
        let ajenos = renovar_upnp(&gw, router, local, &puertos, 7200).await;
        assert_eq!(ajenos, [(36_940, Protocolo::Udp)]);
        assert_eq!(pedidas("AddPortMapping"), 3, "dos al abrir y el suyo");
        limpiar_upnp(&gw, router, local, &puertos).await;
        assert_eq!(*tabla.lock().expect("lock"), ajena);
    }

    /// Lo renueva la propia concesión, y quien la tiene se entera de que ya no es suya.
    #[tokio::test(start_paused = true)]
    async fn si_lo_pierde_al_renovar_se_sabe() {
        let (gw, _, tabla) = router_como("198.51.100.4", Como::default(), Vec::new()).await;
        let puertos = vec![(36_940, Protocolo::Tcp)];
        let mapeo = crear_mapeo_upnp(
            (Apuntes::default(), aqui()),
            puertos,
            None,
            Arc::new(gw),
            aqui().1,
            7200,
        );
        assert!(!mapeo.perdido());
        let suya = regla("TCP", 36_940, OTRO, "Undaload");
        tabla.lock().expect("lock").push(suya.clone());
        // Que empiece a contar la hora antes de adelantarla.
        tokio::task::yield_now().await;
        tokio::time::advance(Duration::from_secs(3601)).await;
        tokio::time::resume();
        let tope = std::time::Instant::now() + Duration::from_secs(10);
        while !mapeo.perdido() {
            assert!(std::time::Instant::now() < tope, "no se entera");
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        mapeo.cerrar().await;
        assert_eq!(*tabla.lock().expect("lock"), [suya]);
    }

    /// Hay routers que al renovar contestan que ese puerto ya está cogido, y es por la regla de este mismo Mac.
    #[tokio::test]
    async fn que_se_niegue_a_renovar_lo_suyo_no_es_perderlo() {
        let puertos = [(36_940, Protocolo::Tcp)];
        for callado in [false, true] {
            let como = Como {
                se_niega: true,
                callado,
                ..Como::default()
            };
            let suya = vec![regla("TCP", 36_940, "127.0.0.1", "Undaload")];
            let (gw, _, _) = router_como("198.51.100.4", como, suya).await;
            let (router, local) = aqui();
            let ajenos = renovar_upnp(&gw, router, local, &puertos, 7200).await;
            assert!(ajenos.is_empty(), "{callado}");
        }
    }

    /// El router se niega: si es por la regla que puso aquí la persona, no es de otro y no hay que cambiar de puerto.
    #[tokio::test]
    async fn una_regla_puesta_a_mano_para_este_mac_no_es_de_otro() {
        let puertos = [(36_940, Protocolo::Tcp)];
        for (de, callado, consta) in [
            ("127.0.0.1", false, None),
            ("127.0.0.1", true, Some(false)),
            (OTRO, true, Some(false)),
            (OTRO, false, Some(true)),
        ] {
            let como = Como {
                se_niega: true,
                callado,
                ..Como::default()
            };
            let suya = vec![regla("TCP", 36_940, de, "a mano")];
            let (gw, _, tabla) = router_como("198.51.100.4", como, suya.clone()).await;
            let apuntes = Apuntes::default();
            let fin = intentar_upnp(&apuntes, aqui(), Arc::new(gw), &puertos).await;
            let dicho = match fin {
                ResultadoIntento::Ocupado { consta, .. } => Some(consta),
                ResultadoIntento::Rechazado { .. } => None,
                _ => panic!("{de} {callado}"),
            };
            assert_eq!(dicho, consta, "{de} {callado}");
            assert_eq!(*tabla.lock().expect("lock"), suya);
        }
    }

    #[tokio::test]
    async fn natpmp_falso_abre_y_cierra_puertos() {
        // crab_nat usa siempre el puerto 5351.
        let Ok(socket) = tokio::net::UdpSocket::bind(("127.0.0.1", crab_nat::GATEWAY_PORT)).await
        else {
            undaload_sistema::desarrollo::se_salta("el puerto 5351 está ocupado");
            return;
        };
        let eventos = Arc::new(Mutex::new(Vec::<(u8, u16, u16, u32)>::new()));
        let eventos_srv = eventos.clone();
        let tarea = tokio::spawn(async move {
            let mut buf = [0u8; 128];
            loop {
                let Ok((n, origen)) = socket.recv_from(&mut buf).await else {
                    break;
                };
                if n < 2 || buf[0] != 0 {
                    continue;
                }
                match buf[1] {
                    // ExternalAddress request (2 bytes)
                    0 => {
                        let mut resp = [0u8; 12];
                        resp[0] = 0;
                        resp[1] = 128;
                        resp[4..8].copy_from_slice(&123u32.to_be_bytes());
                        resp[8..12].copy_from_slice(&[203, 0, 113, 9]);
                        let _ = socket.send_to(&resp, origen).await;
                    }
                    // Map UDP (1) o TCP (2) request (12 bytes)
                    op @ (1 | 2) if n >= 12 => {
                        let interno = u16::from_be_bytes([buf[4], buf[5]]);
                        let externo = u16::from_be_bytes([buf[6], buf[7]]);
                        let vida = u32::from_be_bytes([buf[8], buf[9], buf[10], buf[11]]);
                        eventos_srv
                            .lock()
                            .expect("lock")
                            .push((op, interno, externo, vida));
                        let mut resp = [0u8; 16];
                        resp[0] = 0;
                        resp[1] = 128 + op;
                        resp[4..8].copy_from_slice(&123u32.to_be_bytes());
                        resp[8..10].copy_from_slice(&interno.to_be_bytes());
                        // El 30000 ya es de otro: da el siguiente.
                        let ext_asignado = match externo {
                            _ if vida == 0 => 0,
                            30_000 => 30_001,
                            _ => externo,
                        };
                        resp[10..12].copy_from_slice(&ext_asignado.to_be_bytes());
                        resp[12..16].copy_from_slice(&vida.to_be_bytes());
                        let _ = socket.send_to(&resp, origen).await;
                    }
                    _ => {}
                }
            }
        });

        let puertos = [(24662, Protocolo::Tcp), (24672, Protocolo::Udp)];
        let aqui: (IpAddr, IpAddr) = ("127.0.0.1".parse().unwrap(), "127.0.0.1".parse().unwrap());
        let res = intentar_natpmp(aqui.0, &puertos).await;
        match res {
            ResultadoIntento::Abierto {
                externa,
                abiertos,
                concesiones,
                duracion,
            } => {
                assert_eq!(externa, Some("203.0.113.9".parse().unwrap()));
                assert_eq!(abiertos, puertos);
                let mapeo = crear_mapeo(
                    (Apuntes::default(), aqui),
                    Metodo::NatPmp,
                    abiertos,
                    externa,
                    concesiones,
                    duracion,
                );
                mapeo.cerrar().await;
            }
            _ => panic!("se esperaba apertura NAT-PMP exitosa"),
        }

        let cogido = [(30_000, Protocolo::Tcp)];
        assert!(matches!(
            intentar_natpmp(aqui.0, &cogido).await,
            ResultadoIntento::Ocupado { consta: false, .. }
        ));

        tarea.abort();
        let mut lista = eventos.lock().expect("lock").clone();
        // Lo que dio en lugar del que se pidió se devuelve.
        let del_cogido: Vec<_> = lista
            .extract_if(.., |e| e.1 == 30_000)
            .map(|e| e.3 > 0)
            .collect();
        assert_eq!(del_cogido, [true, false]);
        // Dos altas (lifetime > 0) y dos bajas (lifetime == 0).
        assert_eq!(lista.iter().filter(|e| e.3 > 0).count(), 2);
        assert_eq!(lista.iter().filter(|e| e.3 == 0).count(), 2);
    }

    /// Un cortafuegos de mentira que contesta lo que dice `guion`.
    async fn segun(nombre: &str, guion: &str) -> Option<EstadoCortafuegos> {
        use std::os::unix::fs::PermissionsExt;
        let ruta = std::env::temp_dir().join(format!(
            "undaload-cortafuegos-{nombre}-{}",
            std::process::id()
        ));
        std::fs::write(&ruta, format!("#!/bin/sh\n{guion}\n")).expect("escribir");
        std::fs::set_permissions(&ruta, PermissionsExt::from_mode(0o700)).expect("permisos");
        let hay = estado_segun(ruta.to_str().expect("ruta")).await;
        let _ = std::fs::remove_file(ruta);
        hay
    }

    /// Dar por abierto un cortafuegos que no ha contestado le diría a la persona que mire en otro sitio.
    #[tokio::test]
    async fn si_el_cortafuegos_contesta_a_medias_no_se_da_por_abierto() {
        let global = "echo 'Firewall is enabled. (State = 1)'";
        let todo = "echo 'Firewall has block all state set to disabled.'";
        let con = |a: &str, b: &str| format!("case $1 in --getglobalstate) {a};; *) {b};; esac");
        let hay = segun("entero", &con(global, todo)).await.expect("las dos");
        assert!(hay.activo && !hay.bloquear_todo);
        assert_eq!(segun("sin-estado", &con("exit 1", todo)).await, None);
        assert_eq!(segun("sin-bloqueo", &con(global, "exit 1")).await, None);
        assert_eq!(segun("callado", &con("exit 0", todo)).await, None);
        assert_eq!(estado_segun("/no/esta").await, None);
    }
}
