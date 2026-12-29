//! Abstracción de transporte HTTP: peticiones/respuestas crudas y el trait que implementa
//! [`ReqwestTransport`] en producción y los transports de fixtures en tests (sin red).

use std::time::Duration;

use async_trait::async_trait;

/// Límite por defecto del cuerpo de una respuesta HTTP (16 MiB).
pub const MAX_RESPONSE_BYTES: usize = 16 * 1024 * 1024;

/// Método HTTP de una petición.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Method {
    /// Búsqueda o lectura de datos.
    #[default]
    Get,
    /// Comprobación de disponibilidad sin bajar el contenido.
    Head,
    /// Envío JSON.
    Post,
    /// Qué hay en una carpeta de un servidor WebDAV.
    Propfind,
}

/// Petición HTTP cruda (URL + headers + método).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request {
    /// URL completa.
    pub url: String,
    /// Headers en orden de envío (User-Agent, If-None-Match…).
    pub headers: Vec<(String, String)>,
    /// Tope de bytes de la respuesta ya descomprimida (`None` usa el límite del transporte).
    pub max_response_bytes: Option<usize>,
    /// JSON que se envía con un `POST`.
    pub cuerpo: Option<String>,
    /// Método HTTP.
    pub metodo: Method,
    /// Si una respuesta pública GET puede guardarse en la memoria compartida del transporte.
    pub cacheable: bool,
    /// Si el cliente superior ya gestiona los retries del 429.
    pub reintentar_en_cliente: bool,
}

impl Request {
    /// Petición GET con headers.
    pub fn get(url: impl Into<String>, headers: Vec<(String, String)>) -> Self {
        Self {
            url: url.into(),
            headers,
            max_response_bytes: None,
            cuerpo: None,
            metodo: Method::Get,
            cacheable: true,
            reintentar_en_cliente: false,
        }
    }

    /// Petición HEAD con headers.
    pub fn head(url: impl Into<String>, headers: Vec<(String, String)>) -> Self {
        Self {
            url: url.into(),
            headers,
            max_response_bytes: Some(0),
            cuerpo: None,
            metodo: Method::Head,
            cacheable: true,
            reintentar_en_cliente: false,
        }
    }

    /// Petición POST con JSON y headers.
    pub fn post(
        url: impl Into<String>,
        cuerpo: impl Into<String>,
        headers: Vec<(String, String)>,
    ) -> Self {
        Self {
            url: url.into(),
            headers,
            max_response_bytes: None,
            cuerpo: Some(cuerpo.into()),
            metodo: Method::Post,
            cacheable: false,
            reintentar_en_cliente: false,
        }
    }

    /// Evita guardar cuerpos de archivos o respuestas personales en la caché compartida.
    pub fn sin_cache(mut self) -> Self {
        self.cacheable = false;
        self
    }

    /// Ajusta el límite máximo de bytes (descomprimidos) para esta petición.
    pub fn with_max_response_bytes(mut self, max_bytes: usize) -> Self {
        self.max_response_bytes = Some(max_bytes);
        self
    }

    /// Valor de un header (búsqueda case-insensitive).
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }
}

/// Respuesta cruda (status + headers + body).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Response {
    /// Status HTTP.
    pub status: u16,
    /// Headers como los recibió el cliente (case-insensitive en [`Response::header`]).
    pub headers: Vec<(String, String)>,
    /// Cuerpo.
    pub body: Vec<u8>,
}

impl Response {
    /// Valor de un header (búsqueda case-insensitive).
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }

    /// Cuerpo como texto (pérdida de acentos sólo para body binario).
    pub fn body_text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }

    /// Status 2xx/3xx (éxito de transporte; la semántica 4xx la decide el adaptador).
    pub fn ok(&self) -> bool {
        self.status < 400
    }
}

/// Error de transporte (fase de conexión; los statuses los decide el adaptador).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TransportError {
    /// Falló la resolución DNS o la conexión (ENOTFOUND, refused, TLS).
    Connect { url: String, message: String },
    /// Timeout de la petición.
    Timeout { url: String },
    /// El cuerpo (ya descomprimido) superó el límite configurado.
    ResponseTooLarge { url: String, limit: usize },
    /// No se puede salir a ningún sitio: falla el proxy de la persona. No es cosa del servidor al que se iba.
    SinSalida(&'static str),
    /// Iba por Tor, y Tor no está. Al servidor no se le ha pedido nada, y por otro camino no se le pide.
    SinTor(String),
    /// Se ha gastado lo que ese servicio deja preguntar, y falta ese rato: no se le ha preguntado.
    Espera(Duration),
    /// Otro error (builder, body, …).
    Other(String),
}

impl TransportError {
    /// ¿Error de fase de conexión? (dispara el fallback DoH y la rotación de hosts).
    pub fn is_connect(&self) -> bool {
        matches!(self, Self::Connect { .. })
    }
}

impl std::fmt::Display for TransportError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Connect { url, message } => write!(f, "conexión a {url}: {message}"),
            Self::Timeout { url } => write!(f, "timeout {url}"),
            Self::ResponseTooLarge { url, limit } => write!(
                f,
                "la respuesta de {url} supera el límite máximo de {limit} bytes"
            ),
            Self::SinSalida(motivo) => f.write_str(motivo),
            Self::Espera(rato) => write!(f, "hay que esperar {} s", rato.as_secs() + 1),
            Self::SinTor(message) | Self::Other(message) => f.write_str(message),
        }
    }
}

/// Transporte HTTP: [`ReqwestTransport`] en producción, fixtures en tests (sin red).
#[async_trait]
pub trait HttpTransport: Send + Sync {
    /// Ejecuta la petición.
    async fn get(&self, request: Request) -> Result<Response, TransportError>;

    /// Registra una pausa indicada por la respuesta para que otros clientes del mismo transporte
    /// respeten el mismo `Retry-After`. Los transports que no agrupan hosts no necesitan actuar.
    async fn posponer(&self, _url: &str, _duracion: Duration) {}

    /// Ejecuta la petición sin seguir redirecciones 3xx (por defecto delega en [`Self::get`]).
    async fn get_no_redirect(&self, request: Request) -> Result<Response, TransportError> {
        self.get(request).await
    }

    /// Resuelve `host:port` y comprueba que ninguna dirección sea local o privada.
    /// Si todas son públicas devuelve la primera para fijarla y evitar DNS rebinding.
    /// Los transports simulados sin DNS devuelven `Ok(None)`.
    async fn resolver_y_verificar_publico(
        &self,
        _host: &str,
        _port: u16,
    ) -> Result<Option<std::net::SocketAddr>, TransportError> {
        Ok(None)
    }

    /// ¿Manda el DNS de la conexión a `host` a una página de bloqueo? Solo para decir por qué no se llega. Los que no
    /// usan ese DNS, como Tor o los de las pruebas, no lo saben.
    async fn lleva_a_un_bloqueo(&self, _host: &str) -> bool {
        false
    }

    /// Fija host→IP (fallback DoH cuando `getaddrinfo` falla). Por defecto no-op: los
    /// transports de fixtures resuelven por URL.
    fn pin(&self, _host: &str, _ip: &str) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn headers_case_insensitive() {
        let request = Request::get(
            "https://x/y",
            vec![("User-Agent".to_owned(), "undaload".to_owned())],
        );
        assert_eq!(request.header("user-agent"), Some("undaload"));
        assert_eq!(request.header("COOKIE"), None);
        let response = Response {
            status: 403,
            headers: vec![("CF-Mitigated".to_owned(), "challenge".to_owned())],
            body: vec![],
        };
        assert_eq!(response.header("cf-mitigated"), Some("challenge"));
        assert!(!response.ok());
    }

    #[test]
    fn transport_error_connect() {
        let err = TransportError::Connect {
            url: "https://x/y".to_owned(),
            message: "dns".to_owned(),
        };
        assert!(err.is_connect());
        assert!(
            !TransportError::Timeout {
                url: "u".to_owned()
            }
            .is_connect()
        );
    }
}
