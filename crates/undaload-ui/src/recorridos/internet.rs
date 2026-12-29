//! Lo que en un recorrido hace Internet. Lo que preguntan las fuentes lo contesta una lista de páginas, y lo que
//! baja el motor de descargas directas lo da un servidor de este Mac. A lo demás se contesta que no existe.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::Duration;

use undaload_sources::net::{HttpTransport, Request, Response, TransportError};

/// Con qué empieza una dirección y qué se contesta.
type Pagina = (String, Vec<u8>);

static PAGINAS: OnceLock<Mutex<Vec<Pagina>>> = OnceLock::new();

static PEDIDAS: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// Las direcciones que se han pedido, contesten o no.
pub(super) fn pedidas() -> Vec<String> {
    PEDIDAS
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone()
}

/// Lo que solo contesta a quien lleva esa sesión: principio de la dirección, sesión y página.
static CON_SECRETO: Mutex<Vec<(String, String, Vec<u8>)>> = Mutex::new(Vec::new());
/// A quién se le ha mandado una, y cuál.
static MANDADAS: Mutex<Vec<(String, String)>> = Mutex::new(Vec::new());

/// Lo que se contesta a esas direcciones si se pide con esa sesión.
pub(super) fn poner_con(principio: &str, secreto: &str, cuerpo: impl Into<Vec<u8>>) {
    CON_SECRETO
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .push((principio.to_owned(), secreto.to_owned(), cuerpo.into()));
}

/// Ninguna sesión vale ya.
pub(super) fn sin_secreto() {
    CON_SECRETO
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clear();
}

/// Las direcciones a las que se les ha mandado.
pub(super) fn con_secreto(secreto: &str) -> Vec<String> {
    let mandadas = MANDADAS.lock().unwrap_or_else(PoisonError::into_inner);
    let suyas = mandadas.iter().filter(|(_, c)| c.contains(secreto));
    suyas.map(|(u, _)| u.clone()).collect()
}

/// Lo que no contesta bien: principio de la dirección, estado y a dónde manda.
static DE_OTRA_MANERA: Mutex<Vec<(String, u16, String)>> = Mutex::new(Vec::new());

/// Desde ahora, a esas direcciones se contesta con ese estado; si manda a otra, a `adonde`.
pub(super) fn poner_estado(principio: &str, estado: u16, adonde: &str) {
    DE_OTRA_MANERA
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .push((principio.to_owned(), estado, adonde.to_owned()));
}

/// Vuelven a contestar como siempre.
pub(super) fn como_siempre() {
    DE_OTRA_MANERA
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clear();
}

/// Quien contesta por los dos buscadores de siempre, cuando lo que importa es cuánto tardan.
static BUSCADORES: Mutex<Option<Arc<dyn HttpTransport>>> = Mutex::new(None);

pub(super) fn poner_buscadores(red: Arc<dyn HttpTransport>) {
    *BUSCADORES.lock().unwrap_or_else(PoisonError::into_inner) = Some(red);
}

/// Si en este recorrido Tor está en marcha.
static CON_TOR: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Desde ahora Tor va, y por él se llega a lo mismo que sin él.
pub(super) fn con_tor() {
    CON_TOR.store(true, std::sync::atomic::Ordering::Release);
}

/// Lo que contesta por Tor, si en este recorrido va.
pub(crate) fn por_tor() -> Option<Arc<dyn HttpTransport>> {
    let va = CON_TOR.load(std::sync::atomic::Ordering::Acquire);
    va.then(la_de_mentira).flatten()
}

struct DeMentira;

/// Solo dentro de un recorrido.
pub(crate) fn la_de_mentira() -> Option<Arc<dyn HttpTransport>> {
    super::dentro().then(|| Arc::new(DeMentira) as _)
}

/// Lo que se contesta a las direcciones que empiezan así, desde ahora.
pub(super) fn poner(principio: &str, cuerpo: impl Into<Vec<u8>>) {
    let mut paginas = PAGINAS
        .get_or_init(Mutex::default)
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    paginas.retain(|(p, _)| p != principio);
    paginas.push((principio.to_owned(), cuerpo.into()));
}

#[async_trait::async_trait]
impl HttpTransport for DeMentira {
    async fn get(&self, request: Request) -> Result<Response, TransportError> {
        let suya = [
            crate::medida::hasta_el_final::INDEXADOR,
            crate::medida::hasta_el_final::OTRO,
        ];
        if suya.iter().any(|u| request.url.contains(u)) {
            let red = BUSCADORES
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .clone();
            if let Some(red) = red {
                return red.get(request).await;
            }
        }
        PEDIDAS
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(request.url.clone());
        let raras = DE_OTRA_MANERA
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if let Some((_, status, adonde)) = raras.iter().find(|(p, ..)| request.url.starts_with(p)) {
            let headers = (!adonde.is_empty()).then(|| ("location".to_owned(), adonde.clone()));
            return Ok(Response {
                status: *status,
                headers: headers.into_iter().collect(),
                body: Vec::new(),
            });
        }
        drop(raras);
        if let Some(galletas) = request.header("cookie") {
            MANDADAS
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push((request.url.clone(), galletas.to_owned()));
            let con = CON_SECRETO.lock().unwrap_or_else(PoisonError::into_inner);
            let vale = con
                .iter()
                .find(|(p, s, _)| request.url.starts_with(p) && galletas.contains(s));
            if let Some((_, _, cuerpo)) = vale {
                return Ok(Response {
                    status: 200,
                    headers: Vec::new(),
                    body: cuerpo.clone(),
                });
            }
        }
        let paginas = PAGINAS
            .get_or_init(Mutex::default)
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let suya = paginas.iter().find(|(p, _)| request.url.starts_with(p));
        Ok(Response {
            // Un fallo de red se volvería a intentar, con sus esperas.
            status: if suya.is_some() { 200 } else { 404 },
            headers: Vec::new(),
            body: suya.map(|(_, cuerpo)| cuerpo.clone()).unwrap_or_default(),
        })
    }
}

/// Un servidor de archivos en este Mac.
pub(super) struct Servidor {
    puerto: u16,
}

/// Un archivo que se sirve: con `a_trozos`, despacio.
#[derive(Clone)]
struct Servido {
    datos: Vec<u8>,
    a_trozos: bool,
}

impl Servidor {
    pub(super) fn nuevo(archivos: &[(&str, &[u8])]) -> Self {
        Self::con(archivos, false)
    }

    /// Da unos kilobytes por segundo: da tiempo a cerrar la app a medias.
    pub(super) fn lento(archivos: &[(&str, &[u8])]) -> Self {
        Self::con(archivos, true)
    }

    fn con(archivos: &[(&str, &[u8])], a_trozos: bool) -> Self {
        let escucha = TcpListener::bind("127.0.0.1:0").expect("puerto");
        let puerto = escucha.local_addr().expect("dirección").port();
        let archivos: HashMap<String, Servido> = archivos
            .iter()
            .map(|(nombre, datos)| {
                let datos = datos.to_vec();
                (format!("/{nombre}"), Servido { datos, a_trozos })
            })
            .collect();
        let archivos = Arc::new(archivos);
        std::thread::spawn(move || {
            for conexion in escucha.incoming().flatten() {
                let archivos = Arc::clone(&archivos);
                // Que la app corte a medias es parte de la prueba.
                std::thread::spawn(move || atender(conexion, &archivos));
            }
        });
        Self { puerto }
    }

    pub(super) fn url(&self, nombre: &str) -> String {
        format!("http://127.0.0.1:{}/{nombre}", self.puerto)
    }
}

fn atender(mut conexion: TcpStream, archivos: &HashMap<String, Servido>) -> std::io::Result<()> {
    let mut lector = BufReader::new(conexion.try_clone()?);
    let mut primera = String::new();
    lector.read_line(&mut primera)?;
    let mut desde = None;
    loop {
        let mut linea = String::new();
        lector.read_line(&mut linea)?;
        let linea = linea.trim().to_ascii_lowercase();
        if linea.is_empty() {
            break;
        }
        if let Some(rango) = linea.strip_prefix("range: bytes=") {
            let (a, b) = rango.split_once('-').unwrap_or((rango, ""));
            desde = a
                .parse::<usize>()
                .ok()
                .map(|a| (a, b.parse::<usize>().ok()));
        }
    }
    let mut partes = primera.split_whitespace();
    let (metodo, ruta) = (partes.next().unwrap_or(""), partes.next().unwrap_or(""));
    let Some(suyo) = archivos.get(ruta) else {
        return conexion.write_all(
            b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
        );
    };
    let total = suyo.datos.len();
    let (estado, trozo, rango) = match desde {
        Some((a, b)) if a < total => {
            let b = b.map_or(total, |b| (b + 1).min(total));
            let rango = format!("Content-Range: bytes {a}-{}/{total}\r\n", b - 1);
            ("206 Partial Content", &suyo.datos[a..b], rango)
        }
        _ => ("200 OK", &suyo.datos[..], String::new()),
    };
    write!(
        conexion,
        "HTTP/1.1 {estado}\r\nContent-Type: application/octet-stream\r\nContent-Length: {}\r\n\
         Accept-Ranges: bytes\r\nETag: \"uno\"\r\n{rango}Connection: close\r\n\r\n",
        trozo.len()
    )?;
    if metodo == "HEAD" {
        return Ok(());
    }
    if !suyo.a_trozos {
        return conexion.write_all(trozo);
    }
    for parte in trozo.chunks(16 << 10) {
        conexion.write_all(parte)?;
        std::thread::sleep(Duration::from_millis(40));
    }
    Ok(())
}
