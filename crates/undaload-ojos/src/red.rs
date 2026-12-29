//! Quien trae lo que pide una página. Blood no tiene red: lo que no pase por aquí no sale de este Mac.

use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use reqwest::header::{HeaderMap, HeaderName, HeaderValue};
use undaload_navega::documento::MAX_DE_WEB;
use url::Url;

/// Lo más que mide una cosa de una página. Un guion o un texto que pase de ahí no se trae.
const MAX_CUERPO: usize = 12 * 1024 * 1024;
/// Lo que se espera a que un servidor diga algo. Por Tor se tarda.
const CALLADO: Duration = Duration::from_secs(20);

/// Lo que pide una página.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pide {
    pub url: Url,
    pub metodo: String,
    pub cabeceras: Vec<(String, String)>,
    pub cuerpo: Option<Vec<u8>>,
    /// Es la página misma: si resulta ser un archivo, solo se trae si se puede leer.
    pub principal: bool,
}

impl Pide {
    pub(crate) fn dice(&self, cabecera: &str) -> Option<&str> {
        let suya = |(n, _): &&(String, String)| n.eq_ignore_ascii_case(cabecera);
        self.cabeceras.iter().find(suya).map(|(_, v)| v.as_str())
    }
}

/// Lo que ha contestado el servidor. Si manda a otro sitio, no se ha ido: eso lo pide la página otra vez.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Traido {
    pub estado: u16,
    pub cabeceras: Vec<(String, String)>,
    pub cuerpo: Vec<u8>,
}

impl Traido {
    pub(crate) fn dice(&self, cabecera: &str) -> Option<&str> {
        let suya = |(n, _): &&(String, String)| n.eq_ignore_ascii_case(cabecera);
        self.cabeceras.iter().find(suya).map(|(_, v)| v.as_str())
    }
}

/// Por qué no se ha traído.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SinTraer {
    /// No ha llegado a salir.
    NoSalio,
    /// Ha salido y se ha cortado, o no cabía: puede haber llegado.
    NoSeSabe,
}

/// Algo que se está trayendo.
pub type Trayendo = Pin<Box<dyn Future<Output = Result<Traido, SinTraer>> + Send>>;

/// De dónde sale un recadero para cada lectura.
pub trait Trae: Send + Sync + std::fmt::Debug {
    /// Uno nuevo, que no comparte conexiones ni nada con los de otras lecturas.
    fn empezar(&self) -> Option<Arc<dyn Recadero>>;
}

/// Quien trae lo de una lectura.
pub trait Recadero: Send + Sync {
    fn traer(&self, pide: Pide) -> Trayendo;

    /// La página ha resultado ser un documento, y lo está trayendo: tarda más.
    fn trae_un_documento(&self) -> bool {
        false
    }
}

/// Por el intermediario del navegador: pone la VPN o Tor, comprueba que cada nombre lleve a una dirección pública y
/// conecta con esa misma.
#[derive(Clone)]
pub struct PorElCamino {
    pub puerto: u16,
    pub clave: String,
}

// Con la clave se sale por la VPN de la persona.
impl std::fmt::Debug for PorElCamino {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("PorElCamino")
    }
}

impl Trae for PorElCamino {
    fn empezar(&self) -> Option<Arc<dyn Recadero>> {
        // Con otro nombre cada vez, por Tor cada lectura va por su circuito.
        static CUAL: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let cual = CUAL.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let paso = reqwest::Proxy::all(format!("http://127.0.0.1:{}", self.puerto))
            .ok()?
            .basic_auth(&format!("ojos-{cual}"), &self.clave);
        let cliente = reqwest::Client::builder()
            .no_proxy()
            .proxy(paso)
            .https_only(true)
            .redirect(reqwest::redirect::Policy::none())
            .referer(false)
            .connect_timeout(CALLADO)
            .read_timeout(CALLADO)
            .build()
            .ok()?;
        Some(Arc::new(Cliente(cliente, Arc::default())))
    }
}

struct Cliente(reqwest::Client, Arc<AtomicBool>);

impl Recadero for Cliente {
    fn trae_un_documento(&self) -> bool {
        self.1.load(Ordering::Relaxed)
    }

    fn traer(&self, pide: Pide) -> Trayendo {
        let (cliente, documento) = (self.0.clone(), self.1.clone());
        Box::pin(async move {
            let metodo = pide.metodo.parse().map_err(|_| SinTraer::NoSalio)?;
            let de = pide.url.clone();
            let mut sale = cliente
                .request(metodo, pide.url)
                .headers(cabeceras(&pide.cabeceras));
            if let Some(cuerpo) = pide.cuerpo {
                sale = sale.body(cuerpo);
            }
            let mut llega = sale.send().await.map_err(|e| {
                if e.is_connect() || e.is_builder() {
                    SinTraer::NoSalio
                } else {
                    SinTraer::NoSeSabe
                }
            })?;
            // Se lee letra a letra: una web puede mandar lo que no es UTF-8, y Blood solo admite lo que cabe en una línea.
            let suyas = llega
                .headers()
                .iter()
                .map(|(n, v)| {
                    let valor: String = v.as_bytes().iter().map(|b| char::from(*b)).collect();
                    (n.as_str().to_owned(), valor)
                })
                .collect();
            let mut traido = Traido {
                estado: llega.status().as_u16(),
                cabeceras: suyas,
                cuerpo: Vec::new(),
            };
            let mut cabe = MAX_CUERPO;
            if pide.principal && !crate::trafico::es_pagina(&traido) {
                if !crate::trafico::es_documento(&de, &traido) {
                    return Ok(traido);
                }
                documento.store(true, Ordering::Relaxed);
                cabe = MAX_DE_WEB;
            }
            while let Some(trozo) = llega.chunk().await.map_err(|_| SinTraer::NoSeSabe)? {
                if traido.cuerpo.len() + trozo.len() > cabe {
                    return Err(SinTraer::NoSeSabe);
                }
                traido.cuerpo.extend_from_slice(&trozo);
            }
            Ok(traido)
        })
    }
}

/// Las que pone quien habla con el servidor, y no una página.
const NUESTRAS: [&str; 9] = [
    "host",
    "connection",
    "content-length",
    "transfer-encoding",
    "accept-encoding",
    "proxy-authorization",
    "proxy-connection",
    "upgrade",
    "te",
];

fn cabeceras(pide: &[(String, String)]) -> HeaderMap {
    pide.iter()
        .filter(|(n, _)| !NUESTRAS.contains(&n.to_ascii_lowercase().as_str()))
        .filter_map(|(n, v)| {
            let nombre: HeaderName = n.parse().ok()?;
            Some((nombre, HeaderValue::from_str(v).ok()?))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn una_pagina_no_pone_las_cabeceras_de_la_conexion() {
        let de = |n: &str, v: &str| (n.to_owned(), v.to_owned());
        let salen = cabeceras(&[
            de("Accept", "text/html"),
            de("Host", "otra.example"),
            de("Proxy-Authorization", "Basic eA=="),
            de("X-Mala", "a\r\nHost: b"),
        ]);
        assert_eq!(salen.len(), 1);
        assert_eq!(salen["accept"], "text/html");
    }

    #[test]
    fn la_clave_del_camino_no_se_escribe() {
        let suyo = PorElCamino {
            puerto: 1,
            clave: "secreta".to_owned(),
        };
        assert!(!format!("{suyo:?}").contains("secreta"));
    }
}
