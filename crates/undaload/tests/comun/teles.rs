//! Teles de mentira en este Mac: una con lo de Google y otra del estándar, que se portan como se les
//! diga. Piden de verdad lo que se les pone, y apuntan todo lo que se les manda. Aquí no se habla con
//! ningún aparato de nadie: todo es 127.0.0.1.

#![allow(dead_code, reason = "cada prueba usa las que necesita")]

use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream, UdpSocket};
use tokio::task::JoinSet;
use tokio_rustls::TlsAcceptor;
use tokio_rustls::rustls::pki_types::pem::PemObject;
use tokio_rustls::rustls::pki_types::{CertificateDer, PrivateKeyDer};
use tokio_rustls::rustls::{self, ServerConfig};
use undaload_engines::tele::{Destinos, Red};

/// Cómo se porta.
#[derive(Clone, Debug, Default)]
pub struct Manera {
    /// No puede con las primeras tantas cosas que se le ponen.
    pub rechaza: usize,
    /// Rechaza todo lo que no sea de este tipo.
    pub solo: Option<&'static str>,
    /// Se apaga a los tantos milisegundos de empezar.
    pub se_apaga: Option<u64>,
    /// Alguien pone otra cosa.
    pub la_usan: Option<u64>,
    /// La paran con el mando.
    pub la_paran: Option<u64>,
    /// Lo que dura lo que se ve, para que acabe.
    pub acaba: Option<f64>,
    /// Contesta con un mensaje imposible de grande.
    pub enorme: bool,
    /// La descripción que da, en lugar de la buena.
    pub descripcion: Option<String>,
    /// Deja la respuesta a medias y no cuelga.
    pub a_medias: bool,
    /// Dónde dice que está, en lugar de la verdad.
    pub ubicacion: Option<String>,
    /// Lo que dice que admite.
    pub admite: Option<&'static str>,
    /// Dice que aún no a los primeros tantos saltos.
    pub no_salta: usize,
    /// Tarda tantos milisegundos en saltar.
    pub salta_lento: u64,
    /// No deja mover el volumen.
    pub volumen_fijo: bool,
}

/// Lo que ha pasado en ella.
#[derive(Debug, Default)]
pub struct Diario {
    /// Órdenes, por su nombre y en su orden.
    pub ordenes: Vec<String>,
    /// Lo que se le ha puesto, tal como llegó.
    pub puestas: Vec<String>,
    /// Lo que ha pedido: dirección, código, tipo y cuánto ha recibido.
    pub pedidas: Vec<(String, u16, String, usize)>,
    /// Los subtítulos que ha leído.
    pub textos: Vec<String>,
    /// Lo primero de lo último que ha pedido.
    pub datos: Vec<u8>,
    pub segundo: f64,
    pub en_marcha: bool,
    pub volumen: f64,
    pub callada: bool,
    desde: Option<Instant>,
    empezada: Option<Instant>,
}

impl Diario {
    pub fn ha_hecho(&self, orden: &str) -> bool {
        self.ordenes.iter().any(|o| o == orden)
    }

    fn ahora(&self) -> f64 {
        let corre = self.desde.filter(|_| self.en_marcha);
        self.segundo + corre.map_or(0.0, |d| d.elapsed().as_secs_f64())
    }

    fn poner(&mut self, segundo: f64, en_marcha: bool) {
        self.segundo = segundo;
        self.en_marcha = en_marcha;
        self.desde = Some(Instant::now());
        self.empezada.get_or_insert_with(Instant::now);
    }

    fn marcha(&mut self, si: bool) {
        self.segundo = self.ahora();
        self.en_marcha = si;
        self.desde = Some(Instant::now());
    }

    fn pasado(&self, plazo: Option<u64>) -> bool {
        plazo.is_some_and(|p| {
            self.empezada
                .is_some_and(|e| e.elapsed() > Duration::from_millis(p))
        })
    }
}

/// Una tele encendida. Al soltarla se apaga.
pub struct Falsa {
    /// Lo que ha pasado en ella.
    pub diario: Arc<Mutex<Diario>>,
    /// Dónde se pregunta por ella.
    pub preguntas: SocketAddrV4,
    /// Dónde atiende.
    pub puerto: u16,
    tareas: JoinSet<()>,
}

impl Falsa {
    pub fn mirar<T>(&self, que: impl FnOnce(&mut Diario) -> T) -> T {
        que(&mut self.diario.lock().unwrap_or_else(PoisonError::into_inner))
    }

    pub fn apagar(&mut self) {
        self.tareas.abort_all();
    }
}

/// Un sitio de este Mac donde no contesta nadie.
pub async fn nadie() -> SocketAddrV4 {
    let (s, d) = oido().await;
    // Se queda ocupado: así no lo coge otro.
    std::mem::forget(s);
    d
}

async fn oido() -> (UdpSocket, SocketAddrV4) {
    let s = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0))
        .await
        .expect("oído");
    let SocketAddr::V4(d) = s.local_addr().expect("dirección") else {
        unreachable!("es IPv4")
    };
    (s, d)
}

/// Donde preguntar por estas, y por nadie más.
pub async fn destinos(google: Option<&Falsa>, estandar: Option<&Falsa>) -> Destinos {
    let mdns = match google {
        Some(f) => f.preguntas,
        None => nadie().await,
    };
    let ssdp = match estandar {
        Some(f) => f.preguntas,
        None => nadie().await,
    };
    Destinos {
        mdns,
        ssdp,
        redes: vec![Red::propia()],
    }
}

/// Pide lo que se le ha puesto, como haría una tele, y lo apunta.
async fn pedir(diario: &Mutex<Diario>, url: &str) -> bool {
    let Ok(mut r) = reqwest::Client::new()
        .get(url)
        .header("Origin", "https://www.gstatic.com")
        .timeout(Duration::from_secs(20))
        .send()
        .await
    else {
        return false;
    };
    let tipo = r
        .headers()
        .get("content-type")
        .and_then(|t| t.to_str().ok())
        .unwrap_or_default()
        .to_owned();
    let estado = r.status().as_u16();
    let mut datos = Vec::new();
    while let Ok(Some(trozo)) = r.chunk().await {
        datos.extend_from_slice(&trozo);
        // Para empezar basta: mientras lo lee no atiende a nada más.
        if datos.len() > 512 * 1024 {
            break;
        }
    }
    let texto = String::from_utf8_lossy(&datos).into_owned();
    let mut d = diario.lock().unwrap_or_else(PoisonError::into_inner);
    d.pedidas
        .push((url.to_owned(), estado, tipo.clone(), datos.len()));
    if tipo.contains("vtt") || tipo.contains("srt") {
        d.textos.push(texto);
    } else {
        d.datos = datos;
    }
    estado < 300
}

/// Sigue una lista de trozos hasta el primero de imagen.
async fn seguir_lista(diario: &Mutex<Diario>, url: &str) -> bool {
    let mut url = url.to_owned();
    for _ in 0..3 {
        if !pedir(diario, &url).await {
            return false;
        }
        let texto = {
            let d = diario.lock().unwrap_or_else(PoisonError::into_inner);
            String::from_utf8_lossy(&d.datos).into_owned()
        };
        if !texto.starts_with("#EXTM3U") {
            return true;
        }
        let Some(dentro) = texto.lines().find(|l| !l.starts_with('#') && !l.is_empty()) else {
            return false;
        };
        let base = url.rsplit_once('/').map_or("", |(b, _)| b).to_owned();
        url = format!("{base}/{dentro}");
    }
    true
}

// --- La de Google ---------------------------------------------------------------------------

fn nombre_dns(p: &mut Vec<u8>, nombre: &str) {
    for trozo in nombre.split('.') {
        p.push(trozo.len() as u8);
        p.extend_from_slice(trozo.as_bytes());
    }
    p.push(0);
}

fn registro(p: &mut Vec<u8>, de: &str, tipo: u16, dentro: &[u8]) {
    nombre_dns(p, de);
    p.extend_from_slice(&tipo.to_be_bytes());
    p.extend_from_slice(&[0, 1, 0, 0, 0, 120]);
    p.extend_from_slice(&(dentro.len() as u16).to_be_bytes());
    p.extend_from_slice(dentro);
}

fn anuncio(nombre: &str, modelo: &str, puerto: u16) -> Vec<u8> {
    const SERVICIO: &str = "_googlecast._tcp.local";
    let suyo = format!("cc-{puerto}.{SERVICIO}");
    let mut p = vec![0, 0, 0x84, 0, 0, 0, 0, 1, 0, 0, 0, 3];
    let mut dentro = Vec::new();
    nombre_dns(&mut dentro, &suyo);
    registro(&mut p, SERVICIO, 12, &dentro);
    let mut srv = vec![0, 0, 0, 0];
    srv.extend_from_slice(&puerto.to_be_bytes());
    nombre_dns(&mut srv, "cc.local");
    registro(&mut p, &suyo, 33, &srv);
    let mut txt = Vec::new();
    for d in [
        format!("id=cc{puerto}"),
        format!("fn={nombre}"),
        format!("md={modelo}"),
        "ca=4101".to_owned(),
    ] {
        txt.push(d.len() as u8);
        txt.extend_from_slice(d.as_bytes());
    }
    registro(&mut p, &suyo, 16, &txt);
    registro(&mut p, "cc.local", 1, &[127, 0, 0, 1]);
    p
}

/// Un certificado hecho por el propio aparato, como los suyos. Se hace cada vez: aquí no se guarda
/// ninguna clave.
fn certificado() -> ServerConfig {
    // La hora no basta: dos pruebas que empiezan a la vez compartirían carpeta.
    static CUANTAS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let carpeta = std::env::temp_dir().join(format!(
        "undaload-falsa-{}-{}",
        std::process::id(),
        CUANTAS.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&carpeta).expect("carpeta");
    let (clave, cert) = (carpeta.join("c.pem"), carpeta.join("d.pem"));
    // Con extensiones, para que salga en la versión 3, que es la que hacen ellos.
    let como = carpeta.join("como.cnf");
    std::fs::write(
        &como,
        "[req]\ndistinguished_name=n\nx509_extensions=v\n[n]\n[v]\nsubjectKeyIdentifier=hash\n",
    )
    .expect("configuración");
    let hecho = std::process::Command::new("/usr/bin/openssl")
        .args(["req", "-x509", "-newkey", "rsa:2048", "-nodes"])
        .args(["-days", "2", "-config"])
        .arg(&como)
        .args(["-subj", "/CN=aparato-de-mentira", "-keyout"])
        .arg(&clave)
        .arg("-out")
        .arg(&cert)
        .output()
        .expect("openssl");
    assert!(
        hecho.status.success(),
        "openssl no hace el certificado: {}",
        String::from_utf8_lossy(&hecho.stderr)
    );
    let certs = vec![CertificateDer::from_pem_file(&cert).expect("certificado")];
    let clave = PrivateKeyDer::from_pem_file(&clave).expect("clave");
    let _ = std::fs::remove_dir_all(carpeta);
    ServerConfig::builder_with_provider(Arc::new(rustls::crypto::aws_lc_rs::default_provider()))
        .with_safe_default_protocol_versions()
        .expect("versiones")
        .with_no_client_auth()
        .with_single_cert(certs, clave)
        .expect("certificado")
}

fn numero(mut n: usize, en: &mut Vec<u8>) {
    while n >= 0x80 {
        en.push(n as u8 | 0x80);
        n >>= 7;
    }
    en.push(n as u8);
}

fn envuelto(de: &str, espacio: &str, dice: &Value) -> Vec<u8> {
    let dice = dice.to_string();
    let mut m = vec![8, 0];
    for (campo, t) in [(0x12, de), (0x1a, "*"), (0x22, espacio)] {
        m.push(campo);
        numero(t.len(), &mut m);
        m.extend_from_slice(t.as_bytes());
    }
    m.extend_from_slice(&[0x28, 0, 0x32]);
    numero(dice.len(), &mut m);
    m.extend_from_slice(dice.as_bytes());
    let mut todo = (m.len() as u32).to_be_bytes().to_vec();
    todo.extend(m);
    todo
}

/// Lo que llega: a quién, en qué espacio y qué dice.
async fn leido(de: &mut (impl AsyncRead + Unpin)) -> Option<(String, String, Value)> {
    let largo = de.read_u32().await.ok()? as usize;
    let mut m = vec![0; largo];
    de.read_exact(&mut m).await.ok()?;
    let (mut a, mut espacio, mut dice) = (String::new(), String::new(), Value::Null);
    let mut i = 0;
    while i < m.len() {
        let clave = m[i];
        i += 1;
        let (mut n, mut mueve) = (0_usize, 0);
        loop {
            let b = m[i];
            i += 1;
            n |= usize::from(b & 0x7f) << mueve;
            mueve += 7;
            if b & 0x80 == 0 {
                break;
            }
        }
        if clave & 7 == 2 {
            let t = String::from_utf8_lossy(&m[i..i + n]).into_owned();
            i += n;
            match clave >> 3 {
                3 => a = t,
                4 => espacio = t,
                6 => dice = serde_json::from_str(&t).unwrap_or_default(),
                _ => {}
            }
        }
    }
    Some((a, espacio, dice))
}

/// Enciende una con lo de Google.
pub async fn de_google(nombre: &str, modelo: &str, manera: Manera) -> Falsa {
    let oye = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
        .await
        .expect("puerto");
    google_en(oye, nombre, modelo, manera).await
}

/// Como [`de_google`], en un puerto que ya está cogido.
pub async fn google_en(oye: TcpListener, nombre: &str, modelo: &str, manera: Manera) -> Falsa {
    let puerto = oye.local_addr().expect("dirección").port();
    let (pregunta, preguntas) = oido().await;
    let diario = Arc::new(Mutex::new(Diario {
        volumen: 0.3,
        ..Diario::default()
    }));
    let mut tareas = JoinSet::new();
    let respuesta = anuncio(nombre, modelo, puerto);
    tareas.spawn(async move {
        let mut buf = [0; 2048];
        while let Ok((n, de)) = pregunta.recv_from(&mut buf).await {
            if buf[..n].windows(11).any(|v| v == b"_googlecast") {
                let _ = pregunta.send_to(&respuesta, de).await;
            }
        }
    });
    let tls = TlsAcceptor::from(Arc::new(certificado()));
    let suyo = diario.clone();
    tareas.spawn(async move {
        let mut charlas = JoinSet::new();
        while let Ok((s, _)) = oye.accept().await {
            let (tls, diario, manera) = (tls.clone(), suyo.clone(), manera.clone());
            charlas.spawn(async move {
                if let Ok(s) = tls.accept(s).await {
                    charlar(s, diario, manera).await;
                }
            });
        }
    });
    Falsa {
        diario,
        preguntas,
        puerto,
        tareas,
    }
}

const MEDIOS: &str = "urn:x-cast:com.google.cast.media";
const APARATO: &str = "urn:x-cast:com.google.cast.receiver";
const LATIDO: &str = "urn:x-cast:com.google.cast.tp.heartbeat";

async fn charlar(
    s: impl AsyncRead + AsyncWrite + Unpin + Send + 'static,
    diario: Arc<Mutex<Diario>>,
    manera: Manera,
) {
    let (mut lee, mut escribe) = tokio::io::split(s);
    let (envia, mut llega) = tokio::sync::mpsc::channel(16);
    let mut oyente = JoinSet::new();
    oyente.spawn(async move {
        while let Some(m) = leido(&mut lee).await {
            if envia.send(m).await.is_err() {
                return;
            }
        }
    });
    if manera.enorme {
        let _ = escribe.write_all(&[0xff, 0xff, 0xff, 0xf0]).await;
        let _ = escribe.write_all(&[7; 4096]).await;
        tokio::time::sleep(Duration::from_secs(30)).await;
        return;
    }
    let mira = |que: &mut dyn FnMut(&mut Diario)| {
        que(&mut diario.lock().unwrap_or_else(PoisonError::into_inner));
    };
    let mut abierta = false;
    let mut puesta: Option<Value> = None;
    let mut medio = 0;
    let mut rechazadas = 0;
    let mut acabada = false;
    let mut activas = json!([]);
    loop {
        let mut apagada = false;
        let mut usada = false;
        let mut parada = false;
        mira(&mut |d| {
            apagada = d.pasado(manera.se_apaga);
            usada = d.pasado(manera.la_usan);
            parada = d.pasado(manera.la_paran);
        });
        if apagada {
            // Sin despedirse, como al quitarle la corriente.
            std::future::pending::<()>().await;
        }
        let ronda = tokio::time::timeout(Duration::from_millis(100), llega.recv()).await;
        let volumen = {
            let d = diario.lock().unwrap_or_else(PoisonError::into_inner);
            let como = if manera.volumen_fijo {
                "fixed"
            } else {
                "attenuation"
            };
            json!({"level": d.volumen, "muted": d.callada, "controlType": como})
        };
        let aparato = |app: Option<&str>, n: &Value| {
            let apps = app.map_or_else(
                || json!([]),
                |a| json!([{"appId": a, "sessionId": format!("s-{a}"), "transportId": format!("t-{a}")}]),
            );
            json!({"type": "RECEIVER_STATUS", "requestId": n, "status": {"applications": apps, "volume": volumen}})
        };
        let mut di = Vec::new();
        if usada {
            di.push(envuelto(
                "receiver-0",
                APARATO,
                &aparato(Some("OTRA"), &json!(0)),
            ));
        }
        let Ok(mensaje) = ronda else {
            for m in di {
                let _ = escribe.write_all(&m).await;
            }
            continue;
        };
        let Some((_, espacio, dice)) = mensaje else {
            return;
        };
        let tipo = dice["type"].as_str().unwrap_or_default().to_owned();
        if tipo != "GET_STATUS" && tipo != "PING" {
            mira(&mut |d| d.ordenes.push(tipo.clone()));
        }
        let n = dice["requestId"].clone();
        let app = abierta.then_some("CC1AD845");
        match (espacio.as_str(), tipo.as_str()) {
            (LATIDO, "PING") => di.push(envuelto("receiver-0", LATIDO, &json!({"type": "PONG"}))),
            (APARATO, "GET_STATUS") => di.push(envuelto("receiver-0", APARATO, &aparato(app, &n))),
            (APARATO, "LAUNCH") => {
                abierta = true;
                di.push(envuelto(
                    "receiver-0",
                    APARATO,
                    &aparato(Some("CC1AD845"), &n),
                ));
            }
            (APARATO, "STOP") => {
                abierta = false;
                mira(&mut |d| d.marcha(false));
                di.push(envuelto("receiver-0", APARATO, &aparato(None, &n)));
            }
            (APARATO, "SET_VOLUME") => {
                mira(&mut |d| {
                    if let Some(v) = dice["volume"]["level"].as_f64() {
                        d.volumen = v;
                    }
                    if let Some(m) = dice["volume"]["muted"].as_bool() {
                        d.callada = m;
                    }
                });
            }
            (MEDIOS, "LOAD") => {
                if puesta.is_some() {
                    // Lo de antes acaba, y lo cuenta como respuesta a lo nuevo.
                    let e = json!([{"mediaSessionId": medio, "playerState": "IDLE", "idleReason": "INTERRUPTED"}]);
                    let m = json!({"type": "MEDIA_STATUS", "requestId": n, "status": e});
                    let _ = escribe.write_all(&envuelto("t-CC1AD845", MEDIOS, &m)).await;
                }
                let que = dice["media"].clone();
                mira(&mut |d| d.puestas.push(dice.to_string()));
                let mime = que["contentType"].as_str().unwrap_or_default().to_owned();
                let url = que["contentId"].as_str().unwrap_or_default().to_owned();
                let no =
                    rechazadas < manera.rechaza || manera.solo.is_some_and(|s| !mime.contains(s));
                let vale = !no
                    && if mime.contains("mpegurl") {
                        seguir_lista(&diario, &url).await
                    } else {
                        pedir(&diario, &url).await
                    };
                if vale {
                    if let Some(t) = que["tracks"][0]["trackContentId"].as_str() {
                        pedir(&diario, t).await;
                    }
                    medio += 1;
                    acabada = false;
                    activas = dice["activeTrackIds"].clone();
                    mira(&mut |d| {
                        let desde = dice["currentTime"].as_f64().unwrap_or_default();
                        d.poner(desde, dice["autoplay"] != false);
                    });
                    puesta = Some(que);
                } else {
                    rechazadas += 1;
                    puesta = None;
                    let no = json!({"type": "LOAD_FAILED", "requestId": n});
                    di.push(envuelto("t-CC1AD845", MEDIOS, &no));
                }
            }
            (MEDIOS, "PLAY") => mira(&mut |d| d.marcha(true)),
            (MEDIOS, "PAUSE") => mira(&mut |d| d.marcha(false)),
            (MEDIOS, "SEEK") => mira(&mut |d| {
                let m = d.en_marcha;
                d.poner(dice["currentTime"].as_f64().unwrap_or_default(), m);
            }),
            (MEDIOS, "EDIT_TRACKS_INFO") => activas = dice["activeTrackIds"].clone(),
            _ => {}
        }
        if espacio == MEDIOS && tipo != "LOAD_FAILED" {
            let mut estados = json!([]);
            if let Some(que) = &puesta {
                let (segundo, marcha) = {
                    let d = diario.lock().unwrap_or_else(PoisonError::into_inner);
                    (d.ahora(), d.en_marcha)
                };
                let mut que = que.clone();
                if que["contentId"]
                    .as_str()
                    .is_some_and(|u| u.ends_with("maestra.m3u8"))
                {
                    // Los que vienen en la lista los cuenta ella.
                    que["tracks"] = json!([{"trackId": 3, "type": "TEXT"}]);
                }
                let mut e = json!({
                    "mediaSessionId": medio, "media": que, "currentTime": segundo,
                    "activeTrackIds": activas,
                    "playerState": if marcha { "PLAYING" } else { "PAUSED" },
                });
                acabada |= manera.acaba.is_some_and(|a| segundo >= a);
                if acabada || parada {
                    e["playerState"] = "IDLE".into();
                    e["idleReason"] = if acabada { "FINISHED" } else { "CANCELLED" }.into();
                    puesta = None;
                }
                estados = json!([e]);
            }
            let m = json!({"type": "MEDIA_STATUS", "requestId": n, "status": estados});
            di.push(envuelto("t-CC1AD845", MEDIOS, &m));
        }
        for m in di {
            if escribe.write_all(&m).await.is_err() {
                return;
            }
        }
        let _ = escribe.flush().await;
    }
}

// --- La del estándar ------------------------------------------------------------------------

fn descripcion(nombre: &str, id: u16) -> String {
    let servicio = |n: &str| {
        format!(
            "<service><serviceType>urn:schemas-upnp-org:service:{n}:1</serviceType>\
             <serviceId>urn:upnp-org:serviceId:{n}</serviceId>\
             <controlURL>/{n}/control</controlURL></service>"
        )
    };
    format!(
        "<?xml version=\"1.0\"?><root xmlns=\"urn:schemas-upnp-org:device-1-0\"><device>\
         <deviceType>urn:schemas-upnp-org:device:MediaRenderer:1</deviceType>\
         <friendlyName>{nombre}</friendlyName><manufacturer>LG Electronics</manufacturer>\
         <modelName>LG TV</modelName><UDN>uuid:falsa-{id}</UDN><serviceList>{}{}{}</serviceList>\
         </device></root>",
        servicio("AVTransport"),
        servicio("RenderingControl"),
        servicio("ConnectionManager")
    )
}

/// Enciende una del estándar.
pub async fn del_estandar(nombre: &str, manera: Manera) -> Falsa {
    let oye = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
        .await
        .expect("puerto");
    let puerto = oye.local_addr().expect("dirección").port();
    let (pregunta, preguntas) = oido().await;
    let diario = Arc::new(Mutex::new(Diario {
        volumen: 20.0,
        ..Diario::default()
    }));
    let mut tareas = JoinSet::new();
    let donde = manera
        .ubicacion
        .clone()
        .unwrap_or_else(|| format!("http://127.0.0.1:{puerto}/descripcion.xml"));
    tareas.spawn(async move {
        let mut buf = [0; 2048];
        while let Ok((n, de)) = pregunta.recv_from(&mut buf).await {
            if buf[..n].starts_with(b"M-SEARCH") {
                let r = format!("HTTP/1.1 200 OK\r\nST: x\r\nLOCATION: {donde}\r\n\r\n");
                let _ = pregunta.send_to(r.as_bytes(), de).await;
            }
        }
    });
    let suyo = diario.clone();
    let texto = manera
        .descripcion
        .clone()
        .unwrap_or_else(|| descripcion(nombre, puerto));
    tareas.spawn(async move {
        let mut charlas = JoinSet::new();
        let estado = Arc::new(tokio::sync::Mutex::new(Transporte::default()));
        while let Ok((s, _)) = oye.accept().await {
            let (diario, manera, texto, estado) =
                (suyo.clone(), manera.clone(), texto.clone(), estado.clone());
            charlas.spawn(async move {
                let _ = contestar(s, &diario, &manera, &texto, &estado).await;
            });
        }
    });
    Falsa {
        diario,
        preguntas,
        puerto,
        tareas,
    }
}

#[derive(Default)]
struct Transporte {
    saltos: usize,
    url: String,
    como: &'static str,
    rechazadas: usize,
}

fn dentro<'a>(texto: &'a str, clave: &str) -> &'a str {
    texto
        .split_once(&format!("<{clave}>"))
        .and_then(|(_, r)| r.split_once(&format!("</{clave}>")))
        .map_or("", |(v, _)| v)
}

fn sin_escapar(t: &str) -> String {
    t.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&amp;", "&")
}

fn hms(s: f64) -> String {
    let s = s as u64;
    format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
}

async fn contestar(
    mut s: TcpStream,
    diario: &Mutex<Diario>,
    manera: &Manera,
    texto: &str,
    estado: &tokio::sync::Mutex<Transporte>,
) -> std::io::Result<()> {
    let mut pedido = Vec::new();
    let mut buf = [0; 4096];
    let (cabeceras, cuerpo) = loop {
        let n = s.read(&mut buf).await?;
        if n == 0 {
            return Ok(());
        }
        pedido.extend_from_slice(&buf[..n]);
        let todo = String::from_utf8_lossy(&pedido).into_owned();
        if let Some((c, cuerpo)) = todo.split_once("\r\n\r\n") {
            let largo = c
                .lines()
                .find_map(|l| {
                    l.to_lowercase()
                        .strip_prefix("content-length: ")?
                        .parse()
                        .ok()
                })
                .unwrap_or(0_usize);
            if cuerpo.len() >= largo {
                break (c.to_owned(), cuerpo.to_owned());
            }
        }
    };
    let apagada = {
        let d = diario.lock().unwrap_or_else(PoisonError::into_inner);
        d.pasado(manera.se_apaga)
    };
    if apagada {
        // Ni contesta ni cuelga: como un cable arrancado.
        std::future::pending::<()>().await;
    }
    let mandar = |codigo: &str, cuerpo: String| {
        format!(
            "HTTP/1.1 {codigo}\r\nContent-Type: text/xml\r\nContent-Length: {}\r\n\r\n{cuerpo}",
            cuerpo.len()
        )
    };
    if cabeceras.starts_with("GET") {
        if manera.a_medias {
            s.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 90000\r\n\r\n<root>")
                .await?;
            tokio::time::sleep(Duration::from_secs(60)).await;
        }
        return s
            .write_all(mandar("200 OK", texto.to_owned()).as_bytes())
            .await;
    }
    let accion = cabeceras
        .lines()
        .find(|l| l.to_lowercase().starts_with("soapaction"))
        .and_then(|l| l.trim_end_matches('"').rsplit_once('#'))
        .map(|(_, a)| a.to_owned())
        .unwrap_or_default();
    if !accion.starts_with("Get") {
        let mut d = diario.lock().unwrap_or_else(PoisonError::into_inner);
        d.ordenes.push(accion.clone());
    }
    let mut t = estado.lock().await;
    let (usada, parada, segundo) = {
        let d = diario.lock().unwrap_or_else(PoisonError::into_inner);
        (
            d.pasado(manera.la_usan),
            d.pasado(manera.la_paran),
            d.ahora(),
        )
    };
    let acabada = manera.acaba.is_some_and(|a| segundo >= a);
    if (parada || acabada) && !t.como.is_empty() {
        t.como = "STOPPED";
    }
    let mira = |que: &mut dyn FnMut(&mut Diario)| {
        que(&mut diario.lock().unwrap_or_else(PoisonError::into_inner));
    };
    let mut fallo = None;
    let mut dice = String::new();
    match accion.as_str() {
        "GetProtocolInfo" => {
            let admite = manera.admite.unwrap_or(
                "http-get:*:video/mp4:*,http-get:*:video/x-matroska:*,http-get:*:video/mpeg:*,http-get:*:audio/mpeg:*",
            );
            dice = format!("<Source></Source><Sink>{admite}</Sink>");
        }
        "GetVolume" => {
            let mut v = 0.0;
            mira(&mut |d| v = d.volumen);
            dice = format!("<CurrentVolume>{v}</CurrentVolume>");
        }
        "SetVolume" => mira(&mut |d| {
            d.volumen = dentro(&cuerpo, "DesiredVolume").parse().unwrap_or_default();
        }),
        "GetMute" => dice = "<CurrentMute>0</CurrentMute>".into(),
        "SetMute" => mira(&mut |d| d.callada = dentro(&cuerpo, "DesiredMute") == "1"),
        "SetAVTransportURI" => {
            let ficha = sin_escapar(dentro(&cuerpo, "CurrentURIMetaData"));
            mira(&mut |d| d.puestas.push(ficha.clone()));
            let no = t.rechazadas < manera.rechaza * 2
                || manera.solo.is_some_and(|s| {
                    !ficha.is_empty() && !ficha.contains(&format!("http-get:*:{s}:"))
                });
            if no {
                t.rechazadas += 1;
                fallo = Some(714);
            } else {
                t.url = sin_escapar(dentro(&cuerpo, "CurrentURI"));
                t.como = "STOPPED";
                if let Some((_, r)) = ficha.split_once("http-get:*:text/srt:*\">")
                    && let Some((url, _)) = r.split_once('<')
                {
                    pedir(diario, &sin_escapar(url)).await;
                }
            }
        }
        "Play" => {
            if t.como != "PAUSED_PLAYBACK" {
                if pedir(diario, &t.url).await {
                    mira(&mut |d| d.poner(0.0, true));
                } else {
                    fallo = Some(716);
                }
            }
            mira(&mut |d| d.marcha(true));
            t.como = "PLAYING";
        }
        "Pause" => {
            mira(&mut |d| d.marcha(false));
            t.como = "PAUSED_PLAYBACK";
        }
        "Stop" => {
            mira(&mut |d| d.marcha(false));
            t.como = "STOPPED";
        }
        "Seek" if t.saltos < manera.no_salta => {
            t.saltos += 1;
            fallo = Some(701);
        }
        "Seek" => {
            tokio::time::sleep(Duration::from_millis(manera.salta_lento)).await;
            let a = dentro(&cuerpo, "Target")
                .split(':')
                .fold(0.0, |s, p| s * 60.0 + p.parse::<f64>().unwrap_or_default());
            mira(&mut |d| {
                let m = d.en_marcha;
                d.poner(a, m);
            });
        }
        "GetTransportInfo" => {
            let como = if t.como.is_empty() {
                "NO_MEDIA_PRESENT"
            } else {
                t.como
            };
            dice = format!(
                "<CurrentTransportState>{como}</CurrentTransportState>\
                 <CurrentTransportStatus>OK</CurrentTransportStatus>"
            );
        }
        "GetPositionInfo" => {
            let url = if usada {
                "http://10.9.9.9/otra.mp4"
            } else {
                &t.url
            };
            dice = format!(
                "<TrackURI>{url}</TrackURI><RelTime>{}</RelTime>",
                hms(segundo)
            );
        }
        _ => fallo = Some(401),
    }
    let r = match fallo {
        Some(n) => mandar(
            "500 Internal Server Error",
            format!(
                "<s:Envelope xmlns:s=\"http://schemas.xmlsoap.org/soap/envelope/\"><s:Body><s:Fault><detail>\
                 <UPnPError xmlns=\"urn:schemas-upnp-org:control-1-0\"><errorCode>{n}</errorCode></UPnPError>\
                 </detail></s:Fault></s:Body></s:Envelope>"
            ),
        ),
        None => mandar(
            "200 OK",
            format!(
                "<s:Envelope xmlns:s=\"http://schemas.xmlsoap.org/soap/envelope/\"><s:Body>\
                 <u:{accion}Response xmlns:u=\"urn:x\">{dice}</u:{accion}Response></s:Body></s:Envelope>"
            ),
        ),
    };
    s.write_all(r.as_bytes()).await
}
