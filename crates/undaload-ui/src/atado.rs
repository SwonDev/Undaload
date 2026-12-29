//! Lo que se pregunta fuera de casa sin Tor, atado a la red que ha elegido la persona.
//!
//! Una búsqueda dura un rato y reintenta: si a mitad se elige una VPN, lo que estuviera en camino se suelta y lo
//! siguiente ya no sale por la de antes.

use std::net::SocketAddr;
use std::time::Duration;

use undaload_engines::salida::Salida;
use undaload_sources::net::{HttpTransport, Request, ReqwestTransport, Response, TransportError};

/// Un transporte que solo vale mientras no se elija otra red.
pub(crate) struct Atado {
    salida: Salida,
    interfaz: Option<String>,
    red: ReqwestTransport,
}

impl Atado {
    /// Solo a direcciones públicas.
    pub(crate) fn nuevo(salida: &Salida, plazo: Duration) -> Self {
        let mut suyo = Self::a_un_servidor_propio(salida, plazo);
        suyo.red = suyo.red.solo_publico();
        suyo
    }

    /// Para un servidor de la persona que está fuera de casa: sus redirecciones sí pueden llevar a ella.
    pub(crate) fn a_un_servidor_propio(salida: &Salida, plazo: Duration) -> Self {
        let interfaz = salida.interfaz();
        Self {
            salida: salida.clone(),
            red: ReqwestTransport::new(plazo, None).with_interface(interfaz.clone()),
            interfaz,
        }
    }

    /// Lo más que se lee de una respuesta.
    pub(crate) fn con_tope(mut self, bytes: usize) -> Self {
        self.red = self.red.with_max_response_bytes(bytes);
        self
    }

    async fn mientras<T>(
        &self,
        url: &str,
        tarea: impl Future<Output = Result<T, TransportError>>,
    ) -> Result<T, TransportError> {
        let mut cambio = self.salida.cambio();
        let hecho = if self.salida.interfaz() == self.interfaz {
            cambio.mientras(tarea).await
        } else {
            None
        };
        hecho.unwrap_or_else(|| {
            Err(TransportError::Other(tf!(
                "se ha elegido otra red antes de que contestara {url}"
            )))
        })
    }
}

#[async_trait::async_trait]
impl HttpTransport for Atado {
    async fn get(&self, request: Request) -> Result<Response, TransportError> {
        #[cfg(test)]
        if let Some(de_mentira) = crate::recorridos::internet::la_de_mentira() {
            return de_mentira.get(request).await;
        }
        let url = request.url.clone();
        self.mientras(&url, self.red.get(request)).await
    }

    async fn get_no_redirect(&self, request: Request) -> Result<Response, TransportError> {
        #[cfg(test)]
        if let Some(de_mentira) = crate::recorridos::internet::la_de_mentira() {
            return de_mentira.get(request).await;
        }
        let url = request.url.clone();
        self.mientras(&url, self.red.get_no_redirect(request)).await
    }

    async fn resolver_y_verificar_publico(
        &self,
        host: &str,
        port: u16,
    ) -> Result<Option<SocketAddr>, TransportError> {
        #[cfg(test)]
        if crate::recorridos::internet::la_de_mentira().is_some() {
            return Ok(None);
        }
        self.mientras(host, self.red.resolver_y_verificar_publico(host, port))
            .await
    }

    async fn lleva_a_un_bloqueo(&self, host: &str) -> bool {
        self.red.lleva_a_un_bloqueo(host).await
    }

    fn pin(&self, host: &str, ip: &str) {
        self.red.pin(host, ip);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn al_elegir_otra_red_se_suelta_lo_que_iba_y_no_se_pide_nada_mas() {
        let escucha = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("puerto");
        let url = format!("http://{}/", escucha.local_addr().expect("dirección"));
        let salida = Salida::default();
        let red = Atado::a_un_servidor_propio(&salida, Duration::from_secs(20));
        let pide = async {
            tokio::time::timeout(
                Duration::from_secs(5),
                red.get(Request::get(&url, Vec::new())),
            )
            .await
            .expect("se suelta en el acto")
        };
        // El servidor coge la llamada y no contesta.
        let cambia = async {
            let llamada = escucha.accept().await.expect("llega");
            salida.elegir(Some("utun9".to_owned()));
            llamada
        };
        let (fin, _llamada) = tokio::join!(pide, cambia);
        assert!(fin.is_err());
        assert!(red.get(Request::get(&url, Vec::new())).await.is_err());
        let otra = tokio::time::timeout(Duration::from_millis(200), escucha.accept()).await;
        assert!(otra.is_err(), "por la de antes ya no sale nada");
    }
}
