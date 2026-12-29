//! El paso por el que `freshclam` baja su lista. Él pide; esto lo pide por él al servidor de ClamAV, tal cual y con su
//! nombre, y se lo va dando según llega.
//!
//! Hace falta porque `freshclam` no sabe seguir una descarga: si se corta o se cierra la app, tira lo que llevaba y
//! vuelve a pedir la lista entera, y el servidor deja de contestar a quien la pide varias veces. Aquí lo que llega de
//! cada lista se guarda, y la siguiente vez se pide solo lo que falta. Que esté entera y sea la suya lo sigue
//! comprobando `freshclam` con la firma.

use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use reqwest::StatusCode;
use reqwest::header::{self, HeaderMap, HeaderName, HeaderValue};
use tokio::io::{AsyncReadExt as _, AsyncSeekExt as _, AsyncWriteExt as _};
use tokio::net::{TcpListener, TcpStream};
use undaload_sources::net::policy::retry_after_delay;

use super::espera;
use crate::por_tor::{self, Tor};
use crate::salida::{Cambio, Salida, es_de_este_mac};
use crate::tunel::{self, Tunel, leer_cabeceras};

/// Donde espera lo que ha llegado a medias, dentro de la carpeta de la lista.
pub(super) const A_MEDIAS: &str = "a-medias";

const PLAZO_CABECERAS: Duration = Duration::from_secs(10);
const CONECTAR: Duration = Duration::from_secs(20);
/// Sin recibir nada en este rato, se da por cortada.
const SIN_DATOS: Duration = Duration::from_secs(30);
/// Con qué nombre va por Tor: por un camino suyo, que no es el de las páginas ni el de las búsquedas.
const QUIEN: &str = "lista-de-virus";
/// Lo que se espera tras cada corte seguido. `freshclam` aguanta dos minutos sin recibir nada.
const TRAS_UN_CORTE: [Duration; 5] = [
    Duration::from_secs(1),
    Duration::from_secs(3),
    Duration::from_secs(6),
    Duration::from_secs(12),
    Duration::from_secs(20),
];
/// Si no dice cuánto: lo mismo que espera `freshclam`.
const SIN_DECIR: Duration = Duration::from_secs(4 * 60 * 60);
const RECHAZADO: Duration = Duration::from_secs(24 * 60 * 60);
/// La mayor ocupa menos de cien megas. Un servidor que no para de mandar no llena el disco.
const TOPE: u64 = 1024 * 1024 * 1024;

/// Lo que cuenta de cómo ha ido.
#[derive(Clone)]
struct Dicho {
    /// Cuándo llegó algo por última vez.
    movido: Instant,
    /// Lo que lo ha parado, en palabras para la persona.
    fallo: Option<String>,
    /// El servidor no admite que se le pida por aquí.
    rechazado: bool,
}

struct Dentro {
    origen: String,
    /// La de la lista.
    carpeta: PathBuf,
    salida: Salida,
    /// Por Tor, si es por donde se ha decidido ir.
    en_privado: Option<EnPrivado>,
    dicho: Mutex<Dicho>,
}

struct EnPrivado {
    tunel: Tunel,
    /// Quién se dice que es: ver [`con_otro_nombre`].
    quien: String,
}

/// El paso abierto. Al soltarlo se corta.
pub(super) struct Paso {
    puerto: u16,
    /// Va delante de lo que se pide: sin ella, otro programa de este Mac preguntaría por la VPN de la persona.
    clave: String,
    dentro: Arc<Dentro>,
    _motor: tokio::runtime::Runtime,
}

impl Paso {
    /// Con `tor`, todo sale por ahí o no sale.
    pub(super) fn abrir(
        origen: &str,
        carpeta: &Path,
        salida: Salida,
        tor: Option<Tor>,
    ) -> std::io::Result<Self> {
        std::fs::create_dir_all(carpeta.join(A_MEDIAS))?;
        // Se llama desde hilos que esperan a `freshclam`: tiene que andar en otro.
        let motor = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .thread_name("undaload-firmas")
            .enable_all()
            .build()?;
        let escucha = motor.block_on(TcpListener::bind("127.0.0.1:0"))?;
        let puerto = escucha.local_addr()?.port();
        let al_azar = || crate::emision::token_aleatorio().map_err(std::io::Error::other);
        let clave = al_azar()?;
        let en_privado = match tor {
            Some(tor) => Some(EnPrivado {
                tunel: motor.block_on(tunel::abrir_por_tor(
                    tor.como(QUIEN),
                    Arc::new(tunel::Paso::nuevo(true)),
                ))?,
                quien: con_guiones(&al_azar()?),
            }),
            None => None,
        };
        let dentro = Arc::new(Dentro {
            origen: origen.trim_end_matches('/').to_owned(),
            carpeta: carpeta.to_owned(),
            salida,
            en_privado,
            dicho: Mutex::new(Dicho {
                movido: Instant::now(),
                fallo: None,
                rechazado: false,
            }),
        });
        let (suyo, suya) = (dentro.clone(), clave.clone());
        motor.spawn(async move {
            loop {
                let Ok((cliente, _)) = escucha.accept().await else {
                    // Sin descriptores libres `accept` falla al momento: se espera a que haya.
                    tokio::time::sleep(Duration::from_millis(200)).await;
                    continue;
                };
                // `freshclam` pide de una en una, y dos a la vez escribirían en el mismo archivo.
                suyo.atender(cliente, &suya).await;
            }
        });
        Ok(Self {
            puerto,
            clave,
            dentro,
            _motor: motor,
        })
    }

    pub(super) fn puerto(&self) -> u16 {
        self.puerto
    }

    /// La que se le da a `freshclam`, con la clave dentro.
    pub(super) fn direccion(&self) -> String {
        format!("http://127.0.0.1:{}/{}", self.puerto, self.clave)
    }

    /// Cuándo llegó algo por última vez.
    pub(super) fn movido(&self) -> Instant {
        self.dentro.dicho().movido
    }

    /// Lo que lo ha parado, si algo lo ha parado.
    pub(super) fn fallo(&self) -> Option<String> {
        self.dentro.dicho().fallo.clone()
    }

    /// ¿Ha dicho el servidor que por aquí no?
    pub(super) fn rechazado(&self) -> bool {
        self.dentro.dicho().rechazado
    }
}

/// Quita lo que llegó entero: `freshclam` ya lo ha puesto en su sitio, o no lo ha querido.
pub(super) fn quitar_enteras(carpeta: &Path) {
    for entrada in std::fs::read_dir(carpeta.join(A_MEDIAS))
        .into_iter()
        .flatten()
        .flatten()
    {
        let ruta = entrada.path();
        if ruta.extension().is_some_and(|e| e == "de") {
            continue;
        }
        let hechos = entrada.metadata().map_or(0, |m| m.len());
        if Marca::leer(&ruta).is_none_or(|m| hechos >= m.total) {
            let _ = std::fs::remove_file(Marca::archivo(&ruta));
            let _ = std::fs::remove_file(&ruta);
        }
    }
}

/// De qué versión es lo que hay a medias: sin saberlo no se puede seguir.
#[derive(Debug, PartialEq, Eq)]
struct Marca {
    total: u64,
    /// La huella o la fecha con la que el servidor la reconoce.
    cual: String,
}

impl Marca {
    fn archivo(lista: &Path) -> PathBuf {
        PathBuf::from(format!("{}.de", lista.display()))
    }

    fn leer(lista: &Path) -> Option<Self> {
        let texto = std::fs::read_to_string(Self::archivo(lista)).ok()?;
        let (total, cual) = texto.split_once('\n')?;
        Some(Self {
            total: total.parse().ok().filter(|t| *t > 0)?,
            cual: cual.to_owned(),
        })
    }

    /// De lo que contesta a quien la pide entera. Una huella floja no asegura que sea la misma byte a byte.
    fn de(cabeceras: &HeaderMap, total: u64) -> Option<Self> {
        let texto = |c: HeaderName| cabeceras.get(c).and_then(|v| v.to_str().ok());
        let cual = texto(header::ETAG)
            .filter(|e| e.starts_with('"'))
            .or_else(|| texto(header::LAST_MODIFIED))?;
        Some(Self {
            total,
            cual: cual.to_owned(),
        })
    }
}

/// Una lista a medias en el disco.
struct Media {
    ruta: PathBuf,
    archivo: tokio::fs::File,
    hechos: u64,
    marca: Option<Marca>,
}

impl Media {
    async fn abrir(ruta: PathBuf) -> std::io::Result<Self> {
        let marca = Marca::leer(&ruta);
        let archivo = tokio::fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(&ruta)
            .await?;
        let mut media = Self {
            hechos: archivo.metadata().await?.len(),
            ruta,
            archivo,
            marca,
        };
        match &media.marca {
            // Aunque esté entera se pide el último trozo: así dice el servidor si sigue siendo esa.
            Some(m) => media.dejar_en(media.hechos.min(m.total - 1)).await?,
            None => media.dejar_en(0).await?,
        }
        Ok(media)
    }

    async fn dejar_en(&mut self, hechos: u64) -> std::io::Result<()> {
        self.archivo.set_len(hechos).await?;
        self.archivo.seek(std::io::SeekFrom::Start(hechos)).await?;
        self.hechos = hechos;
        Ok(())
    }

    async fn empezar(&mut self, marca: Option<Marca>) -> std::io::Result<()> {
        self.dejar_en(0).await?;
        let suya = Marca::archivo(&self.ruta);
        match &marca {
            Some(m) => tokio::fs::write(suya, format!("{}\n{}", m.total, m.cual)).await?,
            None => match tokio::fs::remove_file(suya).await {
                Err(e) if e.kind() != ErrorKind::NotFound => return Err(e),
                _ => {}
            },
        }
        self.marca = marca;
        Ok(())
    }

    async fn sumar(&mut self, trozo: &[u8]) -> std::io::Result<()> {
        self.archivo.write_all(trozo).await?;
        self.hechos += trozo.len() as u64;
        Ok(())
    }

    /// Le da lo que ya había.
    async fn dar(&mut self, cliente: &mut TcpStream) -> std::io::Result<()> {
        self.archivo.flush().await?;
        self.archivo.rewind().await?;
        let mut quedan = (&mut self.archivo).take(self.hechos);
        tokio::io::copy(&mut quedan, cliente).await?;
        self.archivo
            .seek(std::io::SeekFrom::Start(self.hechos))
            .await?;
        Ok(())
    }
}

/// Lo que pide `freshclam`.
#[derive(Debug)]
struct Pedido {
    nombre: String,
    cabeceras: HeaderMap,
}

impl Pedido {
    fn leer(texto: &str, clave: &str) -> Option<Self> {
        let mut lineas = texto.trim_end().split("\r\n");
        let mut primera = lineas.next()?.split(' ');
        let (metodo, camino) = (primera.next()?, primera.next()?);
        let nombre = camino.strip_prefix('/')?.strip_prefix(clave)?;
        let nombre = nombre.strip_prefix('/')?;
        let vale = metodo == "GET"
            && (1..=80).contains(&nombre.len())
            && !nombre.starts_with('.')
            && nombre
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b));
        if !vale {
            return None;
        }
        // Lo que es de esta conexión no va al servidor, y sin comprimir se puede seguir por cualquier sitio.
        const DE_AQUI: [&str; 6] = [
            "host",
            "connection",
            "accept-encoding",
            "content-length",
            "transfer-encoding",
            "if-range",
        ];
        let mut cabeceras = HeaderMap::new();
        for linea in lineas {
            let Some((nombre, valor)) = linea.split_once(':') else {
                continue;
            };
            let nombre = nombre.trim().to_ascii_lowercase();
            if DE_AQUI.contains(&nombre.as_str()) || nombre.starts_with("proxy-") {
                continue;
            }
            if let (Ok(n), Ok(v)) = (
                HeaderName::from_bytes(nombre.as_bytes()),
                HeaderValue::from_str(valor.trim()),
            ) {
                cabeceras.append(n, v);
            }
        }
        cabeceras.insert(
            header::ACCEPT_ENCODING,
            HeaderValue::from_static("identity"),
        );
        Some(Self {
            nombre: nombre.to_owned(),
            cabeceras,
        })
    }

    /// ¿Una lista entera? Lo demás es menudo, y se repite sin más.
    fn es_una_lista(&self) -> bool {
        self.nombre.ends_with(".cvd") && !self.cabeceras.contains_key(header::RANGE)
    }
}

/// En qué ha quedado un tramo.
enum Fin {
    /// Ya tiene su respuesta: la lista entera, o lo que haya dicho el servidor.
    Contestado,
    /// Se ha cortado por el camino.
    Cortado,
    /// Lo que había a medias es de otra: se empieza.
    DesdeCero,
    /// No se puede seguir.
    Parado,
}

impl Dentro {
    fn dicho(&self) -> std::sync::MutexGuard<'_, Dicho> {
        self.dicho.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn falla(&self, motivo: impl Into<String>) {
        self.dicho().fallo = Some(motivo.into());
    }

    fn se_mueve(&self) {
        let mut dicho = self.dicho();
        dicho.movido = Instant::now();
        dicho.fallo = None;
    }

    async fn atender(&self, mut cliente: TcpStream, clave: &str) {
        let Ok(Some((texto, _))) =
            tokio::time::timeout(PLAZO_CABECERAS, leer_cabeceras(&mut cliente)).await
        else {
            return;
        };
        let Some(pedido) = Pedido::leer(&texto, clave) else {
            let _ = contestar(&mut cliente, StatusCode::NOT_FOUND, "").await;
            return;
        };
        // A quien llega por Tor ya le ha dicho que no. `freshclam` no tiene que saber por qué: lo apuntaría como suyo.
        if self.en_privado.is_some() && espera::por_tor(&self.carpeta).is_some() {
            let _ = contestar(&mut cliente, StatusCode::BAD_GATEWAY, "").await;
            return;
        }
        // Ha pedido que se espere: no se le llama, ni para que lo repita.
        if let Some(hasta) = espera::leer(&self.carpeta) {
            let queda = hasta.saturating_sub(super::ahora_secs()).max(1);
            let cuanto = format!("Retry-After: {queda}\r\n");
            let _ = contestar(&mut cliente, StatusCode::TOO_MANY_REQUESTS, &cuanto).await;
            return;
        }
        if pedido.es_una_lista() {
            self.lista(cliente, &pedido).await;
        } else {
            self.menudo(cliente, &pedido).await;
        }
    }

    fn cliente(&self) -> reqwest::Result<(reqwest::Client, Cambio)> {
        if let Some(privado) = &self.en_privado {
            // Antes de abrirlo: un cambio entre las dos cosas también cuenta.
            let cambio = self.salida.cambio();
            let cliente = por_tor::por_el_paso(&privado.tunel)?
                .read_timeout(por_tor::PLAZO)
                .https_only(self.origen.starts_with("https:"))
                .build()?;
            return Ok((cliente, cambio));
        }
        let cifrado = !es_de_este_mac(&self.origen);
        self.salida.abrir(
            reqwest::Client::builder()
                .connect_timeout(CONECTAR)
                .read_timeout(SIN_DATOS)
                .https_only(cifrado),
        )
    }

    /// Pregunta al servidor. Nada si no contesta, con el motivo apuntado.
    async fn pedir(
        &self,
        pedido: &Pedido,
        desde: Option<(u64, &str)>,
    ) -> Option<(reqwest::Response, Cambio)> {
        let (http, mut red) = self
            .cliente()
            .map_err(|e| self.falla(crate::fallos::causa(&e)))
            .ok()?;
        let mut cabeceras = pedido.cabeceras.clone();
        if let Some(privado) = &self.en_privado {
            con_otro_nombre(&mut cabeceras, &privado.quien);
        }
        let mut pregunta = http
            .get(format!("{}/{}", self.origen, pedido.nombre))
            .headers(cabeceras);
        if let Some((hechos, cual)) = desde {
            pregunta = pregunta
                .header(header::RANGE, format!("bytes={hechos}-"))
                .header(header::IF_RANGE, cual);
        }
        match red.mientras(pregunta.send()).await? {
            Ok(respuesta) => {
                if self.en_privado.is_none() {
                    self.mirar_si_hay_que_esperar(&respuesta);
                } else if self.no_admite_tor(&respuesta) {
                    return None;
                }
                Some((respuesta, red))
            }
            Err(e) => {
                self.falla(crate::fallos::causa(&e));
                None
            }
        }
    }

    /// ¿No quiere a quien llega por Tor? Se apunta aparte: a este Mac no le ha dicho nada.
    fn no_admite_tor(&self, respuesta: &reqwest::Response) -> bool {
        let no = matches!(
            respuesta.status(),
            StatusCode::FORBIDDEN | StatusCode::TOO_MANY_REQUESTS | StatusCode::SERVICE_UNAVAILABLE
        );
        if no {
            let dicho = de_su_cabecera(respuesta, header::RETRY_AFTER).and_then(retry_after_delay);
            espera::apuntar_por_tor(&self.carpeta, dicho.unwrap_or(RECHAZADO));
        }
        no
    }

    /// Se apunta en cuanto lo dice: la app puede cerrarse antes de que acabe `freshclam`.
    fn mirar_si_hay_que_esperar(&self, respuesta: &reqwest::Response) {
        let dicho = de_su_cabecera(respuesta, header::RETRY_AFTER).and_then(retry_after_delay);
        let sin_decir = match respuesta.status() {
            StatusCode::TOO_MANY_REQUESTS => SIN_DECIR,
            StatusCode::FORBIDDEN => {
                self.dicho().rechazado = true;
                RECHAZADO
            }
            _ => return,
        };
        espera::apuntar(&self.carpeta, dicho.unwrap_or(sin_decir));
    }

    /// Lo que no es una lista entera va y viene sin guardarse.
    async fn menudo(&self, mut cliente: TcpStream, pedido: &Pedido) {
        let Some((mut respuesta, mut red)) = self.pedir(pedido, None).await else {
            let _ = contestar(&mut cliente, StatusCode::BAD_GATEWAY, "").await;
            return;
        };
        if empezar_a_contestar(&mut cliente, &respuesta).await.is_err() {
            return;
        }
        let mut hechos = 0;
        while let Some(Ok(Some(trozo))) = red.mientras(respuesta.chunk()).await {
            hechos += trozo.len() as u64;
            if hechos > TOPE || cliente.write_all(&trozo).await.is_err() {
                return;
            }
            self.se_mueve();
        }
    }

    async fn lista(&self, mut cliente: TcpStream, pedido: &Pedido) {
        let ruta = self.carpeta.join(A_MEDIAS).join(&pedido.nombre);
        let mut media = match Media::abrir(ruta).await {
            Ok(media) => media,
            Err(e) => {
                self.falla(crate::fallos::causa(&e));
                let _ = contestar(&mut cliente, StatusCode::BAD_GATEWAY, "").await;
                return;
            }
        };
        let mut empezada = false;
        let mut cortes = 0;
        loop {
            let antes = media.hechos;
            match self
                .tramo(&mut cliente, pedido, &mut media, &mut empezada)
                .await
            {
                Fin::Contestado | Fin::Parado => break,
                Fin::DesdeCero => {}
                Fin::Cortado => {
                    // Sin haberle dado nada, que lo sepa ya: él también vuelve a probar.
                    if !empezada {
                        let _ = contestar(&mut cliente, StatusCode::BAD_GATEWAY, "").await;
                        break;
                    }
                    if media.hechos > antes {
                        cortes = 0;
                    }
                    let Some(espera) = TRAS_UN_CORTE.get(cortes) else {
                        break;
                    };
                    cortes += 1;
                    tokio::time::sleep(*espera).await;
                }
            }
        }
        let _ = media.archivo.sync_all().await;
    }

    /// Pide lo que falta y lo va dando.
    async fn tramo(
        &self,
        cliente: &mut TcpStream,
        pedido: &Pedido,
        media: &mut Media,
        empezada: &mut bool,
    ) -> Fin {
        let desde = media
            .marca
            .as_ref()
            .filter(|_| media.hechos > 0)
            .map(|m| (media.hechos, m.cual.as_str()));
        let seguia = desde.is_some();
        let Some((mut respuesta, mut red)) = self.pedir(pedido, desde).await else {
            return Fin::Cortado;
        };
        let puesta = match respuesta.status() {
            StatusCode::PARTIAL_CONTENT if sigue_ahi(&respuesta, media) => Ok(()),
            // Lo que ya se le ha dado es de otra: que vuelva a pedirla.
            StatusCode::OK if *empezada => return Fin::Parado,
            StatusCode::OK => {
                let marca = respuesta
                    .content_length()
                    .filter(|total| (1..=TOPE).contains(total))
                    .and_then(|total| Marca::de(respuesta.headers(), total));
                media.empezar(marca).await
            }
            StatusCode::PARTIAL_CONTENT | StatusCode::RANGE_NOT_SATISFIABLE
                if seguia && !*empezada =>
            {
                match media.empezar(None).await {
                    Ok(()) => return Fin::DesdeCero,
                    Err(e) => Err(e),
                }
            }
            _ if *empezada => return Fin::Parado,
            // Ni la tiene ni la da. Lo que cuente en su página no le sirve a `freshclam`.
            otro => {
                let cuanto = de_su_cabecera(&respuesta, header::RETRY_AFTER)
                    .map(|v| format!("Retry-After: {v}\r\n"))
                    .unwrap_or_default();
                let _ = contestar(cliente, otro, &cuanto).await;
                return Fin::Contestado;
            }
        };
        if let Err(e) = puesta {
            self.falla(crate::fallos::causa(&e));
            return Fin::Parado;
        }
        if !*empezada {
            let total = media.marca.as_ref().map(|m| m.total);
            let mut cabeza = String::new();
            if let Some(total) = total.or(respuesta.content_length()) {
                cabeza = format!("Content-Length: {total}\r\n");
            }
            if let Some(fecha) = de_su_cabecera(&respuesta, header::LAST_MODIFIED) {
                cabeza.push_str(&format!("Last-Modified: {fecha}\r\n"));
            }
            *empezada = true;
            if escribir_cabeza(cliente, StatusCode::OK, &cabeza)
                .await
                .is_err()
                || media.dar(cliente).await.is_err()
            {
                return Fin::Parado;
            }
        }
        loop {
            // Con otra red elegida se deja: quien lo abrió vuelve a empezar por la nueva.
            let Some(trozo) = red.mientras(respuesta.chunk()).await else {
                return Fin::Parado;
            };
            match trozo {
                Ok(Some(trozo)) => {
                    let tope = media.marca.as_ref().map_or(TOPE, |m| m.total);
                    if media.hechos + trozo.len() as u64 > tope {
                        let _ = media.empezar(None).await;
                        self.falla("el servidor manda más de lo que debería");
                        return Fin::Parado;
                    }
                    if let Err(e) = media.sumar(&trozo).await {
                        self.falla(crate::fallos::causa(&e));
                        return Fin::Parado;
                    }
                    self.se_mueve();
                    if cliente.write_all(&trozo).await.is_err() {
                        return Fin::Parado;
                    }
                }
                Ok(None) if media.marca.as_ref().is_none_or(|m| media.hechos >= m.total) => {
                    let _ = cliente.shutdown().await;
                    return Fin::Contestado;
                }
                Ok(None) => {
                    self.falla("se ha cortado la conexión");
                    return Fin::Cortado;
                }
                Err(e) => {
                    undaload_sistema::diario::anotar("firmas", &e);
                    self.falla("se ha cortado la conexión");
                    return Fin::Cortado;
                }
            }
        }
    }
}

/// Treinta y dos cifras, con los guiones donde los pone `freshclam`.
fn con_guiones(cifras: &str) -> String {
    let mut quien = String::with_capacity(cifras.len() + 4);
    for (i, c) in cifras.chars().enumerate() {
        if matches!(i, 8 | 12 | 16 | 20) {
            quien.push('-');
        }
        quien.push(c);
    }
    quien
}

/// `freshclam` dice en cada petición un número que es siempre el mismo en este Mac: por Tor contaría que quien pregunta es
/// el de siempre. Va otro, que cambia cada vez; lo demás lo dice igual.
fn con_otro_nombre(cabeceras: &mut HeaderMap, quien: &str) {
    const ANTES: &str = "UUID: ";
    let otro = cabeceras
        .get(header::USER_AGENT)
        .and_then(|v| v.to_str().ok())
        .and_then(|dicho| dicho.split_once(ANTES))
        .and_then(|(antes, resto)| {
            let fin = resto.trim_start_matches(|c: char| c.is_ascii_hexdigit() || c == '-');
            HeaderValue::from_str(&format!("{antes}{ANTES}{quien}{fin}")).ok()
        });
    if let Some(otro) = otro {
        cabeceras.insert(header::USER_AGENT, otro);
    }
}

/// ¿Sigue justo donde se quedó, y es del mismo tamaño?
fn sigue_ahi(respuesta: &reqwest::Response, media: &Media) -> bool {
    let trozo = de_su_cabecera(respuesta, header::CONTENT_RANGE)
        .and_then(|v| v.strip_prefix("bytes "))
        .and_then(|v| v.split_once('/'))
        .and_then(|(tramo, total)| {
            let (desde, _) = tramo.split_once('-')?;
            Some((desde.parse::<u64>().ok()?, total.parse::<u64>().ok()?))
        });
    media
        .marca
        .as_ref()
        .is_some_and(|m| trozo == Some((media.hechos, m.total)))
}

fn de_su_cabecera(respuesta: &reqwest::Response, cual: HeaderName) -> Option<&str> {
    respuesta.headers().get(cual).and_then(|v| v.to_str().ok())
}

/// Lo que dice el servidor, con lo que `freshclam` mira de ello.
async fn empezar_a_contestar(
    cliente: &mut TcpStream,
    respuesta: &reqwest::Response,
) -> std::io::Result<()> {
    let mut cabeza = String::new();
    for nombre in [
        header::CONTENT_LENGTH,
        header::CONTENT_RANGE,
        header::LAST_MODIFIED,
        header::RETRY_AFTER,
    ] {
        if let Some(valor) = de_su_cabecera(respuesta, nombre.clone()) {
            cabeza.push_str(&format!("{nombre}: {valor}\r\n"));
        }
    }
    escribir_cabeza(cliente, respuesta.status(), &cabeza).await
}

async fn escribir_cabeza(
    cliente: &mut TcpStream,
    estado: StatusCode,
    cabeceras: &str,
) -> std::io::Result<()> {
    let cabeza = format!(
        "HTTP/1.1 {} {}\r\n{cabeceras}Connection: close\r\n\r\n",
        estado.as_u16(),
        estado.canonical_reason().unwrap_or("")
    );
    cliente.write_all(cabeza.as_bytes()).await
}

async fn contestar(
    cliente: &mut TcpStream,
    estado: StatusCode,
    cabeceras: &str,
) -> std::io::Result<()> {
    escribir_cabeza(
        cliente,
        estado,
        &format!("{cabeceras}Content-Length: 0\r\n"),
    )
    .await?;
    cliente.shutdown().await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn por_tor_no_se_dice_quien_es() {
        const DE_SIEMPRE: &str = "01234567-89ab-4cde-8f01-23456789abcd";
        let otro = con_guiones("00112233445566778899aabbccddeeff");
        assert_eq!(otro, "00112233-4455-6677-8899-aabbccddeeff");
        let mut cabeceras = HeaderMap::new();
        let dicho =
            format!("ClamAV/1.5.5 (OS: Darwin, ARCH: arm64, CPU: arm64, UUID: {DE_SIEMPRE})");
        cabeceras.insert(
            header::USER_AGENT,
            HeaderValue::from_str(&dicho).expect("cabecera"),
        );
        con_otro_nombre(&mut cabeceras, &otro);
        assert_eq!(
            cabeceras[header::USER_AGENT],
            dicho.replace(DE_SIEMPRE, &otro)
        );
        // Sin él no hay nada que cambiar.
        cabeceras.insert(header::USER_AGENT, HeaderValue::from_static("ClamAV/1.5.5"));
        con_otro_nombre(&mut cabeceras, &otro);
        assert_eq!(cabeceras[header::USER_AGENT], "ClamAV/1.5.5");
    }
}
