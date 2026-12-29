//! Un Jellyfin o un Emby de mentira, en este Mac, para las pruebas. Es tan estricto como los de verdad con lo que
//! importa: cada uno solo entiende sus cabeceras y sus rutas, y sin testigo no da nada.

#![allow(dead_code, reason = "cada crate usa una parte en sus pruebas")]

use std::io::{BufRead as _, BufReader, Read as _, Write as _};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use serde_json::{Value, json};

pub const USUARIO: &str = "ana";
pub const CONTRASENA: &str = "la de ana";
pub const ID: &str = "5e1f0c0de5e1f0c0de5e1f0c0de00001";
const PERSONA: &str = "aaaa0000aaaa0000aaaa0000aaaa0000";
const TROZO: usize = 64 * 1024;
const TESTIGO: &str = "testigo-de-mentira";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dialecto {
    Jellyfin,
    Emby,
}

/// Algo que le ha llegado.
#[derive(Clone, Debug)]
pub struct Pedido {
    pub metodo: String,
    pub camino: String,
    pub cuerpo: Value,
}

pub struct DeMentira {
    direccion: SocketAddr,
    dentro: Arc<Dentro>,
}

struct Dentro {
    dialecto: Dialecto,
    cosas: Mutex<Vec<Value>>,
    video: Vec<u8>,
    pedidos: Mutex<Vec<Pedido>>,
    /// No contesta a nadie: corta en cuanto le hablan.
    apagado: AtomicBool,
    /// El testigo ya no vale.
    echado: AtomicBool,
    /// Corta la conexión cada tantos bytes de vídeo.
    corta_cada: AtomicUsize,
    /// Desde este byte del vídeo no da nada, como si se hubiera apagado.
    solo_hasta: AtomicUsize,
    /// Lo que tarda en dar cada trozo, en milésimas.
    por_trozo: AtomicUsize,
    /// Manda a otro sitio en vez de contestar.
    desvia: Mutex<Option<String>>,
    acaba: AtomicBool,
}

impl Drop for DeMentira {
    fn drop(&mut self) {
        self.dentro.acaba.store(true, Ordering::Release);
        let _ = TcpStream::connect(self.direccion);
    }
}

fn coger<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Una película con unos subtítulos aparte.
pub fn pelicula(id: &str, titulo: &str, año: u16, mide: usize) -> Value {
    json!({
        "Id": id, "Name": titulo, "Type": "Movie", "ProductionYear": año,
        "DateCreated": "2025-11-02T10:00:00.0000000Z", "RunTimeTicks": 54_000_000_000_i64,
        "Overview": "Una ciudad partida en dos.", "LocationType": "FileSystem",
        "MediaSources": [{
            "Id": id, "Name": titulo, "Protocol": "File", "Container": "mkv", "Size": mide,
            "Path": format!("/media/{titulo}.mkv"), "VideoType": "VideoFile", "IsRemote": false,
            "MediaStreams": [
                {"Type": "Video", "Codec": "h264", "Index": 0, "IsExternal": false},
                {"Type": "Subtitle", "Codec": "subrip", "Index": 3, "IsExternal": true, "Language": "spa",
                 "IsForced": false, "IsTextSubtitleStream": true},
                {"Type": "Subtitle", "Codec": "subrip", "Index": 2, "IsExternal": false, "Language": "eng",
                 "IsTextSubtitleStream": true}
            ]
        }],
        "UserData": {"Played": false, "PlaybackPositionTicks": 0}
    })
}

pub fn episodio(id: &str, serie: &str, temporada: u32, numero: u32, mide: usize) -> Value {
    json!({
        "Id": id, "Name": if numero == 1 { "El día 2x04 de 1984" } else { "Episodio 2" }, "Type": "Episode", "ProductionYear": 2023,
        "SeriesName": serie, "SeriesId": format!("serie-{serie}"), "ParentIndexNumber": temporada,
        "IndexNumber": numero, "DateCreated": "2025-11-03T10:00:00.0000000Z",
        "RunTimeTicks": 30_000_000_000_i64, "LocationType": "FileSystem",
        "MediaSources": [{
            "Id": id, "Protocol": "File", "Container": "matroska,webm", "Size": mide,
            "VideoType": "VideoFile", "MediaStreams": []
        }],
        "UserData": {"Played": false, "PlaybackPositionTicks": 0}
    })
}

impl DeMentira {
    pub fn nuevo(dialecto: Dialecto, cosas: Vec<Value>, video: Vec<u8>) -> Self {
        let oye = TcpListener::bind("127.0.0.1:0").expect("puerto");
        let direccion = oye.local_addr().expect("dirección");
        let dentro = Arc::new(Dentro {
            dialecto,
            cosas: Mutex::new(cosas),
            video,
            pedidos: Mutex::default(),
            apagado: AtomicBool::new(false),
            echado: AtomicBool::new(false),
            corta_cada: AtomicUsize::new(usize::MAX),
            solo_hasta: AtomicUsize::new(usize::MAX),
            por_trozo: AtomicUsize::new(0),
            desvia: Mutex::default(),
            acaba: AtomicBool::new(false),
        });
        let suyo = dentro.clone();
        std::thread::spawn(move || {
            for llega in oye.incoming().flatten() {
                if suyo.acaba.load(Ordering::Acquire) {
                    return;
                }
                let suyo = suyo.clone();
                std::thread::spawn(move || suyo.atender(llega));
            }
        });
        Self { direccion, dentro }
    }

    pub fn direccion(&self) -> String {
        format!("http://{}", self.direccion)
    }

    pub fn apagar(&self, si: bool) {
        self.dentro.apagado.store(si, Ordering::Release);
    }

    pub fn echar(&self, si: bool) {
        self.dentro.echado.store(si, Ordering::Release);
    }

    pub fn cortar_cada(&self, bytes: usize) {
        self.dentro.corta_cada.store(bytes, Ordering::Release);
    }

    pub fn ir_despacio(&self, milesimas: usize) {
        self.dentro.por_trozo.store(milesimas, Ordering::Release);
    }

    pub fn dar_solo_hasta(&self, byte: usize) {
        self.dentro.solo_hasta.store(byte, Ordering::Release);
    }

    pub fn desviar(&self, a: &str) {
        *coger(&self.dentro.desvia) = Some(a.to_owned());
    }

    pub fn poner(&self, cosas: Vec<Value>) {
        *coger(&self.dentro.cosas) = cosas;
    }

    /// Lo que se le ha pedido hasta ahora, y lo olvida.
    pub fn pedidos(&self) -> Vec<Pedido> {
        std::mem::take(&mut *coger(&self.dentro.pedidos))
    }

    /// Cómo consta algo.
    pub fn consta(&self, id: &str) -> Value {
        let cosas = coger(&self.dentro.cosas);
        let suya = cosas.iter().find(|c| c["Id"] == id);
        suya.map(|c| c["UserData"].clone()).unwrap_or_default()
    }

    /// Como si se hubiera visto en otro aparato.
    pub fn visto_en_otro(&self, id: &str, consta: Value) {
        self.dentro.apuntar(id, |u| *u = consta);
    }
}

impl Dentro {
    fn apuntar(&self, id: &str, hacer: impl FnOnce(&mut Value)) {
        if let Some(c) = coger(&self.cosas).iter_mut().find(|c| c["Id"] == id) {
            hacer(&mut c["UserData"]);
        }
    }

    fn atender(&self, socket: TcpStream) {
        if self.apagado.load(Ordering::Acquire) {
            return;
        }
        let mut lee = BufReader::new(&socket);
        let mut linea = String::new();
        if lee.read_line(&mut linea).is_err() {
            return;
        }
        let mut partes = linea.split_whitespace();
        let (metodo, entero) = (
            partes.next().unwrap_or_default().to_owned(),
            partes.next().unwrap_or_default().to_owned(),
        );
        let mut cabeceras = Vec::new();
        loop {
            let mut l = String::new();
            if lee.read_line(&mut l).is_err() || l.trim().is_empty() {
                break;
            }
            if let Some((k, v)) = l.split_once(':') {
                cabeceras.push((k.to_ascii_lowercase(), v.trim().to_owned()));
            }
        }
        let cabecera = |n: &str| {
            let suya = cabeceras.iter().find(|(k, _)| k == n);
            suya.map(|(_, v)| v.as_str()).unwrap_or_default()
        };
        let mut cuerpo = vec![0; cabecera("content-length").parse().unwrap_or(0)];
        let _ = lee.read_exact(&mut cuerpo);
        let cuerpo: Value = serde_json::from_slice(&cuerpo).unwrap_or_default();
        coger(&self.pedidos).push(Pedido {
            metodo: metodo.clone(),
            camino: entero.clone(),
            cuerpo: cuerpo.clone(),
        });
        let (camino, consulta) = entero.split_once('?').unwrap_or((&entero, ""));
        let de = |k: &str| {
            consulta
                .split('&')
                .filter_map(|p| p.split_once('='))
                .find(|(n, _)| n.eq_ignore_ascii_case(k))
                .map(|(_, v)| v.to_owned())
        };
        if let Some(a) = &*coger(&self.desvia) {
            let _ = write!(
                &socket,
                "HTTP/1.1 302 Found\r\nLocation: {a}{entero}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
            );
            return;
        }
        if camino == "/System/Info/Public" {
            let mut es = json!({"ServerName": "Salón", "Version": "4.9.1.0", "Id": ID});
            if self.dialecto == Dialecto::Jellyfin {
                es["ProductName"] = "Jellyfin Server".into();
                es["StartupWizardCompleted"] = true.into();
            }
            return contestar(&socket, 200, &es);
        }
        let senas = cabecera("authorization");
        if camino == "/Users/AuthenticateByName" {
            let bien = cuerpo["Username"] == USUARIO && cuerpo["Pw"] == CONTRASENA;
            // Sin las señas del aparato no dejan entrar.
            if !bien || !senas.contains("DeviceId=\"") || !senas.contains("Client=\"") {
                return contestar(&socket, 401, &Value::Null);
            }
            let dentro = json!({
                "AccessToken": TESTIGO, "ServerId": ID, "User": {"Id": PERSONA, "Name": "Ana"}
            });
            return contestar(&socket, 200, &dentro);
        }
        let suyo = match self.dialecto {
            Dialecto::Jellyfin => {
                senas.starts_with("MediaBrowser ")
                    && senas.contains(&format!("Token=\"{TESTIGO}\""))
            }
            Dialecto::Emby => {
                senas.starts_with("Emby UserId=") && cabecera("x-emby-token") == TESTIGO
            }
        };
        if !suyo || self.echado.load(Ordering::Acquire) {
            return contestar(&socket, 401, &Value::Null);
        }
        let lista = match self.dialecto {
            Dialecto::Jellyfin => "/Items".to_owned(),
            Dialecto::Emby => format!("/Users/{PERSONA}/Items"),
        };
        if camino == lista {
            let numero = |k: &str| de(k).and_then(|n| n.parse::<usize>().ok()).unwrap_or(0);
            let cosas = coger(&self.cosas).clone();
            let pagina: Vec<Value> = cosas
                .iter()
                .skip(numero("StartIndex"))
                .take(numero("Limit"))
                .cloned()
                .collect();
            let sale = json!({"Items": pagina, "TotalRecordCount": cosas.len()});
            return contestar(&socket, 200, &sale);
        }
        let visto = match self.dialecto {
            Dialecto::Jellyfin => camino.strip_prefix("/UserPlayedItems/").map(str::to_owned),
            Dialecto::Emby => camino
                .strip_prefix(&format!("/Users/{PERSONA}/PlayedItems/"))
                .map(str::to_owned),
        };
        if let Some(id) = visto {
            self.apuntar(&id, |u| {
                u["Played"] = (metodo == "POST").into();
                if metodo == "POST" {
                    u["LastPlayedDate"] = ahora().into();
                }
                u["PlaybackPositionTicks"] = 0.into();
            });
            return contestar(&socket, 200, &json!({}));
        }
        if let Some(que) = camino.strip_prefix("/Sessions/") {
            let id = cuerpo["ItemId"].as_str().unwrap_or_default();
            if que == "Playing" {
                self.apuntar(id, |u| u["LastPlayedDate"] = ahora().into());
            }
            // Como los de verdad: al principio no se ha empezado, y al final está visto.
            if matches!(que, "Playing/Stopped" | "Playing/Progress") {
                let dura = coger(&self.cosas)
                    .iter()
                    .find(|c| c["Id"] == id)
                    .and_then(|c| c["RunTimeTicks"].as_f64())
                    .unwrap_or(1.0);
                let ticks = cuerpo["PositionTicks"].as_i64().unwrap_or(0);
                let parte = ticks as f64 / dura;
                self.apuntar(id, |u| {
                    u["LastPlayedDate"] = ahora().into();
                    let a_medias = (0.05..=0.9).contains(&parte);
                    u["PlaybackPositionTicks"] = if a_medias { ticks } else { 0 }.into();
                    if parte > 0.9 {
                        u["Played"] = true.into();
                    }
                });
            }
            if que == "Logout" {
                self.echado.store(true, Ordering::Release);
            }
            return contestar(&socket, 204, &Value::Null);
        }
        if camino.contains("/Subtitles/") {
            let texto = b"1\n00:00:00,000 --> 00:00:09,000\nHola\n";
            let _ = write!(
                &socket,
                "HTTP/1.1 200 OK\r\nContent-Type: application/x-subrip\r\nConnection: close\r\n\r\n"
            );
            let _ = (&socket).write_all(texto);
            return;
        }
        if camino.ends_with("/stream") && de("static").as_deref() == Some("true") {
            return self.dar_video(&socket, cabecera("range"));
        }
        contestar(&socket, 404, &Value::Null);
    }

    fn dar_video(&self, mut socket: &TcpStream, rango: &str) {
        let total = self.video.len();
        let desde = rango
            .strip_prefix("bytes=")
            .and_then(|r| r.split('-').next())
            .and_then(|n| n.parse::<usize>().ok())
            .unwrap_or(0);
        if desde >= total {
            let _ = write!(
                socket,
                "HTTP/1.1 416 Range Not Satisfiable\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
            );
            return;
        }
        let hasta = self.solo_hasta.load(Ordering::Acquire);
        if desde >= hasta {
            return;
        }
        let _ = write!(
            socket,
            "HTTP/1.1 206 Partial Content\r\nContent-Type: video/x-matroska\r\nContent-Length: {}\r\n\
             Content-Range: bytes {desde}-{}/{total}\r\nConnection: close\r\n\r\n",
            total - desde,
            total - 1
        );
        let cabe = self.corta_cada.load(Ordering::Acquire).min(total - desde);
        for (n, trozo) in self.video[desde..desde + cabe].chunks(TROZO).enumerate() {
            if desde + n * TROZO >= self.solo_hasta.load(Ordering::Acquire)
                || socket.write_all(trozo).is_err()
            {
                return;
            }
            let despacio = self.por_trozo.load(Ordering::Acquire);
            if despacio > 0 {
                std::thread::sleep(std::time::Duration::from_millis(despacio as u64));
            }
        }
    }
}

/// Ahora, como lo escriben ellos.
fn ahora() -> String {
    let unix = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let (dia, hora) = (unix / 86_400, unix % 86_400);
    // Días civiles, de Howard Hinnant.
    let z = dia + 719_468;
    let (era, doe) = (z / 146_097, z % 146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let (d, m) = (
        doy - (153 * mp + 2) / 5 + 1,
        if mp < 10 { mp + 3 } else { mp - 9 },
    );
    let a = yoe + era * 400 + u64::from(m <= 2);
    format!(
        "{a:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}.0000000Z",
        hora / 3_600,
        hora / 60 % 60,
        hora % 60
    )
}

fn contestar(mut socket: &TcpStream, estado: u16, que: &Value) {
    let texto = if que.is_null() {
        String::new()
    } else {
        que.to_string()
    };
    let _ = write!(
        socket,
        "HTTP/1.1 {estado} Vale\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\
         Connection: close\r\n\r\n{texto}",
        texto.len()
    );
}
