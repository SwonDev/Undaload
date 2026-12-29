//! Un vídeo que se convierte mientras se ve. La app lo ofrece sin cifrar, solo dentro de este Mac; aquí se pasa al
//! móvil por la conexión cifrada y solo a quien lo ha pedido.

use std::net::SocketAddr;
use std::time::{Duration, Instant};

use bytes::Bytes;
use http_body_util::{BodyExt as _, Empty, Limited, StreamBody};
use hyper::body::Frame;
use hyper::header::{CONTENT_LENGTH, CONTENT_TYPE, HOST, HeaderValue};
use hyper::{Request, Response, StatusCode};
use hyper_util::rt::TokioIo;
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;

use super::Preparado;
use crate::escucha::{Respuesta, al_azar, estado, lleno, mismo_secreto};

/// Con el vídeo en pausa este rato, se deja de convertir. Al seguir, la página lo vuelve a pedir desde ahí.
const OCIOSO: Duration = Duration::from_secs(10 * 60);
const PLAZO: Duration = Duration::from_secs(20);
const DE_LISTA: &str = "application/vnd.apple.mpegurl";
/// Una película de diez horas no llega a la cuarta parte.
const MAX_LISTA: usize = 1 << 20;

pub(super) struct Trozos {
    clave: String,
    a: SocketAddr,
    /// La parte de la dirección que hace de llave dentro del Mac.
    raiz: String,
    usado: Instant,
    _sigue: Box<dyn std::any::Any + Send + Sync>,
}

/// Dónde está un trozo.
pub(super) struct Donde {
    a: SocketAddr,
    camino: String,
}

impl Trozos {
    /// Lo guarda y dice a la página cómo pedirlo.
    pub fn de(p: Preparado) -> (Self, Value) {
        let suya = p.url.strip_prefix("http://").unwrap_or_default();
        let (a, camino) = suya.split_once('/').unwrap_or_default();
        let (raiz, lista) = camino.rsplit_once('/').unwrap_or_default();
        let clave = al_azar();
        let dicho = json!({
            "url": format!("/trozos/{clave}/{lista}"),
            "empieza": p.empieza,
            "dura": p.dura,
        });
        let trozos = Self {
            clave,
            // Nunca otra dirección, aunque la app se equivocara: esto no es un pasaje a la red de casa.
            a: a.parse()
                .ok()
                .filter(|a: &SocketAddr| a.ip().is_loopback())
                .unwrap_or_else(|| SocketAddr::from(([127, 0, 0, 1], 0))),
            raiz: raiz.to_owned(),
            usado: Instant::now(),
            _sigue: p.sigue,
        };
        (trozos, dicho)
    }

    pub fn donde(&mut self, clave: &str, cual: &str) -> Option<Donde> {
        let suyo = |c: char| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-');
        let vale = !cual.starts_with('.') && !cual.is_empty() && cual.chars().all(suyo);
        if !vale || !mismo_secreto(&self.clave, clave) {
            return None;
        }
        self.usado = Instant::now();
        Some(Donde {
            a: self.a,
            camino: format!("/{}/{cual}", self.raiz),
        })
    }

    pub fn se_usa(&self) -> bool {
        self.usado.elapsed() < OCIOSO
    }
}

/// Mientras no está entera, Safari toma la lista por la de un directo y empieza por lo último que hay.
fn desde_el_principio(lista: &[u8]) -> Bytes {
    const CABEZA: &[u8] = b"#EXTM3U\n";
    match lista.strip_prefix(CABEZA) {
        Some(resto) => {
            let empieza: &[u8] = b"#EXT-X-START:TIME-OFFSET=0,PRECISE=YES\n";
            [CABEZA, empieza, resto].concat().into()
        }
        None => Bytes::copy_from_slice(lista),
    }
}

pub(super) async fn traer(donde: &Donde, corte: CancellationToken) -> Respuesta {
    let pedir = async {
        let tcp = tokio::net::TcpStream::connect(donde.a).await.ok()?;
        let (mut envia, conexion) = hyper::client::conn::http1::handshake(TokioIo::new(tcp))
            .await
            .ok()?;
        tokio::spawn(async move {
            let _ = conexion.await;
        });
        let peticion = Request::builder()
            .uri(&donde.camino)
            .header(HOST, donde.a.to_string())
            .body(Empty::<Bytes>::new())
            .ok()?;
        envia.send_request(peticion).await.ok()
    };
    let Ok(Some(suya)) = tokio::time::timeout(PLAZO, pedir).await else {
        return estado(StatusCode::BAD_GATEWAY);
    };
    let (partes, cuerpo) = suya.into_parts();
    if partes.status != StatusCode::OK {
        return estado(StatusCode::NOT_FOUND);
    }
    let lista = partes
        .headers
        .get(CONTENT_TYPE)
        .is_some_and(|t| t == DE_LISTA);
    if lista {
        let Ok(entera) = Limited::new(cuerpo, MAX_LISTA).collect().await else {
            return estado(StatusCode::BAD_GATEWAY);
        };
        let mut r = Response::new(lleno(desde_el_principio(&entera.to_bytes())));
        r.headers_mut()
            .insert(CONTENT_TYPE, HeaderValue::from_static(DE_LISTA));
        return r;
    }
    let trozos = futures_util::stream::unfold((cuerpo, corte), |(mut cuerpo, corte)| async move {
        if corte.is_cancelled() {
            return None;
        }
        let trozo = cuerpo.frame().await?;
        let trozo = trozo
            .map(|f| Frame::data(f.into_data().unwrap_or_default()))
            .map_err(std::io::Error::other);
        Some((trozo, (cuerpo, corte)))
    });
    let mut r = Response::new(StreamBody::new(trozos).boxed());
    r.headers_mut()
        .insert(CONTENT_TYPE, HeaderValue::from_static("video/mp4"));
    if let Some(mide) = partes.headers.get(CONTENT_LENGTH) {
        r.headers_mut().insert(CONTENT_LENGTH, mide.clone());
    }
    r
}

#[cfg(test)]
mod tests {
    use super::*;

    fn uno(url: &str) -> Trozos {
        let preparado = Preparado {
            url: url.to_owned(),
            empieza: 0.0,
            dura: None,
            sigue: Box::new(()),
        };
        Trozos::de(preparado).0
    }

    #[test]
    fn lo_que_aun_se_convierte_empieza_por_el_principio() {
        let dicho = desde_el_principio(b"#EXTM3U\n#EXT-X-VERSION:7\n");
        let dicho = std::str::from_utf8(&dicho).unwrap();
        assert!(dicho.starts_with("#EXTM3U\n#EXT-X-START:TIME-OFFSET=0,"));
        assert!(dicho.ends_with("YES\n#EXT-X-VERSION:7\n"));
        assert_eq!(&desde_el_principio(b"otra cosa")[..], b"otra cosa");
    }

    #[test]
    fn solo_se_llega_a_los_trozos_de_ese_video_y_dentro_del_mac() {
        let mut t = uno("http://127.0.0.1:5000/llave/lista.m3u8");
        let clave = t.clave.clone();
        assert_eq!(t.donde(&clave, "a_0.m4s").unwrap().camino, "/llave/a_0.m4s");
        for malo in ["", "..", ".env", "../otra", "a/b", "a%2fb", "a?b"] {
            assert!(t.donde(&clave, malo).is_none(), "{malo}");
        }
        assert!(t.donde("otra", "lista.m3u8").is_none());
        // Una dirección de fuera no se usa: ni el router ni nadie.
        for fuera in [
            "http://192.168.1.1/x/y",
            "http://8.8.8.8:80/x/y",
            "https://x/y",
            "",
        ] {
            assert!(uno(fuera).a.ip().is_loopback(), "{fuera}");
            assert_eq!(uno(fuera).a.port(), 0);
        }
    }
}
