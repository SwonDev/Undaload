//! Ver una publicación por donde se quiera, sin traerla antes. `yt-dlp` dice en una sola lectura dónde están su imagen
//! y su sonido, con qué cabeceras se piden y cuánto dura; aquí se le piden a su web solo los bytes que quiere el
//! reproductor, que sigue hablando solo con este Mac.
//!
//! Todo sale por el mismo túnel que `yt-dlp`, que comprueba cada conexión: un salto a otro sitio pasa por lo mismo. Si
//! la dirección caduca se vuelve a pedir y se sigue por el mismo byte. Lo que no se puede ver así, porque su web no deja
//! pedir trozos o porque se está emitiendo, se ve como siempre, en [`super::ver`].

use std::collections::{HashMap, VecDeque};
use std::fmt::Write as _;
use std::pin::Pin;

use reqwest::header::{self, HeaderMap, HeaderName, HeaderValue};
use reqwest::{Client, Response, StatusCode, Url};

use tokio_util::bytes::Bytes;

use super::variables::{
    MAX_LISTA, Resuelta, Variables, atributo, atributos, la_mejor, lineas, resolver,
};
use super::*;
use crate::servidores::{Abriendo, Fallo as Falla, LectorLejano, PorRangos};

/// Lo que se pide de cada vez de un archivo. Algunas webs van muy despacio con quien lo pide todo junto, y al saltar no
/// se queda a medias una petición enorme.
const VENTANA: u64 = 10 * 1024 * 1024;
/// Lo que se espera a que una web empiece a contestar.
const PLAZO: Duration = Duration::from_secs(20);
/// A la primera, menos: si calla, se le pide otra vez por una conexión nueva. Una que se ha quedado colgada no contesta
/// por mucho que se espere.
const PRONTO: Duration = Duration::from_secs(3);
/// Lo que puede callar a mitad de un trozo antes de pedirlo desde donde iba.
const CALLADA: Duration = Duration::from_secs(5);
/// Algunas webs cuentan las peticiones y, si van muy seguidas, piden esperar. Se les hace caso, y desde entonces van más
/// despacio. Si piden más que esto, se dice en vez de esperar.
const FRENO_MAXIMO: Duration = Duration::from_secs(30);
const FRENO_SIN_DECIR: Duration = Duration::from_secs(5);
const DESPACIO: Duration = Duration::from_secs(1);
const MUY_DESPACIO: Duration = Duration::from_secs(3);
/// Pasado este rato sin que lo pida otra vez, se le vuelve a pedir como a las demás.
const SE_OLVIDA: Duration = Duration::from_secs(10 * 60);
/// Las peticiones que puede gastar en un rato la imagen de la barra: las demás son para lo que se ve.
const DE_PASO: usize = 6;
const RATO_DE_PASO: Duration = Duration::from_secs(10);
/// Lo último leído de cada archivo se guarda: el índice y el principio los piden el reproductor, la imagen de la barra y
/// la tele, y volver atrás no cuesta otra petición.
const GUARDADO: usize = 24 * 1024 * 1024;
const PARTE_GUARDADA: usize = 2 * 1024 * 1024;
const MAX_SALTOS: usize = 8;
/// Volver a leer la página cuesta segundos: si lo recién pedido tampoco vale, no se insiste.
const ENTRE_RENOVACIONES: Duration = Duration::from_secs(15);
/// Un trozo de una lista que no dice cuánto mide se guarda entero en la memoria.
const MAX_TROZO: usize = 64 * 1024 * 1024;
const MAX_TROZOS: usize = 50_000;

/// Una galleta que la web dio a `yt-dlp`, y a qué servidores se les enseña.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Galleta {
    par: String,
    /// Sin él vale solo para el servidor de la dirección.
    dominio: Option<String>,
    cifrada: bool,
}

/// Lo que cuenta `yt-dlp`: `a=1; Domain=.x; Path=/; Secure; b=2; Domain=.x`.
fn leer_galletas(texto: &str) -> Vec<Galleta> {
    let mut hay: Vec<Galleta> = Vec::new();
    for parte in texto.split(';').map(str::trim).filter(|p| !p.is_empty()) {
        let (nombre, valor) = parte.split_once('=').unwrap_or((parte, ""));
        match nombre.to_ascii_lowercase().as_str() {
            "domain" => {
                if let Some(g) = hay.last_mut() {
                    g.dominio = Some(valor.trim_start_matches('.').to_ascii_lowercase());
                }
            }
            "secure" => {
                if let Some(g) = hay.last_mut() {
                    g.cifrada = true;
                }
            }
            "path" | "expires" | "version" | "discard" | "httponly" | "samesite" | "max-age" => {}
            _ => hay.push(Galleta {
                par: parte.to_owned(),
                dominio: None,
                cifrada: false,
            }),
        }
    }
    hay
}

/// Las que se le enseñan a `donde`. `suya`, la dirección para la que se dieron.
fn galletas_para(hay: &[Galleta], suya: &Url, donde: &Url) -> Option<HeaderValue> {
    let servidor = donde.host_str()?.to_ascii_lowercase();
    let van: Vec<&str> = hay
        .iter()
        .filter(|g| !g.cifrada || donde.scheme() == "https")
        .filter(|g| match &g.dominio {
            Some(d) => servidor
                .strip_suffix(d.as_str())
                .is_some_and(|antes| antes.is_empty() || antes.ends_with('.')),
            None => suya.host_str() == donde.host_str(),
        })
        .map(|g| g.par.as_str())
        .collect();
    (!van.is_empty())
        .then(|| HeaderValue::from_str(&van.join("; ")).ok())
        .flatten()
}

/// Cómo se le pide a una web algo suyo.
#[derive(Clone, Debug)]
pub(super) struct Pedida {
    url: Url,
    cabeceras: HeaderMap,
    galletas: Arc<[Galleta]>,
    /// Lo suyo es solo esa parte: desde qué byte y cuántos.
    parte: Option<(u64, u64)>,
}

impl Pedida {
    /// Una dirección suelta, y de qué página sale.
    fn suelta(url: &str, pagina: Option<&str>) -> Option<Self> {
        let mut cabeceras = HeaderMap::new();
        if let Some(pagina) = pagina.and_then(|p| HeaderValue::from_str(p).ok()) {
            cabeceras.insert(header::REFERER, pagina);
        }
        Some(Self {
            url: de_una_web(url)?,
            cabeceras,
            galletas: Arc::default(),
            parte: None,
        })
    }

    /// La de una pista, con lo que `yt-dlp` dice que hay que mandar.
    fn de(pista: &Value) -> Option<Self> {
        /// Esto lo pone quien pide.
        const NUESTRAS: [HeaderName; 7] = [
            header::HOST,
            header::RANGE,
            header::COOKIE,
            header::CONNECTION,
            header::CONTENT_LENGTH,
            header::TRANSFER_ENCODING,
            header::ACCEPT_ENCODING,
        ];
        let mut cabeceras = HeaderMap::new();
        for (nombre, valor) in pista["http_headers"].as_object().into_iter().flatten() {
            let (Ok(nombre), Some(valor)) = (
                HeaderName::from_bytes(nombre.as_bytes()),
                valor.as_str().and_then(|v| HeaderValue::from_str(v).ok()),
            ) else {
                continue;
            };
            if !NUESTRAS.contains(&nombre) {
                cabeceras.insert(nombre, valor);
            }
        }
        let galletas = pista["cookies"].as_str().map(leer_galletas);
        Some(Self {
            url: de_una_web(pista["url"].as_str()?)?,
            cabeceras,
            galletas: galletas.unwrap_or_default().into(),
            parte: None,
        })
    }

    /// Lo mismo, para otra dirección de esa web.
    fn otra(&self, url: &str, parte: Option<(u64, u64)>) -> Option<Self> {
        Some(Self {
            url: de_una_web(url)?,
            parte,
            ..self.clone()
        })
    }
}

fn de_una_web(url: &str) -> Option<Url> {
    let url = Url::parse(url).ok()?;
    (matches!(url.scheme(), "http" | "https") && url.host_str().is_some()).then_some(url)
}

/// Por qué no ha dado algo una web.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum No {
    /// Esa dirección ya no vale.
    Caducada,
    /// Ahora mismo no.
    Luego,
    /// No ha contestado, o no se ha llegado a ella.
    Callada,
    /// Pide que se espere.
    Frena(Duration),
    Nunca,
}

/// Cuándo se le puede volver a pedir algo a una web que ha pedido calma.
#[derive(Debug, Default)]
struct Freno {
    hasta: Option<Instant>,
    /// Lo que se deja entre una y otra desde que la ha pedido.
    entre: Duration,
    /// Hasta cuándo se deja.
    despacio_hasta: Option<Instant>,
    /// Cuándo han salido las últimas de paso.
    de_paso: VecDeque<Instant>,
}

impl Freno {
    /// Lo que falta para poder pedir. Si ya se puede, cuenta como que se pide.
    fn falta(&mut self) -> Duration {
        let ahora = Instant::now();
        if let Some(hasta) = self.hasta.filter(|h| *h > ahora) {
            return hasta - ahora;
        }
        if self.despacio_hasta.is_some_and(|h| h <= ahora) {
            (self.entre, self.despacio_hasta) = (Duration::ZERO, None);
        }
        self.hasta = Some(ahora + self.entre);
        Duration::ZERO
    }

    fn frena(&mut self, cuanto: Duration) {
        // Un año es para siempre; más no cabe en un reloj.
        let hasta = Instant::now() + cuanto.min(Duration::from_secs(365 * 24 * 3_600));
        self.hasta = Some(self.hasta.map_or(hasta, |h| h.max(hasta)));
        self.entre = (self.entre * 2).clamp(DESPACIO, MUY_DESPACIO);
        self.despacio_hasta = Some(hasta + SE_OLVIDA);
    }

    /// ¿Puede pedir algo quien solo mira por encima? A una web que ha pedido calma, no.
    fn deja_de_paso(&mut self) -> bool {
        while self
            .de_paso
            .front()
            .is_some_and(|c| c.elapsed() > RATO_DE_PASO)
        {
            self.de_paso.pop_front();
        }
        let deja = self.entre.is_zero() && self.de_paso.len() < DE_PASO;
        if deja {
            self.de_paso.push_back(Instant::now());
        }
        deja
    }
}

/// El freno de un sitio, y quien espera por él.
#[derive(Debug, Default)]
struct Sitio {
    freno: Mutex<Freno>,
    /// Si quien espera se va, deja pasar al siguiente.
    turno: tokio::sync::Mutex<()>,
}

impl Sitio {
    /// Espera a que se le pueda pedir. Falla si pide más calma de la que se puede esperar.
    async fn calma(&self) -> std::result::Result<(), Falla> {
        let _turno = self.turno.lock().await;
        loop {
            let falta = bloquear(&self.freno).falta();
            if falta.is_zero() {
                return Ok(());
            }
            if falta > FRENO_MAXIMO {
                return Err(Falla::Otro("Su web pide esperar un rato".to_owned()));
            }
            tokio::time::sleep(falta).await;
        }
    }
}

/// Lo que ha pedido cada sitio. Vale para todo lo que se ve de él: cerrar un vídeo y abrir otro no le quita la razón.
#[derive(Default)]
pub(super) struct Sitios(Mutex<HashMap<String, Arc<Sitio>>>);

impl Sitios {
    /// Antes de lanzar un programa que no sabe esperar: si el sitio de esa dirección ha pedido calma, se espera aquí.
    pub(super) async fn calma(&self, url: &str) -> Result<()> {
        let url = Url::parse(url).ok();
        Ok(self.de(url.as_ref()).calma().await?)
    }

    fn de(&self, url: Option<&Url>) -> Arc<Sitio> {
        /// Los que se recuerdan. De los que nadie usa ni han pedido nada no hay que acordarse.
        const TOPE: usize = 64;
        let nombre = url.and_then(Url::host_str).unwrap_or_default();
        let mut todos = bloquear(&self.0);
        if todos.len() >= TOPE {
            todos.retain(|_, s| Arc::strong_count(s) > 1 || !bloquear(&s.freno).entre.is_zero());
        }
        todos
            .entry(nombre.to_ascii_lowercase())
            .or_default()
            .clone()
    }
}

/// Lo último que se ha leído de un archivo.
#[derive(Default)]
struct Memoria {
    /// Dónde empieza cada parte y lo que trae. Al final, la última que ha hecho falta.
    partes: VecDeque<(u64, Vec<u8>)>,
}

impl Memoria {
    /// Lo que se tiene seguido desde ese byte.
    fn desde(&mut self, aqui: u64) -> Option<Bytes> {
        let suya = |(empieza, datos): &(u64, Vec<u8>)| {
            (*empieza..*empieza + datos.len() as u64).contains(&aqui)
        };
        let puesto = self.partes.iter().position(suya)?;
        let parte = self.partes.remove(puesto)?;
        let hay = Bytes::copy_from_slice(&parte.1[(aqui - parte.0) as usize..]);
        self.partes.push_back(parte);
        Some(hay)
    }

    fn guardar(&mut self, aqui: u64, trozo: &[u8]) {
        let sigue = |(empieza, datos): &(u64, Vec<u8>)| {
            empieza + datos.len() as u64 == aqui && datos.len() < PARTE_GUARDADA
        };
        if self
            .partes
            .iter()
            .any(|(empieza, datos)| (*empieza..*empieza + datos.len() as u64).contains(&aqui))
        {
            return;
        }
        match self.partes.iter().position(sigue) {
            Some(puesto) => {
                if let Some(mut parte) = self.partes.remove(puesto) {
                    parte.1.extend_from_slice(trozo);
                    self.partes.push_back(parte);
                }
            }
            None => self.partes.push_back((aqui, trozo.to_vec())),
        }
        let mut hay: usize = self.partes.iter().map(|(_, d)| d.len()).sum();
        while hay > GUARDADO {
            let Some((_, vieja)) = self.partes.pop_front() else {
                break;
            };
            hay -= vieja.len();
        }
    }
}

type Renovando = Pin<Box<dyn Future<Output = Option<Vec<Pedida>>> + Send>>;
type Renovar = Box<dyn Fn() -> Renovando + Send + Sync>;

/// Las direcciones de lo que se está viendo.
struct Vigentes {
    /// Cuántas veces se han vuelto a pedir.
    vez: u64,
    suyas: Arc<[Pedida]>,
    cuando: Option<Instant>,
}

/// La web de la que sale lo que se ve.
pub(super) struct Web {
    cliente: Client,
    /// Uno que no vuelve a usar una conexión: para cuando la de siempre se calla.
    sin_reusar: Client,
    sitio: Arc<Sitio>,
    /// Suele tardar en contestar más de lo que se le da a la primera.
    lenta: AtomicBool,
    vigentes: tokio::sync::Mutex<Vigentes>,
    /// A dónde llevó cada una, para no repetir el salto en cada petición.
    saltos: Mutex<HashMap<(u64, usize), Url>>,
    renovar: Renovar,
}

impl Web {
    fn nueva(
        [cliente, sin_reusar]: Clientes,
        suyas: Vec<Pedida>,
        renovar: Renovar,
        sitios: &Sitios,
    ) -> Arc<Self> {
        Arc::new(Self {
            cliente,
            sin_reusar,
            sitio: sitios.de(suyas.first().map(|s| &s.url)),
            lenta: AtomicBool::new(false),
            vigentes: tokio::sync::Mutex::new(Vigentes {
                vez: 0,
                suyas: suyas.into(),
                cuando: None,
            }),
            saltos: Mutex::default(),
            renovar,
        })
    }

    /// Las vuelve a pedir si nadie lo ha hecho ya desde `vez`. Dice si hay otras.
    async fn renovada(&self, vez: u64) -> bool {
        let mut v = self.vigentes.lock().await;
        if v.vez != vez {
            return true;
        }
        if v.cuando.is_some_and(|c| c.elapsed() < ENTRE_RENOVACIONES) {
            return false;
        }
        let otras = (self.renovar)().await;
        v.cuando = Some(Instant::now());
        // Si ya no son las mismas, por donde se iba no es el mismo sitio.
        let Some(otras) = otras.filter(|o| o.len() == v.suyas.len()) else {
            return false;
        };
        v.suyas = otras.into();
        v.vez += 1;
        bloquear(&self.saltos).clear();
        true
    }

    /// Pide la que hace `cual` desde un byte suyo. Con `cuantos`, solo esos.
    async fn pedir(
        &self,
        cual: usize,
        aqui: u64,
        cuantos: Option<u64>,
    ) -> std::result::Result<Response, Falla> {
        let mut callada = false;
        for _ in 0..5 {
            self.sitio.calma().await?;
            let (vez, suya) = {
                let v = self.vigentes.lock().await;
                (v.vez, v.suyas.get(cual).cloned())
            };
            let suya = suya.ok_or_else(|| Falla::Otro("Esa parte no existe".to_owned()))?;
            let (desde, hasta) = match suya.parte {
                Some((empieza, mide)) => (empieza + aqui, Some(empieza + mide)),
                None => (aqui, cuantos.map(|n| aqui + n)),
            };
            let rango = (desde > 0 || hasta.is_some()).then(|| {
                let hasta = hasta.map_or_else(String::new, |h| h.saturating_sub(1).to_string());
                format!("bytes={desde}-{hasta}")
            });
            let atajo = bloquear(&self.saltos).get(&(vez, cual)).cloned();
            let por_atajo = atajo.is_some();
            let cliente = if callada {
                &self.sin_reusar
            } else {
                &self.cliente
            };
            let plazo = if callada || self.lenta.load(Ordering::Relaxed) {
                PLAZO
            } else {
                PRONTO
            };
            let antes = Instant::now();
            match abrir(cliente, &suya, atajo.as_ref(), rango.as_deref(), plazo).await {
                Ok((r, donde)) => {
                    if antes.elapsed() > PRONTO {
                        self.lenta.store(true, Ordering::Relaxed);
                    }
                    if donde != suya.url && !por_atajo {
                        bloquear(&self.saltos).insert((vez, cual), donde);
                    }
                    return Ok(r);
                }
                Err(No::Frena(cuanto)) => bloquear(&self.sitio.freno).frena(cuanto),
                Err(No::Callada) if !callada => callada = true,
                // El sitio al que llevaba ya no vale; el de siempre, quizá sí.
                Err(_) if por_atajo => {
                    bloquear(&self.saltos).remove(&(vez, cual));
                }
                Err(No::Luego | No::Callada) => return Err(Falla::NoContesta),
                Err(No::Caducada) if self.renovada(vez).await => {}
                Err(No::Caducada | No::Nunca) => break,
            }
        }
        Err(Falla::Otro("Su web ha dejado de darlo".to_owned()))
    }
}

/// Lo que se manda a `donde`, que puede ser un sitio al que ha llevado un salto. El pase con el que se entra en una web
/// es para ella: a otra no se le enseña.
fn cabeceras_para(suya: &Pedida, donde: &Url) -> HeaderMap {
    let mut cabeceras = suya.cabeceras.clone();
    if donde.origin() != suya.url.origin() {
        cabeceras.remove(header::AUTHORIZATION);
        cabeceras.remove(header::PROXY_AUTHORIZATION);
    }
    cabeceras
}

/// Adónde lleva un salto. De cifrado a sin cifrar no se baja nadie, ni se sale de la web.
fn salto(donde: &Url, lleva: &str) -> Option<Url> {
    let otra = donde.join(lleva).ok()?;
    let vale = otra.scheme() == "https" || otra.scheme() == donde.scheme();
    vale.then(|| de_una_web(otra.as_str())).flatten()
}

/// Lo pide, siguiendo sus saltos. Dice dónde estaba.
async fn abrir(
    cliente: &Client,
    suya: &Pedida,
    atajo: Option<&Url>,
    rango: Option<&str>,
    plazo: Duration,
) -> std::result::Result<(Response, Url), No> {
    let mut donde = atajo.unwrap_or(&suya.url).clone();
    for _ in 0..MAX_SALTOS {
        let mut pide = cliente
            .get(donde.clone())
            .headers(cabeceras_para(suya, &donde))
            // Lo que se pide son bytes del archivo: comprimidos serían otros.
            .header(header::ACCEPT_ENCODING, "identity");
        if let Some(rango) = rango {
            pide = pide.header(header::RANGE, rango);
        }
        if let Some(galletas) = galletas_para(&suya.galletas, &suya.url, &donde) {
            pide = pide.header(header::COOKIE, galletas);
        }
        let dado = tokio::time::timeout(plazo, pide.send()).await;
        let Ok(Ok(r)) = dado else {
            return Err(No::Callada);
        };
        let estado = r.status();
        if estado.is_redirection() {
            let lleva = r.headers().get(header::LOCATION);
            let lleva = lleva.and_then(|l| l.to_str().ok());
            donde = lleva.and_then(|l| salto(&donde, l)).ok_or(No::Nunca)?;
            continue;
        }
        return match estado.as_u16() {
            200..=299 => Ok((r, donde)),
            401 | 403 | 404 | 410 => Err(No::Caducada),
            429 | 503 => {
                let dice = r.headers().get(header::RETRY_AFTER);
                let dice = dice.and_then(|d| d.to_str().ok());
                match dice.and_then(undaload_sources::net::policy::retry_after_delay) {
                    Some(cuanto) => Err(No::Frena(cuanto)),
                    None if estado.as_u16() == 429 => Err(No::Frena(FRENO_SIN_DECIR)),
                    None => Err(No::Luego),
                }
            }
            408 | 425 | 500..=599 => Err(No::Luego),
            _ => Err(No::Nunca),
        };
    }
    Err(No::Nunca)
}

/// Desde qué byte es lo que ha dado, y cuánto mide entero.
fn que_da(r: &Response) -> Option<(u64, u64)> {
    if r.status() != StatusCode::PARTIAL_CONTENT {
        return None;
    }
    let rango = r.headers().get(header::CONTENT_RANGE)?.to_str().ok()?;
    let (trozo, total) = rango.strip_prefix("bytes ")?.split_once('/')?;
    Some((
        trozo.split('-').next()?.trim().parse().ok()?,
        total.trim().parse().ok()?,
    ))
}

/// La etiqueta que cambia con el contenido, y quién la da: dos servidores con el mismo archivo pueden ponerle otra. Las
/// débiles valen para dos que no son iguales byte a byte.
fn de_que_version(r: &Response) -> Option<(String, HeaderValue)> {
    let etiqueta = r.headers().get(header::ETAG)?;
    let quien = r.url().host_str()?.to_owned();
    etiqueta
        .as_bytes()
        .starts_with(b"\"")
        .then(|| (quien, etiqueta.clone()))
}

/// Quien solo mira por encima pide poco, para que a lo que se ve nunca le toque esperar. Vacío, es quien lo ve.
#[derive(Clone, Default)]
struct DePaso(Option<Arc<AtomicBool>>);

impl DePaso {
    fn nuevo() -> Self {
        Self(Some(Arc::default()))
    }

    /// Si no le toca pedir, lo apunta y se queda quieto hasta que se vaya: cortar haría que lo volviera a pedir.
    async fn dejar(&self, web: &Web) {
        if let Some(falta) = &self.0
            && !bloquear(&web.sitio.freno).deja_de_paso()
        {
            falta.store(true, Ordering::Release);
            std::future::pending::<()>().await;
        }
    }

    fn ha_faltado(&self) -> bool {
        self.0
            .as_ref()
            .is_some_and(|f| f.swap(false, Ordering::AcqRel))
    }
}

/// Un archivo de una web que se deja leer por donde se quiera.
#[derive(Clone)]
pub(crate) struct Lejano {
    web: Arc<Web>,
    cual: usize,
    total: u64,
    /// La etiqueta de esa versión del archivo, si su web la da.
    version: Option<(String, HeaderValue)>,
    /// Con lo que se vio que se puede: es el principio, y sirve para empezar.
    primera: Arc<Mutex<Option<Response>>>,
    memoria: Arc<Mutex<Memoria>>,
    de_paso: DePaso,
}

impl PorRangos for Lejano {
    fn desde(&self, aqui: u64) -> Abriendo<'_> {
        Box::pin(async move {
            self.de_paso.dejar(&self.web).await;
            let cuantos = VENTANA.min(self.total.saturating_sub(aqui));
            let r = self.web.pedir(self.cual, aqui, Some(cuantos)).await?;
            // Aunque mida lo mismo: juntar dos versiones daría una imagen rota.
            if let (Some((quien, era)), Some((otro, es))) = (&self.version, de_que_version(&r))
                && *quien == otro
                && *era != es
            {
                return Err(Falla::Otro("El vídeo ha cambiado en su web".to_owned()));
            }
            match que_da(&r) {
                Some((empieza, total)) if empieza == aqui => Ok((r, total)),
                _ => Err(Falla::Otro("Su web ya no deja saltar".to_owned())),
            }
        })
    }

    fn guardado(&self, aqui: u64) -> Option<Bytes> {
        bloquear(&self.memoria).desde(aqui)
    }

    fn guardar(&self, aqui: u64, trozo: &Bytes) {
        bloquear(&self.memoria).guardar(aqui, trozo);
    }

    fn paciencia(&self) -> Duration {
        CALLADA
    }
}

impl Lejano {
    /// Mira si se deja pedir por trozos y cuánto mide. Nada si no se deja.
    async fn mirar(web: &Arc<Web>, cual: usize) -> Option<Self> {
        let r = web.pedir(cual, 0, Some(VENTANA)).await;
        let r = r.map_err(|e| no_va("su web no lo da:", e)).ok()?;
        let Some((empieza, total)) = que_da(&r) else {
            no_va("su web no deja pedirlo a trozos:", r.status());
            return None;
        };
        // Una página de error también se deja pedir a trozos.
        let tipo = r.headers().get(header::CONTENT_TYPE);
        if tipo.is_some_and(|t| t.as_bytes().starts_with(b"text/")) {
            no_va("lo que da su web no es un vídeo", "");
            return None;
        }
        (empieza == 0 && total > 0).then(|| Self {
            web: web.clone(),
            cual,
            total,
            version: de_que_version(&r),
            primera: Arc::new(Mutex::new(Some(r))),
            memoria: Arc::default(),
            de_paso: DePaso::default(),
        })
    }

    /// El mismo, para mirar por encima.
    pub(crate) fn de_muestra(&self) -> Self {
        Self {
            de_paso: DePaso::nuevo(),
            ..self.clone()
        }
    }

    /// ¿Se ha dejado de pedir algo por ir de paso, desde la última vez que se preguntó?
    pub(crate) fn ha_faltado(&self) -> bool {
        self.de_paso.ha_faltado()
    }

    /// Cuánto mide.
    pub(crate) fn mide(&self) -> u64 {
        self.total
    }

    /// Para leerlo. No pide nada hasta que se lee.
    pub(crate) fn abrir(&self) -> LectorLejano {
        let primera = bloquear(&self.primera).take();
        LectorLejano::nuevo(Arc::new(self.clone()), self.total, primera)
    }
}

/// Una parte de una lista: se pide entera.
struct Trozo {
    web: Arc<Web>,
    cual: usize,
    mide: u64,
}

impl PorRangos for Trozo {
    fn desde(&self, aqui: u64) -> Abriendo<'_> {
        Box::pin(async move {
            let r = self.web.pedir(self.cual, aqui, None).await?;
            // Solo si se ha cortado se sigue por la mitad, y entonces tiene que ser justo por ahí.
            if aqui > 0 && que_da(&r).is_none() {
                return Err(Falla::Otro("Su web ya no deja saltar".to_owned()));
            }
            Ok((r, self.mide))
        })
    }
}

/// Lo que se puede leer de una lista.
pub(crate) enum ParteDeLista {
    Entero(Arc<[u8]>),
    Llegando(LectorLejano, u64),
}

/// Una lista HLS entera, con cada trozo servido desde aquí.
#[derive(Clone)]
pub(crate) struct ListaLejana {
    web: Arc<Web>,
    texto: Arc<[u8]>,
    /// Cómo se llama aquí cada parte.
    nombres: Arc<[String]>,
    /// En qué puesto de la web está la primera.
    primera: usize,
    de_paso: DePaso,
}

impl ListaLejana {
    /// La misma, para mirar por encima.
    pub(crate) fn de_muestra(&self) -> Self {
        Self {
            de_paso: DePaso::nuevo(),
            ..self.clone()
        }
    }

    /// ¿Se ha dejado de pedir algo por ir de paso, desde la última vez que se preguntó?
    pub(crate) fn ha_faltado(&self) -> bool {
        self.de_paso.ha_faltado()
    }

    /// Si no contesta se le vuelve a pedir: el reproductor se saltaría el trozo que no llega.
    async fn insistir(&self, cual: usize) -> std::result::Result<Response, Falla> {
        const ESPERAS: [Duration; 3] = [
            Duration::from_millis(300),
            Duration::from_secs(1),
            Duration::from_secs(3),
        ];
        for espera in ESPERAS {
            match self.web.pedir(cual, 0, None).await {
                Err(Falla::NoContesta) => tokio::time::sleep(espera).await,
                otro => return otro,
            }
        }
        self.web.pedir(cual, 0, None).await
    }

    /// Lo que hay detrás de un nombre de los suyos, o la lista.
    pub(crate) async fn abrir(&self, pedido: &str) -> Result<ParteDeLista> {
        if pedido == super::ver::LISTA {
            return Ok(ParteDeLista::Entero(self.texto.clone()));
        }
        let puesto = self.nombres.iter().position(|n| n == pedido);
        let cual = self.primera + puesto.ok_or("Esa parte no existe")?;
        self.de_paso.dejar(&self.web).await;
        let mut r = self.insistir(cual).await?;
        if let Some(mide) = r.content_length().filter(|m| *m > 0) {
            let suyo = Arc::new(Trozo {
                web: self.web.clone(),
                cual,
                mide,
            });
            return Ok(ParteDeLista::Llegando(
                LectorLejano::nuevo(suyo, mide, Some(r)),
                mide,
            ));
        }
        let mut entero = Vec::new();
        while let Some(trozo) = tokio::time::timeout(PLAZO, r.chunk()).await?? {
            if entero.len() + trozo.len() > MAX_TROZO {
                return Err("Un trozo de ese vídeo es demasiado grande".into());
            }
            entero.extend_from_slice(&trozo);
        }
        Ok(ParteDeLista::Entero(entero.into()))
    }
}

/// Lo que hay que pedir para ver una pista.
#[derive(Debug)]
enum Pista {
    /// Un archivo, y con qué extensión se sirve.
    Archivo(Pedida, String),
    Lista(Repartida),
}

/// Una lista con sus partes cambiadas por nombres de aquí.
#[derive(Debug)]
struct Repartida {
    texto: String,
    partes: Vec<Pedida>,
    nombres: Vec<String>,
    dura: f64,
}

/// La extensión con la que se sirve un trozo: el conversor y el reproductor miran que sea la de lo que lleva dentro.
fn como_se_llama(url: &Url, con_inicio: bool) -> &'static str {
    const VALEN: [&str; 8] = ["ts", "aac", "mp3", "ac3", "ec3", "m4s", "m4a", "mp4"];
    if con_inicio {
        return "m4s";
    }
    let suya = url.path().rsplit('.').next().unwrap_or_default();
    let suya = suya.to_ascii_lowercase();
    VALEN.into_iter().find(|v| *v == suya).unwrap_or("ts")
}

/// «547266@1327»: cuántos bytes y desde cuál. Sin el segundo, detrás de lo anterior.
fn parte(dicho: &str, detras: u64) -> Option<(u64, u64)> {
    let (mide, desde) = match dicho.split_once('@') {
        Some((mide, desde)) => (mide, desde.trim().parse().ok()?),
        None => (dicho, detras),
    };
    let mide = mide.trim().parse::<u64>().ok().filter(|m| *m > 0)?;
    desde.checked_add(mide)?;
    Some((desde, mide))
}

/// Cambia cada dirección de una lista de trozos por un nombre de aquí. Nada si no está entera o si lleva algo que no se
/// sabe servir.
fn repartir(lista: &str, base: &Pedida) -> Option<Repartida> {
    /// Las que se quedan como están. Las demás hablan de cosas que aquí no hay, o de por dónde empezar.
    const VALEN: [&str; 9] = [
        "#EXTM3U",
        "#EXTINF:",
        "#EXT-X-VERSION:",
        "#EXT-X-TARGETDURATION:",
        "#EXT-X-MEDIA-SEQUENCE:",
        "#EXT-X-DISCONTINUITY",
        "#EXT-X-PLAYLIST-TYPE:",
        "#EXT-X-INDEPENDENT-SEGMENTS",
        "#EXT-X-ENDLIST",
    ];
    if !lista.contains("#EXT-X-ENDLIST") || lista.contains("#EXT-X-SKIP") {
        return None;
    }
    let mut r = Repartida {
        texto: String::with_capacity(lista.len() / 2),
        partes: Vec::new(),
        nombres: Vec::new(),
        dura: 0.0,
    };
    let mut ya: HashMap<(String, Option<(u64, u64)>), String> = HashMap::new();
    let (mut con_inicio, mut suya, mut detras) = (false, None, HashMap::<String, u64>::new());
    let mut poner = |r: &mut Repartida, url: &str, parte: Option<(u64, u64)>, como: &str| {
        let clave = (url.to_owned(), parte);
        if let Some(nombre) = ya.get(&clave) {
            return Some(nombre.clone());
        }
        if r.partes.len() >= MAX_TROZOS {
            return None;
        }
        r.partes.push(base.otra(url, parte)?);
        let nombre = format!("t{}.{como}", r.partes.len());
        r.nombres.push(nombre.clone());
        ya.insert(clave, nombre.clone());
        Some(nombre)
    };
    for linea in lineas(lista) {
        if let Some(dice) = linea.strip_prefix("#EXT-X-MAP:") {
            let hay = atributos(dice);
            let url = atributo(&hay, "URI")?;
            let suya = match atributo(&hay, "BYTERANGE") {
                Some(b) => Some(parte(b, 0)?),
                None => None,
            };
            let nombre = poner(&mut r, url, suya, "mp4")?;
            con_inicio = true;
            let _ = writeln!(r.texto, "#EXT-X-MAP:URI=\"{nombre}\"");
        } else if let Some(dice) = linea.strip_prefix("#EXT-X-KEY:") {
            let hay = atributos(dice);
            let formato = atributo(&hay, "KEYFORMAT");
            match atributo(&hay, "METHOD")? {
                "NONE" => r.texto.push_str("#EXT-X-KEY:METHOD=NONE\n"),
                "AES-128" if formato.is_none_or(|f| f == "identity") => {
                    let nombre = poner(&mut r, atributo(&hay, "URI")?, None, "key")?;
                    let _ = write!(r.texto, "#EXT-X-KEY:METHOD=AES-128,URI=\"{nombre}\"");
                    if let Some(iv) = atributo(&hay, "IV") {
                        // Son cifras. Cualquier otra cosa acabaría escrita detrás de la dirección de la clave.
                        let cifras = iv.strip_prefix("0x").or(iv.strip_prefix("0X"))?;
                        if cifras.is_empty() || !cifras.bytes().all(|b| b.is_ascii_hexdigit()) {
                            return None;
                        }
                        let _ = write!(r.texto, ",IV={iv}");
                    }
                    r.texto.push('\n');
                }
                // Lo demás es de un sistema que protege lo suyo.
                _ => return None,
            }
        } else if let Some(dice) = linea.strip_prefix("#EXT-X-BYTERANGE:") {
            suya = Some(dice);
        } else if linea.starts_with('#') {
            if VALEN.iter().any(|v| linea.starts_with(v)) {
                let _ = writeln!(r.texto, "{linea}");
            }
            if let Some(dice) = linea.strip_prefix("#EXTINF:") {
                let segundos = dice.split(',').next()?.trim().parse::<f64>().ok()?;
                r.dura += segundos.max(0.0);
            }
        } else {
            let hasta = detras.entry(linea.to_owned()).or_default();
            let esta = match suya.take() {
                Some(dice) => Some(parte(dice, *hasta)?),
                None => None,
            };
            if let Some((desde, mide)) = esta {
                *hasta = desde + mide;
            }
            let como = como_se_llama(&de_una_web(linea)?, con_inicio);
            let nombre = poner(&mut r, linea, esta, como)?;
            let _ = writeln!(r.texto, "{nombre}");
        }
    }
    (r.dura > 0.0).then_some(r)
}

/// Los trozos de un DASH que da `yt-dlp`, escritos como una lista HLS.
fn de_dash(pista: &Value) -> Option<String> {
    let trozos = pista["fragments"].as_array()?;
    let base = pista["fragment_base_url"].as_str();
    let donde = |t: &Value| match (t["url"].as_str(), t["path"].as_str(), base) {
        (Some(url), ..) => Some(url.to_owned()),
        (None, Some(suyo), Some(base)) => Some(format!("{base}{suyo}")),
        _ => None,
    };
    // En una lista solo caben trozos de MP4, con su principio aparte.
    if !matches!(pista["ext"].as_str(), Some("mp4" | "m4a")) || pista["is_live"] == true {
        return None;
    }
    let (inicio, demas) = trozos.split_first()?;
    if demas.is_empty() || !inicio["duration"].is_null() {
        return None;
    }
    let duran: Option<Vec<f64>> = demas.iter().map(|t| t["duration"].as_f64()).collect();
    let duran = duran?;
    let tope = duran.iter().copied().fold(1.0, f64::max).ceil();
    let mut lista = format!(
        "#EXTM3U\n#EXT-X-VERSION:7\n#EXT-X-TARGETDURATION:{tope}\n#EXT-X-MEDIA-SEQUENCE:0\n\
         #EXT-X-PLAYLIST-TYPE:VOD\n#EXT-X-MAP:URI=\"{}\"\n",
        donde(inicio)?
    );
    for (t, dura) in demas.iter().zip(duran) {
        let _ = writeln!(lista, "#EXTINF:{dura:.6},\n{}", donde(t)?);
    }
    lista.push_str("#EXT-X-ENDLIST\n");
    Some(lista)
}

/// Lo que se ha leído de una publicación para verla por donde se quiera.
pub(super) struct Leida {
    imagen: Pista,
    sonido: Option<Pista>,
    dura: Option<f64>,
    /// Qué formatos son, para volver a pedir los mismos.
    formato: Option<String>,
}

impl Leida {
    fn partes(&self) -> Vec<Pedida> {
        let mut todas = Vec::new();
        for pista in std::iter::once(&self.imagen).chain(&self.sonido) {
            match pista {
                Pista::Archivo(suya, _) => todas.push(suya.clone()),
                Pista::Lista(l) => todas.extend(l.partes.iter().cloned()),
            }
        }
        todas
    }
}

/// Lo que se sirve de una publicación que se ve por donde se quiera.
#[derive(Clone)]
pub(crate) enum Servida {
    Archivo(Lejano, String),
    Lista(ListaLejana),
}

impl Servida {
    /// Lo que falta para que su web deje pedirle algo más, si ha pedido calma.
    pub(super) fn pide_esperar(&self) -> Option<Duration> {
        let web = match self {
            Self::Archivo(suyo, _) => &suyo.web,
            Self::Lista(suya) => &suya.web,
        };
        let hasta = bloquear(&web.sitio.freno).hasta?;
        // Lo que se deja entre una y otra no es una espera que contar.
        let falta = hasta.checked_duration_since(Instant::now())?;
        (falta > MUY_DESPACIO).then_some(falta)
    }
}

/// Una publicación que se puede ver ya, y desde cualquier segundo.
pub(super) struct Directa {
    pub(super) imagen: Servida,
    pub(super) sonido: Option<Servida>,
    pub(super) dura: Option<f64>,
}

/// Se verá de corrido, sin poder saltar: que quede dicho por qué, sin decir de qué vídeo.
fn no_va(por: &str, detalle: impl std::fmt::Display) {
    undaload_sistema::diario::anotar(
        "ver sin descargar",
        format_args!("va de corrido: {por} {detalle}"),
    );
}

/// El de siempre, y otro que no vuelve a usar ninguna conexión.
type Clientes = [Client; 2];

impl Videos {
    fn cliente_de_web(paso: &str, reusa: bool) -> Result<Client> {
        Ok(Client::builder()
            .pool_max_idle_per_host(if reusa { 4 } else { 0 })
            .proxy(reqwest::Proxy::all(paso)?)
            // Wikimedia no da nada a quien no dice quién es. Si `yt-dlp` pide que se mande otro nombre, va ese.
            .user_agent(undaload_sources::agente())
            // Cada salto se mira aquí, y el túnel comprueba a dónde va.
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(PLAZO)
            // Al saltar se deja a medias lo que se estaba pidiendo: así se corta eso y nada más. Con HTTP/2 iría todo por
            // una conexión.
            .http1_only()
            .build()?)
    }

    /// Una lista, y dónde estaba.
    async fn texto_de(&self, cliente: &Client, suya: &Pedida) -> Option<(String, Url)> {
        let dado = abrir(cliente, suya, None, None, PLAZO).await;
        if let Err(No::Frena(cuanto)) = &dado {
            // Lo que se lance después para la misma web tampoco puede ir antes.
            let sitio = self.interior.sitios.de(Some(&suya.url));
            bloquear(&sitio.freno).frena(*cuanto);
        }
        let (mut r, donde) = dado.ok()?;
        let mut leido = Vec::new();
        while let Some(trozo) = tokio::time::timeout(PLAZO, r.chunk()).await.ok()?.ok()? {
            if leido.len() + trozo.len() > MAX_LISTA {
                return None;
            }
            leido.extend_from_slice(&trozo);
        }
        Some((String::from_utf8(leido).ok()?, donde))
    }

    /// Una lista de trozos lista para servir y, si venía en una de calidades, su sonido aparte.
    async fn lista_de(
        &self,
        cliente: &Client,
        suya: &Pedida,
        ya: Option<&str>,
    ) -> Option<(Repartida, Option<Repartida>)> {
        let resuelta = async |suya: &Pedida, heredan: &Variables| -> Option<Resuelta> {
            let (texto, donde) = self.texto_de(cliente, suya).await?;
            resolver(&texto, &donde, heredan)
        };
        let principal = match ya {
            Some(texto) => resolver(texto, &suya.url, &Variables::new())?,
            None => resuelta(suya, &Variables::new()).await?,
        };
        if principal.de_trozos() {
            return Some((repartir(&principal.texto, suya)?, None));
        }
        let mejor = la_mejor(&principal)?;
        let una = async |url: &str| {
            let otra = suya.otra(url, None)?;
            repartir(&resuelta(&otra, &principal.variables).await?.texto, suya)
        };
        let imagen = una(&mejor.imagen).await?;
        let sonido = match &mejor.sonido {
            Some(url) => Some(una(url).await?),
            None => None,
        };
        Some((imagen, sonido))
    }

    /// Una pista de las que dice `yt-dlp`.
    async fn pista_de(&self, cliente: &Client, pista: &Value) -> Option<(Pista, Option<Pista>)> {
        let suya = Pedida::de(pista)?;
        match pista["protocol"].as_str()? {
            "http" | "https" => {
                let como = pista["ext"].as_str().filter(|e| {
                    (1..=5).contains(&e.len()) && e.bytes().all(|b| b.is_ascii_alphanumeric())
                })?;
                Some((Pista::Archivo(suya, como.to_owned()), None))
            }
            "m3u8" | "m3u8_native" => {
                let ya = pista["hls_media_playlist_data"].as_str();
                let (imagen, sonido) = self.lista_de(cliente, &suya, ya).await?;
                Some((Pista::Lista(imagen), sonido.map(Pista::Lista)))
            }
            "http_dash_segments" => {
                let lista = de_dash(pista)?;
                Some((Pista::Lista(repartir(&lista, &suya)?), None))
            }
            _ => None,
        }
    }

    /// Lo que dice `yt-dlp` de una publicación, si se puede ver por donde se quiera.
    ///
    /// # Errors
    /// Si no se debe ver: está protegida o no se admite.
    pub(super) async fn leer_para_ver(
        &self,
        cliente: &Client,
        datos: &mut Value,
        url: &str,
    ) -> std::result::Result<Option<Leida>, Fallo> {
        match leer_contenido(datos, url, &[]) {
            // Si no trae formatos, que lo intente el camino de siempre.
            Err(fallo) if fallo.rotura => return Ok(None),
            Err(fallo) => return Err(fallo),
            Ok(_) => {}
        }
        let se_emite = datos["is_live"] == true
            || matches!(
                datos["live_status"].as_str(),
                Some("is_live" | "post_live" | "is_upcoming")
            );
        if se_emite {
            return Ok(None);
        }
        if self.sin_variables(datos, url).await.is_err() {
            no_va("su lista no se entiende", "");
            return Ok(None);
        }
        let pistas = match datos["requested_formats"].as_array().map(Vec::as_slice) {
            Some([imagen, sonido]) => {
                let (i, s) = tokio::join!(
                    self.pista_de(cliente, imagen),
                    self.pista_de(cliente, sonido)
                );
                match (i, s) {
                    (Some((i, None)), Some((s, None))) => Some((i, Some(s))),
                    _ => None,
                }
            }
            Some([sola]) => self.pista_de(cliente, sola).await,
            Some(_) => None,
            None => self.pista_de(cliente, datos).await,
        };
        if pistas.is_none() {
            let como = |d: &Value| format!("{} {}", d["protocol"], d["ext"]);
            let suyas = datos["requested_formats"].as_array();
            let suyas: Vec<String> =
                suyas.map_or_else(|| vec![como(datos)], |p| p.iter().map(como).collect());
            no_va("no se sabe servir", suyas.join(" con "));
        }
        Ok(pistas.map(|(imagen, sonido)| Leida {
            dura: duracion(datos).map(|d| d.as_secs_f64()),
            formato: texto(&datos["format_id"]),
            imagen,
            sonido,
        }))
    }

    /// Lo deja listo para servir. Nada si su web no deja pedirlo por trozos, o si la imagen y el sonido van de distinta
    /// forma.
    async fn directa(&self, clientes: Clientes, leida: Leida, renovar: Renovar) -> Option<Directa> {
        let de_lista = |p: &Pista| matches!(p, Pista::Lista(_));
        let distintas = |s: &Pista| de_lista(s) != de_lista(&leida.imagen);
        if leida.sonido.as_ref().is_some_and(distintas) {
            no_va("la imagen y el sonido van de distinta forma", "");
            return None;
        }
        let web = Web::nueva(clientes, leida.partes(), renovar, &self.interior.sitios);
        let Leida {
            imagen,
            sonido,
            mut dura,
            ..
        } = leida;
        let detras = match &imagen {
            Pista::Archivo(..) => 1,
            Pista::Lista(l) => {
                dura = dura.or(Some(l.dura));
                l.partes.len()
            }
        };
        let servir = async |pista: Pista, primera: usize| {
            Some(match pista {
                Pista::Archivo(_, como) => {
                    Servida::Archivo(Lejano::mirar(&web, primera).await?, como)
                }
                Pista::Lista(l) => Servida::Lista(ListaLejana {
                    web: web.clone(),
                    texto: l.texto.into_bytes().into(),
                    nombres: l.nombres.into(),
                    primera,
                    de_paso: DePaso::default(),
                }),
            })
        };
        let sonido = async {
            match sonido {
                Some(s) => servir(s, detras).await.map(Some),
                None => Some(None),
            }
        };
        let (imagen, sonido) = tokio::join!(servir(imagen, 0), sonido);
        Some(Directa {
            imagen: imagen?,
            sonido: sonido?,
            dura,
        })
    }

    /// La publicación que ha leído `yt-dlp`, para verla por donde se quiera. Nada si no se deja.
    ///
    /// # Errors
    /// Si no se debe ver.
    pub(super) async fn por_donde_se_quiera(
        &self,
        herramientas: &HerramientasVideo,
        datos: &mut Value,
        url: &str,
        cuenta: Option<Arc<Prestada>>,
    ) -> std::result::Result<Option<Directa>, Fallo> {
        let Some(clientes) = self.clientes().await else {
            return Ok(None);
        };
        let cliente = clientes[0].clone();
        let Some(leida) = self.leer_para_ver(&cliente, datos, url).await? else {
            return Ok(None);
        };
        let formato = leida.formato.clone();
        let (yo, herramientas, suyo) = (self.clone(), herramientas.clone(), cliente.clone());
        let url = url.to_owned();
        let renovar: Renovar = Box::new(move || {
            let (yo, herramientas, cliente) = (yo.clone(), herramientas.clone(), suyo.clone());
            let (url, formato, cuenta) = (url.clone(), formato.clone(), cuenta.clone());
            Box::pin(async move {
                // Los mismos formatos: con otros no se podría seguir por el mismo byte.
                let formato = formato?;
                let cuenta = cuenta.as_deref();
                let datos = yo.leer_lo_que_se_ve(&herramientas, &url, &formato, cuenta);
                let mut datos = datos.await.ok()?;
                let leida = yo.leer_para_ver(&cliente, &mut datos, &url).await.ok()??;
                Some(leida.partes())
            })
        });
        Ok(self.directa(clientes, leida, renovar).await)
    }

    /// Lo mismo con un vídeo suelto, por su dirección.
    pub(super) async fn archivo_por_donde_se_quiera(&self, url: &str) -> Option<Directa> {
        let como = de_una_web(url)?.path().rsplit_once('.')?.1.to_owned();
        let suya = Pedida::suelta(url, None)?;
        let leida = Leida {
            imagen: Pista::Archivo(suya.clone(), como.to_ascii_lowercase()),
            sonido: None,
            dura: None,
            formato: None,
        };
        // Su dirección no caduca, pero sí el sitio al que lleva.
        let renovar: Renovar = Box::new(move || {
            let suya = suya.clone();
            Box::pin(async move { Some(vec![suya]) })
        });
        self.directa(self.clientes().await?, leida, renovar).await
    }

    /// Lo mismo con una lista `.m3u8` suelta, si está entera.
    pub(super) async fn lista_por_donde_se_quiera(&self, suelto: &Manifiesto) -> Option<Directa> {
        let clientes = self.clientes().await?;
        let cliente = clientes[0].clone();
        let leer = async |yo: &Self, cliente: &Client, suelto: &Manifiesto| {
            let suya = Pedida::suelta(&suelto.url, suelto.pagina.as_deref())?;
            let (imagen, sonido) = yo.lista_de(cliente, &suya, None).await?;
            Some(Leida {
                imagen: Pista::Lista(imagen),
                sonido: sonido.map(Pista::Lista),
                dura: None,
                formato: None,
            })
        };
        let leida = leer(self, &cliente, suelto).await?;
        let (yo, suyo, otra_vez) = (self.clone(), cliente.clone(), suelto.clone());
        let renovar: Renovar = Box::new(move || {
            let (yo, cliente, suelto) = (yo.clone(), suyo.clone(), otra_vez.clone());
            Box::pin(async move {
                let suya = Pedida::suelta(&suelto.url, suelto.pagina.as_deref())?;
                let (imagen, sonido) = yo.lista_de(&cliente, &suya, None).await?;
                let mut partes = imagen.partes;
                partes.extend(sonido.into_iter().flat_map(|s| s.partes));
                Some(partes)
            })
        });
        self.directa(clientes, leida, renovar).await
    }

    async fn clientes(&self) -> Option<Clientes> {
        let tunel = self.tunel().await;
        let tunel = tunel
            .map_err(|e| no_va("no se ha podido salir a la red:", e))
            .ok()?;
        let uno = |reusa| {
            let hecho = Self::cliente_de_web(&tunel.direccion(), reusa);
            hecho
                .map_err(|e| no_va("no se ha podido salir a la red:", e))
                .ok()
        };
        Some([uno(true)?, uno(false)?])
    }
}

#[cfg(test)]
mod tests {
    use std::io::SeekFrom;
    use std::sync::atomic::AtomicUsize;

    use tokio::io::AsyncSeekExt as _;

    use super::super::pruebas::saltos::{Casa, con_cuerpo, no, por_trozos};
    use super::*;

    fn base() -> Pedida {
        Pedida::suelta("https://v.example/a/lista.m3u8", None).expect("vale")
    }

    #[test]
    fn lo_ya_leido_no_se_vuelve_a_pedir_y_no_crece_sin_fin() {
        let mut m = Memoria::default();
        m.guardar(100, b"abc");
        m.guardar(103, b"def");
        assert_eq!(m.partes.len(), 1, "va seguido");
        assert_eq!(m.desde(102).as_deref(), Some(&b"cdef"[..]));
        assert_eq!(m.desde(106), None);
        assert_eq!(m.desde(99), None);
        // Leer otra vez lo mismo no lo guarda dos veces.
        m.guardar(101, b"bc");
        assert_eq!(m.partes.len(), 1);
        for n in 0..40 {
            m.guardar((1 << 30) | (n * (4 << 20)), &vec![1; 1 << 20]);
        }
        let hay: usize = m.partes.iter().map(|(_, d)| d.len()).sum();
        assert!(
            hay <= GUARDADO && m.desde(102).is_none(),
            "se va lo más viejo"
        );
    }

    #[test]
    fn a_quien_pide_calma_se_le_da() {
        let mut f = Freno::default();
        assert!(
            f.falta().is_zero() && f.falta().is_zero(),
            "nadie la ha pedido"
        );
        assert!((0..DE_PASO).all(|_| f.deja_de_paso()) && !f.deja_de_paso());
        f.frena(Duration::from_secs(11));
        let falta = f.falta();
        assert!(falta > Duration::from_secs(10) && falta <= Duration::from_secs(11));
        // Al acabar, de una en una y cada vez más despacio.
        f.hasta = None;
        assert!(f.falta().is_zero() && f.falta() > DESPACIO / 2);
        f.frena(Duration::ZERO);
        f.frena(Duration::ZERO);
        assert_eq!(f.entre, MUY_DESPACIO);
        f.de_paso.clear();
        assert!(
            !f.deja_de_paso(),
            "la imagen de la barra ya no le pide nada"
        );
        f.frena(Duration::from_secs(u64::MAX));
    }

    /// Un archivo de cien mil bytes en una web de mentira.
    async fn suyo(casa: &Casa) -> Lejano {
        suyo_de(casa, &Sitios::default()).await
    }

    async fn suyo_de(casa: &Casa, sitios: &Sitios) -> Lejano {
        let suelto = Pedida::suelta(&casa.donde, None).expect("vale");
        let renovar: Renovar = Box::new(|| Box::pin(async { None }));
        let clientes = [Client::new(), Client::new()];
        let web = Web::nueva(clientes, vec![suelto], renovar, sitios);
        Lejano::mirar(&web, 0).await.expect("se deja pedir")
    }

    async fn lee(suyo: &Lejano, desde: u64) -> Vec<u8> {
        let mut flujo = suyo.abrir();
        let mut hay = vec![0; 100];
        flujo.seek(SeekFrom::Start(desde)).await.expect("salta");
        flujo.read_exact(&mut hay).await.expect("lee");
        hay
    }

    fn cien_mil() -> Vec<u8> {
        (0..100_000_u32).map(|n| (n / 7) as u8).collect()
    }

    /// CVE-2024-2608, CVE-2024-2613 y CVE-2024-6613: una web que da vueltas sin fin o que dice tamaños imposibles.
    #[tokio::test]
    async fn una_web_que_miente_no_nos_cuelga_ni_desborda_la_cuenta() {
        let vueltas = Casa::nueva(|_| {
            let mut r = no(302);
            r.cabeceras = "Location: /otra\r\n".to_owned();
            r
        });
        let sin_seguir = Client::builder().redirect(reqwest::redirect::Policy::none());
        let cliente = sin_seguir.build().expect("cliente");
        let suelta = Pedida::suelta(&vueltas.donde, None).expect("vale");
        let dado = abrir(&cliente, &suelta, None, None, PLAZO).await;
        assert_eq!(dado.map(|_| ()), Err(No::Nunca));
        assert_eq!(vueltas.peticiones.load(Ordering::SeqCst), MAX_SALTOS);

        let enorme = Casa::nueva(|_| {
            let mut r = con_cuerpo(206, &[7; 100]);
            r.cabeceras = format!("Content-Range: bytes 0-99/{}\r\n", u64::MAX);
            r
        });
        let suyo = suyo(&enorme).await;
        assert_eq!(suyo.mide(), u64::MAX);
        assert_eq!(lee(&suyo, 0).await, [7; 100]);
        for desde in [u64::MAX - 10, u64::MAX] {
            let mut flujo = suyo.abrir();
            flujo.seek(SeekFrom::Start(desde)).await.expect("salta");
            assert!(flujo.read_exact(&mut [0; 100]).await.is_err(), "{desde}");
        }
        for imposible in [
            "18446744073709551615@1",
            "1@18446744073709551615",
            "99999999999999999999@0",
            "-1@0",
            "0@0",
            "",
        ] {
            assert_eq!(parte(imposible, 0), None, "{imposible}");
        }
        assert_eq!(parte("5", u64::MAX), None);
    }

    /// Wikimedia contesta 403 a quien no lo dice, y sus vídeos no se veían enteros.
    #[tokio::test]
    async fn se_dice_que_programa_pide() {
        let suyo = format!("user-agent: {}", undaload_sources::agente());
        let casa = Casa::nueva(move |p| no(if p.lleva(&suyo) { 204 } else { 403 }));
        // Hace de intermediario: le llega lo mismo que saldría a la web.
        let cliente = Videos::cliente_de_web(&casa.donde, true).expect("cliente");
        let suelta = Pedida::suelta("http://v.example/a.webm", None).expect("vale");
        let dado = abrir(&cliente, &suelta, None, None, PLAZO).await;
        assert_eq!(dado.map(|(r, _)| r.status().as_u16()), Ok(204));
    }

    /// Wikimedia contesta 429 a la undécima petición seguida y dice cuánto hay que esperar.
    #[tokio::test]
    async fn si_la_web_pide_calma_el_salto_espera_lo_justo_y_llega() {
        let (datos, van) = (cien_mil(), AtomicUsize::new(0));
        let casa = Casa::nueva(move |p| {
            if van.fetch_add(1, Ordering::SeqCst) == 2 {
                let mut r = no(429);
                r.cabeceras = "Retry-After: 1\r\n".to_owned();
                return r;
            }
            por_trozos(&datos, p)
        });
        let (suyo, datos) = (suyo(&casa).await, cien_mil());
        assert_eq!(lee(&suyo, 50_000).await, datos[50_000..50_100]);
        let antes = Instant::now();
        assert_eq!(lee(&suyo, 20_000).await, datos[20_000..20_100]);
        let tarda = antes.elapsed();
        assert!(tarda > Duration::from_secs(1) && tarda < Duration::from_secs(3));
        assert_eq!(casa.peticiones.load(Ordering::SeqCst), 4, "sin insistir");
        // Lo ya leído no se pide otra vez, y la imagen de la barra se queda sin lo demás.
        assert_eq!(lee(&suyo, 50_000).await, datos[50_000..50_100]);
        assert_eq!(casa.peticiones.load(Ordering::SeqCst), 4);
        let muestra = suyo.de_muestra();
        assert_eq!(lee(&muestra, 20_000).await, datos[20_000..20_100]);
        assert!(!muestra.ha_faltado());
        let nada = tokio::time::timeout(Duration::from_millis(300), lee(&muestra, 10)).await;
        assert!(nada.is_err() && muestra.ha_faltado());
        assert_eq!(casa.peticiones.load(Ordering::SeqCst), 4);
    }

    /// Cerrar un vídeo y abrir otro no le quita la razón a la web.
    #[tokio::test]
    async fn la_calma_que_pide_un_sitio_vale_para_todo_lo_suyo() {
        let datos = cien_mil();
        let casa = Casa::nueva(move |p| por_trozos(&datos, p));
        let sitios = Sitios::default();
        let uno = suyo_de(&casa, &sitios).await;
        bloquear(&uno.web.sitio.freno).frena(Duration::from_secs(1));
        drop(uno);
        let antes = Instant::now();
        let otro = suyo_de(&casa, &sitios).await;
        assert!(antes.elapsed() > Duration::from_millis(900));
        assert!(!bloquear(&otro.web.sitio.freno).deja_de_paso());
        // Pasado un buen rato, como a las demás.
        let mut f = Freno::default();
        f.frena(Duration::ZERO);
        f.despacio_hasta = Some(Instant::now());
        assert!(f.falta().is_zero() && f.falta().is_zero());
    }

    #[tokio::test]
    async fn quien_se_va_mientras_se_espera_no_hace_esperar_al_siguiente() {
        let datos = cien_mil();
        let casa = Casa::nueva(move |p| por_trozos(&datos, p));
        let suyo = suyo(&casa).await;
        bloquear(&suyo.web.sitio.freno).frena(Duration::from_secs(1));
        let antes = Instant::now();
        for n in 1..=8 {
            let salto = tokio::time::timeout(Duration::from_millis(50), lee(&suyo, n * 10_000));
            assert!(salto.await.is_err());
        }
        lee(&suyo, 95_000).await;
        assert!(antes.elapsed() < Duration::from_millis(1_800));
        assert_eq!(casa.peticiones.load(Ordering::SeqCst), 2, "solo el último");
    }

    #[tokio::test]
    async fn una_peticion_que_se_queda_colgada_se_corta_y_se_repite() {
        let (datos, van) = (cien_mil(), AtomicUsize::new(0));
        let casa = Casa::nueva(move |p| {
            if van.fetch_add(1, Ordering::SeqCst) == 1 {
                std::thread::sleep(Duration::from_secs(30));
            }
            por_trozos(&datos, p)
        });
        let suyo = suyo(&casa).await;
        let antes = Instant::now();
        assert_eq!(lee(&suyo, 50_000).await, cien_mil()[50_000..50_100]);
        assert!(antes.elapsed() < PRONTO + Duration::from_secs(1));
    }

    #[test]
    fn cada_galleta_va_solo_a_quien_la_dio() {
        let hay = leer_galletas(
            "a=1; Domain=.archive.org; Path=/; Secure; Expires=18; b=x=y; Domain=otra.example; Path=/; c=3",
        );
        let url = |u: &str| Url::parse(u).expect("vale");
        let suya = url("https://archive.org/v");
        let van = |u: &str| {
            let van = galletas_para(&hay, &suya, &url(u));
            van.map(|v| v.to_str().expect("texto").to_owned())
        };
        assert_eq!(van("https://archive.org/v").as_deref(), Some("a=1; c=3"));
        assert_eq!(van("https://ia8.archive.org/v").as_deref(), Some("a=1"));
        assert_eq!(van("http://archive.org/v").as_deref(), Some("c=3"));
        assert_eq!(van("https://otra.example/v").as_deref(), Some("b=x=y"));
        assert_eq!(van("https://noarchive.org/v"), None);
    }

    #[test]
    fn cada_trozo_de_la_lista_se_llama_como_aqui_y_se_pide_donde_estaba() {
        let lista = "#EXTM3U\n#EXT-X-VERSION:7\n#EXT-X-START:TIME-OFFSET=30\n#EXT-X-TARGETDURATION:6\n\
             #EXT-X-MAP:URI=\"https://v.example/v.mp4\",BYTERANGE=\"1327@0\"\n\
             #EXTINF:5.9,\n#EXT-X-BYTERANGE:500@1327\nhttps://v.example/v.mp4\n\
             #EXTINF:4,\n#EXT-X-BYTERANGE:400\nhttps://v.example/v.mp4\n#EXT-X-ENDLIST\n";
        let r = repartir(lista, &base()).expect("está entera");
        assert_eq!(
            r.texto,
            "#EXTM3U\n#EXT-X-VERSION:7\n#EXT-X-TARGETDURATION:6\n#EXT-X-MAP:URI=\"t1.mp4\"\n\
             #EXTINF:5.9,\nt2.m4s\n#EXTINF:4,\nt3.m4s\n#EXT-X-ENDLIST\n"
        );
        let partes: Vec<_> = r.partes.iter().map(|p| p.parte).collect();
        assert_eq!(
            partes,
            [Some((0, 1327)), Some((1327, 500)), Some((1827, 400))]
        );
        assert!((r.dura - 9.9).abs() < 1e-9);
    }

    #[test]
    fn la_clave_se_pide_desde_aqui_y_lo_protegido_no_se_toca() {
        let con = |clave: &str| {
            format!(
                "#EXTM3U\n#EXT-X-TARGETDURATION:4\n#EXT-X-KEY:{clave}\n#EXTINF:4,\nhttps://v.example/1.jpg\n\
                 #EXTINF:4,\nhttps://v.example/2.jpg\n#EXT-X-ENDLIST\n"
            )
        };
        let r = repartir(
            &con("METHOD=AES-128,URI=\"https://v.example/k\",IV=0x01"),
            &base(),
        )
        .expect("se sabe");
        assert!(
            r.texto
                .contains("#EXT-X-KEY:METHOD=AES-128,URI=\"t1.key\",IV=0x01\n")
        );
        // Lo llame como lo llame su web, el nombre de aquí dice lo que es.
        assert_eq!(r.nombres, ["t1.key", "t2.ts", "t3.ts"]);
        for no in [
            "METHOD=SAMPLE-AES,URI=\"skd://x\"",
            "METHOD=AES-128,URI=\"https://v.example/k\",KEYFORMAT=\"com.apple.streamingkeydelivery\"",
        ] {
            assert!(repartir(&con(no), &base()).is_none(), "{no}");
        }
    }

    /// Lo que se le da al reproductor solo nombra cosas de aquí: nada de lo que escriba una web llega a él como dirección.
    #[test]
    fn a_la_lista_de_aqui_no_se_le_cuela_ninguna_direccion() {
        let con = |medio: &str| {
            format!(
                "#EXTM3U\n#EXT-X-TARGETDURATION:4\n{medio}\n#EXTINF:4,\nhttps://v.example/1.ts\n#EXT-X-ENDLIST\n"
            )
        };
        let clave = "#EXT-X-KEY:METHOD=AES-128,URI=\"https://v.example/k\",IV";
        for no in [
            "#EXTINF:4,\rfile:///etc/passwd".to_owned(),
            "#EXTINF:4,\0file:///etc/passwd".to_owned(),
            format!("{clave}=\"0x1,URI=file:///etc/passwd\""),
            format!("{clave}=1"),
            format!("{clave}=0x"),
        ] {
            assert!(repartir(&con(&no), &base()).is_none(), "{no:?}");
        }
        // Una de la web escondida igual se sirve, pero desde aquí y con un nombre de aquí.
        for escondida in [
            "#EXTINF:4,\rhttp://10.0.0.1/a.ts",
            "#EXTINF:4,Uno\0http://10.0.0.1/a.ts",
        ] {
            let r = repartir(&con(escondida), &base()).expect("está entera");
            assert!(
                !r.texto.contains("://") && !r.texto.contains(['\r', '\0']),
                "{}",
                r.texto
            );
            assert_eq!(r.partes.len(), 2);
        }
    }

    #[test]
    fn un_salto_no_baja_a_sin_cifrar_ni_sale_de_la_web_ni_se_lleva_el_pase() {
        let url = |u: &str| Url::parse(u).expect("dirección");
        let cifrada = url("https://v.example/a/v.mp4");
        assert_eq!(
            salto(&cifrada, "b.mp4"),
            Some(url("https://v.example/a/b.mp4"))
        );
        assert_eq!(
            salto(&cifrada, "//c.example/v"),
            Some(url("https://c.example/v"))
        );
        for no in [
            "http://v.example/v.mp4",
            "file:///etc/passwd",
            "data:,x",
            "ftp://v.example/v",
            "javascript:1",
        ] {
            assert_eq!(salto(&cifrada, no), None, "{no}");
        }
        assert!(salto(&url("http://v.example/v"), "http://c.example/v").is_some());

        let suya = Pedida::de(&json!({
            "url": "https://v.example/a/v.mp4",
            "http_headers": {"Authorization": "Bearer x", "Referer": "https://w.example/"},
        }))
        .expect("es de una web");
        let lleva = |a: &str| cabeceras_para(&suya, &url(a)).contains_key(header::AUTHORIZATION);
        assert!(lleva("https://v.example/otra"));
        for otra in [
            "https://c.example/v",
            "https://v.example.c.example/v",
            "https://v.example:8443/v",
            "http://v.example/v",
        ] {
            assert!(!lleva(otra), "{otra}");
            assert!(cabeceras_para(&suya, &url(otra)).contains_key(header::REFERER));
        }
    }

    #[test]
    fn lo_que_se_emite_o_lleva_a_otro_sitio_no_se_sirve_asi() {
        let viva = "#EXTM3U\n#EXTINF:4,\nhttps://v.example/1.ts\n";
        assert!(repartir(viva, &base()).is_none());
        for no in ["file:///etc/hosts", "data:,x", "ftp://v.example/1.ts"] {
            let lista = format!("#EXTM3U\n#EXTINF:4,\n{no}\n#EXT-X-ENDLIST\n");
            assert!(repartir(&lista, &base()).is_none(), "{no}");
        }
    }

    #[test]
    fn un_dash_se_escribe_como_una_lista() {
        let pista = json!({
            "ext": "mp4", "fragment_base_url": "https://v.example/d/",
            "fragments": [{"path": "init.mp4"}, {"path": "1.m4s", "duration": 4.0}, {"path": "2.m4s", "duration": 2.5}],
        });
        let lista = de_dash(&pista).expect("cabe");
        let r = repartir(&lista, &base()).expect("está entera");
        assert_eq!(r.partes[2].url.as_str(), "https://v.example/d/2.m4s");
        assert!(
            r.texto.contains("#EXTINF:2.500000,\nt3.m4s\n"),
            "{}",
            r.texto
        );
        assert!((r.dura - 6.5).abs() < 1e-9);
        // Sin saber lo que dura cada trozo no se podría saltar.
        let sin = json!({"ext": "mp4", "fragments": [{"url": "https://v.example/0"}, {"url": "https://v.example/1"}]});
        assert!(de_dash(&sin).is_none());
    }
}
