//! De quién es cada regla de UPnP del router. Dos Mac de la misma casa pueden querer el mismo puerto, y hay routers que se
//! lo dan al último que lo pide sin decir nada: antes de poner, renovar o quitar una regla se mira de quién es.

use std::net::IpAddr;
use std::time::Duration;

use igd_next::PortMappingProtocol;
use igd_next::aio::tokio::Tokio;
use igd_next::aio::{Gateway, Provider};

use super::Protocolo;

/// Lo que se le deja para decirlo. Al cerrar la app también se pregunta, y ahí no se puede esperar más.
const ESPERA: Duration = Duration::from_millis(1500);
/// Una contestación cabe de sobra.
const MAX_BYTES: usize = 16 * 1024;

/// De quién es una regla.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Dueno {
    /// No hay ninguna para ese puerto.
    Nadie,
    /// De este Mac.
    DeAqui,
    /// De otro aparato: no se pisa ni se quita.
    DeOtro,
    /// El router no lo dice.
    NoDice,
}

/// Quién pregunta: el router y las direcciones de este Mac. Si una vez no contesta, no se le insiste: haría esperar por
/// cada puerto.
pub(super) struct Preguntas<'a> {
    gw: &'a Gateway<Tokio>,
    mias: Vec<IpAddr>,
    callado: bool,
}

impl<'a> Preguntas<'a> {
    /// `mia`: la dirección para la que se piden. Las demás que tenga este Mac en esa red, por cable o por Wi-Fi, también
    /// son suyas.
    pub(super) fn a(gw: &'a Gateway<Tokio>, router: IpAddr, mia: IpAddr) -> Self {
        let mut mias = vec![mia];
        mias.extend(
            super::interfaces()
                .into_iter()
                .filter(|i| i.llega_a(router))
                .map(|i| i.ip),
        );
        Self {
            gw,
            mias,
            callado: false,
        }
    }

    pub(super) async fn de_quien(&mut self, (puerto, protocolo): (u16, Protocolo)) -> Dueno {
        if self.callado {
            return Dueno::NoDice;
        }
        let dicho = tokio::time::timeout(ESPERA, preguntar(self.gw, puerto, protocolo)).await;
        match dicho.ok().flatten() {
            Some(Regla::Ninguna) => Dueno::Nadie,
            Some(Regla::Lleva(a)) if self.mias.contains(&a) => Dueno::DeAqui,
            Some(Regla::Lleva(_)) => Dueno::DeOtro,
            None => {
                self.callado = true;
                Dueno::NoDice
            }
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
enum Regla {
    Ninguna,
    Lleva(IpAddr),
}

/// `igd-next` solo sabe leer la tabla regla a regla, y en algunos routers son cien.
async fn preguntar(gw: &Gateway<Tokio>, puerto: u16, protocolo: Protocolo) -> Option<Regla> {
    const ACCION: &str = "GetSpecificPortMappingEntry";
    // Lo que dice el router de sí mismo va dentro de la petición: solo lo que tiene forma de nombre de servicio.
    let servicio = Some(gw.service_type.as_str()).filter(|s| {
        s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b":-_.".contains(&b))
    })?;
    let protocolo = match protocolo.a_igd() {
        PortMappingProtocol::TCP => "TCP",
        PortMappingProtocol::UDP => "UDP",
    };
    let cuerpo = format!(
        r#"<?xml version="1.0"?><s:Envelope s:encodingStyle="http://schemas.xmlsoap.org/soap/encoding/" xmlns:s="http://schemas.xmlsoap.org/soap/envelope/"><s:Body><u:{ACCION} xmlns:u="{servicio}"><NewRemoteHost></NewRemoteHost><NewExternalPort>{puerto}</NewExternalPort><NewProtocol>{protocolo}</NewProtocol></u:{ACCION}></s:Body></s:Envelope>"#
    );
    // Siempre a la dirección en la que contestó, nunca a otra que diga su ficha.
    let ruta = Some(gw.control_url.as_str()).filter(|r| r.starts_with('/'))?;
    let url = format!("http://{}{ruta}", gw.addr);
    let accion = format!("\"{servicio}#{ACCION}\"");
    let texto = Tokio::send_async(&url, &accion, &cuerpo).await.ok()?;
    leer(&texto)
}

fn leer(texto: &str) -> Option<Regla> {
    /// «No hay ninguna así».
    const NO_ESTA: &str = "714";
    if texto.len() > MAX_BYTES {
        return None;
    }
    let documento = roxmltree::Document::parse(texto).ok()?;
    let dice = |cual: &str| {
        let suyo = documento
            .descendants()
            .find(|n| n.is_element() && n.tag_name().name() == cual)?;
        Some(suyo.text().unwrap_or_default().trim())
    };
    if let Some(a) = dice("NewInternalClient") {
        // Hay routers que a lo que no está contestan con la regla vacía.
        return if a.is_empty() {
            Some(Regla::Ninguna)
        } else {
            a.parse().ok().map(Regla::Lleva)
        };
    }
    (dice("errorCode") == Some(NO_ESTA)).then_some(Regla::Ninguna)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn se_entiende_lo_que_dicen_y_lo_que_no() {
        let con = |dentro: &str| {
            leer(&format!(
                r#"<s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/"><s:Body>{dentro}</s:Body></s:Envelope>"#
            ))
        };
        let de = |ip: &str| {
            con(&format!(
                "<r><NewInternalClient>{ip}</NewInternalClient></r>"
            ))
        };
        let otro = "192.168.1.9".parse().expect("dirección");
        assert_eq!(de(" 192.168.1.9 "), Some(Regla::Lleva(otro)));
        assert_eq!(de(""), Some(Regla::Ninguna));
        assert_eq!(de("el-mac-de-al-lado"), None);
        let falla = |n: u16| con(&format!("<f><errorCode>{n}</errorCode></f>"));
        assert_eq!(falla(714), Some(Regla::Ninguna));
        // No sabe hacerlo, o no quiere.
        assert_eq!((falla(401), falla(606)), (None, None));
        assert_eq!((leer(""), leer("<html>")), (None, None));
        assert_eq!(leer(&" ".repeat(MAX_BYTES + 1)), None);
    }
}
