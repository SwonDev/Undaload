//! Llamar a otro aparato.

use std::net::{Ipv4Addr, SocketAddrV4};
use std::time::Duration;

use bytes::Bytes;
use http_body_util::{BodyExt as _, Limited};
use hyper::client::conn::http1::{SendRequest, handshake};
use hyper::header::{CONTENT_LENGTH, CONTENT_TYPE, HOST};
use hyper::{Method, Request, Response, StatusCode};
use hyper_util::rt::TokioIo;
use serde::Serialize;
use tokio_rustls::rustls;
use tokio_rustls::rustls::pki_types::ServerName;

use crate::escucha::{Cuerpo, lleno};
use crate::mensajes::{Presentacion, RAIZ};
use crate::{Fallo, Huella, Identidad, Red, tls};

const PLAZO_SALUDO: Duration = Duration::from_secs(6);
/// Lo que se espera a una respuesta que no depende de nadie.
const PLAZO: Duration = Duration::from_secs(8);
/// Ninguna respuesta de las que se leen enteras es mayor: la que más, con un permiso por archivo.
const TOPE: usize = 16 * 1024 * 1024;

/// Dónde está un aparato, y por qué red se llega.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Sitio {
    pub red: Red,
    pub ip: Ipv4Addr,
    pub puerto: u16,
}

/// Una conexión abierta con un aparato. Quién es se ha comprobado ya.
pub(crate) struct Linea {
    envia: SendRequest<Cuerpo>,
    sitio: Sitio,
    pub huella: Huella,
}

impl Linea {
    /// Con una huella, solo si es él. Sin ella, para saber quién es.
    pub async fn abrir(
        yo: &Identidad,
        sitio: &Sitio,
        esperada: Option<Huella>,
    ) -> Result<Self, Fallo> {
        let conector = tls::para_llamar(yo, esperada)?;
        let tcp = sitio
            .red
            .conectar(SocketAddrV4::new(sitio.ip, sitio.puerto))
            .await
            .map_err(|_| Fallo::NoContesta)?;
        let _ = tcp.set_nodelay(true);
        let nombre = ServerName::IpAddress(std::net::IpAddr::from(sitio.ip).into());
        let tls = tokio::time::timeout(PLAZO_SALUDO, conector.connect(nombre, tcp))
            .await
            .map_err(|_| Fallo::NoContesta)?
            .map_err(|e| por_que_no(&e))?;
        let suyo = tls.get_ref().1.peer_certificates().and_then(|c| c.first());
        let huella = suyo.map(Huella::de).ok_or(Fallo::NoEsEl)?;
        let (envia, conexion) = handshake(TokioIo::new(tls))
            .await
            .map_err(|_| Fallo::NoContesta)?;
        // Acaba sola al soltar la línea.
        tokio::spawn(async move {
            let _ = conexion.await;
        });
        Ok(Self {
            envia,
            sitio: sitio.clone(),
            huella,
        })
    }

    pub fn sirve(&self) -> bool {
        !self.envia.is_closed()
    }

    /// Manda una petición y espera a que empiece a contestar.
    pub async fn pedir(
        &mut self,
        camino: &str,
        tipo: &str,
        mide: u64,
        cuerpo: Cuerpo,
    ) -> Result<Response<hyper::body::Incoming>, Fallo> {
        let peticion = Request::builder()
            .method(Method::POST)
            .uri(camino)
            .header(HOST, format!("{}:{}", self.sitio.ip, self.sitio.puerto))
            .header(CONTENT_TYPE, tipo)
            .header(CONTENT_LENGTH, mide)
            .body(cuerpo)
            .map_err(|e| Fallo::por_dentro("no se pudo preparar el envío", e))?;
        self.envia.ready().await.map_err(|_| Fallo::Cortado)?;
        self.envia
            .send_request(peticion)
            .await
            .map_err(|_| Fallo::Cortado)
    }

    /// Lo mismo con un JSON. Da el estado y lo que contesta. Si quien contesta es una persona, puede tardar: el
    /// plazo lo pone quien llama.
    pub async fn decir(
        &mut self,
        camino: &str,
        que: &impl Serialize,
    ) -> Result<(StatusCode, Bytes), Fallo> {
        let texto = serde_json::to_vec(que)
            .map_err(|e| Fallo::por_dentro("no se pudo preparar el envío", e))?;
        let mide = texto.len() as u64;
        let r = self
            .pedir(camino, "application/json", mide, lleno(texto))
            .await?;
        let estado = r.status();
        let leido = tokio::time::timeout(PLAZO, Limited::new(r.into_body(), TOPE).collect());
        let cuerpo = leido
            .await
            .map_err(|_| Fallo::NoContesta)?
            .map_err(|_| Fallo::Cortado)?;
        Ok((estado, cuerpo.to_bytes()))
    }
}

fn por_que_no(e: &std::io::Error) -> Fallo {
    let de_tls = e.get_ref().and_then(|e| e.downcast_ref::<rustls::Error>());
    match de_tls {
        Some(rustls::Error::InvalidCertificate(_)) => Fallo::NoEsEl,
        // Contesta, pero no con cifrado.
        Some(rustls::Error::InvalidMessage(_)) => Fallo::SinCifrar,
        _ => Fallo::NoContesta,
    }
}

/// Se presenta a un aparato y averigua quién es. La huella sale de su certificado, no de lo que diga.
pub(crate) async fn saludar(
    yo: &Identidad,
    mia: &Presentacion,
    sitio: &Sitio,
    esperada: Option<Huella>,
) -> Result<(Huella, Presentacion), Fallo> {
    let hablar = async {
        let mut linea = Linea::abrir(yo, sitio, esperada).await?;
        let (estado, dicho) = linea.decir(&format!("{RAIZ}/register"), mia).await?;
        if estado != StatusCode::OK {
            return Err(Fallo::NoContesta);
        }
        let suya = serde_json::from_slice(&dicho).map_err(|_| Fallo::NoContesta)?;
        Ok((linea.huella, suya))
    };
    tokio::time::timeout(PLAZO, hablar)
        .await
        .unwrap_or(Err(Fallo::NoContesta))
}
