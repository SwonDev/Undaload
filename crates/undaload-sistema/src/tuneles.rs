//! Qué VPN hay conectadas y cuál es cada una.
//!
//! El número de `utun4` no dice nada: macOS se lo da a la primera que llega, y mañana lo puede tener otra. Aquí se sabe de
//! quién es cada túnel, por este orden:
//!
//! 1. El servicio de red al que pertenece, con el identificador y el nombre que le da macOS. Lo tienen las que se añaden en
//!    Ajustes del Sistema y las de las apps que usan el sistema de VPN de macOS. Cambiarle el nombre no cambia cuál es.
//! 2. El programa que lo abrió, que macOS dice sin pedir permisos. Es lo que hay con las que traen su propio motor. Un programa
//!    que sirve para cualquier VPN no dice cuál de ellas es: entonces cuenta también la dirección que ha dado.
//!
//! Con ninguna de las dos no se sabe cuál es, y se dice así. Solo se mira: aquí no se cambia nada de la red.

use std::collections::HashMap;
use std::ffi::CStr;
use std::io::Write as _;
use std::net::Ipv4Addr;
use std::process::{Command, Stdio};

/// Cómo se llaman las interfaces de una VPN.
const DE_VPN: [&str; 6] = ["utun", "ipsec", "ppp", "tun", "tap", "wg"];
/// Lo que se le pide a `scutil`: por qué interfaz va cada servicio, y cómo se llama.
const PREGUNTAS: &str = "show State:/Network/Service/[^/]+/IPv4 pattern\n\
    show Setup:/Network/Service/[^/]+ pattern\nquit\n";
/// Programas que abren la VPN que se les dé. Que vuelva el mismo no quiere decir que sea la misma.
const DE_CUALQUIERA: [&str; 14] = [
    "tunnelblick",
    "viscosity",
    "openvpn",
    "ovpn",
    "openconnect",
    "wireguard",
    "shimo",
    "forticlient",
    "cisco",
    "globalprotect",
    "sing-box",
    "clash",
    "xray",
    "v2ray",
];

/// Una VPN conectada.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Tunel {
    /// La interfaz que tiene ahora: `utun4`.
    pub interfaz: String,
    /// Cómo se llama, si se sabe.
    pub nombre: Option<String>,
    /// Con qué se la reconoce la próxima vez. Sin ella no se sabe cuál es.
    pub sena: Option<String>,
    /// La dirección que le ha dado a este Mac.
    pub ip: Option<Ipv4Addr>,
}

impl Tunel {
    /// Para decirlo: su nombre o, si no se sabe, la interfaz.
    #[must_use]
    pub fn dicho(&self) -> &str {
        self.nombre.as_deref().unwrap_or(&self.interfaz)
    }
}

/// Una de la que solo se sabe dónde está.
impl From<&str> for Tunel {
    fn from(interfaz: &str) -> Self {
        Self {
            interfaz: interfaz.to_owned(),
            ..Self::default()
        }
    }
}

/// ¿Son del mismo programa, aunque no conste que sean la misma VPN?
#[must_use]
pub fn del_mismo_programa(una: &str, otra: &str) -> bool {
    let programa = |s: &str| {
        let s = s.strip_prefix("programa:")?;
        Some(s.rsplit_once('@').map_or(s, |(p, _)| p).to_owned())
    };
    programa(una).is_some_and(|p| programa(otra) == Some(p))
}

/// Las VPN conectadas ahora. Nada si no se ha podido saber: no es lo mismo que no haber ninguna. Lanza dos programas de macOS,
/// así que fuera de la interfaz.
#[must_use]
pub fn hay() -> Option<Vec<Tunel>> {
    let abiertos = interfaces()?;
    if abiertos.is_empty() {
        return Some(Vec::new());
    }
    let servicios = servicios(&preguntar("/usr/sbin/scutil", &[], PREGUNTAS)?);
    let duenos = duenos(&preguntar(
        "/usr/sbin/netstat",
        &["-an", "-v", "-f", "systm"],
        "",
    )?);
    Some(
        abiertos
            .into_iter()
            .map(|(interfaz, ip)| {
                let programa = duenos.get(&interfaz).and_then(|pid| ruta_de(*pid));
                reconocer(interfaz, ip, &servicios, programa.as_deref())
            })
            .collect(),
    )
}

/// La dirección de esa interfaz. Nada si no está o se ha quedado sin ella. No lanza ningún programa.
#[must_use]
pub fn direccion_de(interfaz: &str) -> Option<Ipv4Addr> {
    interfaces()?
        .into_iter()
        .find_map(|(i, ip)| (i == interfaz).then_some(ip))
}

/// Llama a `f` cada vez que a este Mac le aparece, le desaparece o le cambia de dirección una interfaz. Lo dice macOS en el
/// momento, y mientras no pasa nada no gasta nada.
pub fn al_moverse(f: impl Fn() + Send + 'static) {
    // SAFETY: una toma nueva y solo de lectura. Si no la da, vale menos que cero y no se usa.
    let toma = unsafe { libc::socket(libc::PF_ROUTE, libc::SOCK_RAW, 0) };
    if toma < 0 {
        return;
    }
    // SAFETY: la toma es de aquí y de nadie más.
    unsafe { libc::fcntl(toma, libc::F_SETFD, libc::FD_CLOEXEC) };
    let hilo = std::thread::Builder::new().name("interfaces".to_owned());
    let escucha = hilo.spawn(move || {
        let mut aviso = [0_u8; 2048];
        loop {
            // SAFETY: escribe como mucho lo que cabe en `aviso`.
            let leidos = unsafe { libc::read(toma, aviso.as_mut_ptr().cast(), aviso.len()) };
            match usize::try_from(leidos) {
                Ok(0) => break,
                Ok(n) => {
                    if se_mueve(&aviso[..n]) {
                        f();
                    }
                }
                // Con muchos de golpe se pierde alguno: que se mire todo.
                Err(_) => match std::io::Error::last_os_error().raw_os_error() {
                    Some(libc::EINTR) => {}
                    Some(libc::ENOBUFS) => f(),
                    _ => break,
                },
            }
        }
        // SAFETY: ya no la usa nadie.
        unsafe { libc::close(toma) };
    });
    if escucha.is_err() {
        // SAFETY: el hilo no ha llegado a empezar.
        unsafe { libc::close(toma) };
    }
}

/// ¿Dice ese aviso que se ha movido una VPN? Los de rutas son muchos más, y los del wifi no dicen nada aquí.
fn se_mueve(aviso: &[u8]) -> bool {
    let (Some(tipo), Some(&[uno, otro])) = (aviso.get(3), aviso.get(12..14)) else {
        return false;
    };
    let de_interfaz =
        [libc::RTM_NEWADDR, libc::RTM_DELADDR, libc::RTM_IFINFO].contains(&i32::from(*tipo));
    // Si ya no tiene nombre, es que se acaba de ir.
    de_interfaz
        && nombre_de(u16::from_ne_bytes([uno, otro]))
            .is_none_or(|n| DE_VPN.iter().any(|t| n.starts_with(t)))
}

/// Cómo se llama la interfaz de ese número.
fn nombre_de(indice: u16) -> Option<String> {
    let mut hueco = [0 as libc::c_char; libc::IF_NAMESIZE];
    // SAFETY: en `hueco` caben todas las letras que admite macOS, con su cero.
    let puesto = unsafe { libc::if_indextoname(indice.into(), hueco.as_mut_ptr()) };
    // SAFETY: si no es nulo, es `hueco`, que acaba en cero y sigue vivo.
    (!puesto.is_null()).then(|| {
        unsafe { CStr::from_ptr(puesto) }
            .to_string_lossy()
            .into_owned()
    })
}

/// Las interfaces de una VPN que tienen dirección. macOS crea varios `utun` propios sin ella.
fn interfaces() -> Option<Vec<(String, Ipv4Addr)>> {
    let mut suyas: Vec<(String, Ipv4Addr)> = Vec::new();
    let mut lista = std::ptr::null_mut();
    // SAFETY: macOS deja en `lista` una lista suya, que se recorre sin tocarla y se le devuelve al acabar. La dirección se lee
    // como lo que dice ser su familia.
    unsafe {
        if libc::getifaddrs(&mut lista) != 0 {
            return None;
        }
        let mut una = lista;
        while !una.is_null() {
            let (nombre, a) = ((*una).ifa_name, (*una).ifa_addr);
            if !a.is_null() && libc::c_int::from((*a).sa_family) == libc::AF_INET {
                let nombre = CStr::from_ptr(nombre).to_string_lossy();
                if DE_VPN.iter().any(|t| nombre.starts_with(t))
                    && !suyas.iter().any(|(i, _)| *i == *nombre)
                {
                    let v4 = a.cast::<libc::sockaddr_in>().read_unaligned();
                    let ip = Ipv4Addr::from_bits(u32::from_be(v4.sin_addr.s_addr));
                    suyas.push((nombre.into_owned(), ip));
                }
            }
            una = (*una).ifa_next;
        }
        libc::freeifaddrs(lista);
    }
    Some(suyas)
}

/// Lo que contesta un programa de macOS a `dicho`. Nada si falla.
fn preguntar(programa: &str, con: &[&str], dicho: &str) -> Option<String> {
    let mut hijo = Command::new(programa)
        .args(con)
        .env("LC_ALL", "C")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let escrito = hijo
        .stdin
        .take()
        .is_some_and(|mut entrada| entrada.write_all(dicho.as_bytes()).is_ok());
    let salida = hijo.wait_with_output().ok()?;
    ((escrito || dicho.is_empty()) && salida.status.success())
        .then(|| String::from_utf8_lossy(&salida.stdout).into_owned())
}

/// De cada interfaz, el identificador de su servicio y cómo se llama.
fn servicios(dicho: &str) -> HashMap<String, (String, Option<String>)> {
    let (mut por_donde, mut nombres) = (Vec::new(), HashMap::new());
    let mut de = "";
    for linea in dicho.lines().map(str::trim) {
        if let Some((_, resto)) = linea.split_once(":/Network/Service/") {
            de = resto.split(['/', ' ']).next().unwrap_or_default();
        } else if let Some(interfaz) = linea.strip_prefix("InterfaceName : ") {
            por_donde.push((interfaz.to_owned(), de.to_owned()));
        } else if let Some(nombre) = linea.strip_prefix("UserDefinedName : ") {
            nombres.insert(de.to_owned(), nombre.to_owned());
        }
    }
    por_donde
        .into_iter()
        .map(|(interfaz, de)| {
            let nombre = nombres.get(&de).cloned();
            (interfaz, (de, nombre))
        })
        .collect()
}

/// Qué proceso abrió cada túnel, según `netstat`. La unidad 5 es `utun4`.
fn duenos(dicho: &str) -> HashMap<String, i32> {
    let una = |linea: &str| {
        let trozos: Vec<&str> = linea.split_whitespace().collect();
        let [.., unidad, _, control] = trozos.as_slice() else {
            return None;
        };
        let tipo = match *control {
            "com.apple.net.utun_control" => "utun",
            "com.apple.net.ipsec_control" => "ipsec",
            _ => return None,
        };
        let numero = unidad.parse::<u32>().ok()?.checked_sub(1)?;
        // «Mullvad VPN:123»: el nombre puede llevar espacios, y se corta.
        let pid = trozos
            .iter()
            .find_map(|t| t.rsplit_once(':')?.1.parse().ok())?;
        Some((format!("{tipo}{numero}"), pid))
    };
    dicho.lines().filter_map(una).collect()
}

/// Dónde está el programa de ese proceso.
#[must_use]
pub fn ruta_de(pid: i32) -> Option<String> {
    let mut ruta = vec![0_u8; libc::PROC_PIDPATHINFO_MAXSIZE as usize];
    // SAFETY: escribe como mucho lo que cabe en `ruta` y dice cuánto.
    let cabe = unsafe { libc::proc_pidpath(pid, ruta.as_mut_ptr().cast(), ruta.len() as u32) };
    ruta.truncate(usize::try_from(cabe).ok().filter(|n| *n > 0)?);
    String::from_utf8(ruta).ok()
}

fn reconocer(
    interfaz: String,
    ip: Ipv4Addr,
    servicios: &HashMap<String, (String, Option<String>)>,
    programa: Option<&str>,
) -> Tunel {
    let programa = programa.and_then(de_programa);
    let (sena, nombre) = match (servicios.get(&interfaz), programa) {
        // Sin nombre no es de los de macOS: lo apunta el programa, y puede cambiar cada vez.
        (Some((de, Some(nombre))), _) => (Some(format!("servicio:{de}")), Some(nombre.clone())),
        (_, Some((de, nombre))) => {
            let suyo = nombre.to_lowercase();
            let de_cualquiera = DE_CUALQUIERA.iter().any(|c| suyo.contains(c));
            let sena = if de_cualquiera {
                format!("programa:{de}@{ip}")
            } else {
                format!("programa:{de}")
            };
            (Some(sena), Some(nombre))
        }
        _ => (None, None),
    };
    Tunel {
        interfaz,
        nombre,
        sena,
        ip: Some(ip),
    }
}

/// Cuál es el programa que hay en `ruta` y cómo se llama. Nada si es de macOS, que abre túneles en nombre de otros.
fn de_programa(ruta: &str) -> Option<(String, String)> {
    const DE_MACOS: [&str; 5] = [
        "/System/",
        "/usr/libexec/",
        "/usr/sbin/",
        "/usr/bin/",
        "/sbin/",
    ];
    if DE_MACOS.iter().any(|m| ruta.starts_with(m)) {
        return None;
    }
    let trozos: Vec<&str> = ruta.split('/').collect();
    // En «/Library/SystemExtensions» la carpeta de cada una cambia al ponerse al día.
    if let Some(extension) = trozos
        .iter()
        .find_map(|t| t.strip_suffix(".systemextension"))
    {
        return Some((extension.to_owned(), de_dentro(extension)));
    }
    for (i, trozo) in trozos.iter().enumerate() {
        let app = crate::sin_app(trozo).or_else(|| trozo.strip_suffix(".framework"));
        if let Some(app) = app.filter(|a| !a.is_empty()) {
            return Some((trozos[..=i].join("/"), app.to_owned()));
        }
    }
    let nombre = trozos.last().filter(|n| !n.is_empty())?;
    Some((ruta.to_owned(), de_dentro(nombre)))
}

/// De «com.ejemplo.mac.ayudante», «ejemplo». Lo que no va escrito así se queda como está.
fn de_dentro(nombre: &str) -> String {
    let trozos: Vec<&str> = nombre.split('.').collect();
    match trozos.as_slice() {
        [_, suyo, _, ..] if !suyo.is_empty() => (*suyo).to_owned(),
        _ => nombre.to_owned(),
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    const IP: Ipv4Addr = Ipv4Addr::new(10, 8, 0, 2);
    const SCUTIL: &str = "<dictionary> {
  State:/Network/Service/AAAA-1/IPv4 : <dictionary> {
    Addresses : <array> {
      0 : 10.2.0.2
    }
    InterfaceName : utun4
  }
  State:/Network/Service/BBBB-2/IPv4 : <dictionary> {
    ConfirmedInterfaceName : en0
    InterfaceName : en0
  }
}
<dictionary> {
  Setup:/Network/Service/AAAA-1 : <dictionary> {
    UserDefinedName : Trabajo de Añó: 2
  }
  Setup:/Network/Service/BBBB-2 : <dictionary> {
    UserDefinedName : Wi-Fi
  }
}
";
    const NETSTAT: &str = "Active kernel control sockets
Proto Recv-Q Send-Q rxbytes txbytes rhiwat shiwat process:pid state options gencnt flags flags1 usecnt rtncnt fltrs unit id name
kctl     100      0          200            0  524288  524288                 :476    00182 00000000 0000000000000a31 00008000 00000000      1      0 000000      1      5 com.apple.net.utun_control
kctl       0      0       657044            0  524288  524288 Mullvad VPN:671    00182 00000000 0000000000000b29 00008000 00000000      1      0 000000      6      5 com.apple.net.utun_control
kctl       0      0       657044            0  524288  524288 racoon:88    00182 00000000 0000000000000b29 00008000 00000000      1      0 000000      1      7 com.apple.net.ipsec_control
kctl       0      0            0            0    8192    2048 otro:9    00182 00000000 0000000000000b29 00008000 00000000      1      0 000000      2      3 com.apple.netsrc
";

    fn con(interfaz: &str, programa: Option<&str>) -> Tunel {
        reconocer(interfaz.to_owned(), IP, &servicios(SCUTIL), programa)
    }

    #[test]
    fn se_sabe_de_que_servicio_es_y_quien_lo_abrio() {
        let hay = servicios(SCUTIL);
        let suyo = ("AAAA-1".to_owned(), Some("Trabajo de Añó: 2".to_owned()));
        assert_eq!(hay.get("utun4"), Some(&suyo));
        assert_eq!(hay.len(), 2);
        let duenos = duenos(NETSTAT);
        for (interfaz, pid) in [("utun0", 476), ("utun5", 671), ("ipsec0", 88)] {
            assert_eq!(duenos.get(interfaz), Some(&pid), "{interfaz}");
        }
        assert_eq!(duenos.len(), 3);
    }

    #[test]
    fn manda_el_servicio_y_si_no_lo_hay_el_programa() {
        let mullvad = "/Applications/Mullvad VPN.app/Contents/Resources/mullvad-daemon";
        let del_sistema = con("utun4", Some(mullvad));
        assert_eq!(del_sistema.sena.as_deref(), Some("servicio:AAAA-1"));
        assert_eq!(del_sistema.dicho(), "Trabajo de Añó: 2");
        let suya = con("utun5", Some(mullvad));
        assert_eq!(
            suya.sena.as_deref(),
            Some("programa:/Applications/Mullvad VPN.app")
        );
        assert_eq!(suya.dicho(), "Mullvad VPN");
        // Las abre macOS para otro, o no se sabe quién: no se supone nada.
        for nadie in [None, Some("/usr/libexec/nesessionmanager")] {
            let t = con("utun6", nadie);
            assert_eq!((t.sena.as_deref(), t.dicho()), (None, "utun6"));
        }
    }

    #[test]
    fn cada_programa_con_su_nombre() {
        for (ruta, de, nombre) in [
            (
                "/Library/SystemExtensions/7F-1/com.nordvpn.mac.tunel.systemextension/Contents/MacOS/x",
                "com.nordvpn.mac.tunel",
                "nordvpn",
            ),
            (
                "/Library/PrivilegedHelperTools/com.surfshark.vpn.ayudante",
                "/Library/PrivilegedHelperTools/com.surfshark.vpn.ayudante",
                "surfshark",
            ),
            (
                "/Applications/Una.app/Contents/PlugIns/Otra.app/Contents/MacOS/x",
                "/Applications/Una.app",
                "Una",
            ),
            (
                "/usr/local/bin/tailscaled",
                "/usr/local/bin/tailscaled",
                "tailscaled",
            ),
        ] {
            assert_eq!(
                de_programa(ruta),
                Some((de.to_owned(), nombre.to_owned())),
                "{ruta}"
            );
        }
    }

    /// Con el mismo programa se entra en la del trabajo y en la de casa.
    #[test]
    fn un_programa_que_vale_para_cualquiera_no_basta_para_saber_cual_es() {
        let en = |ip| {
            let ruta = "/Applications/Tunnelblick.app/Contents/Resources/openvpn/openvpn";
            let t = reconocer("utun5".into(), ip, &HashMap::new(), Some(ruta));
            t.sena.expect("seña")
        };
        let (casa, trabajo) = (en(IP), en([172, 16, 0, 9].into()));
        assert_ne!(casa, trabajo);
        assert!(del_mismo_programa(&casa, &trabajo));
        assert!(!del_mismo_programa(
            &casa,
            "programa:/Applications/Otra.app"
        ));
        assert!(!del_mismo_programa("servicio:A", "servicio:A"));
    }

    #[test]
    fn solo_avisa_lo_que_habla_de_una_vpn() {
        // SAFETY: solo lee el nombre.
        let de_casa = unsafe { libc::if_nametoindex(c"lo0".as_ptr()) } as u16;
        let ida = u16::MAX;
        for (tipo, cual, si) in [
            (0xc, ida, true),
            (0xd, ida, true),
            (0xe, ida, true),
            (0xc, de_casa, false),
            (0x1, ida, false),
        ] {
            let mut aviso = [0; 20];
            aviso[3] = tipo;
            aviso[12..14].copy_from_slice(&cual.to_ne_bytes());
            assert_eq!(se_mueve(&aviso), si, "{tipo} {cual}");
        }
        assert!(!se_mueve(&[8, 0, 5, 0xc]));
    }

    /// Lo que contesta este Mac se entiende, sin que importe qué tenga.
    #[test]
    fn a_este_mac_se_le_puede_preguntar() {
        for t in hay().unwrap_or_default() {
            assert!(DE_VPN.iter().any(|v| t.interfaz.starts_with(v)));
        }
        assert_eq!(direccion_de("lo0"), None, "no es de una VPN");
    }
}
