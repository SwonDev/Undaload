//! Ritmo único por servicio: las distintas fuentes, fichas y enlaces no se pisan entre sí.

use std::collections::{HashMap, VecDeque};
use std::future::Future;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::Duration;

use async_trait::async_trait;
use tokio::sync::Mutex as AsyncMutex;
// El reloj con el que se espera: en las pruebas se adelanta, y no hay que esperar una hora para contar una.
use tokio::time::Instant;

use crate::veto;

use super::limites::{self, Limite};
use super::policy::{
    espera_pedida, hasta_que_vuelva, is_retryable_status, no_dice_cuanto, quedan, retry_after_delay,
};
use super::transport::{HttpTransport, Method, Request, Response, TransportError};

/// Los transportes directos tienen tiempo para un retry corto; los largos se dejan a la UI.
const MAX_REINTENTO_TRANSPORTE: Duration = Duration::from_secs(20);
/// Lo que se espera en la fila de un servicio. Si falta más, se dice al momento: quien pregunta sigue sin él y vuelve luego.
const PACIENCIA: Duration = Duration::from_secs(12);
/// Límite para que una sesión larga no acumule cuerpos sin cota.
const TOPE_CACHE: usize = 512;
/// No se guardan archivos grandes en la memoria compartida.
const TOPE_CUERPO: usize = 16 * 1024 * 1024;
/// Límite total de bytes de respuestas guardadas.
const TOPE_CACHE_BYTES: usize = 32 * 1024 * 1024;

#[derive(Debug, Default)]
struct RitmoCasa {
    /// Cuándo le tocaría a la siguiente si fueran todas espaciadas.
    siguiente: Option<Instant>,
    /// Cuándo se le ha preguntado, hasta donde alcance la más larga de sus cuotas.
    hechas: VecDeque<Instant>,
    /// Cuántas veces seguidas ha pedido calma sin decir cuánta.
    sin_decir: u32,
    /// Las que dijo que quedaban la última vez, y hasta cuándo vale: otro programa de esta conexión puede gastar de las mismas.
    dichas: Option<(Instant, usize)>,
}

impl RitmoCasa {
    /// Lo que falta para poder preguntarle otra vez.
    fn falta(&self, limite: &Limite, ahora: Instant) -> Duration {
        let por_ritmo = self.siguiente.map_or(Duration::ZERO, |s| {
            s.saturating_duration_since(ahora)
                .saturating_sub(adelanto(limite))
        });
        let por_topes = limite.topes.iter().filter_map(|tope| {
            // Con la cuota llena, hay sitio cuando la más antigua de las que cuentan sale de ella.
            let i = self.hechas.len().checked_sub(tope.cuantas)?;
            Some((*self.hechas.get(i)? + tope.en).saturating_duration_since(ahora))
        });
        por_topes.fold(por_ritmo, Duration::max)
    }

    /// Las que se le pueden hacer aún sin que haya que esperar a que se repongan.
    fn sobran(&self, limite: &Limite, ahora: Instant) -> Option<usize> {
        if self.falta(limite, ahora) > PACIENCIA {
            return Some(0);
        }
        let contadas = limite.topes.iter().map(|tope| {
            let recientes = self.hechas.iter().rev();
            let van = recientes
                .take_while(|h| ahora.saturating_duration_since(**h) < tope.en)
                .count();
            tope.cuantas.saturating_sub(van)
        });
        let dichas = self.dichas.filter(|(hasta, _)| *hasta > ahora);
        contadas.chain(dichas.map(|(_, n)| n)).min()
    }

    fn apuntar(&mut self, limite: &Limite, ahora: Instant) {
        let le_toca = self.siguiente.map_or(ahora, |s| s.max(ahora));
        self.siguiente = Some(le_toca + limite.entre);
        let Some(mas_larga) = limite.topes.iter().map(|t| t.en).max() else {
            return;
        };
        while self
            .hechas
            .front()
            .is_some_and(|h| ahora.saturating_duration_since(*h) >= mas_larga)
        {
            self.hechas.pop_front();
        }
        self.hechas.push_back(ahora);
    }

    /// Espera, si falta poco, y apunta la pregunta. Si no, dice cuánto falta sin retener a quien pregunta.
    async fn esperar(&mut self, limite: &Limite) -> Result<(), TransportError> {
        let falta = self.falta(limite, Instant::now());
        if falta > PACIENCIA {
            return Err(TransportError::Espera(falta));
        }
        if !falta.is_zero() {
            tokio::time::sleep(falta).await;
        }
        self.apuntar(limite, Instant::now());
        Ok(())
    }

    /// Lo que se espera tras esa respuesta. A quien pide calma sin decir cuánta, cada vez el doble: 5 s, 10 s, 20 s…
    fn calma(&mut self, respuesta: &Response) -> Option<Duration> {
        const COMO_MUCHO: Duration = Duration::from_secs(5 * 60);
        let pedida = espera_pedida(respuesta);
        if respuesta.ok() {
            self.sin_decir = 0;
        }
        if !no_dice_cuanto(respuesta) {
            return pedida;
        }
        let veces = 1_u32 << self.sin_decir.min(6);
        self.sin_decir += 1;
        pedida.map(|p| (p * veces).min(COMO_MUCHO))
    }

    /// A quien pide calma no se le vuelve a preguntar de golpe.
    fn posponer(&mut self, limite: &Limite, duracion: Duration) {
        let hasta = Instant::now() + duracion;
        let le_toca = self.siguiente.map_or(hasta, |s| s.max(hasta));
        self.siguiente = Some(le_toca + adelanto(limite));
    }
}

/// Lo que puede adelantarse una pregunta a su turno.
fn adelanto(limite: &Limite) -> Duration {
    limite.entre * limite.de_golpe.saturating_sub(1)
}

/// Estado compartido entre búsquedas, fichas, erratas, autoría y carátulas.
#[derive(Debug, Default)]
pub struct Turnos {
    casas: Mutex<HashMap<String, Arc<AsyncMutex<RitmoCasa>>>>,
    /// Hasta cuándo vale cada una.
    cache: Mutex<HashMap<String, (Instant, Response)>>,
}

impl Turnos {
    /// Estado único del proceso para las consultas de API y de fuentes públicas.
    #[must_use]
    pub fn compartidos() -> Arc<Self> {
        static TURNOS: OnceLock<Arc<Turnos>> = OnceLock::new();
        Arc::clone(TURNOS.get_or_init(|| Arc::new(Self::default())))
    }

    /// Ejecuta una consulta con el ritmo, memoria y pausas compartidos por servicio.
    pub async fn consultar<F, Fut>(
        &self,
        mut pregunta: Request,
        pedir: F,
    ) -> Result<Response, TransportError>
    where
        F: Fn(Request) -> Fut,
        Fut: Future<Output = Result<Response, TransportError>>,
    {
        // Lo que no se busca no se le pregunta a nadie, venga de donde venga la pregunta.
        if veto::peticion_vetada(&pregunta.url, pregunta.cuerpo.as_deref()) {
            return Err(TransportError::Other(veto::NO.to_owned()));
        }
        if pregunta.header("user-agent").is_none() {
            pregunta
                .headers
                .push(("User-Agent".to_owned(), crate::agente()));
        }
        let cache = clave_cache(&pregunta);
        if let Some(clave) = &cache
            && let Some(response) = self.buscar_cache(clave)
        {
            return Ok(response);
        }
        let Some((nombre, limite)) = casa_de(&pregunta.url) else {
            return pedir(pregunta).await;
        };
        let fin_reintentos = Instant::now() + MAX_REINTENTO_TRANSPORTE;
        for intento in 0..3 {
            let mut turno = self.casa(nombre.clone()).lock_owned().await;
            // Quien iba delante puede haber preguntado lo mismo: no se gasta otra.
            if let Some(clave) = &cache
                && let Some(response) = self.buscar_cache(clave)
            {
                return Ok(response);
            }
            turno.esperar(&limite).await?;
            let respuesta = pedir(pregunta.clone()).await;
            if let Ok(respuesta) = &respuesta {
                if let Some(duracion) = espera_en_el_cuerpo(respuesta) {
                    turno.posponer(&limite, duracion);
                    if !pregunta.reintentar_en_cliente
                        && intento < 2
                        && duracion <= fin_reintentos.saturating_duration_since(Instant::now())
                    {
                        continue;
                    }
                    if !pregunta.reintentar_en_cliente {
                        return Err(TransportError::Espera(duracion));
                    }
                }
                if let Some(duracion) = turno.calma(respuesta) {
                    turno.posponer(&limite, duracion);
                    if !super::challenge::detect_challenge(respuesta)
                        && !pregunta.reintentar_en_cliente
                        && intento < 2
                        && duracion <= fin_reintentos.saturating_duration_since(Instant::now())
                    {
                        continue;
                    }
                }
                if let (Some(n), Some(falta)) = (quedan(respuesta), hasta_que_vuelva(respuesta)) {
                    let n = usize::try_from(n).unwrap_or(usize::MAX);
                    turno.dichas = Some((Instant::now() + falta, n));
                }
                // La última que dejaba: otro programa de esta conexión puede haber gastado las demás.
                if quedan(respuesta) == Some(0)
                    && let Some(falta) = hasta_que_vuelva(respuesta)
                {
                    turno.posponer(&limite, falta);
                }
                if respuesta_cacheable(respuesta)
                    && let Some(clave) = &cache
                {
                    // Que no exista puede cambiar en un rato.
                    let vida = if respuesta.ok() {
                        limite.vida
                    } else {
                        limites::SIN_PUBLICAR.vida
                    };
                    self.guardar_cache(clave.clone(), respuesta, vida);
                }
            }
            return respuesta;
        }
        unreachable!("el bucle de maxlag siempre devuelve en su último intento")
    }

    fn casa(&self, nombre: String) -> Arc<AsyncMutex<RitmoCasa>> {
        let mut casas = self.casas.lock().unwrap_or_else(PoisonError::into_inner);
        casas.entry(nombre).or_default().clone()
    }

    /// Cuántas preguntas se le pueden hacer aún a quien sirve `url`, por las que se le han hecho y por lo que dijo la última
    /// vez. Nada si no tiene un tope conocido. Si alguien está en su fila, ninguna: va delante.
    #[must_use]
    pub fn sobran(&self, url: &str) -> Option<usize> {
        let (nombre, limite) = casa_de(url)?;
        let casa = self.casa(nombre);
        match casa.try_lock() {
            Ok(turno) => turno.sobran(&limite, Instant::now()),
            Err(_) => Some(0),
        }
    }

    /// Lo que falta para poder preguntarle otra vez a quien sirve `url`. Si alguien está en su fila, ya se le está preguntando.
    #[must_use]
    pub fn falta(&self, url: &str) -> Duration {
        let Some((nombre, limite)) = casa_de(url) else {
            return Duration::ZERO;
        };
        let casa = self.casa(nombre);
        casa.try_lock()
            .map_or(Duration::ZERO, |turno| turno.falta(&limite, Instant::now()))
    }

    /// No se le vuelve a preguntar a quien sirve `url` hasta dentro de ese rato.
    pub async fn posponer(&self, url: &str, duracion: Duration) {
        if let Some((nombre, limite)) = casa_de(url) {
            self.casa(nombre).lock().await.posponer(&limite, duracion);
        }
    }

    /// Olvida lo que se ha contestado. Las pausas que ha pedido cada servicio siguen.
    pub fn olvidar(&self) {
        let mut cache = self.cache.lock().unwrap_or_else(PoisonError::into_inner);
        cache.clear();
    }

    /// Suelta lo que ya no vale. Solo se hacía al guardar otra: tras la última pregunta se quedaba todo.
    pub fn soltar_lo_caducado(&self) {
        let ahora = Instant::now();
        let mut cache = self.cache.lock().unwrap_or_else(PoisonError::into_inner);
        cache.retain(|_, (caduca, _)| *caduca > ahora);
        cache.shrink_to_fit();
    }

    fn buscar_cache(&self, clave: &str) -> Option<Response> {
        let ahora = Instant::now();
        let mut cache = self.cache.lock().unwrap_or_else(PoisonError::into_inner);
        if cache.get(clave).is_some_and(|(caduca, _)| *caduca <= ahora) {
            cache.remove(clave);
            return None;
        }
        cache.get(clave).map(|(_, response)| response.clone())
    }

    fn guardar_cache(&self, clave: String, response: &Response, vida: Duration) {
        if response.body.len() > TOPE_CUERPO {
            return;
        }
        let mut cache = self.cache.lock().unwrap_or_else(PoisonError::into_inner);
        let ahora = Instant::now();
        cache.retain(|_, (caduca, _)| *caduca > ahora);
        let mut bytes = cache.values().map(|(_, r)| r.body.len()).sum::<usize>();
        while cache.len() >= TOPE_CACHE
            || bytes.saturating_add(response.body.len()) > TOPE_CACHE_BYTES
        {
            let Some(vieja) = cache
                .iter()
                .min_by_key(|(_, (caduca, _))| *caduca)
                .map(|(clave, _)| clave.clone())
            else {
                break;
            };
            if let Some((_, eliminada)) = cache.remove(&vieja) {
                bytes = bytes.saturating_sub(eliminada.body.len());
            }
        }
        if let Some((_, anterior)) = cache.remove(&clave) {
            bytes = bytes.saturating_sub(anterior.body.len());
        }
        if bytes.saturating_add(response.body.len()) > TOPE_CACHE_BYTES {
            return;
        }
        cache.insert(clave, (ahora + vida, response.clone()));
    }
}

fn clave_cache(pregunta: &Request) -> Option<String> {
    if pregunta.metodo != Method::Get || !pregunta.cacheable {
        return None;
    }
    let mut cabeceras = Vec::new();
    for (nombre, valor) in &pregunta.headers {
        let nombre = nombre.to_ascii_lowercase();
        match nombre.as_str() {
            "user-agent" | "accept" | "accept-language" => {
                cabeceras.push((nombre, valor.as_str()));
            }
            // Los validadores no cambian la consulta. Ignorarlos permite reutilizar un 200
            // compartido sin enviar una petición idéntica que solo pediría un 304.
            "if-none-match" | "if-modified-since" => {}
            _ => return None,
        }
    }
    cabeceras.sort_unstable();
    let url = reqwest::Url::parse(&pregunta.url).ok()?;
    if url.query_pairs().any(|(nombre, _)| {
        let nombre = nombre.to_ascii_lowercase();
        [
            "auth", "token", "key", "secret", "password", "session", "email",
        ]
        .iter()
        .any(|palabra| nombre.contains(palabra))
    }) {
        return None;
    }
    Some(format!(
        "{:?}|{}|{}|{cabeceras:?}",
        pregunta.metodo,
        pregunta.max_response_bytes.unwrap_or(TOPE_CUERPO),
        pregunta.url
    ))
}

fn respuesta_cacheable(response: &Response) -> bool {
    (200..500).contains(&response.status)
        && !is_retryable_status(response.status)
        && response.body.len() <= TOPE_CUERPO
        && response.header("set-cookie").is_none()
        && !super::challenge::detect_challenge(response)
        && espera_en_el_cuerpo(response).is_none()
}

/// Con quién comparte la cuenta lo que hay en `url`, y lo que se le respeta.
fn casa_de(url: &str) -> Option<(String, Limite)> {
    let url = reqwest::Url::parse(url).ok()?;
    let host = url.host_str()?.to_ascii_lowercase();
    let ruta = match url.query() {
        Some(pregunta) => format!("{}?{pregunta}", url.path()),
        None => url.path().to_owned(),
    };
    Some(match limites::de(&host, &ruta) {
        Some(limite) => (limite.casa.to_owned(), limite),
        None => (familia(&host), limites::SIN_PUBLICAR),
    })
}

/// Los de un mismo dominio son la misma casa.
fn familia(host: &str) -> String {
    // Fallback común para los dominios con subdominios de segundo nivel conocidos.
    let etiquetas: Vec<_> = host.split('.').collect();
    if etiquetas.len() >= 3
        && etiquetas.last().is_some_and(|etiqueta| etiqueta.len() == 2)
        && matches!(
            etiquetas[etiquetas.len() - 2],
            "ac" | "co" | "com" | "edu" | "gov" | "net" | "org"
        )
    {
        format!(
            "{}.{}.{}",
            etiquetas[etiquetas.len() - 3],
            etiquetas[etiquetas.len() - 2],
            etiquetas[etiquetas.len() - 1]
        )
    } else if etiquetas.len() >= 2 {
        format!(
            "{}.{}",
            etiquetas[etiquetas.len() - 2],
            etiquetas[etiquetas.len() - 1]
        )
    } else {
        host.to_owned()
    }
}

/// Un transporte que serializa todo lo que llega a la misma casa y obedece sus pausas.
pub struct PorTurno {
    red: Arc<dyn HttpTransport>,
    turnos: Arc<Turnos>,
}

impl PorTurno {
    /// Pone en fila lo que sale por `red`.
    #[must_use]
    pub fn nuevo(red: Arc<dyn HttpTransport>, turnos: Arc<Turnos>) -> Self {
        Self { red, turnos }
    }

    async fn ejecutar(
        &self,
        pregunta: Request,
        sin_redirecciones: bool,
    ) -> Result<Response, TransportError> {
        let red = Arc::clone(&self.red);
        self.turnos
            .consultar(pregunta, move |pregunta| {
                let red = Arc::clone(&red);
                async move {
                    if sin_redirecciones {
                        red.get_no_redirect(pregunta).await
                    } else {
                        red.get(pregunta).await
                    }
                }
            })
            .await
    }
}

/// Lo que hay que esperar cuando lo dicen dentro de un HTTP 200: MediaWiki, que ahora no puede.
pub(super) fn espera_en_el_cuerpo(response: &Response) -> Option<Duration> {
    let cuerpo: serde_json::Value = serde_json::from_slice(&response.body).ok()?;
    let codigo = cuerpo["error"]["code"].as_str()?;
    if !matches!(codigo, "maxlag" | "ratelimited") && !codigo.starts_with("cirrussearch-too-busy") {
        return None;
    }
    Some(
        response
            .header("retry-after")
            .and_then(retry_after_delay)
            .unwrap_or(Duration::from_secs(5))
            .max(Duration::from_secs(5)),
    )
}

#[async_trait]
impl HttpTransport for PorTurno {
    async fn get(&self, pregunta: Request) -> Result<Response, TransportError> {
        self.ejecutar(pregunta, false).await
    }

    async fn get_no_redirect(&self, pregunta: Request) -> Result<Response, TransportError> {
        self.ejecutar(pregunta, true).await
    }

    async fn posponer(&self, url: &str, duracion: Duration) {
        self.turnos.posponer(url, duracion).await;
    }

    async fn resolver_y_verificar_publico(
        &self,
        host: &str,
        puerto: u16,
    ) -> Result<Option<SocketAddr>, TransportError> {
        self.red.resolver_y_verificar_publico(host, puerto).await
    }

    async fn lleva_a_un_bloqueo(&self, host: &str) -> bool {
        self.red.lleva_a_un_bloqueo(host).await
    }

    fn pin(&self, host: &str, ip: &str) {
        self.red.pin(host, ip);
    }
}

#[cfg(test)]
mod pruebas {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;

    /// Apunta cuántas preguntas ha tenido a la vez.
    #[derive(Default)]
    struct Lenta {
        ahora: AtomicUsize,
        maximo: AtomicUsize,
        llamadas: AtomicUsize,
    }

    #[async_trait]
    impl HttpTransport for Lenta {
        async fn get(&self, _: Request) -> Result<Response, TransportError> {
            self.llamadas.fetch_add(1, Ordering::SeqCst);
            let a_la_vez = self.ahora.fetch_add(1, Ordering::SeqCst) + 1;
            self.maximo.fetch_max(a_la_vez, Ordering::SeqCst);
            tokio::time::sleep(Duration::from_millis(20)).await;
            self.ahora.fetch_sub(1, Ordering::SeqCst);
            Ok(Response {
                status: 200,
                headers: Vec::new(),
                body: Vec::new(),
            })
        }

        async fn resolver_y_verificar_publico(
            &self,
            _: &str,
            _: u16,
        ) -> Result<Option<SocketAddr>, TransportError> {
            Err(TransportError::Other("es una dirección local".to_owned()))
        }
    }

    async fn tres_a(urls: [&str; 3]) -> (usize, usize, Duration) {
        let red = Arc::new(Lenta::default());
        let turnos = Arc::new(Turnos::default());
        let uno = PorTurno::nuevo(red.clone(), turnos.clone());
        let otro = PorTurno::nuevo(red.clone(), turnos);
        let preguntas = urls.map(|url| Request::get(url.to_owned(), Vec::new()));
        let antes = Instant::now();
        let [a, b, c] = preguntas;
        let (a, b, c) = tokio::join!(uno.get(a), otro.get(b), uno.get(c));
        assert!(a.is_ok() && b.is_ok() && c.is_ok());
        (
            red.maximo.load(Ordering::SeqCst),
            red.llamadas.load(Ordering::SeqCst),
            antes.elapsed(),
        )
    }

    #[tokio::test]
    async fn wikimedia_y_la_misma_casa_no_aceptan_peticiones_en_paralelo() {
        let (maximo, llamadas, duracion) = tres_a([
            "https://commons.wikimedia.org/w/api.php?action=query&titles=uno",
            "https://es.wikipedia.org/w/api.php?action=query&titles=dos",
            "https://www.wikidata.org/w/api.php?action=query&titles=tres",
        ])
        .await;
        assert_eq!(maximo, 1);
        assert_eq!(llamadas, 3);
        // Tres preguntas, dos esperas.
        let (_, limite) = casa_de("https://es.wikipedia.org/w/api.php").expect("es suya");
        assert!(duracion >= limite.entre * 2, "{duracion:?}");
    }

    #[tokio::test]
    async fn la_misma_lectura_se_reutiliza_entre_transportes() {
        let red = Arc::new(Lenta::default());
        let turnos = Arc::new(Turnos::default());
        let una = PorTurno::nuevo(red.clone(), turnos.clone());
        let otra = PorTurno::nuevo(red.clone(), turnos);
        let respuesta = una
            .get(Request::get(
                "https://api.example.test/search?q=igual",
                vec![],
            ))
            .await
            .expect("primera");
        let repetida = otra
            .get(Request::get(
                "https://api.example.test/search?q=igual",
                vec![],
            ))
            .await
            .expect("memoria compartida");
        assert_eq!(respuesta, repetida);
        assert_eq!(red.llamadas.load(Ordering::SeqCst), 1);
    }

    #[derive(Default)]
    struct NoExiste(AtomicUsize);

    #[async_trait]
    impl HttpTransport for NoExiste {
        async fn get(&self, _: Request) -> Result<Response, TransportError> {
            self.0.fetch_add(1, Ordering::SeqCst);
            Ok(Response {
                status: 404,
                headers: Vec::new(),
                body: b"no existe".to_vec(),
            })
        }

        async fn resolver_y_verificar_publico(
            &self,
            _: &str,
            _: u16,
        ) -> Result<Option<SocketAddr>, TransportError> {
            Ok(None)
        }
    }

    /// Ni en la dirección ni en lo que se manda dentro. Lo que se dice no lo repite.
    #[tokio::test]
    async fn lo_vetado_no_sale_del_mac() {
        let red = Arc::new(Lenta::default());
        let puerta = PorTurno::nuevo(red.clone(), Arc::new(Turnos::default()));
        let vetado = format!("{}{}%20{}yo", "po", "rn", 3 * 4);
        let url = format!("https://api.example.test/search?q={vetado}");
        let cuerpo = format!("{{\"q\":\"{vetado}\"}}");
        let en_la_url = Request::get(url, Vec::new());
        let dentro = Request::post("https://api.example.test/search", cuerpo, Vec::new());
        for pregunta in [en_la_url, dentro] {
            let dicho = puerta.get(pregunta).await.map(|r| r.status);
            assert_eq!(dicho.map_err(|e| e.to_string()), Err(veto::NO.to_owned()));
        }
        assert_eq!(red.llamadas.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn una_respuesta_permanente_tambien_se_reutiliza_en_la_memoria() {
        let red = Arc::new(NoExiste::default());
        let turnos = Arc::new(Turnos::default());
        let una = PorTurno::nuevo(red.clone(), turnos.clone());
        let otra = PorTurno::nuevo(red.clone(), turnos);
        let pregunta = Request::get("https://api.example.test/missing", Vec::new());

        assert_eq!(una.get(pregunta.clone()).await.unwrap().status, 404);
        assert_eq!(otra.get(pregunta).await.unwrap().status, 404);
        assert_eq!(red.0.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn las_api_directas_comparten_memoria_con_las_fuentes() {
        let red = Arc::new(Lenta::default());
        let turnos = Arc::new(Turnos::default());
        let pregunta = Request::get("https://api.example.test/search?q=igual", Vec::new());
        let api = Arc::clone(&red);
        let respuesta_api = turnos
            .consultar(pregunta.clone(), move |pregunta| {
                let api = Arc::clone(&api);
                async move { api.get(pregunta).await }
            })
            .await
            .expect("consulta de API");
        let fuentes = PorTurno::nuevo(red.clone(), turnos);
        let respuesta_fuente = fuentes.get(pregunta).await.expect("consulta de fuente");

        assert_eq!(respuesta_fuente, respuesta_api);
        assert_eq!(red.llamadas.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn una_lectura_vence_al_caducar_su_memoria() {
        let turnos = Turnos::default();
        let respuesta = Response {
            status: 200,
            headers: Vec::new(),
            body: b"lectura".to_vec(),
        };
        turnos
            .cache
            .lock()
            .unwrap()
            .insert("fuente".to_owned(), (Instant::now(), respuesta));

        assert!(turnos.buscar_cache("fuente").is_none());
    }

    #[test]
    fn un_limite_de_respuesta_distinto_no_reutiliza_un_cuerpo_truncado() {
        let corta = Request::get("https://api.example.test/search?q=igual", Vec::new())
            .with_max_response_bytes(8);
        let larga = Request::get("https://api.example.test/search?q=igual", Vec::new())
            .with_max_response_bytes(128);
        assert_ne!(clave_cache(&corta), clave_cache(&larga));
    }

    #[derive(Default)]
    struct PideCalma(AtomicUsize);

    #[async_trait]
    impl HttpTransport for PideCalma {
        async fn get(&self, _: Request) -> Result<Response, TransportError> {
            let intento = self.0.fetch_add(1, Ordering::SeqCst);
            Ok(Response {
                status: if intento == 0 { 429 } else { 200 },
                headers: if intento == 0 {
                    vec![("Retry-After".to_owned(), "0".to_owned())]
                } else {
                    Vec::new()
                },
                body: Vec::new(),
            })
        }

        async fn resolver_y_verificar_publico(
            &self,
            _: &str,
            _: u16,
        ) -> Result<Option<SocketAddr>, TransportError> {
            Ok(None)
        }
    }

    #[tokio::test]
    async fn una_peticion_directa_reintenta_429_tras_retry_after() {
        let red = Arc::new(PideCalma::default());
        let turno = PorTurno::nuevo(red.clone(), Arc::default());
        let inicio = Instant::now();
        let respuesta = turno
            .get(Request::get("https://example.test/search", Vec::new()))
            .await
            .expect("segundo intento");
        assert_eq!(respuesta.status, 200);
        assert_eq!(red.0.load(Ordering::SeqCst), 2);
        assert!(inicio.elapsed() >= limites::SIN_PUBLICAR.entre);
    }

    #[test]
    fn a_quien_no_dice_cuanto_se_le_espera_cada_vez_mas() {
        let con = |status, cabeceras: &[(&str, &str)]| Response {
            status,
            headers: cabeceras
                .iter()
                .map(|(n, v)| ((*n).to_owned(), (*v).to_owned()))
                .collect(),
            body: Vec::new(),
        };
        let mut casa = RitmoCasa::default();
        let mut espera = |r: &Response| casa.calma(r).map(|d| d.as_secs());
        let calla = con(429, &[]);
        let primeras: Vec<_> = (0..4).map(|_| espera(&calla)).collect();
        assert_eq!(primeras, [Some(5), Some(10), Some(20), Some(40)]);
        // Si lo dice, manda lo que diga.
        assert_eq!(espera(&con(429, &[("Retry-After", "7")])), Some(7));
        assert_eq!(espera(&con(503, &[])), None);
        for _ in 0..40 {
            espera(&calla);
        }
        assert_eq!(espera(&calla), Some(300));
        // En cuanto contesta, se empieza de nuevo.
        assert_eq!(espera(&con(200, &[])), None);
        assert_eq!(espera(&calla), Some(5));
    }

    #[derive(Default)]
    struct PideCalma5xx(AtomicUsize);

    #[async_trait]
    impl HttpTransport for PideCalma5xx {
        async fn get(&self, _: Request) -> Result<Response, TransportError> {
            let intento = self.0.fetch_add(1, Ordering::SeqCst);
            Ok(Response {
                status: if intento == 0 { 503 } else { 200 },
                headers: if intento == 0 {
                    vec![("Retry-After".to_owned(), "0".to_owned())]
                } else {
                    Vec::new()
                },
                body: Vec::new(),
            })
        }

        async fn resolver_y_verificar_publico(
            &self,
            _: &str,
            _: u16,
        ) -> Result<Option<SocketAddr>, TransportError> {
            Ok(None)
        }
    }

    #[tokio::test]
    async fn peticion_directa_reintenta_5xx_si_el_servidor_da_retry_after() {
        let red = Arc::new(PideCalma5xx::default());
        let turno = PorTurno::nuevo(red.clone(), Arc::default());
        let respuesta = turno
            .get(Request::get("https://example.test/search", Vec::new()))
            .await
            .expect("segundo intento");

        assert_eq!(respuesta.status, 200);
        assert_eq!(red.0.load(Ordering::SeqCst), 2);
    }

    #[derive(Default)]
    struct MaxlagLargo(AtomicUsize);

    #[async_trait]
    impl HttpTransport for MaxlagLargo {
        async fn get(&self, _: Request) -> Result<Response, TransportError> {
            self.0.fetch_add(1, Ordering::SeqCst);
            Ok(Response {
                status: 200,
                headers: vec![("Retry-After".to_owned(), "60".to_owned())],
                body: br#"{"error":{"code":"maxlag"}}"#.to_vec(),
            })
        }

        async fn resolver_y_verificar_publico(
            &self,
            _: &str,
            _: u16,
        ) -> Result<Option<SocketAddr>, TransportError> {
            Ok(None)
        }
    }

    #[tokio::test]
    async fn maxlag_largo_pausa_la_casa_sin_retener_la_busqueda() {
        let red = Arc::new(MaxlagLargo::default());
        let turnos = Arc::new(Turnos::default());
        let turno = PorTurno::nuevo(red.clone(), turnos.clone());
        let error = tokio::time::timeout(
            Duration::from_secs(1),
            turno.get(Request::get(
                "https://api.wikidata.org/w/api.php",
                Vec::new(),
            )),
        )
        .await
        .expect("maxlag largo no debe retener la búsqueda")
        .expect_err("maxlag agotado no puede parecer una búsqueda vacía");
        assert_eq!(error, TransportError::Espera(Duration::from_secs(60)));
        assert_eq!(red.0.load(Ordering::SeqCst), 1);
        assert!(
            turnos
                .casa("wikimedia".to_owned())
                .lock()
                .await
                .siguiente
                .is_some_and(|siguiente| siguiente > Instant::now())
        );
    }

    /// Las que caben, sin esperar más que su ritmo; la que ya no cabe se sabe al momento, y a las demás casas ni les va.
    #[tokio::test(start_paused = true)]
    async fn al_gastar_la_cuota_se_dice_enseguida_y_vuelve_sola() {
        let red = Arc::new(Lenta::default());
        let puerta = PorTurno::nuevo(red.clone(), Arc::default());
        let pide = |url: String| puerta.get(Request::get(url, Vec::new()));
        for i in 0..9 {
            let url = format!("https://api.github.com/search/repositories?q={i}");
            assert!(pide(url).await.is_ok(), "la {i} cabe");
        }
        let otra = || pide("https://api.github.com/search/repositories?q=otra".to_owned());
        let Err(TransportError::Espera(falta)) = otra().await else {
            panic!("la décima no cabe en este minuto");
        };
        assert!(
            falta > PACIENCIA && falta <= Duration::from_secs(60),
            "{falta:?}"
        );
        assert_eq!(red.llamadas.load(Ordering::SeqCst), 9, "no ha salido");
        assert!(
            pide("https://api.github.com/repos/a/b".to_owned())
                .await
                .is_ok()
        );
        assert!(
            pide("https://gitlab.com/api/v4/projects".to_owned())
                .await
                .is_ok()
        );
    }

    /// Dice en cada respuesta las que quedan, como GitHub.
    struct ConCuenta(u64);

    #[async_trait]
    impl HttpTransport for ConCuenta {
        async fn get(&self, _: Request) -> Result<Response, TransportError> {
            Ok(Response {
                status: 200,
                headers: vec![
                    ("X-RateLimit-Remaining".to_owned(), self.0.to_string()),
                    ("X-RateLimit-Reset".to_owned(), "1800".to_owned()),
                ],
                body: Vec::new(),
            })
        }

        async fn resolver_y_verificar_publico(
            &self,
            _: &str,
            _: u16,
        ) -> Result<Option<SocketAddr>, TransportError> {
            Ok(None)
        }
    }

    /// Quien pregunta por adelantado tiene que saber cuánto dejaría a los demás.
    #[tokio::test(start_paused = true)]
    async fn se_sabe_cuantas_preguntas_sobran() {
        const FICHA: &str = "https://api.github.com/repos/a/b";
        let pide = async |turnos: &Arc<Turnos>, red: Arc<dyn HttpTransport>, url: String| {
            let puerta = PorTurno::nuevo(red, turnos.clone());
            puerta
                .get(Request::get(url, Vec::new()))
                .await
                .expect("cabe");
        };
        let turnos = Arc::new(Turnos::default());
        assert_eq!(turnos.sobran(FICHA), Some(55));
        assert_eq!(turnos.sobran("https://example.test/"), None, "sin tope");
        for i in 0..5 {
            pide(&turnos, Arc::new(Lenta::default()), format!("{FICHA}{i}")).await;
        }
        assert_eq!(turnos.sobran(FICHA), Some(50));
        // Buscar en GitHub lleva su cuenta; en GitLab, la misma.
        let busca = "https://api.github.com/search/repositories?q=a".to_owned();
        pide(&turnos, Arc::new(Lenta::default()), busca).await;
        assert_eq!(turnos.sobran(FICHA), Some(50));
        let busca = "https://gitlab.com/api/v4/projects?search=a".to_owned();
        pide(&turnos, Arc::new(Lenta::default()), busca).await;
        assert_eq!(
            turnos.sobran("https://gitlab.com/api/v4/projects/7/releases"),
            Some(54)
        );
        // Otro programa ha gastado casi todas: manda lo que dice GitHub, hasta que las repone.
        pide(&turnos, Arc::new(ConCuenta(3)), format!("{FICHA}-otra")).await;
        assert_eq!(turnos.sobran(FICHA), Some(3));
        turnos.posponer(FICHA, Duration::from_secs(600)).await;
        assert_eq!(turnos.sobran(FICHA), Some(0));
        tokio::time::advance(Duration::from_secs(3_700)).await;
        assert_eq!(turnos.sobran(FICHA), Some(55));
        // Con alguien en la fila, primero él.
        let casa = turnos.casa("github-api".to_owned());
        let _suyo = casa.lock().await;
        assert_eq!(turnos.sobran(FICHA), Some(0));
    }

    /// Lleva la cuenta como la llevaría el servicio: cuándo le llega cada pregunta.
    #[derive(Default)]
    struct Estricto(Mutex<Vec<Instant>>);

    impl Estricto {
        /// Cuántas le han llegado, como mucho, en cualquier rato de ese largo.
        fn mas_seguidas(&self, en: Duration) -> usize {
            let cuando = self.0.lock().expect("nadie se cae con ella");
            let caben = |i: usize| {
                cuando[i..]
                    .iter()
                    .take_while(|t| **t < cuando[i] + en)
                    .count()
            };
            (0..cuando.len()).map(caben).max().unwrap_or(0)
        }
    }

    #[async_trait]
    impl HttpTransport for Estricto {
        async fn get(&self, _: Request) -> Result<Response, TransportError> {
            self.0
                .lock()
                .expect("nadie se cae con ella")
                .push(Instant::now());
            Ok(Response {
                status: 200,
                headers: Vec::new(),
                body: Vec::new(),
            })
        }

        async fn resolver_y_verificar_publico(
            &self,
            _: &str,
            _: u16,
        ) -> Result<Option<SocketAddr>, TransportError> {
            Ok(None)
        }
    }

    /// Pregunta sin descanso durante dos veces y pico lo que dura la cuota, con el reloj parado: tarda lo que tarda en
    /// contar.
    async fn insistir(puerta: &PorTurno, url: &str, en: Duration) {
        let fin = Instant::now() + en * 2 + en / 4;
        for i in 0_u32.. {
            // Distinta cada vez: la misma se contestaría de memoria.
            let junta = if url.contains('?') { '&' } else { '?' };
            let otra = Request::get(format!("{url}{junta}vuelta={i}"), Vec::new());
            if let Err(TransportError::Espera(falta)) = puerta.get(otra).await {
                tokio::time::sleep(falta).await;
            }
            if Instant::now() >= fin {
                return;
            }
        }
    }

    /// La búsqueda corregida va detrás de la escrita sin esperar, y en un minuto no salen más que de una en una.
    #[tokio::test(start_paused = true)]
    async fn la_segunda_no_espera_y_a_la_larga_van_igual_de_espaciadas() {
        let red = Arc::new(Estricto::default());
        let puerta = PorTurno::nuevo(red.clone(), Arc::default());
        let url = "https://una.example/buscar";
        let antes = Instant::now();
        for q in ["audacty", "audacity"] {
            let pide = Request::get(format!("{url}?q={q}"), Vec::new());
            assert!(puerta.get(pide).await.is_ok());
        }
        assert!(antes.elapsed() < Duration::from_millis(100));
        insistir(&puerta, url, limites::MINUTO).await;
        // Una cada dos segundos, y la que se adelanta.
        assert!(red.mas_seguidas(limites::MINUTO) <= 31);
        assert!(red.mas_seguidas(Duration::from_secs(2)) <= 2);
        // Si pide calma, se le da entera, aunque hiciera rato que no se le preguntaba.
        tokio::time::sleep(limites::MINUTO).await;
        puerta.posponer(url, Duration::from_secs(5)).await;
        let antes = Instant::now();
        let otra = Request::get(format!("{url}?q=calma"), Vec::new());
        assert!(puerta.get(otra).await.is_ok());
        assert!(antes.elapsed() >= Duration::from_secs(5));
    }

    #[tokio::test(start_paused = true)]
    async fn ni_preguntando_sin_parar_se_pasa_del_limite_de_nadie() {
        for (host, ruta, cuantas, en) in limites::PUBLICADO {
            let red = Arc::new(Estricto::default());
            let puerta = PorTurno::nuevo(red.clone(), Arc::default());
            insistir(&puerta, &format!("https://{host}{ruta}"), en).await;
            let llegan = red.mas_seguidas(en);
            assert!(
                llegan as u128 <= cuantas,
                "{host}{ruta}: {llegan} y dejan {cuantas}"
            );
            // Tampoco se queda corto: preguntar la mitad de lo que dejan haría esperar para nada.
            if limites::de(host, ruta).is_some_and(|l| !l.topes.is_empty()) {
                assert!(
                    llegan as u128 * 3 >= cuantas,
                    "{host}{ruta}: solo {llegan} de {cuantas}"
                );
            }
        }
    }

    /// Gallica y Zenodo cuentan cada cosa y, además, todas juntas.
    #[tokio::test(start_paused = true)]
    async fn todo_junto_tampoco_pasa_del_limite_de_la_casa() {
        for (host, cuantas, en) in [
            ("gallica.bnf.fr", 150, limites::MINUTO),
            ("zenodo.org", 60, limites::MINUTO),
            ("zenodo.org", 2_000, limites::HORA),
        ] {
            let red = Arc::new(Estricto::default());
            let turnos = Arc::new(Turnos::default());
            let rutas = limites::PUBLICADO
                .iter()
                .filter(|(h, ..)| *h == host)
                .map(|(_, ruta, ..)| *ruta)
                .collect::<std::collections::BTreeSet<_>>();
            let mut todas = tokio::task::JoinSet::new();
            for ruta in rutas {
                let puerta = PorTurno::nuevo(red.clone(), turnos.clone());
                let url = format!("https://{host}{ruta}");
                todas.spawn(async move { insistir(&puerta, &url, en).await });
            }
            todas.join_all().await;
            let llegan = red.mas_seguidas(en);
            assert!(llegan <= cuantas, "{host}: {llegan} y dejan {cuantas}");
        }
    }

    /// Lo que dice un servicio de lo que queda manda sobre nuestra cuenta: la conexión la usan más programas.
    #[tokio::test]
    async fn si_dice_que_no_quedan_no_se_le_pregunta_otra_vez() {
        struct SinNada(AtomicUsize);
        #[async_trait]
        impl HttpTransport for SinNada {
            async fn get(&self, _: Request) -> Result<Response, TransportError> {
                self.0.fetch_add(1, Ordering::SeqCst);
                Ok(Response {
                    status: 403,
                    headers: vec![
                        ("X-RateLimit-Remaining".to_owned(), "0".to_owned()),
                        ("X-RateLimit-Reset".to_owned(), "1800".to_owned()),
                    ],
                    body: Vec::new(),
                })
            }

            async fn resolver_y_verificar_publico(
                &self,
                _: &str,
                _: u16,
            ) -> Result<Option<SocketAddr>, TransportError> {
                Ok(None)
            }
        }
        let red = Arc::new(SinNada(AtomicUsize::new(0)));
        let puerta = PorTurno::nuevo(red.clone(), Arc::default());
        let pide = |ruta: &str| {
            puerta.get(Request::get(
                format!("https://api.github.com{ruta}"),
                Vec::new(),
            ))
        };
        assert_eq!(pide("/repos/a/b").await.expect("contesta").status, 403);
        let falta = pide("/repos/a/c").await.expect_err("no se le pregunta");
        assert!(
            matches!(falta, TransportError::Espera(f) if f > Duration::from_secs(1_700)),
            "{falta:?}"
        );
        assert_eq!(red.0.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn agrupa_las_casas_que_comparten_infraestructura() {
        let casa = |url: &str| casa_de(url).map(|(nombre, _)| nombre);
        assert_eq!(
            casa("https://commons.wikimedia.org/w/api.php"),
            casa("https://www.wikidata.org/w/api.php")
        );
        assert_eq!(
            casa("https://una.example.org/a").as_deref(),
            Some("example.org")
        );
        assert_eq!(casa("no es una dirección"), None);
        assert_eq!(familia("search.example.co.uk"), "example.co.uk");
    }

    #[test]
    fn no_guarda_claves_personales_y_normaliza_validadores_condicionales() {
        let clave = Request::get(
            "https://example.test/search?q=igual",
            vec![("Authorization".to_owned(), "secreto-de-prueba".to_owned())],
        );
        assert!(clave_cache(&clave).is_none());
        let condicional = Request::get(
            "https://example.test/search?q=igual",
            vec![("If-None-Match".to_owned(), "\"v1\"".to_owned())],
        );
        assert_eq!(
            clave_cache(&condicional),
            clave_cache(&Request::get("https://example.test/search?q=igual", vec![],))
        );
        assert!(
            clave_cache(&Request::get(
                "https://example.test/search?api_key=no",
                vec![]
            ))
            .is_none()
        );
    }

    #[tokio::test]
    async fn retry_after_se_comparte_con_otro_transporte() {
        let turnos = Arc::new(Turnos::default());
        turnos
            .posponer("https://www.wikidata.org/w/api.php", Duration::from_secs(3))
            .await;
        assert!(
            turnos
                .casa("wikimedia".to_owned())
                .lock()
                .await
                .siguiente
                .is_some_and(|siguiente| siguiente > Instant::now())
        );
    }

    #[tokio::test]
    async fn no_se_salta_la_comprobacion_de_direcciones() {
        let red = PorTurno::nuevo(Arc::new(Lenta::default()), Arc::default());
        assert!(
            red.resolver_y_verificar_publico("router.local", 80)
                .await
                .is_err()
        );
    }
}
