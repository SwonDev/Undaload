//! En qué red está este Mac y con qué dirección, para saber si los puertos que se abrieron a mano siguen
//! apuntando a él.
//!
//! Aquí solo se mira: la app no cambia nunca la red. Ni ponerle al Mac otra dirección ni volver a pedirla
//! se puede deshacer con seguridad. Quién dio la dirección lo dice macOS; tampoco se
//! le pregunta a la red.

use std::net::{IpAddr, Ipv4Addr};
use std::path::PathBuf;
use std::process::Stdio;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tokio::process::Command;

/// Lo que enseña macOS en lugar de una tarjeta que no quiere enseñar.
const TAPADA: &str = "02:00:00:00:00:00";

/// Dónde está el Mac: en qué red y con qué dirección. La red se reconoce por la tarjeta de su router, que
/// en otra casa es otra aunque la dirección del router sea la misma.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Sitio {
    /// Dirección del router.
    pub(crate) router: Ipv4Addr,
    /// Tarjeta del router. Sin el permiso de «Red local», macOS no la enseña.
    pub(crate) tarjeta: Option<String>,
    /// Dirección del Mac.
    pub(crate) mac: Ipv4Addr,
    /// Con qué tarjeta se presentó el Mac. En cada red Wi-Fi guardada macOS usa una distinta.
    #[serde(default)]
    pub(crate) propia: Option<String>,
    /// Por dónde sale: «Wi-Fi», «Ethernet»…
    #[serde(default)]
    pub(crate) puerto: Option<String>,
}

/// Lo que se pregunta a macOS. En las pruebas, programas de mentira: no se mira la red de nadie.
#[derive(Clone, Debug, Default)]
pub(crate) struct Red {
    programas: Option<PathBuf>,
}

/// La conexión en uso.
struct Conexion {
    interfaz: String,
    puerto: String,
    router: Ipv4Addr,
}

impl Red {
    fn ruta(&self, programa: &str) -> PathBuf {
        let nombre = programa.rsplit('/').next().unwrap_or(programa);
        match &self.programas {
            Some(carpeta) => carpeta.join(nombre),
            None if cfg!(test) => PathBuf::from("/no/existe").join(nombre),
            None => programa.into(),
        }
    }

    async fn pregunta(&self, programa: &str, argumentos: &[&str]) -> Option<String> {
        let salida = Command::new(self.ruta(programa))
            .args(argumentos)
            .env("LC_ALL", "C")
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .output();
        let salida = tokio::time::timeout(Duration::from_secs(8), salida).await;
        Some(String::from_utf8_lossy(&salida.ok()?.ok()?.stdout).into_owned())
    }

    async fn conexion(&self) -> Option<Conexion> {
        let ruta = self
            .pregunta("/sbin/route", &["-n", "get", "default"])
            .await?;
        let interfaz = campo(&ruta, "interface")?.to_owned();
        let router = campo(&ruta, "gateway")?.parse().ok()?;
        let listado = self
            .pregunta("/usr/sbin/networksetup", &["-listnetworkserviceorder"])
            .await?;
        let puerto = puerto_de(&listado, &interfaz)?;
        Some(Conexion {
            interfaz,
            puerto,
            router,
        })
    }

    /// La dirección del Mac en esa interfaz. Las de un solo equipo son añadidas, no la suya.
    async fn direccion(&self, interfaz: &str) -> Option<Ipv4Addr> {
        let texto = self.pregunta("/sbin/ifconfig", &[interfaz]).await?;
        let todas: Vec<(Ipv4Addr, &str)> = texto
            .lines()
            .filter_map(|l| {
                let mut trozos = l.trim().strip_prefix("inet ")?.split(' ');
                Some((trozos.next()?.parse().ok()?, trozos.nth(1)?))
            })
            .collect();
        let suya = todas.iter().find(|(_, mascara)| *mascara != "0xffffffff");
        suya.or(todas.first()).map(|(ip, _)| *ip)
    }

    /// Con qué dirección se sale ahora, por la tabla de rutas de este Mac: ni lanza programas ni manda nada.
    pub(crate) async fn por_donde_sale(&self) -> Option<Ipv4Addr> {
        const FUERA: IpAddr = IpAddr::V4(Ipv4Addr::new(1, 1, 1, 1));
        if self.programas.is_some() {
            return self.direccion("en0").await;
        }
        if cfg!(test) {
            return None;
        }
        match crate::puertos::por_donde_se_iria(FUERA)? {
            IpAddr::V4(ip) => Some(ip),
            IpAddr::V6(_) => None,
        }
    }

    /// Quién tiene una dirección. Un equipo que no contesta al «ping» sí dice su tarjeta.
    async fn quien_tiene(&self, ip: Ipv4Addr) -> Option<String> {
        let ip = ip.to_string();
        let _ = self
            .pregunta("/sbin/ping", &["-c", "2", "-t", "2", &ip])
            .await;
        tarjeta_en(&self.pregunta("/usr/sbin/arp", &["-n", &ip]).await?)
    }

    /// En qué red está el Mac y con qué dirección.
    pub(crate) async fn sitio(&self) -> Option<Sitio> {
        let conexion = self.conexion().await?;
        Some(Sitio {
            router: conexion.router,
            tarjeta: self.quien_tiene(conexion.router).await,
            mac: self.direccion(&conexion.interfaz).await?,
            propia: self.tarjeta_propia().await,
            puerto: Some(conexion.puerto),
        })
    }

    /// La tarjeta con la que el router conoce a este Mac, para reservarle la dirección. Se mira en lo que
    /// le mandó al pedirla: `ifconfig`, llamado por una app, puede dar una inventada para que nadie rastree
    /// al Mac.
    pub(crate) async fn tarjeta_propia(&self) -> Option<String> {
        let conexion = self.conexion().await?;
        let pedida = self
            .pregunta("/usr/sbin/ipconfig", &["getpacket", &conexion.interfaz])
            .await?;
        let tarjeta = pedida
            .lines()
            .find_map(|l| l.trim().strip_prefix("chaddr = "))?;
        let trozos: Vec<String> = tarjeta.split(':').map(|t| format!("{t:0>2}")).collect();
        let tarjeta = trozos.join(":");
        (trozos.len() == 6 && tarjeta != TAPADA).then_some(tarjeta)
    }

    /// Quién le dio al Mac la dirección que tiene.
    pub(crate) async fn quien_la_dio(&self) -> Option<Ipv4Addr> {
        let conexion = self.conexion().await?;
        let texto = self
            .pregunta("/usr/sbin/ipconfig", &["getpacket", &conexion.interfaz])
            .await?;
        campo(&texto, "server_identifier (ip)")?.parse().ok()
    }
}

/// El puerto físico («Wi-Fi») al que pertenece esa interfaz.
fn puerto_de(listado: &str, interfaz: &str) -> Option<String> {
    let marca = format!(", Device: {interfaz})");
    listado
        .lines()
        .filter_map(|l| l.strip_prefix("(Hardware Port: "))
        .find_map(|l| l.strip_suffix(&marca))
        .map(str::to_owned)
}

fn campo<'a>(texto: &'a str, clave: &str) -> Option<&'a str> {
    texto
        .lines()
        .find_map(|l| l.trim().strip_prefix(clave)?.strip_prefix(':'))
        .map(str::trim)
}

/// La tarjeta que contesta por una dirección; nada si nadie contesta.
fn tarjeta_en(arp: &str) -> Option<String> {
    let (_, resto) = arp.split_once(" at ")?;
    let tarjeta = resto.split_whitespace().next()?;
    let tapada = TAPADA.replace("00", "0").replace("02", "2");
    (tarjeta.matches(':').count() == 5 && tarjeta != TAPADA && tarjeta != tapada)
        .then(|| tarjeta.to_owned())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// Una red de mentira, con sus programas. Cada archivo es algo que en un Mac de verdad sabría macOS.
    pub(crate) struct Ensayo {
        pub(crate) base: PathBuf,
        pub(crate) red: Red,
    }

    impl Ensayo {
        /// En casa, por la red principal y con la dirección de siempre: la .23.
        pub(crate) fn nuevo(nombre: &str) -> Self {
            use std::os::unix::fs::PermissionsExt as _;
            let base =
                std::env::temp_dir().join(format!("undaload-red-{nombre}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&base);
            std::fs::create_dir_all(&base).expect("carpeta");
            let dato = |que: &str| format!("$(cat '{}/{que}')", base.display());
            for (programa, texto) in [
                (
                    "route",
                    format!(
                        "echo \"gateway: {}\"; echo 'interface: en0'",
                        dato("router")
                    ),
                ),
                ("ping", "exit 0".to_owned()),
                (
                    "ipconfig",
                    format!(
                        "echo \"chaddr = {}\"; echo \"server_identifier (ip): {}\"",
                        dato("propia"),
                        dato("la-dio")
                    ),
                ),
                (
                    "arp",
                    format!("echo \"? ($2) at {} on en0\"", dato("tarjeta")),
                ),
                (
                    "ifconfig",
                    format!(
                        "echo \"\tinet {} netmask 0xffffff00 broadcast x\"",
                        dato("ip")
                    ),
                ),
                (
                    "networksetup",
                    format!(
                        "echo '(1) Mi red'; echo \"(Hardware Port: {}, Device: en0)\"",
                        dato("puerto")
                    ),
                ),
            ] {
                let ruta = base.join(programa);
                std::fs::write(&ruta, format!("#!/bin/sh\n{texto}\n")).expect("programa");
                std::fs::set_permissions(&ruta, std::fs::Permissions::from_mode(0o755))
                    .expect("permiso");
            }
            let red = Red {
                programas: Some(base.clone()),
            };
            let e = Self { base, red };
            for (que, valor) in [
                ("router", "192.168.0.1"),
                ("tarjeta", "0:1:2:3:4:5"),
                ("ip", "192.168.0.77"),
                ("propia", "0:0:5e:0:53:17"),
                ("la-dio", "192.168.0.1"),
                ("puerto", "Wi-Fi"),
            ] {
                e.pon(que, valor);
            }
            e
        }

        pub(crate) fn pon(&self, que: &str, valor: &str) {
            std::fs::write(self.base.join(que), format!("{valor}\n")).expect("dato");
        }
    }

    impl Drop for Ensayo {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.base);
        }
    }

    #[tokio::test]
    async fn se_sabe_en_que_red_esta_y_con_que_direccion() {
        let e = Ensayo::nuevo("sitio");
        let casa = Sitio {
            router: [192, 168, 0, 1].into(),
            tarjeta: Some("0:1:2:3:4:5".into()),
            mac: [192, 168, 0, 77].into(),
            propia: Some("00:00:5e:00:53:17".into()),
            puerto: Some("Wi-Fi".into()),
        };
        assert_eq!(e.red.sitio().await, Some(casa.clone()));
        assert_eq!(e.red.quien_la_dio().await, Some(casa.router));
        // Sin el permiso de «Red local» no se ve al router, y macOS tapa la tarjeta del Mac.
        e.pon("tarjeta", "(incomplete)");
        e.pon("propia", "2:0:0:0:0:0");
        let tapado = Sitio {
            tarjeta: None,
            propia: None,
            ..casa
        };
        assert_eq!(e.red.sitio().await, Some(tapado));
    }

    #[test]
    fn se_encuentra_por_donde_sale() {
        let listado = "An asterisk (*) denotes that a network service is disabled.\n\
            (*) Thunderbolt Bridge\n(Hardware Port: Thunderbolt Bridge, Device: bridge0)\n\n\
            (2) Wi-Fi de casa (2)\n(Hardware Port: Wi-Fi, Device: en0)\n";
        assert_eq!(puerto_de(listado, "en0").as_deref(), Some("Wi-Fi"));
        assert_eq!(puerto_de(listado, "en1"), None);
    }
}
