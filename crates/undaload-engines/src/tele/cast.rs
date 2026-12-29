//! Las teles y altavoces con lo de Google: Chromecast, Google TV, Android TV y Nest.
//!
//! Se habla por una conexión cifrada con mensajes cortos de JSON envueltos en protobuf. El aparato se
//! presenta con un certificado que se ha hecho él mismo, así que ninguna autoridad responde por él:
//! ver [`SoloEsta`].

use std::collections::HashMap;
use std::net::{Ipv4Addr, SocketAddrV4};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use serde_json::{Value, json};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWriteExt, WriteHalf};
use tokio::net::TcpStream;
use tokio::sync::{mpsc, watch};
use tokio::task::JoinSet;
use tokio::time::Instant;
use tokio_rustls::TlsConnector;
use tokio_rustls::client::TlsStream;
use tokio_rustls::rustls;
use tokio_rustls::rustls::client::danger::{
    HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier,
};
use tokio_rustls::rustls::crypto::{
    CryptoProvider, verify_tls12_signature, verify_tls13_signature,
};
use tokio_rustls::rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use tokio_rustls::rustls::{DigitallySignedStruct, SignatureScheme};

use super::casa::Red;
use super::{Cuenta, Estado, Fase, Pedido, Pedidos, Puesta, Tele};
use crate::Result;

/// El reproductor que traen todas.
const REPRODUCTOR: &str = "CC1AD845";
/// Lo que enseñan cuando no hacen nada.
const EN_REPOSO: &str = "E8C28D3C";
const YO: &str = "sender-0";
const APARATO: &str = "receiver-0";
const CONEXION: &str = "urn:x-cast:com.google.cast.tp.connection";
const LATIDO: &str = "urn:x-cast:com.google.cast.tp.heartbeat";
const DEL_APARATO: &str = "urn:x-cast:com.google.cast.receiver";
const DE_MEDIOS: &str = "urn:x-cast:com.google.cast.media";

/// Lo más que ocupa un mensaje, según Google.
const MAX_MENSAJE: usize = 64 * 1024;
const PLAZO: Duration = Duration::from_secs(5);
const RONDA: Duration = Duration::from_secs(1);
/// Cada cuánto se comprueba que sigue ahí.
const PULSO: Duration = Duration::from_secs(4);
/// Sin oírla en este tiempo, no está.
const CALLADA: Duration = Duration::from_secs(13);
/// Lo que se le deja para abrir su reproductor: encender la pantalla tarda.
const PARA_ABRIR: Duration = Duration::from_secs(25);
/// Lo que se le deja para empezar lo que se le pone.
const PARA_EMPEZAR: Duration = Duration::from_secs(45);
/// Al despertar puede no coger la primera.
const INTENTOS: u32 = 3;

/// Lo que vale lo que se sabe de un aparato sin volver a hablar con él. Cambian de certificado cada pocos
/// días, y con la app abierta tanto tiempo dejaría de reconocerlos.
const SE_RECUERDA: Duration = Duration::from_secs(6 * 3600);

/// Da por bueno el certificado de un aparato, y de ninguno más.
///
/// Nadie responde por él, así que la primera vez en esta sesión se apunta el que enseña y desde entonces
/// tiene que ser ese: si otro aparato se pone en su sitio, no se le manda nada. Que quien contesta tiene
/// la clave de ese certificado se comprueba siempre, y hasta entonces no se apunta. Vale solo para esta
/// conexión: el resto de la app no sabe que existe.
#[derive(Debug)]
struct SoloEsta {
    id: String,
    vistos: &'static Vistos,
    cripto: Arc<CryptoProvider>,
}

type Visto = (CertificateDer<'static>, Instant);

/// El certificado con el que se presentó cada aparato, y cuándo.
#[derive(Debug, Default)]
struct Vistos(Mutex<Option<HashMap<String, Visto>>>);

static VISTOS: Vistos = Vistos(Mutex::new(None));

impl Vistos {
    fn es_el_de_siempre(&self, id: &str, este: &CertificateDer<'_>) -> bool {
        let vistos = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let antes = vistos.as_ref().and_then(|v| v.get(id));
        antes.is_none_or(|(antes, cuando)| antes == este || cuando.elapsed() > SE_RECUERDA)
    }

    fn apuntar(&self, id: &str, este: &CertificateDer<'_>) {
        let mut vistos = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let este = (este.clone().into_owned(), Instant::now());
        vistos.get_or_insert_default().insert(id.to_owned(), este);
    }
}

impl ServerCertVerifier for SoloEsta {
    fn verify_server_cert(
        &self,
        suyo: &CertificateDer<'_>,
        _: &[CertificateDer<'_>],
        _: &ServerName<'_>,
        _: &[u8],
        _: UnixTime,
    ) -> std::result::Result<ServerCertVerified, rustls::Error> {
        if self.vistos.es_el_de_siempre(&self.id, suyo) {
            Ok(ServerCertVerified::assertion())
        } else {
            Err(rustls::CertificateError::ApplicationVerificationFailure.into())
        }
    }

    fn verify_tls12_signature(
        &self,
        mensaje: &[u8],
        suyo: &CertificateDer<'_>,
        firma: &DigitallySignedStruct,
    ) -> std::result::Result<HandshakeSignatureValid, rustls::Error> {
        let como = &self.cripto.signature_verification_algorithms;
        verify_tls12_signature(mensaje, suyo, firma, como)
    }

    fn verify_tls13_signature(
        &self,
        mensaje: &[u8],
        suyo: &CertificateDer<'_>,
        firma: &DigitallySignedStruct,
    ) -> std::result::Result<HandshakeSignatureValid, rustls::Error> {
        let como = &self.cripto.signature_verification_algorithms;
        verify_tls13_signature(mensaje, suyo, firma, como)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.cripto
            .signature_verification_algorithms
            .supported_schemes()
    }
}

async fn conectar(id: &str, red: &Red, ip: Ipv4Addr, puerto: u16) -> Result<TlsStream<TcpStream>> {
    let cripto = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
    let config = rustls::ClientConfig::builder_with_provider(cripto.clone())
        .with_safe_default_protocol_versions()?
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(SoloEsta {
            id: id.to_owned(),
            vistos: &VISTOS,
            cripto,
        }))
        .with_no_client_auth();
    let tcp = red.conectar(SocketAddrV4::new(ip, puerto)).await?;
    tcp.set_nodelay(true)?;
    let nombre = ServerName::IpAddress(std::net::IpAddr::from(ip).into());
    let tls = TlsConnector::from(Arc::new(config)).connect(nombre, tcp);
    let tls = tokio::time::timeout(PLAZO, tls).await??;
    // Ya se sabe que la clave es suya.
    if let Some([suyo, ..]) = tls.get_ref().1.peer_certificates() {
        VISTOS.apuntar(id, suyo);
    }
    Ok(tls)
}

/// Lo que dice el aparato.
#[derive(Debug, PartialEq)]
struct Mensaje {
    de: String,
    espacio: String,
    dice: Value,
}

fn numero(mut n: u64, en: &mut Vec<u8>) {
    while n >= 0x80 {
        en.push(n as u8 | 0x80);
        n >>= 7;
    }
    en.push(n as u8);
}

/// Un mensaje con su tamaño delante. Los campos: 1 versión, 2 de quién, 3 a quién, 4 espacio, 5 clase
/// (cero es texto) y 6 lo que dice.
fn escribir(a: &str, espacio: &str, dice: &str) -> Vec<u8> {
    let mut m = vec![0x08, 0];
    for (campo, texto) in [(2_u8, YO), (3, a), (4, espacio)] {
        m.push(campo << 3 | 2);
        numero(texto.len() as u64, &mut m);
        m.extend_from_slice(texto.as_bytes());
    }
    m.extend_from_slice(&[0x28, 0, 0x32]);
    numero(dice.len() as u64, &mut m);
    m.extend_from_slice(dice.as_bytes());
    let mut todo = (m.len() as u32).to_be_bytes().to_vec();
    todo.append(&mut m);
    todo
}

fn leer_numero(datos: &mut &[u8]) -> Option<u64> {
    let mut n = 0_u64;
    for i in 0..10 {
        let (b, resto) = datos.split_first()?;
        *datos = resto;
        n |= u64::from(b & 0x7f).checked_shl(7 * i)?;
        if b & 0x80 == 0 {
            return Some(n);
        }
    }
    None
}

/// Entiende un mensaje. Los que llevan otra cosa que JSON no interesan.
fn entender(mut datos: &[u8]) -> Option<Mensaje> {
    let (mut de, mut espacio, mut dice) = (String::new(), String::new(), None);
    while !datos.is_empty() {
        let clave = leer_numero(&mut datos)?;
        match clave & 7 {
            0 => {
                leer_numero(&mut datos)?;
            }
            1 => datos = datos.get(8..)?,
            5 => datos = datos.get(4..)?,
            2 => {
                let largo = usize::try_from(leer_numero(&mut datos)?).ok()?;
                let (este, resto) = datos.split_at_checked(largo)?;
                datos = resto;
                match clave >> 3 {
                    2 => de = String::from_utf8_lossy(este).into_owned(),
                    4 => espacio = String::from_utf8_lossy(este).into_owned(),
                    6 => dice = serde_json::from_slice(este).ok(),
                    _ => {}
                }
            }
            _ => return None,
        }
    }
    Some(Mensaje {
        de,
        espacio,
        dice: dice?,
    })
}

/// Pasa lo que diga el aparato hasta que se calle o diga algo imposible.
async fn escuchar(mut de: impl AsyncRead + Unpin, a: mpsc::Sender<Mensaje>) {
    let mut datos = Vec::new();
    while let Ok(largo) = de.read_u32().await {
        // Antes de hacerle sitio: el tamaño lo dice él.
        let Some(largo) = usize::try_from(largo).ok().filter(|l| *l <= MAX_MENSAJE) else {
            return;
        };
        datos.resize(largo, 0);
        if de.read_exact(&mut datos).await.is_err() {
            return;
        }
        if let Some(m) = entender(&datos)
            && a.send(m).await.is_err()
        {
            return;
        }
    }
}

struct Linea {
    escribe: WriteHalf<TlsStream<TcpStream>>,
    pedidos: u64,
}

impl Linea {
    async fn decir(&mut self, a: &str, espacio: &str, que: &Value) -> Result<()> {
        let m = escribir(a, espacio, &que.to_string());
        tokio::time::timeout(PLAZO, async {
            self.escribe.write_all(&m).await?;
            self.escribe.flush().await
        })
        .await??;
        Ok(())
    }

    /// Como [`Self::decir`], con un número por el que se reconoce la respuesta.
    async fn pedir(&mut self, a: &str, espacio: &str, mut que: Value) -> Result<u64> {
        self.pedidos += 1;
        que["requestId"] = self.pedidos.into();
        self.decir(a, espacio, &que).await?;
        Ok(self.pedidos)
    }
}

/// El reproductor de la tele, abierto para esto.
struct Sesion {
    id: String,
    transporte: String,
}

/// Lo que se le ha puesto y en qué punto está.
struct Puesto {
    cual: Puesta,
    cuando: Instant,
    /// Número con el que se le pidió, cuando ya se le ha pedido.
    pedido: Option<u64>,
    /// El que le ha dado la tele.
    medio: Option<i64>,
    textos_puestos: bool,
}

struct Charla<'a> {
    linea: Linea,
    cuenta: Cuenta<'a>,
    sesion: Option<Sesion>,
    puesto: Option<Puesto>,
    abriendo: Option<Instant>,
}

/// Lleva la tele hasta que se suelta el mando.
pub(super) async fn manejar(
    tele: &Tele,
    puerto: u16,
    mut pedidos: Pedidos,
    a: &watch::Sender<Estado>,
) {
    let mut cuenta = Cuenta::nueva(a);
    let mut conexion = None;
    for intento in 0..INTENTOS {
        if intento > 0 {
            tokio::time::sleep(RONDA).await;
        }
        if pedidos.llegan.is_closed() {
            return;
        }
        match conectar(&tele.id, &tele.red, tele.ip, puerto).await {
            Ok(c) => {
                conexion = Some(c);
                break;
            }
            Err(e) => undaload_sistema::diario::anotar("tele", e),
        }
    }
    let Some(conexion) = conexion else {
        cuenta.fase(Fase::Perdida);
        return;
    };
    let (lee, escribe) = tokio::io::split(conexion);
    let (envia, mut llega) = mpsc::channel(32);
    // Al soltarlo se deja de escuchar.
    let mut oyente = JoinSet::new();
    oyente.spawn(escuchar(lee, envia));
    let mut c = Charla {
        linea: Linea {
            escribe,
            pedidos: 0,
        },
        cuenta,
        sesion: None,
        puesto: None,
        abriendo: None,
    };
    let saludo = async {
        c.linea
            .decir(APARATO, CONEXION, &json!({"type": "CONNECT"}))
            .await?;
        c.linea
            .pedir(APARATO, DEL_APARATO, json!({"type": "GET_STATUS"}))
            .await
    };
    if saludo.await.is_err() {
        c.cuenta.fase(Fase::Perdida);
        return;
    }
    let mut oida = Instant::now();
    let mut pulsado = Instant::now();
    let mut ronda = tokio::time::interval(RONDA);
    ronda.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        let hecho = tokio::select! {
            pedido = pedidos.siguiente() => match pedido {
                Some(p) => c.atender(p).await,
                None => break,
            },
            mensaje = llega.recv() => match mensaje {
                Some(m) => {
                    oida = Instant::now();
                    c.oir(m).await
                }
                None => Err("ha colgado".into()),
            },
            _ = ronda.tick() => {
                if oida.elapsed() > CALLADA {
                    Err("no contesta".into())
                } else {
                    c.ronda(&mut pulsado).await
                }
            }
        };
        if let Err(e) = hecho {
            undaload_sistema::diario::anotar("tele", e);
            c.cuenta.fase(Fase::Perdida);
        }
        if c.cuenta.ahora.fase.terminal() {
            return;
        }
    }
    c.despedirse().await;
}

impl Charla<'_> {
    async fn despedirse(&mut self) {
        if let Some(s) = self.sesion.take() {
            let parar = json!({"type": "STOP", "sessionId": s.id});
            let _ = self.linea.pedir(APARATO, DEL_APARATO, parar).await;
        }
        let _ = self
            .linea
            .decir(APARATO, CONEXION, &json!({"type": "CLOSE"}))
            .await;
        let _ = tokio::time::timeout(PLAZO, self.linea.escribe.shutdown()).await;
    }

    async fn ronda(&mut self, pulsado: &mut Instant) -> Result<()> {
        if pulsado.elapsed() >= PULSO {
            *pulsado = Instant::now();
            self.linea
                .decir(APARATO, LATIDO, &json!({"type": "PING"}))
                .await?;
        }
        if self.abriendo.is_some_and(|d| d.elapsed() > PARA_ABRIR) {
            return Err("no abre su reproductor".into());
        }
        let Some(p) = &self.puesto else { return Ok(()) };
        if self.cuenta.ahora.fase == Fase::Cargando
            && p.pedido.is_some()
            && p.cuando.elapsed() > PARA_EMPEZAR
        {
            self.no_admite("no empieza");
            return Ok(());
        }
        // Solo cuenta por dónde va si se le pregunta.
        if p.pedido.is_some() {
            self.al_medio(json!({"type": "GET_STATUS"}), false).await?;
        }
        Ok(())
    }

    fn no_admite(&mut self, por_que: &str) {
        undaload_sistema::diario::anotar("tele", por_que);
        self.puesto = None;
        self.cuenta.fase(Fase::NoAdmite);
    }

    /// Le pide algo al reproductor de la tele; si `de_este`, sobre lo que se le ha puesto.
    async fn al_medio(&mut self, mut que: Value, de_este: bool) -> Result<()> {
        let Some(s) = &self.sesion else {
            return Ok(());
        };
        if de_este {
            let Some(medio) = self.puesto.as_ref().and_then(|p| p.medio) else {
                return Ok(());
            };
            que["mediaSessionId"] = medio.into();
        }
        self.linea.pedir(&s.transporte, DE_MEDIOS, que).await?;
        Ok(())
    }

    async fn atender(&mut self, pedido: Pedido) -> Result<()> {
        match pedido {
            Pedido::Poner(p) => {
                self.cuenta.empieza(&p);
                self.puesto = Some(Puesto {
                    cual: *p,
                    cuando: Instant::now(),
                    pedido: None,
                    medio: None,
                    textos_puestos: false,
                });
                if self.sesion.is_some() {
                    self.cargar().await?;
                } else if self.abriendo.is_none() {
                    self.abriendo = Some(Instant::now());
                    let abrir = json!({"type": "LAUNCH", "appId": REPRODUCTOR});
                    self.linea.pedir(APARATO, DEL_APARATO, abrir).await?;
                }
            }
            Pedido::Sonar(si) => {
                let Some(p) = &mut self.puesto else {
                    return Ok(());
                };
                p.cual.sonar = si;
                self.cuenta.ahora.pausa = !si;
                self.cuenta.contar();
                let que = if si { "PLAY" } else { "PAUSE" };
                self.al_medio(json!({"type": que}), true).await?;
            }
            Pedido::Ir(a) => {
                let Some(p) = &mut self.puesto else {
                    return Ok(());
                };
                self.cuenta.salta(a);
                // Al acabar, la tele lo suelta: para volver atrás hay que ponerlo otra vez.
                if p.medio.is_none() {
                    p.cual.desde = a;
                    if self.cuenta.ahora.fase == Fase::Acabada {
                        p.cual.sonar = true;
                        self.cuenta.empieza(&p.cual);
                        self.cargar().await?;
                    }
                    return Ok(());
                }
                self.al_medio(json!({"type": "SEEK", "currentTime": a}), true)
                    .await?;
            }
            Pedido::Volumen(v) => {
                if self.cuenta.ahora.volumen.is_some() {
                    self.cuenta.ahora.volumen = Some(v);
                    self.cuenta.contar();
                    let que = json!({"type": "SET_VOLUME", "volume": {"level": v / 100.0}});
                    self.linea.pedir(APARATO, DEL_APARATO, que).await?;
                }
            }
            Pedido::Silencio(si) => {
                self.cuenta.ahora.silencio = si;
                self.cuenta.contar();
                let que = json!({"type": "SET_VOLUME", "volume": {"muted": si}});
                self.linea.pedir(APARATO, DEL_APARATO, que).await?;
            }
        }
        Ok(())
    }

    async fn cargar(&mut self) -> Result<()> {
        let (Some(s), Some(p)) = (&self.sesion, &mut self.puesto) else {
            return Ok(());
        };
        p.medio = None;
        p.textos_puestos = false;
        p.cuando = Instant::now();
        let que = carga(&p.cual);
        p.pedido = Some(self.linea.pedir(&s.transporte, DE_MEDIOS, que).await?);
        Ok(())
    }

    async fn oir(&mut self, m: Mensaje) -> Result<()> {
        let tipo = m.dice["type"].as_str().unwrap_or_default();
        match (m.espacio.as_str(), tipo) {
            (LATIDO, "PING") => {
                let pong = json!({"type": "PONG"});
                self.linea.decir(&m.de, LATIDO, &pong).await?;
            }
            (CONEXION, "CLOSE") => {
                if self.sesion.as_ref().is_some_and(|s| s.transporte == m.de) {
                    self.sesion = None;
                    self.se_ha_ido(false);
                }
            }
            (DEL_APARATO, "RECEIVER_STATUS") => self.del_aparato(&m.dice["status"]).await?,
            (DEL_APARATO, "LAUNCH_ERROR") => return Err("no abre su reproductor".into()),
            (DE_MEDIOS, "MEDIA_STATUS") => {
                let responde_a = m.dice["requestId"].as_u64();
                match m.dice["status"].as_array().map(Vec::as_slice) {
                    // Ya no tiene nada puesto.
                    Some([]) if self.cuenta.ahora.fase == Fase::Viendose => self.se_acaba(),
                    Some(todos) => {
                        for e in todos.iter().take(4) {
                            self.del_medio(e, responde_a).await?;
                        }
                    }
                    None => {}
                }
            }
            (DE_MEDIOS, "LOAD_FAILED" | "LOAD_CANCELLED" | "INVALID_REQUEST") => {
                let de_esta = self.puesto.as_ref().and_then(|p| p.pedido);
                if de_esta.is_some() && m.dice["requestId"].as_u64() == de_esta {
                    self.no_admite(tipo);
                }
            }
            _ => {}
        }
        Ok(())
    }

    /// Ha terminado o la han parado: la tele ya no tiene lo que se le puso.
    fn se_acaba(&mut self) {
        let Some(p) = &mut self.puesto else { return };
        p.medio = None;
        p.pedido = None;
        let dura = p.cual.duracion;
        self.cuenta.se_para(dura);
    }

    /// Se ha cerrado el reproductor de la tele.
    fn se_ha_ido(&mut self, con_otra: bool) {
        if self.puesto.is_some() && self.cuenta.ahora.fase != Fase::Acabada {
            let fase = if con_otra {
                Fase::Ocupada
            } else {
                Fase::Parada
            };
            self.cuenta.fase(fase);
        }
    }

    async fn del_aparato(&mut self, estado: &Value) -> Result<()> {
        let volumen = &estado["volume"];
        if volumen.is_object() {
            let fijo = volumen["controlType"] == "fixed";
            let nivel = volumen["level"].as_f64().filter(|_| !fijo);
            self.cuenta.ahora.volumen = nivel.map(|n| (n.clamp(0.0, 1.0) * 100.0) as f32);
            self.cuenta.ahora.silencio = volumen["muted"].as_bool().unwrap_or_default();
        }
        if self.cuenta.ahora.fase == Fase::Conectando {
            self.cuenta.ahora.fase = Fase::Conectada;
        }
        self.cuenta.contar();
        let apps = estado["applications"]
            .as_array()
            .map_or(&[][..], Vec::as_slice);
        if let Some(s) = &self.sesion {
            if !apps.iter().any(|a| a["sessionId"] == s.id.as_str()) {
                self.sesion = None;
                let con_otra = apps
                    .iter()
                    .any(|a| a["appId"] != EN_REPOSO && a["isIdleScreen"] != true);
                self.se_ha_ido(con_otra);
            }
            return Ok(());
        }
        // Solo se entra en el que se ha pedido abrir.
        if self.abriendo.is_none() {
            return Ok(());
        }
        let nuestra = apps.iter().find(|a| a["appId"] == REPRODUCTOR);
        let datos = nuestra.and_then(|a| {
            Some(Sesion {
                id: a["sessionId"].as_str()?.to_owned(),
                transporte: a["transportId"].as_str()?.to_owned(),
            })
        });
        if let Some(s) = datos {
            self.abriendo = None;
            self.linea
                .decir(&s.transporte, CONEXION, &json!({"type": "CONNECT"}))
                .await?;
            self.sesion = Some(s);
            self.cargar().await?;
        }
        Ok(())
    }

    async fn del_medio(&mut self, e: &Value, responde_a: Option<u64>) -> Result<()> {
        let Some(p) = &mut self.puesto else {
            return Ok(());
        };
        let medio = e["mediaSessionId"].as_i64();
        let que = e["media"]["contentId"].as_str();
        if p.medio.is_none() {
            let es_esta = que == Some(p.cual.url.as_str())
                || (p.pedido.is_some() && responde_a == p.pedido && que.is_none());
            // El final de lo que había antes llega como respuesta a lo nuevo.
            let de_antes = matches!(e["idleReason"].as_str(), Some("INTERRUPTED" | "CANCELLED"));
            if !es_esta || de_antes || p.pedido.is_none() {
                return Ok(());
            }
            p.medio = medio;
        } else if medio != p.medio {
            if que.is_some_and(|q| q != p.cual.url) {
                // Alguien ha puesto otra cosa desde su móvil.
                self.cuenta.fase(Fase::Ocupada);
            }
            return Ok(());
        }
        if let Some(t) = e["currentTime"].as_f64() {
            self.cuenta.va_por(t);
        }
        let texto = e["media"]["tracks"]
            .as_array()
            .and_then(|t| t.iter().find(|t| t["type"] == "TEXT"))
            .and_then(|t| t["trackId"].as_i64());
        match e["playerState"].as_str().unwrap_or_default() {
            estado @ ("PLAYING" | "PAUSED" | "BUFFERING") => {
                let cargando = self.cuenta.ahora.fase == Fase::Cargando;
                self.cuenta.ahora.esperando = estado == "BUFFERING";
                if estado == "BUFFERING" && cargando {
                    self.cuenta.contar();
                    return Ok(());
                }
                if estado != "BUFFERING" {
                    self.cuenta.ahora.pausa = estado == "PAUSED";
                }
                let encender = texto.filter(|_| p.cual.textos_dentro && !p.textos_puestos);
                p.textos_puestos |= encender.is_some();
                self.cuenta.fase(Fase::Viendose);
                if let Some(id) = encender {
                    let que = json!({"type": "EDIT_TRACKS_INFO", "activeTrackIds": [id]});
                    self.al_medio(que, true).await?;
                }
            }
            "IDLE" => match e["idleReason"].as_str().unwrap_or_default() {
                "FINISHED" => {
                    p.medio = None;
                    p.pedido = None;
                    self.cuenta.fase(Fase::Acabada);
                }
                "ERROR" => self.no_admite("se ha parado con un error"),
                "CANCELLED" => self.cuenta.fase(Fase::Parada),
                "INTERRUPTED" => self.cuenta.fase(Fase::Ocupada),
                _ => {}
            },
            _ => {}
        }
        Ok(())
    }
}

/// Lo que hay que pedirle para que ponga `p`.
fn carga(p: &Puesta) -> Value {
    let mut medio = json!({
        "contentId": p.url,
        "contentType": p.mime,
        "streamType": "BUFFERED",
        "metadata": {"metadataType": if p.de_audio { 3 } else { 0 }, "title": p.titulo},
        "textTrackStyle": {
            "backgroundColor": "#00000000",
            "foregroundColor": "#FFFFFFFF",
            "edgeType": "OUTLINE",
            "edgeColor": "#000000FF",
            "fontScale": 1.0,
        },
    });
    if let Some(d) = p.duracion {
        medio["duration"] = d.into();
    }
    if crate::emision::es_lista(&p.mime) {
        // Sin decirlo, los antiguos esperan trozos de los de antes.
        medio["hlsSegmentFormat"] = "fmp4".into();
        medio["hlsVideoSegmentFormat"] = "fmp4".into();
    }
    let mut activos = json!([]);
    if let Some(t) = &p.textos {
        medio["tracks"] = json!([{
            "trackId": 1,
            "type": "TEXT",
            "subtype": "SUBTITLES",
            "trackContentId": t.url,
            "trackContentType": "text/vtt",
            "name": "Subtítulos",
            "language": t.idioma.unwrap_or("es"),
        }]);
        activos = json!([1]);
    }
    json!({
        "type": "LOAD",
        "media": medio,
        "autoplay": p.sonar,
        // Siempre: sin él, lo que aún se está convirtiendo empezaría por el final.
        "currentTime": p.desde,
        "activeTrackIds": activos,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn un_mensaje_va_y_vuelve() {
        let dice = json!({"type": "PING", "largo": "ñ".repeat(200)});
        let m = escribir(APARATO, LATIDO, &dice.to_string());
        let largo = u32::from_be_bytes([m[0], m[1], m[2], m[3]]) as usize;
        assert_eq!(largo, m.len() - 4);
        let leido = entender(&m[4..]).expect("se entiende");
        assert_eq!(
            leido,
            Mensaje {
                de: YO.into(),
                espacio: LATIDO.into(),
                dice
            }
        );
        for corte in 4..m.len() {
            assert_eq!(entender(&m[4..corte]), None, "cortado en {corte}");
        }
        assert_eq!(entender(&[0xff; 40]), None);
        assert_eq!(entender(&[0x32, 0xff, 0xff, 0xff, 0xff, 0x7f, 1]), None);
    }

    #[tokio::test]
    async fn quien_anuncia_un_mensaje_imposible_no_ocupa_memoria() {
        let (envia, mut llega) = mpsc::channel(1);
        let mut datos = vec![0xff, 0xff, 0xff, 0xf0];
        datos.extend_from_slice(&[0; 64]);
        escuchar(datos.as_slice(), envia).await;
        assert!(llega.recv().await.is_none());
    }

    #[test]
    fn el_certificado_de_un_aparato_no_vale_para_otro_ni_cambia_por_el_camino() {
        let vistos = Vistos::default();
        let (uno, otro) = (
            CertificateDer::from(vec![1, 2, 3]),
            CertificateDer::from(vec![4, 5, 6]),
        );
        assert!(vistos.es_el_de_siempre("salón", &uno));
        assert!(
            vistos.es_el_de_siempre("salón", &otro),
            "sin demostrar nada no se apunta"
        );
        vistos.apuntar("salón", &uno);
        assert!(vistos.es_el_de_siempre("salón", &uno));
        assert!(!vistos.es_el_de_siempre("salón", &otro));
        assert!(vistos.es_el_de_siempre("cocina", &otro));
    }

    #[test]
    fn lo_que_se_convierte_empieza_por_donde_se_pide() {
        let p = Puesta {
            numero: 1,
            url: "http://192.168.1.4:5/x/lista.m3u8".into(),
            mime: "application/x-mpegurl".into(),
            titulo: "Sintel".into(),
            de_audio: false,
            desde: 0.0,
            duracion: None,
            textos: None,
            textos_dentro: true,
            entero: false,
            sonar: false,
        };
        let c = carga(&p);
        assert_eq!(c["currentTime"], 0.0);
        assert_eq!(c["autoplay"], false);
        assert_eq!(c["media"]["hlsVideoSegmentFormat"], "fmp4");
        assert_eq!(c["media"].get("duration"), None);
        assert_eq!(c["activeTrackIds"], json!([]));
    }
}
