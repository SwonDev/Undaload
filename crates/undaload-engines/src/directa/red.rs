//! Red segura para descargas directas: HTTPS, SSRF, redirecciones, interfaz VPN y límite global.

use std::collections::HashMap;
use std::net::SocketAddr;
use std::num::NonZeroU32;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use reqwest::header::{
    ACCEPT_ENCODING, AUTHORIZATION, COOKIE, IF_RANGE, LOCATION, RANGE, RETRY_AFTER,
};
use reqwest::redirect::Policy;
use reqwest::{ClientBuilder, StatusCode, Url};
use undaload_sources::cuentas::{Clave, Cuentas, Falta, Que, Sitio};
use undaload_sources::net::client::{FUERA_DE_SU_WEB, sale_de_su_web};
use undaload_sources::net::{Method, Request, Response, TransportError, ip_es_local, url_es_local};

use crate::Result;
use crate::enlaces::{self, FalloEnlace};
use crate::por_tor::{self, TOR};
use crate::salud::se_arregla_esperando;

use super::acceso::{self, Credencial, DE_ARCHIVOS_CIFRADOS, con_credencial, puerto_de};
use super::de_archivos;
use super::mega;
use super::relevo::{motivo_perdido, rechazo};
use super::respuesta::{
    MetadatosRespuesta, enlace_perdido, if_range_fuerte, respuesta_completa_valida,
};
use super::rutas::{dividir_extension, nombre_desde_url};
use super::{
    Directas, ErrorIntento, MAX_REDIRECCIONES, PAGINAS, Sondeo, UMBRAL_PARTES_BYTES, bloquear,
};

/// Tope de lo que contesta la API de un alojamiento.
const MAX_RESPUESTA_API: usize = 8 * 1024 * 1024;

/// Timeout de conexión/lectura por petición HTTP.
pub(super) const TIMEOUT_CONEXION: Duration = Duration::from_secs(30);

/// Política de red (producción exige HTTPS e IP públicas con DNS fijado; las pruebas pueden
/// inyectar una política que permita `http://127.0.0.1` contra un servidor local).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct PoliticaRed {
    permitir_http_local: bool,
    /// Admite `http://` hacia direcciones públicas, además de `https://`.
    permitir_http: bool,
    /// Y `ftp://`, que tampoco cifra.
    permitir_ftp: bool,
    /// Y una carpeta de este Mac, que la persona ha añadido como fuente.
    permitir_carpeta: bool,
    /// Que el servidor de este equipo tampoco valga sin cifrar si no se acepta, como los de fuera. Solo en pruebas.
    local_con_permiso: bool,
    /// Va por Tor: solo lo cifrado y los servicios de Tor, haya aceptado lo que haya aceptado.
    por_tor: bool,
    /// Umbral mínimo en bytes para dividir una descarga en partes.
    pub(super) umbral_partes: u64,
}

impl PoliticaRed {
    pub(crate) const PRODUCCION: Self = Self {
        permitir_http_local: false,
        permitir_http: false,
        permitir_ftp: false,
        permitir_carpeta: false,
        local_con_permiso: false,
        por_tor: false,
        umbral_partes: UMBRAL_PARTES_BYTES,
    };

    #[cfg(test)]
    pub(crate) const PRUEBAS_LOCAL: Self = Self {
        permitir_http_local: true,
        permitir_http: false,
        permitir_ftp: false,
        permitir_carpeta: false,
        local_con_permiso: false,
        por_tor: false,
        umbral_partes: UMBRAL_PARTES_BYTES,
    };

    /// La de la app, salvo que una prueba que la recorre entera haga de servidor.
    pub(crate) fn de_la_app() -> Self {
        Self {
            permitir_http_local: undaload_sistema::desarrollo::admite_servidores_de_aqui(),
            ..Self::PRODUCCION
        }
    }

    #[cfg(test)]
    pub(crate) const fn con_umbral_partes(self, umbral_partes: u64) -> Self {
        Self {
            umbral_partes,
            ..self
        }
    }

    #[cfg(test)]
    pub(super) const fn pidiendo_permiso(self) -> Self {
        Self {
            local_con_permiso: true,
            ..self
        }
    }

    /// La misma política, admitiendo también páginas sin cifrar.
    pub(crate) const fn con_http(self) -> Self {
        Self {
            permitir_http: true,
            ..self
        }
    }

    /// La misma política, para una descarga que la persona ha aceptado sin cifrar.
    pub(super) const fn en_claro(self) -> Self {
        Self {
            permitir_ftp: true,
            ..self.con_http()
        }
    }

    /// La misma, para un servidor de su red o de su Mac que la persona ha escrito.
    const fn en_su_casa(self) -> Self {
        Self {
            permitir_http_local: true,
            local_con_permiso: false,
            ..self.en_claro()
        }
    }

    /// La misma, para lo que va por Tor.
    pub(crate) const fn por_tor(self) -> Self {
        Self {
            permitir_http: false,
            permitir_ftp: false,
            permitir_carpeta: false,
            por_tor: true,
            ..self
        }
    }

    /// ¿Es el servidor de este equipo, en una prueba que lo permite?
    pub(crate) fn es_servidor_de_pruebas(self, servidor: &str) -> bool {
        // El de la máquina virtual con la que mide `scripts/banco/lejos.py`.
        #[cfg(test)]
        if std::env::var("UNDALOAD_BANCO_SERVIDOR").is_ok_and(|s| s == servidor) {
            return true;
        }
        self.permitir_http_local && matches!(servidor, "127.0.0.1" | "::1" | "localhost")
    }
}

/// Los clientes HTTP, por servidor, puerto e interfaz. Cada uno lleva fijada la dirección que se comprobó,
/// y así pedir otra cosa al mismo servidor no abre otra conexión.
pub(super) struct Clientes {
    abiertos: Mutex<HashMap<DeQuien, (Instant, reqwest::Client)>>,
    /// Con HTTP/2 todo lo que se pida a la vez va por una sola conexión. Para muchos archivos pequeños es
    /// lo mejor; las partes de uno grande quieren cada una la suya.
    una_por_peticion: bool,
}

type DeQuien = (String, u16, Option<String>);

/// Lo que vale una dirección comprobada antes de volver a preguntar por ella.
const VALE: Duration = Duration::from_secs(60);
/// Lo que se guarda una conexión sin usarla: más, y el servidor la habrá cerrado.
const SIN_USAR: Duration = Duration::from_secs(20);
/// Lo que puede mandar un servidor por HTTP/2 sin esperar a que se le confirme, en cada archivo y entre
/// todos. Con los 2 MiB que trae la biblioteca, a 100 ms no se pasa de 20 MB/s.
const VENTANA: u32 = 8 << 20;
const VENTANA_DE_TODOS: u32 = 16 << 20;

impl Clientes {
    /// Para lo que se pide suelto.
    pub(super) fn comunes() -> Self {
        Self {
            abiertos: Mutex::default(),
            una_por_peticion: false,
        }
    }

    /// Para una parte de un archivo.
    pub(super) fn de_una_parte() -> Self {
        Self {
            abiertos: Mutex::default(),
            una_por_peticion: true,
        }
    }

    fn el_de(&self, quien: &DeQuien) -> Option<reqwest::Client> {
        let mut abiertos = bloquear(&self.abiertos);
        abiertos.retain(|_, (desde, _)| desde.elapsed() < VALE);
        abiertos.get(quien).map(|(_, cliente)| cliente.clone())
    }

    /// Si entre tanto lo ha abierto otra descarga, el suyo: ya tiene conexiones.
    fn guardar(&self, quien: DeQuien, cliente: reqwest::Client) -> reqwest::Client {
        bloquear(&self.abiertos)
            .entry(quien)
            .or_insert((Instant::now(), cliente))
            .1
            .clone()
    }

    /// Con otra red, las conexiones de antes no sirven.
    pub(super) fn olvidar(&self) {
        bloquear(&self.abiertos).clear();
    }
}

/// Limitador de velocidad de bajada, común a todas las conexiones que lo usan: cada trozo se apunta
/// detrás de los anteriores, sean de quien sean, y pasa cuando el límite ha dado para él. Se lleva en
/// bytes y no en tiempo para que cambiar el límite no perdone lo que quedaba por esperar.
pub(crate) struct LimitadorBajada {
    apuntado: f64,
    servido: f64,
    visto: Instant,
    limite: Option<NonZeroU32>,
}

/// Lo que se puede adelantar tras un rato sin bajar nada.
const ADELANTO: Duration = Duration::from_millis(250);

impl LimitadorBajada {
    pub(crate) fn nuevo() -> Self {
        Self {
            apuntado: 0.0,
            servido: 0.0,
            visto: Instant::now(),
            limite: None,
        }
    }

    /// Cuenta lo que ha dado el límite puesto hasta `ahora`, y sigue con `limite`.
    fn poner_al_dia(&mut self, limite: Option<NonZeroU32>, ahora: Instant) {
        if let Some(puesto) = self.limite {
            let ritmo = f64::from(puesto.get());
            let pasado = ahora.saturating_duration_since(self.visto).as_secs_f64();
            self.servido =
                (self.servido + ritmo * pasado).min(self.apuntado + ritmo * ADELANTO.as_secs_f64());
        }
        if limite.is_none() {
            self.servido = self.apuntado;
        }
        self.limite = limite;
        self.visto = ahora;
    }

    /// Apunta `bytes` recibidos y da su puesto en la cola.
    fn apuntar(&mut self, bytes: u64, limite: Option<NonZeroU32>, ahora: Instant) -> f64 {
        self.poner_al_dia(limite, ahora);
        self.apuntado += bytes as f64;
        self.apuntado
    }

    /// Lo que le falta a ese puesto con el límite de ahora.
    fn falta(&mut self, puesto: f64, limite: Option<NonZeroU32>, ahora: Instant) -> Duration {
        self.poner_al_dia(limite, ahora);
        limite.map_or(Duration::ZERO, |l| {
            Duration::from_secs_f64((puesto - self.servido).max(0.0) / f64::from(l.get()))
        })
    }
}

/// Espera lo que toque después de recibir `bytes`. Si entre tanto cambia el límite, lo que quede se
/// espera con el nuevo. Dice si ha hecho falta esperar.
pub(crate) async fn esperar_turno(
    limitador: &Mutex<LimitadorBajada>,
    bytes: u64,
    limite: impl Fn() -> Option<NonZeroU32>,
) -> bool {
    const VUELTA: Duration = Duration::from_millis(500);
    /// Menos que esto no lo mide el reloj de las esperas.
    const NADA: Duration = Duration::from_millis(1);
    let puesto = bloquear(limitador).apuntar(bytes, limite(), Instant::now());
    let mut espera = false;
    loop {
        let falta = bloquear(limitador).falta(puesto, limite(), Instant::now());
        if falta < NADA {
            return espera;
        }
        espera = true;
        tokio::time::sleep(falta.min(VUELTA)).await;
    }
}

pub(super) fn validar_url_inicial(url: &str, politica: PoliticaRed) -> Result<()> {
    validar_y_parsear_url(url, politica)
        .map(|_| ())
        .map_err(Into::into)
}

pub(crate) fn validar_y_parsear_url(
    url: &str,
    politica: PoliticaRed,
) -> std::result::Result<(String, u16, Url), String> {
    let limpia = url.trim();
    if limpia.is_empty() || limpia.bytes().any(|b| b <= b' ' || b == 0x7f) {
        return Err("la dirección de la descarga no vale".to_owned());
    }
    let parsed = Url::parse(limpia)
        .map_err(|e| format!("la dirección no vale: {}", crate::fallos::causa(&e)))?;
    let esquema = parsed.scheme();
    if esquema == "file" && politica.permitir_carpeta {
        return Ok((String::new(), 0, parsed));
    }
    if esquema == "file" {
        return Err("esa carpeta no es una de tus fuentes".to_owned());
    }
    let es_local = url_es_local(limpia);
    let http_permitido = politica.permitir_http
        || (politica.permitir_http_local && es_local && !politica.local_con_permiso);
    let ftp_permitido = esquema == "ftp" && politica.permitir_ftp;
    if politica.por_tor && DE_ARCHIVOS_CIFRADOS.contains(&esquema) {
        return Err("en un servidor de archivos no se entra por Tor".to_owned());
    }
    if politica.por_tor && esquema != "https" {
        let de_tor = parsed.host_str().is_some_and(por_tor::es_onion);
        if esquema != "http" || !(de_tor || http_permitido) {
            return Err(por_tor::NO_CIFRA.to_owned());
        }
    } else if esquema != "https"
        && !(esquema == "http" && http_permitido)
        && !ftp_permitido
        && !DE_ARCHIVOS_CIFRADOS.contains(&esquema)
    {
        return Err(if politica.permitir_http {
            "solo se admiten direcciones http y https".to_owned()
        } else {
            SIN_CIFRAR.to_owned()
        });
    }
    if es_local && !politica.permitir_http_local {
        return Err(
            "esa dirección lleva a una red local o privada, y por seguridad no se abre".to_owned(),
        );
    }
    let Some(host) = parsed.host_str() else {
        return Err("a la dirección le falta el servidor".to_owned());
    };
    let host_limpio = host
        .trim_start_matches('[')
        .trim_end_matches(']')
        .to_owned();
    let puerto = puerto_de(&parsed).unwrap_or(80);
    Ok((host_limpio, puerto, parsed))
}

/// Lo que se dice de una dirección sin cifrar que nadie ha aceptado.
pub const SIN_CIFRAR: &str =
    "esa web no cifra lo que manda, y hay que aceptarlo antes de descargar nada de ella";

/// Por dónde se llega a lo que hay en una dirección.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PorDonde {
    /// Por ella misma: ya va cifrada, o se ha aceptado que no.
    TalCual,
    /// No cifra, pero en esta otra está lo mismo y sí.
    Cifrada(String),
    /// Solo sin cifrar: antes de pedir nada tiene que decir que sí la persona.
    HayQuePreguntar,
}

/// Lo que se espera a la dirección cifrada: muchos servidores antiguos ni contestan.
pub(super) const ESPERA_CIFRADA: Duration = Duration::from_secs(8);

/// La misma dirección por `https`. La contraseña de un FTP no se le enseña a la web de ese equipo.
pub(super) fn direccion_cifrada(url: &str) -> Option<String> {
    let mut suya = Url::parse(url).ok()?;
    let de_ftp = suya.scheme() == "ftp";
    suya.set_scheme("https").ok()?;
    if de_ftp {
        suya.set_port(None).ok()?;
        suya.set_username("").ok()?;
        suya.set_password(None).ok()?;
    }
    Some(suya.into())
}

/// ¿Es lo que se pedía, y no una página de bienvenida o de «aquí no está»? Con nombre de archivo, tiene que serlo.
pub(super) fn es_lo_mismo(url: &str, hay: &Sondeo) -> bool {
    let de_archivo = || {
        nombre_desde_url(url).is_some_and(|n| {
            let extension = dividir_extension(&n).1.map(str::to_ascii_lowercase);
            extension.is_some_and(|e| !PAGINAS.contains(&e.as_str()))
        })
    };
    match hay {
        Sondeo::Archivo(_) => true,
        Sondeo::GoogleDriveSinAnalizar(_) => false,
        Sondeo::Pagina => !de_archivos(url) && !de_archivo(),
        Sondeo::Emisora(_) => true,
        Sondeo::ConPuerta | Sondeo::Rechazo(_) => false,
    }
}

/// ¿Va sin cifrar, y por eso hay que preguntar antes?
#[must_use]
pub fn va_en_claro(url: &str) -> bool {
    // Como lo lee quien conecta: «http:/sitio» y «ht\ntp://sitio» también son «http://sitio».
    if let Ok(leida) = reqwest::Url::parse(url) {
        return matches!(leida.scheme(), "http" | "ftp");
    }
    let url = url.trim_start();
    ["http://", "ftp://"].iter().any(|p| {
        url.get(..p.len())
            .is_some_and(|u| u.eq_ignore_ascii_case(p))
    })
}

pub(super) fn error_http_transitorio(resp: &reqwest::Response) -> ErrorIntento {
    let dicho = |nombre: &str| resp.headers().get(nombre).and_then(|v| v.to_str().ok());
    let espera =
        dicho(RETRY_AFTER.as_str()).and_then(undaload_sources::net::policy::retry_after_delay);
    // «Se ha pasado de lo que puede bajar». MEGA dice además cuántos segundos faltan.
    if resp.status().as_u16() == 509 {
        let falta = dicho("x-mega-time-left")
            .and_then(|segundos| segundos.trim().parse().ok())
            .map(Duration::from_secs);
        let sitio = match resp.url().host_str() {
            Some(host) if mega::es_suyo(host) => "MEGA",
            _ => "Ese sitio",
        };
        return mega::cupo_agotado(sitio, falta.or(espera));
    }
    ErrorIntento::Transitorio {
        motivo: format!(
            "el servidor ha contestado con un error {}",
            resp.status().as_u16()
        ),
        espera_sugerida: espera,
    }
}

/// Por qué no se ha podido pedir. Un certificado que no vale no se arregla esperando, y decir que el servidor no contesta
/// sería mentira.
fn no_se_ha_podido_pedir(error: &reqwest::Error) -> ErrorIntento {
    let mut todo = String::new();
    let mut causa: Option<&dyn std::error::Error> = Some(error);
    while let Some(e) = causa {
        let msg = e.to_string();
        todo.push_str(&msg.to_ascii_lowercase());
        todo.push(' ');
        causa = e.source();
    }
    match certificado_que_no_vale(&todo) {
        Some(motivo) => {
            let cual = error.url().and_then(Url::host_str).unwrap_or_default();
            ErrorIntento::FalloEspejo(crate::salud::del_certificado_de(motivo, cual))
        }
        None => ErrorIntento::Transitorio {
            motivo: format!("error de conexión: {}", crate::fallos::causa(error)),
            espera_sugerida: None,
        },
    }
}

/// Qué le pasa al certificado, si el fallo es de eso.
pub(super) fn certificado_que_no_vale(dicho: &str) -> Option<&'static str> {
    if !dicho.contains("certificate") {
        return None;
    }
    Some(if dicho.contains("not valid yet") {
        "El certificado de ese servidor aún no vale. Mira que la fecha de este Mac esté bien"
    } else if dicho.contains("expired") {
        "El certificado de ese servidor ha caducado: no se puede comprobar que sea él"
    } else {
        "El certificado de ese servidor no es de fiar: no se puede comprobar que sea él"
    })
}

/// ¿Puede ser que falte la cuenta?
fn pide_cuenta(status: StatusCode) -> bool {
    matches!(status.as_u16(), 401 | 403)
}

/// Lo que dice un sitio con cuentas cuando no da un archivo por no saber quién lo pide.
fn lo_que_falta(
    sitio: Sitio,
    resp: &reqwest::Response,
    con_clave: bool,
    cuentas: &Cuentas,
) -> Option<Falta> {
    let dicho = |nombre: &str| resp.headers().get(nombre).and_then(|v| v.to_str().ok());
    Falta::leer(
        sitio,
        resp.status().as_u16(),
        dicho("x-error-code"),
        dicho("x-error-message"),
        con_clave,
        callada(sitio, cuentas),
    )
}

/// ¿Hay cuenta, pero no se usa por la búsqueda privada?
fn callada(sitio: Sitio, cuentas: &Cuentas) -> bool {
    cuentas.calladas() && cuentas.conectadas().contains(&sitio)
}

/// Una web que cifra ha mandado a otra que no.
const BAJA_LA_GUARDIA: &str = "esa web manda el archivo desde otra que no cifra";

fn mismo_origen(a: &str, b: &str) -> bool {
    let de = |u: &str| reqwest::Url::parse(u).ok().map(|u| u.origin());
    matches!((de(a), de(b)), (Some(a), Some(b)) if a == b)
}

/// Dónde está un servidor de casa. Si su nombre lleva ahora a Internet, no es él.
async fn en_su_red(host: &str, puerto: u16) -> std::result::Result<Vec<SocketAddr>, ErrorIntento> {
    let suyas: Vec<SocketAddr> = tokio::net::lookup_host((host, puerto))
        .await
        .map_err(|e| {
            let msg = crate::fallos::causa(&e);
            ErrorIntento::Transitorio {
                motivo: format!("no se encuentra el servidor «{host}»: {msg}"),
                espera_sugerida: None,
            }
        })?
        .collect();
    if suyas.is_empty() || suyas.iter().any(|s| !ip_es_local(s.ip())) {
        return Err(ErrorIntento::FalloEspejo(
            "ese servidor ya no está en tu red".to_owned(),
        ));
    }
    Ok(suyas)
}

/// Sin direcciones, las resuelve él: solo para el servidor de las pruebas.
fn cliente_fijado(
    host: &str,
    comprobadas: &[SocketAddr],
    interfaz: Option<&str>,
    una_por_peticion: bool,
) -> std::result::Result<reqwest::Client, ErrorIntento> {
    let nuevo = ClientBuilder::new().connect_timeout(TIMEOUT_CONEXION);
    let mut builder = de_siempre(nuevo, una_por_peticion);
    if let Some(iface) = interfaz {
        builder = undaload_sources::net::proxy::atar(builder, iface);
    }
    if !comprobadas.is_empty() {
        // Fija lo validado para impedir DNS rebinding entre la comprobación y el connect. Con todas, si
        // la primera no contesta se prueba enseguida la siguiente.
        builder = builder.resolve_to_addrs(host, comprobadas);
    }
    acabar(builder)
}

/// Lo que llevan todos, vayan por donde vayan.
fn de_siempre(nuevo: ClientBuilder, una_por_peticion: bool) -> ClientBuilder {
    let mut builder = nuevo
        // Lo que llegue comprimido se abre al acabar: si lo abriera él, lo dañado parecería un corte, y al seguir por donde
        // iba no cuadrarían los bytes.
        .no_gzip()
        .no_brotli()
        .no_zstd()
        .no_deflate()
        .user_agent(undaload_sources::agente())
        .redirect(Policy::none())
        .pool_idle_timeout(SIN_USAR)
        .http2_initial_stream_window_size(VENTANA)
        .http2_initial_connection_window_size(VENTANA_DE_TODOS);
    if una_por_peticion {
        builder = builder.http1_only();
    }
    // Las conexiones de HTTPS del banco son con un servidor de este Mac, con su propia autoridad.
    #[cfg(test)]
    if let Some(autoridad) = crate::banco::autoridad() {
        builder = builder.tls_certs_merge([autoridad]);
    }
    builder
}

fn acabar(builder: ClientBuilder) -> std::result::Result<reqwest::Client, ErrorIntento> {
    builder.build().map_err(|e| {
        ErrorIntento::NoRecuperable(format!(
            "no se pudo preparar la conexión: {}",
            crate::fallos::causa(&e)
        ))
    })
}

impl Directas {
    /// Con qué reglas se sale a por `url`: sin cifrar, solo si la persona lo ha aceptado para ella.
    pub(super) fn politica_para(&self, url: &str) -> PoliticaRed {
        let politica = self.politica();
        // Ni lo de casa, ni lo aceptado sin cifrar.
        if self.por_tor {
            return politica;
        }
        if self.inner.accesos.es_de_una_carpeta(url) {
            return PoliticaRed {
                permitir_carpeta: true,
                ..politica
            };
        }
        match self.inner.accesos.escrito(url) {
            Some(true) => return politica.en_su_casa(),
            Some(false) => return politica.en_claro(),
            None => {}
        }
        let aceptada = || {
            bloquear(&self.inner.estado)
                .entradas
                .iter()
                .any(|e| e.sin_cifrar && (e.url == url || e.espejos.iter().any(|m| m == url)))
        };
        if va_en_claro(url) && (self.en_claro || aceptada()) {
            politica.en_claro()
        } else {
            politica
        }
    }

    /// Espera lo que toque tras recibir `bytes` de `id`: por su límite, si lo tiene, y por el de todas.
    pub(super) async fn aplicar_limite_velocidad(&self, id: &str, bytes: u64) {
        let mut espera = false;
        if self.limite_de(id).is_some() {
            let suyo = bloquear(&self.inner.propios)
                .entry(id.to_owned())
                .or_insert_with(|| std::sync::Arc::new(Mutex::new(LimitadorBajada::nuevo())))
                .clone();
            espera = esperar_turno(&suyo, bytes, || self.limite_de(id)).await;
        }
        espera |= esperar_turno(&self.inner.limitador, bytes, || {
            bloquear(&self.inner.estado).limite_bajada
        })
        .await;
        if let Some(linea) = self.inner.linea.get() {
            linea.pasar(bytes, espera).await;
        }
    }

    /// Petición a la API de un alojamiento, por la misma vía segura que las descargas.
    pub(super) async fn preguntar_api(
        &self,
        url: String,
    ) -> std::result::Result<enlaces::Respuesta, FalloEnlace> {
        self.preguntar_api_pedido(Request::get(
            url.clone(),
            vec![("User-Agent".to_owned(), undaload_sources::agente())],
        ))
        .await
    }

    /// Ejecuta la API por HTTPS, con DNS comprobado y el ritmo común del sitio.
    pub(super) async fn preguntar_api_pedido(
        &self,
        pregunta: Request,
    ) -> std::result::Result<enlaces::Respuesta, FalloEnlace> {
        let pregunta = pregunta.with_max_response_bytes(MAX_RESPUESTA_API);
        let directas = self.clone();
        let respuesta = self
            .inner
            .turnos
            .consultar(pregunta, move |pregunta| {
                let directas = directas.clone();
                async move {
                    let mut respuesta = match pregunta.metodo {
                        Method::Get => directas
                            .abrir_respuesta_segura(&pregunta.url, 0, None, None, None)
                            .await
                            .map_err(|error| TransportError::Other(error.into_motivo()))?,
                        Method::Post => directas
                            .abrir_post_api_segura(&pregunta)
                            .await
                            .map_err(|error| TransportError::Other(error.into_motivo()))?,
                        Method::Head | Method::Propfind => {
                            return Err(TransportError::Other(
                                "el sitio no admite lo que se le pide".to_owned(),
                            ));
                        }
                    };
                    let codigo = respuesta.status().as_u16();
                    let cabeceras = respuesta
                        .headers()
                        .iter()
                        .filter_map(|(nombre, valor)| {
                            valor
                                .to_str()
                                .ok()
                                .map(|valor| (nombre.to_string(), valor.to_owned()))
                        })
                        .collect();
                    let mut cuerpo = Vec::new();
                    while let Some(trozo) =
                        tokio::time::timeout(TIMEOUT_CONEXION, respuesta.chunk())
                            .await
                            .map_err(|_| TransportError::Timeout {
                                url: pregunta.url.clone(),
                            })?
                            .map_err(|error| TransportError::Other(crate::fallos::causa(&error)))?
                    {
                        if cuerpo.len() + trozo.len() > MAX_RESPUESTA_API {
                            return Err(TransportError::ResponseTooLarge {
                                url: pregunta.url,
                                limit: MAX_RESPUESTA_API,
                            });
                        }
                        cuerpo.extend_from_slice(&trozo);
                    }
                    Ok(Response {
                        status: codigo,
                        headers: cabeceras,
                        body: cuerpo,
                    })
                }
            })
            .await
            .map_err(|error| match error {
                TransportError::Connect { .. } => {
                    FalloEnlace::Pasajero("no se pudo conectar con el sitio".to_owned())
                }
                TransportError::Timeout { .. } => {
                    FalloEnlace::Pasajero("el sitio tardó demasiado en contestar".to_owned())
                }
                TransportError::ResponseTooLarge { .. } => {
                    FalloEnlace::Definitivo("la respuesta del sitio es demasiado grande".to_owned())
                }
                TransportError::SinSalida(motivo) => FalloEnlace::Pasajero(motivo.to_owned()),
                TransportError::Espera(rato) => {
                    FalloEnlace::Pasajero(format!("el sitio pide esperar {} s", rato.as_secs() + 1))
                }
                TransportError::SinTor(motivo) | TransportError::Other(motivo) => {
                    FalloEnlace::Pasajero(motivo)
                }
            })?;
        if se_arregla_esperando(respuesta.status) {
            return Err(FalloEnlace::Pasajero(format!(
                "el sitio ha contestado con un error {} y se volverá a intentar",
                respuesta.status
            )));
        }
        if undaload_sources::net::challenge::detect_challenge(&respuesta) {
            return Err(FalloEnlace::Definitivo(
                "Ese sitio pide una comprobación; ábrelo en su web para continuar".to_owned(),
            ));
        }
        Ok((respuesta.status, respuesta.body_text()))
    }

    async fn abrir_post_api_segura(
        &self,
        pregunta: &Request,
    ) -> std::result::Result<reqwest::Response, ErrorIntento> {
        let (host, puerto, parsed) = validar_y_parsear_url(&pregunta.url, self.inner.politica)
            .map_err(ErrorIntento::FalloEspejo)?;
        let servidor_oficial =
            host == "g.api.mega.co.nz" && parsed.path() == "/cs" && parsed.scheme() == "https";
        #[cfg(test)]
        let servidor_simulado = self.inner.politica.es_servidor_de_pruebas(&host)
            && parsed.path() == "/cs"
            && parsed.scheme() == "http";
        #[cfg(not(test))]
        let servidor_simulado = false;
        if !servidor_oficial && !servidor_simulado {
            return Err(ErrorIntento::FalloEspejo(
                "la dirección de MEGA no vale".to_owned(),
            ));
        }
        let por = self.por_donde_va(false);
        let cliente = self
            .cliente_para(&host, puerto, por.as_deref(), false)
            .await?;
        let Some(cuerpo) = pregunta.cuerpo.as_deref() else {
            return Err(ErrorIntento::FalloEspejo(
                "la petición de MEGA no tiene contenido".to_owned(),
            ));
        };
        let mut builder = cliente
            .post(parsed)
            .header(reqwest::header::CONTENT_TYPE, "application/json")
            .body(cuerpo.to_owned());
        for (nombre, valor) in &pregunta.headers {
            if !nombre.eq_ignore_ascii_case("content-type") {
                builder = builder.header(nombre, valor);
            }
        }
        tokio::time::timeout(TIMEOUT_CONEXION, builder.send())
            .await
            .map_err(|_| ErrorIntento::Transitorio {
                motivo: "MEGA tarda demasiado en contestar".to_owned(),
                espera_sugerida: None,
            })?
            .map_err(|error| ErrorIntento::Transitorio {
                motivo: format!(
                    "no se pudo conectar con MEGA: {}",
                    crate::fallos::causa(&error)
                ),
                espera_sugerida: None,
            })
    }

    /// Lo que hay en una dirección, sin pasar de `tope`, y el código con que contesta.
    pub(super) async fn en_memoria(
        &self,
        url: String,
        tope: usize,
    ) -> std::result::Result<(u16, Vec<u8>), FalloEnlace> {
        let pasajero = FalloEnlace::Pasajero;
        let mut resp = self
            .abrir_respuesta_segura(&url, 0, None, None, None)
            .await
            .map_err(|e| match e {
                ErrorIntento::Transitorio { motivo, .. } => pasajero(motivo),
                ErrorIntento::Cuenta(falta) => FalloEnlace::Cuenta(falta),
                otro => FalloEnlace::Definitivo(otro.into_motivo()),
            })?;
        let codigo = resp.status().as_u16();
        let mut cuerpo = Vec::new();
        while let Some(trozo) = tokio::time::timeout(TIMEOUT_CONEXION, resp.chunk())
            .await
            .map_err(|_| pasajero("el sitio no contesta".to_owned()))?
            .map_err(|e| {
                pasajero(format!(
                    "error leyendo la respuesta: {}",
                    crate::fallos::causa(&e)
                ))
            })?
        {
            if cuerpo.len() + trozo.len() > tope {
                return Err(FalloEnlace::Definitivo(
                    "la respuesta del sitio es demasiado grande".to_owned(),
                ));
            }
            cuerpo.extend_from_slice(&trozo);
        }
        Ok((codigo, cuerpo))
    }

    /// Reabre la descarga desde el byte 0 exigiendo `200 OK` o un `206` que empiece en 0 con total.
    pub(super) async fn reabrir_desde_cero(
        &self,
        url_archivo: &str,
        es_pagina: impl Fn(&MetadatosRespuesta) -> bool,
        motivo_html: &str,
    ) -> std::result::Result<(reqwest::Response, MetadatosRespuesta), ErrorIntento> {
        let resp = self
            .abrir_respuesta_segura(url_archivo, 0, None, None, None)
            .await?;
        let status = resp.status();
        if se_arregla_esperando(status.as_u16()) {
            return Err(error_http_transitorio(&resp));
        }
        if enlace_perdido(status) {
            return Err(ErrorIntento::Perdido(motivo_perdido(status)));
        }
        let meta = MetadatosRespuesta::desde(&resp);
        if !respuesta_completa_valida(status, &meta) {
            return Err(ErrorIntento::FalloEspejo(rechazo(status)));
        }
        if es_pagina(&meta) {
            return Err(ErrorIntento::Perdido(motivo_html.to_owned()));
        }
        Ok((resp, meta))
    }

    pub(super) async fn abrir_respuesta_segura(
        &self,
        url_inicial: &str,
        offset: u64,
        fin_rango: Option<u64>,
        etag: Option<&str>,
        last_modified: Option<&str>,
    ) -> std::result::Result<reqwest::Response, ErrorIntento> {
        self.abrir_con(
            &self.inner.clientes,
            url_inicial,
            offset,
            fin_rango,
            etag,
            last_modified,
        )
        .await
    }

    /// Como [`Self::abrir_respuesta_segura`], aprovechando las conexiones que ya haya en `clientes`.
    pub(super) async fn abrir_con(
        &self,
        clientes: &Clientes,
        url_inicial: &str,
        offset: u64,
        fin_rango: Option<u64>,
        etag: Option<&str>,
        last_modified: Option<&str>,
    ) -> std::result::Result<reqwest::Response, ErrorIntento> {
        let mut actual = url_inicial.to_owned();
        let politica = self.politica_para(url_inicial);
        let de_casa = !self.por_tor && self.inner.accesos.en_casa(url_inicial);
        for salto in 0..=MAX_REDIRECCIONES {
            // El permiso es para ese servidor: no puede mandar a otro de la casa, ni a Internet.
            if de_casa && !mismo_origen(url_inicial, &actual) {
                return Err(ErrorIntento::FalloEspejo(
                    "ese servidor de tu red manda a otra dirección, y ahí no se va".to_owned(),
                ));
            }
            // Quien aceptó una web sin cifrar aceptó esa: una que cifra no puede mandar a otra que no, ni al
            // empezar ni después de haber pasado a cifrar.
            let politica = if salto > 0 && !va_en_claro(&actual) {
                self.politica()
            } else {
                politica
            };
            let (host, puerto, parsed) =
                validar_y_parsear_url(&actual, politica).map_err(|motivo| {
                    let manda_a_otra = salto > 0 && motivo == SIN_CIFRAR;
                    ErrorIntento::FalloEspejo(if manda_a_otra {
                        BAJA_LA_GUARDIA.to_owned()
                    } else {
                        motivo
                    })
                })?;
            let quien = (host, puerto, self.por_donde_va(de_casa));
            let cliente = match clientes.el_de(&quien) {
                Some(cliente) => cliente,
                None => {
                    let nuevo = self
                        .cliente_para(
                            &quien.0,
                            puerto,
                            quien.2.as_deref(),
                            clientes.una_por_peticion,
                        )
                        .await?;
                    clientes.guardar(quien, nuevo)
                }
            };

            // La de la web en la que ha entrado, si es ella. Como la clave, se mira en cada salto.
            let sesion = self
                .inner
                .accesos
                .sesion_para(&parsed)
                .filter(|_| !self.sin_cuentas());
            let pedir = |clave: Option<Clave>, suya: Option<&Credencial>| {
                let (url, acceso) = suya
                    .and_then(|s| con_credencial(&parsed, s))
                    .map_or_else(|| (parsed.clone(), None), |(url, a)| (url, Some(a)));
                // Sin decirlo, el servidor puede mandarlo comprimido, y lo que se guarda no sería el archivo.
                let mut req = cliente.get(url).header(ACCEPT_ENCODING, "identity");
                if self.con_titulos {
                    req = req.header("Icy-MetaData", "1");
                }
                if let Some(fin) = fin_rango {
                    req = req.header(RANGE, format!("bytes={offset}-{fin}"));
                } else if offset > 0 {
                    req = req.header(RANGE, format!("bytes={offset}-"));
                }
                if (offset > 0 || fin_rango.is_some())
                    && let Some(validador) = if_range_fuerte(etag, last_modified)
                {
                    req = req.header(IF_RANGE, validador);
                }
                if let Some(cabecera) = clave.as_ref().and_then(Clave::cabecera).or(acceso) {
                    req = req.header(AUTHORIZATION, cabecera);
                }
                if let Some(sesion) = &sesion {
                    req = req.header(COOKIE, sesion.clone());
                }
                #[cfg(test)]
                super::pruebas_de_cuentas::anotar(&req);
                async { req.send().await.map_err(|e| no_se_ha_podido_pedir(&e)) }
            };
            // La clave se decide en cada salto, así que nunca pasa de su servidor al que guarda el
            // archivo. Y solo se enseña a quien la pide: lo público se baja igual que sin cuenta. Al que
            // hay que presentarse siempre no se le pregunta sin ella.
            let cuentas = &self.inner.cuentas;
            let sitio = cuentas.sitio_de(&parsed);
            let siempre = sitio.filter(|s| s.siempre_con_cuenta());
            // Por Tor, solo la de los sitios que la necesitan también en privado.
            let vale = |s: Sitio| !self.por_tor || s.tambien_en_privado();
            let la_clave = || {
                cuentas
                    .clave_para(&parsed)
                    .filter(|_| sitio.is_some_and(vale))
            };
            let mut clave = la_clave().filter(|_| {
                siempre.is_some() || bloquear(&self.inner.piden_clave).contains(url_inicial)
            });
            if clave.is_none()
                && let Some(sitio) = siempre
            {
                return Err(ErrorIntento::Cuenta(Falta {
                    sitio,
                    que: if callada(sitio, cuentas) {
                        Que::Callada
                    } else {
                        Que::SinCuenta
                    },
                }));
            }
            // Con el usuario y la contraseña de un servidor, lo mismo: solo si los pide, y a él.
            let accesos = &self.inner.accesos;
            let suyas = || {
                let a_prueba = self
                    .a_prueba
                    .as_ref()
                    .filter(|(origen, _)| acceso::origen_de(&parsed).as_ref() == Some(origen))
                    .map(|(_, suya)| suya.clone());
                a_prueba
                    .or_else(|| accesos.para(&parsed))
                    .filter(|_| sitio.is_none() && !self.sin_cuentas())
            };
            let mut suya =
                suyas().filter(|_| bloquear(&self.inner.piden_clave).contains(url_inicial));
            let mut resp = pedir(clave.clone(), suya.as_ref()).await?;
            let callada = self.sin_cuentas();
            let mut puerta = accesos.lo_que_pide(&resp, &parsed, suya.as_ref(), callada);
            if puerta.is_some()
                && suya.is_none()
                && let Some(tenida) = suyas()
            {
                resp = pedir(None, Some(&tenida)).await?;
                puerta = accesos.lo_que_pide(&resp, &parsed, Some(&tenida), callada);
                if puerta.is_none() {
                    bloquear(&self.inner.piden_clave).insert(url_inicial.to_owned());
                }
                suya = Some(tenida);
            }
            if let Some(puerta) = puerta.filter(|_| sitio.is_none()) {
                if suya.is_some() {
                    bloquear(&self.inner.piden_clave).remove(url_inicial);
                }
                return Err(ErrorIntento::Puerta(puerta));
            }
            if clave.is_none()
                && pide_cuenta(resp.status())
                && let Some(suya) = la_clave()
            {
                resp = pedir(Some(suya.clone()), None).await?;
                if !pide_cuenta(resp.status()) {
                    bloquear(&self.inner.piden_clave).insert(url_inicial.to_owned());
                }
                clave = Some(suya);
            }
            if let Some(sitio) = sitio
                && let Some(falta) = lo_que_falta(sitio, &resp, clave.is_some(), cuentas)
            {
                bloquear(&self.inner.piden_clave).remove(url_inicial);
                return Err(ErrorIntento::Cuenta(falta));
            }

            if matches!(
                resp.status(),
                StatusCode::MOVED_PERMANENTLY
                    | StatusCode::FOUND
                    | StatusCode::SEE_OTHER
                    | StatusCode::TEMPORARY_REDIRECT
                    | StatusCode::PERMANENT_REDIRECT
            ) {
                if salto == MAX_REDIRECCIONES {
                    return Err(ErrorIntento::FalloEspejo(format!(
                        "demasiadas redirecciones (máximo {MAX_REDIRECCIONES})"
                    )));
                }
                let Some(loc) = resp.headers().get(LOCATION).and_then(|v| v.to_str().ok()) else {
                    return Err(ErrorIntento::FalloEspejo(format!(
                        "el servidor manda a otra dirección sin decir cuál (error {})",
                        resp.status().as_u16()
                    )));
                };
                let base = Url::parse(&actual).map_err(|e| {
                    ErrorIntento::FalloEspejo(format!(
                        "el servidor manda a una dirección que no vale: {}",
                        crate::fallos::causa(&e)
                    ))
                })?;
                let siguiente = base.join(loc.trim()).map_err(|e| {
                    ErrorIntento::FalloEspejo(format!(
                        "el servidor manda a una dirección que no vale: {}",
                        crate::fallos::causa(&e)
                    ))
                })?;
                if parsed.scheme() == "https" && siguiente.scheme() == "http" {
                    validar_url_inicial(siguiente.as_str(), self.politica())
                        .map_err(|_| ErrorIntento::FalloEspejo(BAJA_LA_GUARDIA.to_owned()))?;
                }
                if de_archivos(siguiente.as_str()) {
                    return Err(ErrorIntento::FalloEspejo(BAJA_LA_GUARDIA.to_owned()));
                }
                if sale_de_su_web(url_inicial, siguiente.as_str()) {
                    return Err(ErrorIntento::FalloEspejo(FUERA_DE_SU_WEB.to_owned()));
                }
                actual = siguiente.to_string();
                continue;
            }
            return Ok(resp);
        }
        Err(ErrorIntento::FalloEspejo(format!(
            "demasiadas redirecciones (máximo {MAX_REDIRECCIONES})"
        )))
    }

    /// Un cliente que solo habla con las direcciones comprobadas de ese servidor.
    async fn cliente_para(
        &self,
        host: &str,
        puerto: u16,
        interfaz: Option<&str>,
        una_por_peticion: bool,
    ) -> std::result::Result<reqwest::Client, ErrorIntento> {
        if self.por_tor {
            return self.cliente_por_tor(una_por_peticion).await;
        }
        let comprobadas = self.resolver_y_verificar_ip(host, puerto).await?;
        cliente_fijado(host, &comprobadas, interfaz, una_por_peticion)
    }

    /// Un cliente que solo sabe salir por el paso que lleva a Tor. No pregunta ningún nombre.
    async fn cliente_por_tor(
        &self,
        una_por_peticion: bool,
    ) -> std::result::Result<reqwest::Client, ErrorIntento> {
        let no = |causa: String| {
            ErrorIntento::NoRecuperable(format!("no se pudo preparar la conexión: {causa}"))
        };
        let tor = bloquear(&self.inner.tor).clone();
        let (Some(tor), None) = (&tor, por_tor::falta(tor.as_ref())) else {
            return Err(self.espera_a_tor().unwrap_or_else(|| no(TOR.to_owned())));
        };
        let abre = || crate::tunel::abrir_por_tor(tor.clone(), self.inner.paso_de_tor.clone());
        let tunel = self.inner.tunel_de_tor.get_or_try_init(abre).await;
        let tunel = tunel.map_err(|e| no(crate::fallos::causa(&e)))?;
        let suyo = por_tor::por_el_paso(tunel).map_err(|e| no(crate::fallos::causa(&e)))?;
        acabar(de_siempre(suyo, una_por_peticion).user_agent(por_tor::COMO))
    }

    /// Las reglas con las que se sale, sin mirar lo que se haya aceptado.
    fn politica(&self) -> PoliticaRed {
        if self.por_tor {
            self.inner.politica.por_tor()
        } else {
            self.inner.politica
        }
    }

    /// El nombre de por donde se sale. A la casa no se llega por la VPN, y por Tor no se va a ninguna casa.
    pub(super) fn por_donde_va(&self, de_casa: bool) -> Option<String> {
        if self.por_tor {
            return Some(TOR.to_owned());
        }
        let interfaz = bloquear(&self.inner.estado).interfaz.clone();
        interfaz.filter(|_| !de_casa)
    }

    /// Con una cuenta se sabe quién es: por Tor no serviría de nada.
    fn sin_cuentas(&self) -> bool {
        self.por_tor || self.inner.cuentas.calladas()
    }

    pub(super) async fn resolver_y_verificar_ip(
        &self,
        host: &str,
        puerto: u16,
    ) -> std::result::Result<Vec<SocketAddr>, ErrorIntento> {
        // Preguntar un nombre ya diría a dónde se va.
        if self.por_tor {
            return Err(ErrorIntento::NoRecuperable(por_tor::NO_CIFRA.to_owned()));
        }
        if self.inner.politica.es_servidor_de_pruebas(host) {
            return Ok(Vec::new());
        }
        if self.inner.accesos.es_de_casa(host, puerto) {
            return en_su_red(host, puerto).await;
        }
        self.inner
            .resolutor
            .resolver_y_verificar_todas(host, puerto)
            .await
            .map_err(|e| {
                let msg = e.to_string();
                if msg.contains("local") || msg.contains("privada") {
                    ErrorIntento::FalloEspejo(
                        "esa dirección lleva a una red local o privada, y por seguridad no se abre"
                            .to_owned(),
                    )
                } else {
                    ErrorIntento::Transitorio {
                        motivo: format!("no se encuentra el servidor «{host}»: {msg}"),
                        espera_sugerida: None,
                    }
                }
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn un_certificado_que_no_vale_se_dice_y_no_se_repite() {
        for (dicho, dice) in [
            (
                "error sending request invalid peer certificate: certificate expired: verification time 1",
                "ha caducado",
            ),
            (
                "invalid peer certificate: certificate not valid yet",
                "aún no vale",
            ),
            ("invalid peer certificate: unknownissuer", "no es de fiar"),
        ] {
            let motivo = certificado_que_no_vale(dicho).expect(dicho);
            assert!(motivo.contains(dice), "{dicho}: {motivo}");
            assert!(!crate::salud::sigue_sola(motivo) && !crate::salud::falla_su_servidor(motivo));
            // Se dice de cuál, y donde no se puede decir queda como estaba.
            let suyo = crate::salud::del_certificado_de(motivo, "cdn.example.org");
            assert!(suyo.contains("certificado de «cdn.example.org»"), "{suyo}");
            assert_eq!(crate::salud::sin_nombrar_el_servidor(&suyo), motivo);
        }
        assert_eq!(
            certificado_que_no_vale("tcp connect error: connection refused"),
            None
        );
    }

    use crate::directa::pruebas::{dir_temporal, esperar_estado, leer_peticion_http};
    use crate::directa::{Directas, Sondeo};
    use crate::engine::EstadoDescarga;
    use tokio::io::AsyncWriteExt;
    use tokio::net::TcpListener;

    /// Repartir el límite entre los motores lo cambia a menudo, con varias conexiones esperando.
    #[tokio::test(flavor = "multi_thread")]
    async fn cambiar_el_limite_no_perdona_lo_que_quedaba_por_esperar() {
        use std::sync::Arc;
        use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
        const TROZO: u64 = 64 * 1024;
        let limitador = Arc::new(Mutex::new(LimitadorBajada::nuevo()));
        let limite = Arc::new(AtomicU32::new(400_000));
        let pasado = Arc::new(AtomicU64::new(0));
        let conexiones: Vec<_> = (0..8)
            .map(|_| {
                let (limitador, limite, pasado) =
                    (limitador.clone(), limite.clone(), pasado.clone());
                tokio::spawn(async move {
                    loop {
                        let puesto = || NonZeroU32::new(limite.load(Ordering::Relaxed));
                        esperar_turno(&limitador, TROZO, puesto).await;
                        pasado.fetch_add(TROZO, Ordering::Relaxed);
                    }
                })
            })
            .collect();
        let desde = Instant::now();
        for vuelta in 0..12 {
            limite.store([400_000, 600_000][vuelta % 2], Ordering::Relaxed);
            tokio::time::sleep(Duration::from_millis(250)).await;
        }
        let ritmo = pasado.load(Ordering::Relaxed) as f64 / desde.elapsed().as_secs_f64();
        for conexion in conexiones {
            conexion.abort();
        }
        assert!((400_000.0..=550_000.0).contains(&ritmo), "{ritmo}");
    }

    #[test]
    fn rechaza_http_y_ssrf_en_produccion() {
        let estado = dir_temporal("prod");
        let destino = dir_temporal("prod-dest");
        let d = Directas::nueva(&estado);
        assert!(
            d.agregar("http://example.com/a.bin", None, destino.clone())
                .is_err()
        );
        assert!(
            d.agregar("https://127.0.0.1/a.bin", None, destino.clone())
                .is_err()
        );
        assert!(
            d.agregar("https://localhost/a.bin", None, destino.clone())
                .is_err()
        );
        assert!(
            d.agregar("https://192.168.1.1/a.bin", None, destino)
                .is_err()
        );
        let _ = std::fs::remove_dir_all(&estado);
    }

    /// Un servidor que apunta todo lo que le llega y no contesta a nada que no sea HTTP con su contraseña.
    async fn que_lo_apunta() -> (u16, std::sync::Arc<Mutex<Vec<u8>>>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let puerto = listener.local_addr().expect("addr").port();
        let visto = std::sync::Arc::new(Mutex::new(Vec::new()));
        let apunta = visto.clone();
        tokio::spawn(async move {
            while let Ok((mut sock, _)) = listener.accept().await {
                let mut trozo = [0; 4096];
                let leido = tokio::io::AsyncReadExt::read(&mut sock, &mut trozo).await;
                let trozo = &trozo[..leido.unwrap_or(0)];
                bloquear(&apunta).extend_from_slice(trozo);
                if !trozo.starts_with(b"GET ") {
                    continue;
                }
                // «ana:secreto»
                let suya = String::from_utf8_lossy(trozo).contains("Basic YW5hOnNlY3JldG8=");
                let respuesta = if suya {
                    "200 OK\r\nContent-Type: application/octet-stream\r\nContent-Length: 9"
                } else {
                    "401 Unauthorized\r\nContent-Length: 9"
                };
                let entera = format!("HTTP/1.1 {respuesta}\r\nConnection: close\r\n\r\nen claro!");
                let _ = sock.write_all(entera.as_bytes()).await;
            }
        });
        (puerto, visto)
    }

    /// Lo único que ve el servidor es que se intenta hablar cifrado: ni la ruta, ni la contraseña, ni una petición.
    #[tokio::test]
    async fn hasta_que_se_acepta_no_sale_nada_en_claro() {
        let (puerto, visto) = que_lo_apunta().await;
        let estado = dir_temporal("pregunta");
        let politica = PoliticaRed::PRUEBAS_LOCAL.pidiendo_permiso();
        let d = Directas::con_politica(&estado, politica);
        let web = format!("http://ana:secreto@127.0.0.1:{puerto}/privado/carta.pdf?de=ana");
        assert_eq!(d.por_donde(&web).await, PorDonde::HayQuePreguntar);
        assert!(d.mirar_archivo(&web).await.is_err());
        let salio = bloquear(&visto).clone();
        assert!(!salio.is_empty(), "se ha probado cifrado");
        let salio = String::from_utf8_lossy(&salio);
        for secreto in ["GET", "carta", "secreto", "YW5h"] {
            assert!(!salio.contains(secreto), "{secreto}");
        }
        let ftp = "ftp://ana:secreto@127.0.0.1:9/carta.pdf";
        assert_eq!(d.por_donde(ftp).await, PorDonde::HayQuePreguntar);

        let aceptada = d.en_claro(true);
        assert_eq!(aceptada.por_donde(&web).await, PorDonde::TalCual);
        assert!(aceptada.mirar_archivo(&web).await.is_ok());
        assert_eq!(
            d.por_donde("https://a.example/x").await,
            PorDonde::TalCual,
            "lo que ya cifra no se toca"
        );
        let _ = std::fs::remove_dir_all(&estado);
    }

    #[test]
    fn la_cifrada_es_la_misma_y_no_vale_una_pagina_cualquiera() {
        for (antes, cifrada) in [
            ("http://a.example/x.zip?y=1", "https://a.example/x.zip?y=1"),
            ("http://a.example:80/x", "https://a.example/x"),
            ("http://a.example:8080/x", "https://a.example:8080/x"),
            (
                "ftp://ana:secreto@f.example/x.iso",
                "https://f.example/x.iso",
            ),
            ("ftp://f.example:2121/x.iso", "https://f.example/x.iso"),
        ] {
            assert_eq!(direccion_cifrada(antes).as_deref(), Some(cifrada));
        }
        let archivo = Sondeo::Archivo(crate::directa::Archivo {
            nombre: None,
            tamano: None,
        });
        assert!(es_lo_mismo("http://a.example/x.zip", &archivo));
        assert!(es_lo_mismo("http://a.example/articulo", &Sondeo::Pagina));
        assert!(!es_lo_mismo("http://a.example/x.zip", &Sondeo::Pagina));
        assert!(!es_lo_mismo("ftp://a.example/x", &Sondeo::Pagina));
        assert!(!es_lo_mismo("http://a.example/x", &Sondeo::Rechazo(403)));
    }

    /// La contraseña baja el archivo y no queda en el disco. Al reabrir falta, y se pone pegando el enlace otra vez.
    #[tokio::test]
    async fn la_contrasena_del_enlace_no_se_guarda() {
        let (puerto, _) = que_lo_apunta().await;
        let (estado, destino) = (dir_temporal("clave"), dir_temporal("clave-dest"));
        let politica = PoliticaRed::PRUEBAS_LOCAL.pidiendo_permiso();
        let en = |nombre: &str| format!("http://ana:secreto@127.0.0.1:{puerto}/{nombre}");
        let sin_ella = || {
            let archivos = std::fs::read_dir(&estado).expect("estado").flatten();
            for a in archivos.filter(|a| a.path().is_file()) {
                let hay = std::fs::read(a.path()).expect("se lee");
                let hay = String::from_utf8_lossy(&hay).into_owned();
                assert!(!hay.contains("secreto"), "{:?}: {hay}", a.file_name());
            }
        };
        let d = Directas::con_politica(&estado, politica).en_claro(true);
        let uno = d
            .agregar(&en("uno.bin"), None, destino.clone())
            .expect("alta");
        esperar_estado(&d, &uno, EstadoDescarga::Completada).await;
        let (pedida, _) = d.pedido(&uno).expect("está");
        assert_eq!(pedida, format!("http://127.0.0.1:{puerto}/uno.bin"));
        let dos = d
            .que_no_empiece(true)
            .agregar(&en("dos.bin"), None, destino.clone())
            .expect("alta");
        sin_ella();
        drop(d);

        let d = Directas::con_politica(&estado, politica).en_claro(true);
        assert!(
            !d.poner_credenciales(&dos, "http://127.0.0.1/dos.bin")
                .expect("nada")
        );
        assert!(d.poner_credenciales(&dos, &en("dos.bin")).expect("sigue"));
        esperar_estado(&d, &dos, EstadoDescarga::Completada).await;
        sin_ella();
        for carpeta in [estado, destino] {
            let _ = std::fs::remove_dir_all(carpeta);
        }
    }

    /// Aceptar una web sin cifrar vale para esa descarga, también al reabrir la app, y para nada más.
    #[tokio::test]
    async fn sin_cifrar_solo_baja_lo_que_se_ha_aceptado() {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let port = listener.local_addr().expect("addr").port();
        let srv = tokio::spawn(async move {
            while let Ok((mut sock, _)) = listener.accept().await {
                let peticion = leer_peticion_http(&mut sock).await;
                let respuesta = if peticion.contains("/a-ftp") {
                    "302 Found\r\nLocation: ftp://127.0.0.1/a.bin\r\nContent-Length: 0\r\n\r\n"
                } else {
                    "200 OK\r\nContent-Type: application/octet-stream\r\nContent-Length: 9\r\n\r\nen claro!"
                };
                let _ = sock
                    .write_all(format!("HTTP/1.1 {respuesta}").as_bytes())
                    .await;
            }
        });
        let (estado, destino) = (dir_temporal("claro"), dir_temporal("claro-dest"));
        let politica = PoliticaRed::PRUEBAS_LOCAL.pidiendo_permiso();
        let en = |ruta: &str| format!("http://127.0.0.1:{port}/{ruta}");
        let d = Directas::con_politica(&estado, politica);
        let sin = d.agregar(&en("uno.bin"), None, destino.clone());
        assert_eq!(
            sin.expect_err("sin permiso, no").to_string(),
            SIN_CIFRAR.to_owned()
        );

        let aceptada = d.en_claro(true);
        let id = aceptada
            .agregar(&en("uno.bin"), None, destino.clone())
            .expect("con permiso, sí");
        esperar_estado(&d, &id, EstadoDescarga::Completada).await;
        let bajado = std::fs::read(destino.join("uno.bin")).expect("está");
        assert_eq!(bajado, b"en claro!");

        let desviada = aceptada
            .agregar(&en("a-ftp"), None, destino.clone())
            .expect("se acepta la dirección");
        esperar_estado(&d, &desviada, EstadoDescarga::Error).await;

        // Reabierta, se acuerda de la aceptada y sigue sin admitir otra.
        let otra_vez = Directas::con_politica(&estado, politica);
        let vale = |url: &str| validar_url_inicial(url, otra_vez.politica_para(url)).is_ok();
        assert!(vale(&en("uno.bin")));
        assert!(!vale(&en("dos.bin")));
        srv.abort();
        for carpeta in [estado, destino] {
            let _ = std::fs::remove_dir_all(carpeta);
        }
    }

    #[tokio::test]
    async fn distingue_un_archivo_de_una_pagina_por_lo_que_dice_el_servidor() {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let port = listener.local_addr().expect("addr").port();
        let srv = tokio::spawn(async move {
            while let Ok((mut sock, _)) = listener.accept().await {
                let peticion = leer_peticion_http(&mut sock).await;
                let cabeceras = if peticion.contains("/archivo") {
                    "200 OK\r\nContent-Type: application/pdf\r\nContent-Disposition: attachment; \
                     filename=\"guía.pdf\"\r\nContent-Length: 9"
                } else if peticion.contains("/sin-tipo.epub") || peticion.contains("/sin-tipo.php")
                {
                    "200 OK\r\nContent-Length: 9"
                } else if peticion.contains("/directo") {
                    "200 OK\r\nContent-Type: application/vnd.apple.mpegurl\r\nContent-Length: 0"
                } else if peticion.contains("/pagina") {
                    "200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: 0"
                } else if peticion.contains("/prohibido") {
                    "403 Forbidden\r\nContent-Type: text/html\r\nContent-Length: 0"
                } else {
                    "404 Not Found\r\nContent-Type: text/html\r\nContent-Length: 0"
                };
                let _ = sock
                    .write_all(
                        format!("HTTP/1.1 {cabeceras}\r\nConnection: close\r\n\r\n").as_bytes(),
                    )
                    .await;
            }
        });
        let estado = dir_temporal("mirar");
        let d = Directas::nueva_para_pruebas(&estado);
        let en = |ruta: &str| format!("http://127.0.0.1:{port}/{ruta}");
        let sondeo = d.mirar_archivo(&en("archivo?id=3")).await;
        let Ok(Sondeo::Archivo(archivo)) = sondeo else {
            panic!("es un archivo: {sondeo:?}");
        };
        assert_eq!(archivo.tamano, Some(9));
        assert!(archivo.nombre.is_some());
        let sin_tipo = d.mirar_archivo(&en("sin-tipo.epub")).await;
        assert!(matches!(sin_tipo, Ok(Sondeo::Archivo(_))));
        for pagina in ["pagina", "directo", "sin-tipo.php"] {
            assert_eq!(
                d.mirar_archivo(&en(pagina)).await.expect("respuesta"),
                Sondeo::Pagina
            );
        }
        // Lo que no existe se dice; lo que se niega a contestar a esta pregunta, no se descarta.
        let nada = d.mirar_archivo(&en("nada")).await.expect_err("no existe");
        assert!(nada.to_string().contains("no existe"), "{nada}");
        assert_eq!(
            d.mirar_archivo(&en("prohibido")).await.expect("respuesta"),
            Sondeo::Rechazo(403)
        );
        // Sin nadie al otro lado no hay respuesta que interpretar.
        assert!(
            d.mirar_archivo("http://127.0.0.1:1/x").await.is_err(),
            "nadie escucha ahí"
        );
        srv.abort();
        let _ = std::fs::remove_dir_all(&estado);
    }

    #[tokio::test]
    async fn rechaza_mas_de_5_redirecciones_y_redireccion_http() {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let port = listener.local_addr().expect("addr").port();
        let srv = tokio::spawn(async move {
            for i in 0..8 {
                let Ok((mut sock, _)) = listener.accept().await else {
                    break;
                };
                let _ = leer_peticion_http(&mut sock).await;
                let resp = format!(
                    "HTTP/1.1 302 Found\r\nLocation: http://127.0.0.1:{port}/paso-{}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                    i + 1
                );
                let _ = sock.write_all(resp.as_bytes()).await;
            }
        });
        let estado = dir_temporal("redir");
        let destino = dir_temporal("redir-dest");
        let d = Directas::nueva_para_pruebas(&estado);
        let id = d
            .agregar(
                &format!("http://127.0.0.1:{port}/paso-0"),
                Some("x.bin"),
                destino.clone(),
            )
            .expect("agregar");
        esperar_estado(&d, &id, EstadoDescarga::Error).await;
        let motivo = d.fallo(&id).expect("motivo");
        assert!(motivo.contains("redirecciones"), "{motivo}");
        srv.abort();
        let _ = std::fs::remove_dir_all(&estado);
        let _ = std::fs::remove_dir_all(&destino);
    }

    /// qBittorrent (CVE-2024-51774) seguía bajando después de ver que el certificado no valía: quien estuviera en medio
    /// podía cambiar el archivo. Aquí se corta antes de pedir nada.
    #[tokio::test]
    async fn con_un_certificado_de_mentira_no_se_llega_a_pedir_nada() {
        use std::sync::Arc;
        use std::sync::atomic::{AtomicUsize, Ordering};
        let (estado, destino) = (dir_temporal("tls"), dir_temporal("tls-dest"));
        let (puerto, saludos, pedidos) = crate::pruebas::tls::de_mentira(&estado).await;
        let d = Directas::nueva_para_pruebas(&estado);
        let url = format!("https://127.0.0.1:{puerto}/programa.dmg");
        let id = d
            .agregar(&url, None, destino.clone())
            .expect("la dirección vale");
        esperar_estado(&d, &id, EstadoDescarga::Error).await;
        let motivo = d.fallo(&id).expect("motivo");
        assert!(motivo.contains("no es de fiar"), "{motivo}");
        let veces = |n: &Arc<AtomicUsize>| n.load(Ordering::SeqCst);
        assert!(veces(&saludos) >= 1, "ha llegado a llamar");
        assert_eq!(veces(&pedidos), 0, "y no ha pedido nada");
        let quedan: Vec<_> = std::fs::read_dir(&destino)
            .expect("carpeta")
            .flatten()
            .map(|e| e.file_name())
            .collect();
        assert!(quedan.is_empty(), "{quedan:?}");
        for carpeta in [estado, destino] {
            let _ = std::fs::remove_dir_all(carpeta);
        }
    }

    #[tokio::test]
    async fn redireccion_de_https_a_http_bloqueada() {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let port = listener.local_addr().expect("addr").port();
        let srv = tokio::spawn(async move {
            let (mut sock, _) = listener.accept().await.expect("accept");
            let _ = leer_peticion_http(&mut sock).await;
            let resp = "HTTP/1.1 302 Found\r\nLocation: http://example.com/mal.bin\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
            let _ = sock.write_all(resp.as_bytes()).await;
        });
        let estado = dir_temporal("downgrade");
        let destino = dir_temporal("downgrade-dest");
        let d = Directas::nueva_para_pruebas(&estado);
        let id = d
            .agregar(
                &format!("http://127.0.0.1:{port}/inicio"),
                Some("x.bin"),
                destino.clone(),
            )
            .expect("agregar");
        esperar_estado(&d, &id, EstadoDescarga::Error).await;
        let motivo = d.fallo(&id).expect("motivo");
        assert!(motivo.contains("no cifra"), "{motivo}");
        let _ = srv.await;
        let _ = std::fs::remove_dir_all(&estado);
        let _ = std::fs::remove_dir_all(&destino);
    }

    /// Con IPv6 a medias, la primera dirección no contesta y la segunda sí.
    #[tokio::test]
    async fn si_la_primera_direccion_no_va_se_usa_otra_de_las_comprobadas() {
        let escucha = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let buena = escucha.local_addr().expect("addr");
        let servidor = tokio::spawn(async move {
            let (mut toma, _) = escucha.accept().await.expect("accept");
            let _ = leer_peticion_http(&mut toma).await;
            let _ = toma
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 4\r\n\r\nhola")
                .await;
        });
        let muerta = SocketAddr::from(([0, 0, 0, 0, 0, 0, 0, 1], buena.port()));
        let cliente = cliente_fijado("sitio.invalid", &[muerta, buena], None, true)
            .map_err(ErrorIntento::into_motivo)
            .expect("cliente");
        let url = format!("http://sitio.invalid:{}/", buena.port());
        let dicho = cliente.get(url).send().await.expect("la segunda");
        assert_eq!(dicho.text().await.expect("texto"), "hola");
        servidor.await.expect("servidor");
    }

    #[tokio::test]
    async fn con_interfaz_inexistente_resuelve_por_doh_y_no_usa_dns_del_sistema() {
        let estado = dir_temporal("iface-doh");
        let d = Directas::nueva(&estado);
        d.con_interfaz(Some("undaload_noexiste_99".to_owned()));
        let err = d
            .resolver_y_verificar_ip("example.com", 443)
            .await
            .expect_err("debe fallar por DoH en interfaz inexistente");
        match err {
            ErrorIntento::Transitorio { motivo, .. } => {
                assert!(
                    motivo.contains("DoH") || motivo.contains("undaload_noexiste_99"),
                    "motivo inesperado: {motivo}"
                );
            }
            otro => {
                panic!(
                    "esperaba error transitorio DoH, obtuve: {}",
                    otro.into_motivo()
                )
            }
        }
        let _ = std::fs::remove_dir_all(&estado);
    }

    /// Se pregunta antes de bajar sin cifrar, se escriba como se escriba: quien conecta entiende todas estas.
    #[test]
    fn sin_cifrar_se_reconoce_como_lo_lee_quien_conecta() {
        for si in [
            "http://ejemplo.org/a",
            " HTTP://ejemplo.org/a",
            "http:/ejemplo.org/a",
            "http:ejemplo.org/a",
            "http:\\\\ejemplo.org\\a",
            "ht\ntp://ejemplo.org/a",
            "\u{1}http://ejemplo.org/a",
            "ftp://ejemplo.org/a",
            "http://",
        ] {
            assert!(va_en_claro(si), "{si:?}");
        }
        for no in [
            "https://ejemplo.org/a",
            "https://ejemplo.org/?de=http://otro.org",
            "magnet:?xt=urn:btih:00",
            "httpx://ejemplo.org",
            "",
        ] {
            assert!(!va_en_claro(no), "{no:?}");
        }
    }
}
