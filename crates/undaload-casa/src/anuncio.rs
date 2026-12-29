//! Decir a la red de casa que este Mac está, y oír a los que lo dicen.
//!
//! Lo que se oye no lo firma nadie: solo sirve para saber a quién llamar. Quién es se comprueba al llamarle, y
//! se le llama a la dirección desde la que habló, no a la que diga.

use std::net::{IpAddr, Ipv4Addr, SocketAddrV4};
use std::sync::Arc;
use std::time::Duration;

use tokio::net::UdpSocket;

use crate::Red;
use crate::cliente::Sitio;
use crate::mensajes::Presentacion;

/// El grupo y el puerto de LocalSend.
pub(crate) const GRUPO: Ipv4Addr = Ipv4Addr::new(224, 0, 0, 167);
pub(crate) const PUERTO: u16 = 53317;
/// Un aviso suelto se pierde con facilidad: se repite.
const VECES: [Duration; 3] = [
    Duration::from_millis(50),
    Duration::from_millis(500),
    Duration::from_millis(2_000),
];
/// Un aviso de verdad no llega a la mitad.
const TOPE: usize = 4 * 1024;

#[derive(Clone)]
pub(crate) struct Voz {
    red: Red,
    oye: Arc<UdpSocket>,
    habla: Arc<UdpSocket>,
}

/// Alguien ha dicho que está.
pub(crate) struct Oido {
    pub sitio: Sitio,
    pub dicho: Presentacion,
}

impl Voz {
    pub fn en(red: &Red) -> std::io::Result<Self> {
        Ok(Self {
            red: red.clone(),
            oye: Arc::new(red.oir_grupo(GRUPO, PUERTO)?),
            habla: Arc::new(red.pregonero(1)?),
        })
    }

    /// Los demás contestan llamando a este Mac.
    pub async fn anunciar(&self, mia: &Presentacion) {
        let aviso = Presentacion {
            announce: Some(true),
            ..mia.clone()
        };
        let Ok(aviso) = serde_json::to_vec(&aviso) else {
            return;
        };
        for espera in VECES {
            tokio::time::sleep(espera).await;
            // Si la red se ha ido, se volverá a anunciar cuando vuelva.
            let _ = self
                .habla
                .send_to(&aviso, SocketAddrV4::new(GRUPO, PUERTO))
                .await;
        }
    }

    /// El siguiente que se oiga que no sea este Mac.
    pub async fn oir(&self, mia: &str) -> std::io::Result<Oido> {
        let mut hueco = [0; TOPE];
        loop {
            let (n, desde) = self.oye.recv_from(&mut hueco).await?;
            let IpAddr::V4(ip) = desde.ip() else { continue };
            if !self.red.contiene(ip) {
                continue;
            }
            let Ok(dicho) = serde_json::from_slice::<Presentacion>(&hueco[..n]) else {
                continue;
            };
            if dicho.fingerprint.eq_ignore_ascii_case(mia) || dicho.port == 0 {
                continue;
            }
            let sitio = Sitio {
                red: self.red.clone(),
                ip,
                puerto: dicho.port,
            };
            return Ok(Oido { sitio, dicho });
        }
    }
}
