//! Semillas web (`url-list` y `ws=` de BEP 19, `httpseeds` de BEP 17): por dónde se piden.
//!
//! El motor reparte las piezas entre la gente y las semillas web, las comprueba y las escribe. Aquí
//! solo se hacen las peticiones, porque las direcciones las elige quien creó el torrent: van por
//! HTTPS, a direcciones públicas ya comprobadas y fijadas, redirecciones incluidas, y por la
//! interfaz de la VPN si hay una.

use std::collections::HashMap;
use std::net::SocketAddr;
use std::pin::Pin;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use librqbit::{WebSeedError, WebSeedTransport};
use reqwest::header::{LOCATION, RANGE, RETRY_AFTER};
use reqwest::redirect::Policy;
use reqwest::{Client, ClientBuilder, Response, StatusCode, Url};
use undaload_sources::net::{HttpTransport, ReqwestTransport, url_es_local};

/// Máximo de redirecciones seguidas al pedir a una semilla web.
const MAX_REDIRECCIONES: usize = 5;

/// Tiempo para resolver el nombre y para conectar con una semilla web.
const TIMEOUT_CONEXION: Duration = Duration::from_secs(20);

/// Cuánto se sigue usando la dirección comprobada de un servidor antes de volver a resolverla.
const VIGENCIA_CLIENTE: Duration = Duration::from_secs(10 * 60);

/// Servidores con los que se mantiene la conexión.
const MAX_CLIENTES: usize = 32;

/// Qué direcciones se admiten: en producción HTTPS e IP públicas; las pruebas añaden HTTP hacia
/// `127.0.0.1`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PoliticaRed {
    Produccion,
    #[cfg(test)]
    ConBucleLocal,
}

impl PoliticaRed {
    fn admite_en_claro(self, host: &str) -> bool {
        self != Self::Produccion && host == "127.0.0.1"
    }
}

/// Hace las peticiones del motor a las semillas web.
pub struct SemillasWeb {
    politica: PoliticaRed,
    interfaz: Option<String>,
    resolutor: ReqwestTransport,
    /// Un cliente por servidor, con su dirección fijada: se aprovecha la conexión entre piezas y el
    /// nombre no puede pasar a señalar a la red de casa.
    clientes: Mutex<HashMap<(String, u16), (Client, Instant)>>,
    /// Hasta cuándo ha pedido cada uno que no se le pida más.
    calma: Mutex<HashMap<String, Instant>>,
}

impl SemillasWeb {
    /// Con `interfaz`, tanto las conexiones como la resolución de nombres salen solo por ella.
    #[must_use]
    pub fn nuevas(interfaz: Option<String>) -> Self {
        Self::con_politica(interfaz, PoliticaRed::Produccion)
    }

    #[cfg(test)]
    pub(crate) fn para_pruebas() -> Self {
        Self::con_politica(None, PoliticaRed::ConBucleLocal)
    }

    fn con_politica(interfaz: Option<String>, politica: PoliticaRed) -> Self {
        let interfaz = interfaz
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty());
        Self {
            politica,
            resolutor: ReqwestTransport::new(TIMEOUT_CONEXION, None)
                .with_interface(interfaz.clone()),
            interfaz,
            clientes: Mutex::new(HashMap::new()),
            calma: Mutex::default(),
        }
    }

    pub(crate) async fn pedir(
        &self,
        url: Url,
        rango: Option<(u64, u64)>,
    ) -> Result<Response, WebSeedError> {
        let mut actual = url;
        for _ in 0..=MAX_REDIRECCIONES {
            actual = url_admitida(actual, self.politica).ok_or("dirección no admitida")?;
            if self.pide_calma(&actual) {
                return Err("esa semilla ha pedido que se espere".into());
            }
            let mut peticion = self.cliente_para(&actual).await?.get(actual.clone());
            if let Some((primero, ultimo)) = rango {
                peticion = peticion.header(RANGE, format!("bytes={primero}-{ultimo}"));
            }
            // Las direcciones pueden llevar una clave personal: no salen en los errores.
            let respuesta = peticion.send().await.map_err(reqwest::Error::without_url)?;
            self.apuntar_la_calma(&actual, &respuesta);
            if !matches!(
                respuesta.status(),
                StatusCode::MOVED_PERMANENTLY
                    | StatusCode::FOUND
                    | StatusCode::SEE_OTHER
                    | StatusCode::TEMPORARY_REDIRECT
                    | StatusCode::PERMANENT_REDIRECT
            ) {
                return Ok(respuesta);
            }
            let destino = respuesta
                .headers()
                .get(LOCATION)
                .and_then(|v| v.to_str().ok())
                .ok_or("redirección sin destino")?;
            actual = actual.join(destino.trim())?;
        }
        Err("demasiadas redirecciones".into())
    }

    /// ¿Queda rato de lo que pidió esperar? Quien la usa vuelve luego: mientras, no le llega ni una petición.
    fn pide_calma(&self, url: &Url) -> bool {
        let mut calma = self.calma.lock().unwrap_or_else(PoisonError::into_inner);
        let ahora = Instant::now();
        calma.retain(|_, hasta| *hasta > ahora);
        url.host_str().is_some_and(|h| calma.contains_key(h))
    }

    fn apuntar_la_calma(&self, url: &Url, respuesta: &Response) {
        if !matches!(respuesta.status().as_u16(), 429 | 503) {
            return;
        }
        let dice = respuesta.headers().get(RETRY_AFTER);
        let espera = dice
            .and_then(|d| d.to_str().ok())
            .and_then(undaload_sources::net::policy::retry_after_delay);
        if let (Some(espera), Some(host)) = (espera, url.host_str()) {
            let mut calma = self.calma.lock().unwrap_or_else(PoisonError::into_inner);
            calma.insert(host.to_owned(), Instant::now() + espera);
        }
    }

    async fn cliente_para(&self, url: &Url) -> Result<Client, WebSeedError> {
        let host = url.host_str().ok_or("dirección sin servidor")?.to_owned();
        let puerto = url.port_or_known_default().unwrap_or(443);
        let clave = (host, puerto);
        if let Some((cliente, desde)) = self.clientes().get(&clave)
            && desde.elapsed() < VIGENCIA_CLIENTE
        {
            return Ok(cliente.clone());
        }
        let ip = self.direccion_comprobada(&clave.0, puerto).await?;
        // Comprimida, la respuesta no tendría los bytes pedidos.
        let mut constructor = ClientBuilder::new()
            .connect_timeout(TIMEOUT_CONEXION)
            .user_agent(undaload_sources::agente())
            .redirect(Policy::none())
            .no_gzip()
            .no_brotli()
            .no_deflate()
            .no_zstd();
        if let Some(interfaz) = &self.interfaz {
            constructor = undaload_sources::net::proxy::atar(constructor, interfaz);
        }
        if let Some(ip) = ip {
            constructor = constructor.resolve(&clave.0, ip);
        }
        let cliente = constructor.build()?;
        let mut clientes = self.clientes();
        if clientes.len() >= MAX_CLIENTES {
            clientes.clear();
        }
        clientes.insert(clave, (cliente.clone(), Instant::now()));
        Ok(cliente)
    }

    async fn direccion_comprobada(
        &self,
        host: &str,
        puerto: u16,
    ) -> Result<Option<SocketAddr>, WebSeedError> {
        if self.politica.admite_en_claro(host) {
            return Ok(None);
        }
        self.resolutor
            .resolver_y_verificar_publico(host, puerto)
            .await
            .map_err(|e| crate::fallos::ajeno("No se pudo encontrar ese servidor", e))
    }

    fn clientes(&self) -> std::sync::MutexGuard<'_, HashMap<(String, u16), (Client, Instant)>> {
        self.clientes.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl WebSeedTransport for SemillasWeb {
    fn get(
        &self,
        url: Url,
        range: Option<(u64, u64)>,
    ) -> Pin<Box<dyn Future<Output = Result<Response, WebSeedError>> + Send + '_>> {
        Box::pin(self.pedir(url, range))
    }
}

/// La dirección tal como se va a pedir, si se puede: HTTPS y fuera de la red local. Las de
/// `archive.org` se piden por HTTPS aunque el torrent las traiga en claro.
fn url_admitida(mut url: Url, politica: PoliticaRed) -> Option<Url> {
    let host = url.host_str()?.to_ascii_lowercase();
    if politica.admite_en_claro(&host) {
        return Some(url);
    }
    if url.scheme() == "http" && es_de_archive_org(&host) {
        url.set_scheme("https").ok()?;
    }
    (url.scheme() == "https" && !url_es_local(url.as_str())).then_some(url)
}

fn es_de_archive_org(host: &str) -> bool {
    host == "archive.org" || host.ends_with(".archive.org")
}

/// Si las dos direcciones llevan a la misma semilla.
pub(crate) fn misma_semilla(una: &Url, otra: &Url) -> bool {
    let admitida = |url: &Url| url_admitida(url.clone(), PoliticaRed::Produccion);
    una == otra || admitida(una).is_some_and(|u| Some(u) == admitida(otra))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::{Path, PathBuf};
    use std::sync::Arc;

    use librqbit::{
        AddTorrent, AddTorrentOptions, CreateTorrentOptions, Session, SessionOptions, TorrentFormat,
    };
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    fn dir_temporal(etiqueta: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "undaload-webseeds-{etiqueta}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("carpeta");
        dir
    }

    /// Servidor de archivos de `raiz`. `/falso/` da basura, `/entero/` no entiende de rangos y
    /// `/salto/` redirige a `destino_salto`.
    async fn servidor(raiz: PathBuf, destino_salto: &'static str) -> u16 {
        let escucha = TcpListener::bind("127.0.0.1:0").await.expect("puerto");
        let puerto = escucha.local_addr().expect("dirección").port();
        tokio::spawn(async move {
            while let Ok((mut socket, _)) = escucha.accept().await {
                let raiz = raiz.clone();
                tokio::spawn(async move {
                    let mut leido = Vec::new();
                    while !leido.windows(4).any(|w| w == b"\r\n\r\n") {
                        if socket.read_buf(&mut leido).await.unwrap_or(0) == 0 {
                            return;
                        }
                    }
                    let texto = String::from_utf8_lossy(&leido).to_lowercase();
                    let ruta = texto.split(' ').nth(1).unwrap_or_default().to_owned();
                    let rango = texto
                        .lines()
                        .find_map(|l| l.strip_prefix("range: bytes="))
                        .and_then(|r| r.split_once('-'))
                        .and_then(|(a, b)| Some((a.parse().ok()?, b.parse().ok()?)));
                    let (modo, archivo) = ruta[1..].split_once('/').unwrap_or_default();
                    let datos = std::fs::read(raiz.join(archivo)).unwrap_or_default();
                    let (a, b): (usize, usize) =
                        rango.unwrap_or((0, datos.len().saturating_sub(1)));
                    let (estado, cuerpo) = match modo {
                        "salto" => {
                            let cabecera = format!(
                                "HTTP/1.1 302 Found\r\nLocation: {destino_salto}{archivo}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                            );
                            let _ = socket.write_all(cabecera.as_bytes()).await;
                            return;
                        }
                        "falso" => ("206 Partial Content", vec![b'X'; b - a + 1]),
                        "entero" => ("200 OK", datos),
                        _ => ("206 Partial Content", datos[a..=b].to_vec()),
                    };
                    let cabecera = format!(
                        "HTTP/1.1 {estado}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        cuerpo.len()
                    );
                    let _ = socket.write_all(cabecera.as_bytes()).await;
                    let _ = socket.write_all(&cuerpo).await;
                });
            }
        });
        puerto
    }

    fn opciones(transporte: SemillasWeb) -> SessionOptions {
        SessionOptions {
            dht: None,
            disable_trackers: true,
            disable_local_service_discovery: true,
            web_seed_transport: Some(Arc::new(transporte)),
            ..SessionOptions::default()
        }
    }

    async fn sesion(salida: &Path, transporte: SemillasWeb) -> Arc<Session> {
        Session::new_with_opts(salida.to_path_buf(), opciones(transporte))
            .await
            .expect("sesión")
    }

    async fn torrent_con(
        original: &Path,
        formato: TorrentFormat,
        semillas: Vec<String>,
    ) -> librqbit::CreateTorrentResult {
        librqbit::create_torrent(
            original,
            CreateTorrentOptions {
                piece_length: Some(16_384),
                web_seeds: semillas,
                format: formato,
                ..CreateTorrentOptions::default()
            },
            &librqbit::spawn_utils::BlockingSpawner::new(1),
        )
        .await
        .expect("torrent")
    }

    async fn bajar(original: &Path, formato: TorrentFormat, semillas: Vec<String>) -> PathBuf {
        let torrent = torrent_con(original, formato, semillas).await;
        let salida = dir_temporal(&format!("salida-{formato:?}"));
        let sesion = sesion(&salida, SemillasWeb::para_pruebas()).await;
        let torrent = sesion
            .add_torrent(
                AddTorrent::from_bytes(torrent.as_bytes().expect("bytes")),
                Some(AddTorrentOptions {
                    output_folder: Some(salida.to_string_lossy().into_owned()),
                    ..AddTorrentOptions::default()
                }),
            )
            .await
            .expect("alta")
            .into_handle()
            .expect("torrent en la sesión");
        tokio::time::timeout(Duration::from_secs(40), torrent.wait_until_completed())
            .await
            .expect("la semilla web lo completa")
            .expect("sin errores");
        sesion.stop().await;
        salida
    }

    #[tokio::test]
    async fn sin_nadie_mas_la_semilla_web_completa_torrents_v1_hibridos_y_v2() {
        let raiz = dir_temporal("origen");
        let paquete = raiz.join("paquete");
        std::fs::create_dir_all(paquete.join("sub")).expect("carpeta");
        let uno: Vec<u8> = (0..50_001u32).map(|i| (i % 251) as u8).collect();
        let dos: Vec<u8> = (0..33_333u32).map(|i| (i % 241) as u8).collect();
        std::fs::write(paquete.join("sub/uno.bin"), &uno).expect("uno");
        std::fs::write(paquete.join("dos.bin"), &dos).expect("dos");
        let puerto = servidor(raiz.clone(), "/bueno/").await;
        // La primera da datos falsos y las demás la suplen: redirigida, sin rangos y normal.
        let semillas: Vec<String> = ["falso", "salto", "entero", "bueno"]
            .map(|modo| format!("http://127.0.0.1:{puerto}/{modo}/"))
            .into();
        let (v1, hibrido, v2) = tokio::join!(
            bajar(&paquete, TorrentFormat::V1, semillas.clone()),
            bajar(&paquete, TorrentFormat::Hybrid, semillas.clone()),
            bajar(&paquete, TorrentFormat::V2, semillas),
        );
        for salida in [v1, hibrido, v2] {
            assert_eq!(std::fs::read(salida.join("sub/uno.bin")).unwrap(), uno);
            assert_eq!(std::fs::read(salida.join("dos.bin")).unwrap(), dos);
            let _ = std::fs::remove_dir_all(&salida);
        }
        let _ = std::fs::remove_dir_all(&raiz);
    }

    /// La semilla sirve por el nombre del torrent; en el disco manda el que puso la persona.
    #[tokio::test]
    async fn la_semilla_web_completa_un_torrent_con_otro_nombre_en_el_disco() {
        let raiz = dir_temporal("origen-nombre");
        let paquete = raiz.join("paquete");
        std::fs::create_dir_all(paquete.join("sub")).expect("carpeta");
        std::fs::write(paquete.join("sub/uno.bin"), vec![1; 50_001]).expect("uno");
        std::fs::write(paquete.join("dos.bin"), vec![2; 33_333]).expect("dos");
        let puerto = servidor(raiz.clone(), "/bueno/").await;
        for formato in [TorrentFormat::V1, TorrentFormat::Hybrid, TorrentFormat::V2] {
            let semillas = vec![format!("http://127.0.0.1:{puerto}/bueno/")];
            let torrent = torrent_con(&paquete, formato, semillas).await;
            let salida = dir_temporal(&format!("nombre-{formato:?}"));
            let motor = crate::rqbit::RqbitEngine::nueva_con_opciones(
                &salida,
                opciones(SemillasWeb::para_pruebas()),
            )
            .await
            .expect("motor");
            let bytes = torrent.as_bytes().expect("bytes").to_vec();
            let hash = motor
                .agregar_renombrado(bytes, None, "El mío", None, false, None)
                .await
                .expect("alta");
            let id = crate::rqbit::hash_o_id(&hash).expect("id");
            let handle = motor.session().get(id).expect("torrent");
            tokio::time::timeout(Duration::from_secs(40), handle.wait_until_completed())
                .await
                .expect("la semilla web lo completa")
                .expect("sin errores");
            let leer = |ruta: &str| std::fs::read(salida.join("El mío").join(ruta)).expect("leer");
            assert_eq!(leer("sub/uno.bin"), vec![1; 50_001], "{formato:?}");
            assert_eq!(leer("dos.bin"), vec![2; 33_333]);
            assert!(!salida.join("paquete").exists());
            motor.session().stop().await;
            let _ = std::fs::remove_dir_all(&salida);
        }
        let _ = std::fs::remove_dir_all(&raiz);
    }

    #[tokio::test]
    async fn una_redireccion_no_lleva_a_la_red_de_casa() {
        let raiz = dir_temporal("salto");
        let puerto = servidor(raiz.clone(), "http://192.168.1.1/").await;
        let url = Url::parse(&format!("http://127.0.0.1:{puerto}/salto/x")).expect("url");
        let error = SemillasWeb::para_pruebas()
            .pedir(url, None)
            .await
            .expect_err("la red local está vetada");
        assert_eq!(error.to_string(), "dirección no admitida");
        let _ = std::fs::remove_dir_all(&raiz);
    }

    /// Red real: un libro de dominio público, solo desde los servidores de Internet Archive y también
    /// con la interfaz fijada, como con una VPN.
    #[tokio::test]
    #[ignore = "usa la red"]
    async fn en_vivo_internet_archive_basta_como_semilla() {
        let url = "https://archive.org/download/TresNovelasEjemplaresYUnPrMiguelDeUnamuno/TresNovelasEjemplaresYUnPrMiguelDeUnamuno_archive.torrent";
        let torrent = SemillasWeb::nuevas(None)
            .pedir(Url::parse(url).expect("url"), None)
            .await
            .expect("torrent")
            .bytes()
            .await
            .expect("bytes");
        for interfaz in [None, Some("en0".to_owned())] {
            let salida = dir_temporal("archivo");
            let sesion = sesion(&salida, SemillasWeb::nuevas(interfaz)).await;
            let torrent = sesion
                .add_torrent(AddTorrent::from_bytes(torrent.clone()), None)
                .await
                .expect("alta")
                .into_handle()
                .expect("torrent en la sesión");
            tokio::time::timeout(Duration::from_secs(120), torrent.wait_until_completed())
                .await
                .expect("a tiempo")
                .expect("sin errores");
            sesion.stop().await;
            let _ = std::fs::remove_dir_all(&salida);
        }
    }

    #[tokio::test]
    async fn a_la_semilla_que_pide_calma_no_se_le_pide_mas() {
        let escucha = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("puerto");
        let url = format!("http://{}/a", escucha.local_addr().expect("dirección"));
        let url = Url::parse(&url).expect("vale");
        let veces = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let cuenta = veces.clone();
        tokio::spawn(async move {
            while let Ok((mut c, _)) = escucha.accept().await {
                cuenta.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                let _ = c.read(&mut [0; 2_048]).await;
                let dice = b"HTTP/1.1 503 X\r\nRetry-After: 60\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
                let _ = c.write_all(dice).await;
            }
        });
        let semillas = SemillasWeb::para_pruebas();
        let dada = semillas.pedir(url.clone(), None).await.expect("contesta");
        assert_eq!(dada.status().as_u16(), 503);
        for _ in 0..3 {
            assert!(semillas.pedir(url.clone(), None).await.is_err());
        }
        assert_eq!(veces.load(std::sync::atomic::Ordering::SeqCst), 1);
    }

    #[test]
    fn solo_https_y_fuera_de_la_red_local() {
        let admitida = |texto: &str| {
            url_admitida(Url::parse(texto).expect("url"), PoliticaRed::Produccion)
                .map(|u| u.to_string())
        };
        assert_eq!(
            admitida("http://ia902201.us.archive.org/28/items/").as_deref(),
            Some("https://ia902201.us.archive.org/28/items/")
        );
        assert_eq!(
            admitida("https://mirror.example.org/x").as_deref(),
            Some("https://mirror.example.org/x")
        );
        for vetada in [
            "http://mirror.example.org/x",
            "http://127.0.0.1/x",
            "https://127.0.0.1/x",
            "https://localhost/x",
            "https://192.168.1.1/x",
            "https://[::1]/x",
            "https://router.local/x",
            "ftp://mirror.example.org/x",
        ] {
            assert_eq!(admitida(vetada), None, "{vetada}");
        }
    }

    #[test]
    fn reconoce_la_misma_semilla_en_claro_y_cifrada() {
        let url = |texto: &str| Url::parse(texto).expect("url");
        assert!(misma_semilla(
            &url("http://archive.org/download/"),
            &url("https://archive.org/download/")
        ));
        assert!(!misma_semilla(
            &url("https://a.example/x"),
            &url("https://b.example/x")
        ));
        // Dos que no se admiten no son la misma por eso.
        assert!(!misma_semilla(
            &url("http://a.example/x"),
            &url("http://b.example/x")
        ));
    }
}
