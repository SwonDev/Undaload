//! Atender conexiones en una red de casa, y lo que comparten sus servidores.

use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;

use bytes::Bytes;
use http_body_util::combinators::BoxBody;
use http_body_util::{BodyExt as _, Full, Limited};
use hyper::body::Incoming;
use hyper::header::{CONTENT_TYPE, HeaderValue};
use hyper::{Request, Response, StatusCode};
use hyper_util::rt::{TokioIo, TokioTimer};
use serde::Serialize;
use serde::de::DeserializeOwned;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::net::{TcpListener, TcpStream};
use tokio_rustls::TlsAcceptor;
use tokio_util::sync::CancellationToken;

use crate::portero::Portero;
use crate::{Huella, Red};

/// Lo que se espera a que acabe de presentarse.
const PLAZO_SALUDO: Duration = Duration::from_secs(10);
/// Y a que diga qué quiere. También es lo que dura sin pedir nada.
const PLAZO_CABECERAS: Duration = Duration::from_secs(if cfg!(test) { 5 } else { 30 });
/// Lo que se espera al siguiente trozo de algo que ya ha empezado.
pub(crate) const PLAZO_TROZO: Duration = Duration::from_secs(45);

pub(crate) type Cuerpo = BoxBody<Bytes, std::io::Error>;
pub(crate) type Respuesta = Response<Cuerpo>;

/// De quién es una petición: lo que se ha comprobado, no lo que dice.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Quien {
    pub ip: IpAddr,
    /// Falta en la página, donde no se pide certificado, y en lo de las teles.
    pub huella: Option<Huella>,
}

/// Desde dónde dice que llama quien viene por Tor: no se sabe, y no es de ninguna red de casa.
pub(crate) const DE_LEJOS: IpAddr = IpAddr::V4(Ipv4Addr::UNSPECIFIED);

impl Quien {
    /// Viene por Tor.
    pub fn de_lejos(&self) -> bool {
        self.ip == DE_LEJOS
    }
}

/// Atiende hasta que se corte. Al cortar, se sueltan también las conexiones abiertas. Sin `tls` va sin cifrar: es solo
/// para las teles, que no saben.
pub(crate) async fn atender<S, F>(
    oyente: TcpListener,
    red: Red,
    tls: Option<TlsAcceptor>,
    portero: Arc<Portero>,
    corte: CancellationToken,
    servicio: S,
) where
    S: Fn(Request<Incoming>, Quien) -> F + Clone + Send + 'static,
    F: Future<Output = Respuesta> + Send + 'static,
{
    loop {
        let (tcp, desde) = tokio::select! {
            () = corte.cancelled() => return,
            llega = oyente.accept() => match llega {
                Ok(llega) => llega,
                Err(_) => {
                    // Sin descriptores libres, volver a intentarlo al momento solo gasta procesador.
                    tokio::time::sleep(Duration::from_millis(100)).await;
                    continue;
                }
            },
        };
        // Antes de leer nada: si no es de casa, no se le contesta ni que no.
        if !es_de(&red, desde) {
            continue;
        }
        let Some(pase) = portero.dejar_pasar(desde.ip()) else {
            continue;
        };
        let (tls, servicio, corte) = (tls.clone(), servicio.clone(), corte.clone());
        tokio::spawn(async move {
            let _pase = pase;
            tokio::select! {
                () = corte.cancelled() => {}
                () = una(tcp, desde.ip(), tls, servicio) => {}
            }
        });
    }
}

fn es_de(red: &Red, desde: SocketAddr) -> bool {
    matches!(desde.ip(), IpAddr::V4(ip) if red.contiene(ip))
}

async fn una<S, F>(tcp: TcpStream, ip: IpAddr, tls: Option<TlsAcceptor>, servicio: S)
where
    S: Fn(Request<Incoming>, Quien) -> F + Clone + Send + 'static,
    F: Future<Output = Respuesta> + Send + 'static,
{
    let _ = tcp.set_nodelay(true);
    let Some(tls) = tls else {
        let quien = Quien { ip, huella: None };
        return servir(tcp, quien, servicio).await;
    };
    let Ok(Ok(tls)) = tokio::time::timeout(PLAZO_SALUDO, tls.accept(tcp)).await else {
        return;
    };
    let suyo = tls.get_ref().1.peer_certificates();
    let quien = Quien {
        ip,
        huella: suyo.and_then(|c| c.first()).map(Huella::de),
    };
    servir(tls, quien, servicio).await;
}

/// Atiende lo que se pida por una conexión que ya se ha presentado: por TLS, por Tor o, solo las teles, sin cifrar.
pub(crate) async fn servir<T, S, F>(conexion: T, quien: Quien, servicio: S)
where
    T: AsyncRead + AsyncWrite + Unpin + Send + 'static,
    S: Fn(Request<Incoming>, Quien) -> F + Clone + Send + 'static,
    F: Future<Output = Respuesta> + Send + 'static,
{
    let servicio = hyper::service::service_fn(move |peticion| {
        let hecho = servicio(peticion, quien);
        async move {
            let r = hecho.await;
            if r.extensions().get::<SinContestar>().is_some() {
                // Con un error, `hyper` cierra sin mandar nada.
                return Err(std::io::Error::from(std::io::ErrorKind::ConnectionAborted));
            }
            Ok(r)
        }
    });
    // Que se corte a medias es cosa del otro lado, y ya se sabe por lo que falta.
    let _ = hyper::server::conn::http1::Builder::new()
        .timer(TokioTimer::new())
        .header_read_timeout(PLAZO_CABECERAS)
        .max_headers(64)
        .serve_connection(TokioIo::new(conexion), servicio)
        .await;
}

/// En una respuesta, que no se mande y se cierre la conexión.
#[derive(Clone, Copy, Debug)]
pub(crate) struct SinContestar;

pub(crate) fn lleno(datos: impl Into<Bytes>) -> Cuerpo {
    Full::new(datos.into())
        .map_err(|nunca| match nunca {})
        .boxed()
}

pub(crate) fn estado(estado: StatusCode) -> Respuesta {
    let mut r = Response::new(lleno(Bytes::new()));
    *r.status_mut() = estado;
    r
}

/// Un no con su motivo. LocalSend enseña el texto de `message` a quien manda.
pub(crate) fn no(cual: StatusCode, motivo: &str) -> Respuesta {
    #[derive(Serialize)]
    struct Motivo<'a> {
        message: &'a str,
    }
    let motivo = undaload_idioma::frase(motivo);
    let mut r = json(&Motivo { message: &motivo });
    *r.status_mut() = cual;
    r
}

pub(crate) fn json(que: &impl Serialize) -> Respuesta {
    let Ok(texto) = serde_json::to_vec(que) else {
        return estado(StatusCode::INTERNAL_SERVER_ERROR);
    };
    let mut r = Response::new(lleno(texto));
    r.headers_mut().insert(
        CONTENT_TYPE,
        HeaderValue::from_static("application/json; charset=utf-8"),
    );
    r
}

/// Lee un JSON de otro sin pasar de `tope` ni esperarlo para siempre.
pub(crate) async fn leer_json<T: DeserializeOwned>(
    cuerpo: Incoming,
    tope: usize,
) -> Result<T, Respuesta> {
    let junto = leer_entero(cuerpo, tope).await?;
    serde_json::from_slice(&junto).map_err(|_| no(StatusCode::BAD_REQUEST, "Eso no se entiende"))
}

/// Lo que manda otro, tal cual, sin pasar de `tope` ni esperarlo para siempre.
pub(crate) async fn leer_entero(cuerpo: Incoming, tope: usize) -> Result<Bytes, Respuesta> {
    let leido = tokio::time::timeout(PLAZO_TROZO, Limited::new(cuerpo, tope).collect()).await;
    match leido {
        Err(_) => Err(estado(StatusCode::REQUEST_TIMEOUT)),
        Ok(Err(e)) if e.is::<http_body_util::LengthLimitError>() => {
            Err(estado(StatusCode::PAYLOAD_TOO_LARGE))
        }
        Ok(Err(_)) => Err(estado(StatusCode::BAD_REQUEST)),
        Ok(Ok(junto)) => Ok(junto.to_bytes()),
    }
}

/// Un dato de los que van detrás de la `?`.
pub(crate) fn dato(peticion: &Request<Incoming>, clave: &str) -> Option<String> {
    buscar_dato(peticion.uri().query()?, clave)
}

fn buscar_dato(consulta: &str, clave: &str) -> Option<String> {
    consulta
        .split('&')
        .filter_map(|par| par.split_once('='))
        .find(|(k, _)| *k == clave)
        .map(|(_, v)| undaload_engines::directa::decodificar_porcentaje(&v.replace('+', " ")))
}

/// ¿Es el mismo secreto? Tarda lo mismo acierte o no, para que no se pueda ir adivinando.
pub(crate) fn mismo_secreto(a: &str, b: &str) -> bool {
    use subtle::ConstantTimeEq as _;
    a.as_bytes().ct_eq(b.as_bytes()).into()
}

/// Imposible de adivinar: 256 bits.
pub(crate) fn al_azar() -> String {
    use base64::Engine as _;
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(rand::random::<[u8; 32]>())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn solo_se_atiende_a_quien_es_de_la_misma_red() {
        let red = Red::propia();
        assert!(es_de(&red, ([127, 0, 0, 1], 5000).into()));
        for fuera in ["8.8.8.8:1", "192.168.1.7:1", "10.0.0.1:1", "[::1]:1"] {
            assert!(!es_de(&red, fuera.parse().unwrap()), "{fuera}");
        }
    }

    #[test]
    fn los_datos_de_la_direccion_se_leen_como_vienen() {
        let q = "sessionId=a%2Fb&fileId=c+d&pin=";
        assert_eq!(buscar_dato(q, "sessionId").as_deref(), Some("a/b"));
        assert_eq!(buscar_dato(q, "fileId").as_deref(), Some("c d"));
        assert_eq!(buscar_dato(q, "pin").as_deref(), Some(""));
        assert_eq!(buscar_dato(q, "Id"), None);
    }
}
