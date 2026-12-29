//! La red de casa: por dónde se llega a los aparatos que hay en ella, aunque Internet vaya por una VPN.

use std::collections::HashMap;
use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4};
use std::num::NonZeroU32;
use std::time::Duration;

use sha2::{Digest, Sha256};
use socket2::{Domain, Protocol, Socket, Type};
use tokio::net::{TcpListener, TcpSocket, TcpStream, UdpSocket};

/// Lo que se espera a que un aparato de casa coja la conexión.
const PLAZO_CONEXION: Duration = Duration::from_secs(4);

/// Una red de casa a la que está conectado este Mac.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Red {
    /// Cómo la llama macOS: «en0».
    pub(crate) interfaz: String,
    /// La dirección de este Mac en ella.
    pub(crate) ip: Ipv4Addr,
    /// Qué parte de la dirección es la de la red.
    pub(crate) mascara: u32,
    /// Con qué se reconoce otro día: sale de su router, y no lo dice. Nada si no tiene.
    pub(crate) cual: Option<String>,
    /// Como la llama macOS: «Wi-Fi». Solo se pregunta si hay varias.
    pub(crate) nombre: Option<String>,
}

impl Red {
    /// La de este Mac consigo mismo: lo único que hay al desarrollar.
    #[must_use]
    pub fn propia() -> Self {
        Self {
            interfaz: "lo0".to_owned(),
            ip: Ipv4Addr::LOCALHOST,
            mascara: 0xff00_0000,
            cual: Some("este-mac".to_owned()),
            nombre: None,
        }
    }

    /// Una inventada, para las pruebas y las escenas.
    #[doc(hidden)]
    #[must_use]
    pub fn de_muestra(interfaz: &str, ip: Ipv4Addr, bits: u32) -> Self {
        Self {
            interfaz: interfaz.to_owned(),
            ip,
            mascara: u32::MAX.checked_shl(32 - bits).unwrap_or_default(),
            cual: Some(interfaz.to_owned()),
            nombre: None,
        }
    }

    /// ¿Solo caben dos aparatos? Es un cable de un Mac a otro: ahí no hay ningún móvil.
    #[must_use]
    pub fn de_dos(&self) -> bool {
        self.mascara.count_ones() >= 30
    }

    /// Para distinguirla de las demás.
    #[must_use]
    pub fn nombre(&self) -> &str {
        self.nombre.as_deref().unwrap_or(&self.interfaz)
    }

    /// Con qué se reconoce esta red otro día.
    #[must_use]
    pub fn cual(&self) -> Option<&str> {
        self.cual.as_deref()
    }

    /// La dirección de este Mac en ella.
    #[must_use]
    pub fn ip(&self) -> Ipv4Addr {
        self.ip
    }

    /// ¿Es de esta red?
    #[must_use]
    pub fn contiene(&self, ip: Ipv4Addr) -> bool {
        self.ip.to_bits() & self.mascara == ip.to_bits() & self.mascara
    }

    fn indice(&self) -> Option<NonZeroU32> {
        let nombre = std::ffi::CString::new(self.interfaz.as_str()).ok()?;
        // SAFETY: es una cadena terminada en cero que vive durante la llamada.
        NonZeroU32::new(unsafe { libc::if_nametoindex(nombre.as_ptr()) })
    }

    /// Una conexión que sale por esta red y no por la VPN.
    fn atada(&self, tipo: Type, protocolo: Protocol) -> std::io::Result<Socket> {
        let s = Socket::new(Domain::IPV4, tipo, Some(protocolo))?;
        s.bind_device_by_index_v4(self.indice())?;
        s.bind(&SocketAddr::from((self.ip, 0)).into())?;
        s.set_nonblocking(true)?;
        Ok(s)
    }

    /// Para preguntar a todos los aparatos de esta red a la vez. `saltos`: cuántos routers puede cruzar.
    ///
    /// # Errors
    /// Si la red no admite grupos o ya no está.
    pub fn pregonero(&self, saltos: u32) -> std::io::Result<UdpSocket> {
        let s = self.atada(Type::DGRAM, Protocol::UDP)?;
        s.set_multicast_if_v4(&self.ip)?;
        s.set_multicast_ttl_v4(saltos)?;
        UdpSocket::from_std(s.into())
    }

    /// Escucha en la dirección de este Mac en esta red, y en ninguna otra: por la VPN no se llega.
    ///
    /// # Errors
    /// Si el puerto está cogido o la red ya no está.
    pub fn escuchar(&self, puerto: u16) -> std::io::Result<TcpListener> {
        let s = Socket::new(Domain::IPV4, Type::STREAM, Some(Protocol::TCP))?;
        s.bind_device_by_index_v4(self.indice())?;
        // Al volver a encenderlo no hay que esperar a que macOS olvide las conexiones de antes.
        s.set_reuse_address(true)?;
        s.bind(&SocketAddr::from((self.ip, puerto)).into())?;
        s.listen(128)?;
        s.set_nonblocking(true)?;
        TcpListener::from_std(s.into())
    }

    /// Oye lo que se dice a un grupo en esta red. Se ata a la dirección del grupo, y así lo que venga a la de este
    /// Mac no llega aquí; a cambio, para hablar hace falta un [`pregonero`](Self::pregonero). Otras apps pueden
    /// oír el mismo.
    ///
    /// # Errors
    /// Si la red no admite grupos o ya no está.
    pub fn oir_grupo(&self, grupo: Ipv4Addr, puerto: u16) -> std::io::Result<UdpSocket> {
        let s = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP))?;
        s.bind_device_by_index_v4(self.indice())?;
        s.set_reuse_address(true)?;
        s.set_reuse_port(true)?;
        s.bind(&SocketAddr::from((grupo, puerto)).into())?;
        s.join_multicast_v4(&grupo, &self.ip)?;
        s.set_nonblocking(true)?;
        UdpSocket::from_std(s.into())
    }

    /// Se conecta con un aparato saliendo por esta red.
    ///
    /// # Errors
    /// Si no contesta a tiempo.
    pub async fn conectar(&self, a: SocketAddrV4) -> std::io::Result<TcpStream> {
        let s = TcpSocket::from_std_stream(self.atada(Type::STREAM, Protocol::TCP)?.into());
        tokio::time::timeout(PLAZO_CONEXION, s.connect(a.into())).await?
    }
}

/// Las redes de casa de este Mac: las de su wifi y sus cables, no la de una VPN. Delante, la que lleva a Internet,
/// que es donde estarán los demás; si ninguna lleva, la wifi. Los cables de un Mac a otro, al final.
pub async fn redes() -> Vec<Red> {
    if crate::rqbit::solo_en_este_mac() {
        return vec![Red::propia()];
    }
    let (interfaces, rutas) = tokio::join!(
        lo_que_dice("/sbin/ifconfig", &[]),
        lo_que_dice("/usr/sbin/netstat", &["-rn", "-f", "inet"]),
    );
    let mut redes = leer_ifconfig(&interfaces);
    let salen = leer_salidas(&rutas);
    let puertos = if redes.len() > 1 {
        lo_que_dice("/usr/sbin/networksetup", &["-listallhardwareports"]).await
    } else {
        String::new()
    };
    ordenar(&mut redes, &salen, &leer_puertos(&puertos));
    redes
}

/// Solo pregunta a macOS: por la red no sale nada.
async fn lo_que_dice(programa: &str, argumentos: &[&str]) -> String {
    let salida = tokio::process::Command::new(programa)
        .args(argumentos)
        .kill_on_drop(true)
        .output()
        .await;
    salida.map_or_else(
        |_| String::new(),
        |s| String::from_utf8_lossy(&s.stdout).into_owned(),
    )
}

/// Por qué interfaces se sale a Internet, y la dirección física de su router si se sabe. Con una VPN puesta, la
/// wifi sigue teniendo la suya.
fn leer_salidas(rutas: &str) -> HashMap<String, Option<String>> {
    let filas: Vec<Vec<&str>> = rutas
        .lines()
        .map(|l| l.split_whitespace().collect())
        .collect();
    let de = |destino: &str| -> Vec<(&str, &str)> {
        filas
            .iter()
            .filter_map(|f| match f[..] {
                [d, por, _, interfaz, ..] if d == destino => Some((por, interfaz)),
                _ => None,
            })
            .collect()
    };
    de("default")
        .into_iter()
        .map(|(router, interfaz)| {
            let fisica = de(router)
                .into_iter()
                .find(|(por, i)| *i == interfaz && por.split(':').count() == 6);
            (interfaz.to_owned(), fisica.map(|(por, _)| por.to_owned()))
        })
        .collect()
}

/// Cómo llama macOS a cada interfaz.
fn leer_puertos(puertos: &str) -> HashMap<&str, &str> {
    let mut nombre = "";
    let mut suyos = HashMap::new();
    for l in puertos.lines().map(str::trim) {
        if let Some(n) = l.strip_prefix("Hardware Port: ") {
            nombre = n;
        } else if let Some(interfaz) = l.strip_prefix("Device: ") {
            suyos.insert(interfaz, nombre);
        }
    }
    suyos
}

fn ordenar(
    redes: &mut [Red],
    salen: &HashMap<String, Option<String>>,
    puertos: &HashMap<&str, &str>,
) {
    for red in redes.iter_mut() {
        let router = salen.get(&red.interfaz).and_then(Option::as_ref);
        red.cual = router.map(|r| {
            let suma = Sha256::digest(format!("undaload red\0{r}"));
            suma[..8].iter().map(|b| format!("{b:02x}")).collect()
        });
        red.nombre = puertos.get(&*red.interfaz).map(|n| (*n).to_owned());
    }
    // Sin cambiar el orden de las que empatan.
    redes.sort_by_key(|r| {
        (
            r.de_dos(),
            !salen.contains_key(&r.interfaz),
            r.nombre() != "Wi-Fi",
        )
    });
}

fn leer_ifconfig(texto: &str) -> Vec<Red> {
    let mut redes = Vec::new();
    let mut fisica = None;
    let mut suya: Option<Red> = None;
    for linea in texto.lines() {
        if !linea.starts_with(char::is_whitespace) {
            fisica = linea.split(':').next().filter(|n| {
                n.strip_prefix("en")
                    .is_some_and(|r| r.starts_with(|c: char| c.is_ascii_digit()))
            });
            suya = None;
        } else if let (Some(interfaz), Some(resto)) = (fisica, linea.trim().strip_prefix("inet ")) {
            let mut trozos = resto.split(' ');
            let ip = trozos.next().and_then(|ip| ip.parse::<Ipv4Addr>().ok());
            let mascara = trozos
                .nth(1)
                .and_then(|m| u32::from_str_radix(m.trim_start_matches("0x"), 16).ok());
            if let (Some(ip), Some(mascara)) = (ip, mascara)
                && ip.is_private()
            {
                suya = Some(Red {
                    interfaz: interfaz.to_owned(),
                    ip,
                    mascara,
                    cual: None,
                    nombre: None,
                });
            }
        } else if linea.trim() == "status: active" {
            redes.extend(suya.take());
        }
    }
    redes
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Lo que dice un Mac con un cable Thunderbolt a otro y la wifi de casa.
    const DOS: &str = "en2: flags=8863<UP>\n\tinet 10.9.0.2 netmask 0xfffffffc broadcast 10.9.0.3\n\tstatus: active\n\
        en0: flags=8863<UP>\n\tinet 192.168.1.23 netmask 0xffffff00 broadcast 192.168.1.255\n\tstatus: active\n\
        en7: flags=8863<UP>\n\tinet 192.168.9.4 netmask 0xffffff00\n\tstatus: active\n";

    #[test]
    fn delante_va_la_que_lleva_a_internet_y_al_final_el_cable_a_otro_mac() {
        let en_orden = |rutas: &str, puertos: &str| -> Vec<Red> {
            let mut redes = leer_ifconfig(DOS);
            assert_eq!(redes[0].interfaz, "en2", "macOS dice antes el cable");
            ordenar(&mut redes, &leer_salidas(rutas), &leer_puertos(puertos));
            redes
        };
        let nombres = |r: &[Red]| -> Vec<String> { r.iter().map(|r| r.interfaz.clone()).collect() };
        let por_en7 = "Destination Gateway Flags Netif Expire\n\
            default 10.8.0.1 UGScg utun4\ndefault 192.168.9.1 UGScIg en7\n\
            192.168.9.1 a4:2b:b0:1:2:3 UHLWIir en7 1189\n";
        let con_internet = en_orden(por_en7, "");
        assert_eq!(nombres(&con_internet), ["en7", "en0", "en2"]);
        let cual = con_internet[0].cual().expect("se reconoce por su router");
        assert_eq!(cual.len(), 16, "no es la dirección física: {cual}");
        assert_eq!(con_internet[1].cual(), None);
        let otra = en_orden(&por_en7.replace("1:2:3", "1:2:4"), "");
        assert_ne!(otra[0].cual(), Some(cual), "otro router es otra red");
        let wifi = "Hardware Port: Ethernet\nDevice: en7\n\nHardware Port: Wi-Fi\nDevice: en0\n";
        let sin_internet = en_orden("", wifi);
        assert_eq!(nombres(&sin_internet), ["en0", "en7", "en2"]);
        let dichos: Vec<&str> = sin_internet.iter().map(Red::nombre).collect();
        assert_eq!(dichos, ["Wi-Fi", "Ethernet", "en2"]);
        // Aunque por el cable se salga a Internet, ahí no hay nadie más.
        let por_el_cable = "default 10.9.0.1 UGScg en2\n";
        assert_eq!(nombres(&en_orden(por_el_cable, ""))[2], "en2");
    }

    #[test]
    fn la_red_de_casa_no_es_la_de_la_vpn() {
        let texto = "lo0: flags=8049<UP>\n\tinet 127.0.0.1 netmask 0xff000000\n\
            utun4: flags=8051<UP>\n\tinet 10.8.0.2 --> 10.8.0.1 netmask 0xffffff00\n\
            en5: flags=8863<UP>\n\tinet 192.168.7.7 netmask 0xffffff00\n\tstatus: inactive\n\
            en0: flags=8863<UP>\n\tether aa\n\tinet 192.168.1.40 netmask 0xffffff00 broadcast 192.168.1.255\n\tstatus: active\n\
            en7: flags=8863<UP>\n\tinet 8.8.4.4 netmask 0xffffff00\n\tstatus: active\n";
        let casa = leer_ifconfig(texto);
        assert_eq!(
            casa,
            [Red {
                interfaz: "en0".into(),
                ip: Ipv4Addr::new(192, 168, 1, 40),
                mascara: 0xffff_ff00,
                cual: None,
                nombre: None,
            }]
        );
        assert!(casa[0].contiene(Ipv4Addr::new(192, 168, 1, 7)));
        assert!(!casa[0].contiene(Ipv4Addr::new(192, 168, 2, 7)));
        assert_eq!(leer_ifconfig("en0: flags\n\tstatus: active\n"), []);
    }

    #[tokio::test]
    async fn al_desarrollar_no_hay_mas_red_que_este_mac() {
        assert_eq!(redes().await, [Red::propia()]);
    }
}
