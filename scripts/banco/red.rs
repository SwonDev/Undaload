//! La red del banco: puentes TCP con caudal, latencia y cortes, y un servidor HTTP con rangos. Solo
//! biblioteca estándar: se compila con `rustc -O` y no entra en la app.
//!
//! Un puente no puede perder paquetes de verdad, que es cosa del núcleo y pide permisos de
//! administrador. `atascos` detiene de vez en cuando toda la conexión, como hace TCP mientras repone lo
//! perdido, y así se llama en los resultados.
//!
//! `red puente TOTAL ESCUCHA DESTINO BAJADA RETARDO ATASCOS CADA ENCENDIDA APAGADA AL_REVÉS [ESCUCHA …]`
//!     TOTAL y BAJADA en B/s (0, sin límite): TOTAL se reparte entre todos los puentes, como la línea de
//!     una casa. RETARDO en ms de ida, ATASCOS en ms y CADA en KiB, y ENCENDIDA y APAGADA en ms (0, sin
//!     cortes). AL_REVÉS es 1 si quien llama es quien comparte.
//! `red web PUERTO CARPETA POR_CONEXION TOTAL RETARDO LENTA CAUDAL_LENTA TOPE_RANGO A_LA_VEZ [LUEGO DESPUES ESPERA]`
//!     LENTA: qué petición de cada archivo va a CAUDAL_LENTA (0, ninguna). TOPE_RANGO: con un rango
//!     mayor contesta 403 (0, ninguno). A_LA_VEZ: con más peticiones que esas contesta 503, como nginx
//!     (0, sin tope). A los LUEGO ms de la primera petición admite DESPUES. Con ESPERA contesta 429 y pide que se
//!     espere esos segundos.
//! `red gloton BLOQUES SEGUNDOS ORIGINAL HUELLA PIEZA VAN_Y_VIENEN PUERTO [PUERTO …]`
//!     Tantos que bajan como puertos, sin disco: piden BLOQUES por delante, comparan cada uno con
//!     ORIGINAL y lo tiran. Acaban al tenerlo entero o a los SEGUNDOS. Con VAN_Y_VIENEN, uno de cada
//!     dos se va y vuelve cada esos ms. Escriben `bajado PUERTO BYTES MS_PRIMERO MS_FINAL`.
//!
//! Escribe `primero ESCUCHA MS_DE_ÉPOCA` cuando pasa el primer dato de verdad y, al cerrarse su
//! entrada, `total ESCUCHA BYTES CONEXIONES`.

use std::collections::{HashMap, VecDeque};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::os::unix::fs::FileExt;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// Lo que se pasa de una vez.
const TROZO: usize = 64 * 1024;
/// Lo que cabe «en el cable» como poco: hasta donde crece la ventana de TCP en macOS.
const EN_EL_CABLE: usize = 4 << 20;
/// Con menos aún son los saludos y no el contenido.
const YA_ES_CONTENIDO: u64 = 48 * 1024;

fn ahora_ms() -> u128 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_millis()
}

/// Reparte un caudal entre quienes lo comparten.
struct Caudal {
    por_segundo: u64,
    libre: Mutex<Instant>,
}

impl Caudal {
    fn nuevo(por_segundo: u64) -> Arc<Self> {
        Arc::new(Self {
            por_segundo,
            libre: Mutex::new(Instant::now()),
        })
    }

    fn pasar(&self, bytes: usize) {
        if self.por_segundo == 0 {
            return;
        }
        let espera = {
            let mut libre = self.libre.lock().unwrap();
            let ahora = Instant::now();
            // Lo que no se usó no se acumula, salvo un respiro para no depender del reloj.
            let desde = (*libre).max(ahora - Duration::from_millis(5));
            *libre = desde + Duration::from_secs_f64(bytes as f64 / self.por_segundo as f64);
            libre.saturating_duration_since(ahora)
        };
        std::thread::sleep(espera);
    }

    fn trozo(&self) -> usize {
        if self.por_segundo == 0 {
            TROZO
        } else {
            // Como mucho 5 ms de caudal por vez.
            ((self.por_segundo / 200) as usize).clamp(1024, TROZO)
        }
    }
}

/// Lo que va de camino, medido en bytes: contado por trozos, quien escribe de poco en poco tendría un
/// cable más corto que los demás.
struct Cable {
    dentro: Mutex<Dentro>,
    cambio: Condvar,
    cabe: usize,
}

#[derive(Default)]
struct Dentro {
    cola: VecDeque<(Instant, Vec<u8>)>,
    bytes: usize,
    cerrado: bool,
}

impl Cable {
    fn nuevo(cabe: usize) -> Arc<Self> {
        Arc::new(Self {
            dentro: Mutex::default(),
            cambio: Condvar::new(),
            cabe,
        })
    }

    /// Espera a que quepa. `false` si al otro lado ya no hay nadie.
    fn meter(&self, cuando: Instant, datos: Vec<u8>) -> bool {
        let lleno = |d: &mut Dentro| !d.cerrado && d.bytes >= self.cabe;
        let mut d = self.cambio.wait_while(self.dentro.lock().unwrap(), lleno).unwrap();
        if d.cerrado {
            return false;
        }
        d.bytes += datos.len();
        d.cola.push_back((cuando, datos));
        self.cambio.notify_all();
        true
    }

    fn sacar(&self) -> Option<(Instant, Vec<u8>)> {
        let vacio = |d: &mut Dentro| !d.cerrado && d.cola.is_empty();
        let mut d = self.cambio.wait_while(self.dentro.lock().unwrap(), vacio).unwrap();
        d.cola.pop_front()
    }

    /// Ya ha llegado: deja su sitio.
    fn entregado(&self, bytes: usize) {
        self.dentro.lock().unwrap().bytes -= bytes;
        self.cambio.notify_all();
    }

    fn cerrar(&self) {
        self.dentro.lock().unwrap().cerrado = true;
        self.cambio.notify_all();
    }
}

struct Puente {
    escucha: String,
    destino: String,
    bajada: Arc<Caudal>,
    total: Arc<Caudal>,
    retardo: Duration,
    atasco: Duration,
    cada: u64,
    encendida: u64,
    apagada: u64,
    al_reves: bool,
    pasado: AtomicU64,
    conexiones: AtomicU64,
    avisado: AtomicBool,
}

impl Puente {
    fn abierto(&self, inicio: Instant) -> bool {
        self.apagada == 0
            || inicio.elapsed().as_millis() as u64 % (self.encendida + self.apagada)
                < self.encendida
    }

    fn contar(&self, n: usize) {
        let antes = self.pasado.fetch_add(n as u64, Ordering::Relaxed);
        if antes + n as u64 >= YA_ES_CONTENIDO && !self.avisado.swap(true, Ordering::Relaxed) {
            println!("primero {} {}", self.escucha, ahora_ms());
        }
    }
}

/// Lo leído sale a su hora: el retardo es el mismo para todo y no se suma trozo a trozo.
fn escribir(mut a: TcpStream, cable: &Cable) {
    while let Some((cuando, datos)) = cable.sacar() {
        let falta = cuando.saturating_duration_since(Instant::now());
        if !falta.is_zero() {
            std::thread::sleep(falta);
        }
        if a.write_all(&datos).is_err() {
            break;
        }
        cable.entregado(datos.len());
    }
    cable.cerrar();
    let _ = a.shutdown(Shutdown::Both);
}

fn sentido(p: Arc<Puente>, mut de: TcpStream, a: TcpStream, baja: bool, semilla: u64) {
    let trozo = if baja { p.bajada.trozo().min(p.total.trozo()) } else { TROZO };
    // Que el cable no sea más estrecho que el caudal que se anuncia: caben dos idas y media.
    let ritmo = if p.bajada.por_segundo == 0 { p.total.por_segundo } else { p.bajada.por_segundo };
    let de_camino = (ritmo as f64 * p.retardo.as_secs_f64() * 2.5) as usize;
    let cable = Cable::nuevo(EN_EL_CABLE.max(de_camino));
    let otra = de.try_clone();
    let suyo = cable.clone();
    let escritor = std::thread::spawn(move || {
        escribir(a, &suyo);
        if let Ok(de) = otra {
            let _ = de.shutdown(Shutdown::Both);
        }
    });
    let mut datos = vec![0; trozo];
    let mut hasta_atasco = p.cada;
    let mut azar = semilla | 1;
    let mut parado_hasta = Instant::now();
    while let Ok(n) = de.read(&mut datos) {
        if n == 0 {
            break;
        }
        if baja {
            p.bajada.pasar(n);
            p.total.pasar(n);
            p.contar(n);
            if p.cada > 0 {
                if (n as u64) >= hasta_atasco {
                    parado_hasta = Instant::now() + p.atasco;
                    // Entre medio y uno y medio: siempre igual con la misma semilla.
                    azar ^= azar << 13;
                    azar ^= azar >> 7;
                    azar ^= azar << 17;
                    hasta_atasco = p.cada / 2 + azar % p.cada;
                } else {
                    hasta_atasco -= n as u64;
                }
            }
        }
        let cuando = (Instant::now() + p.retardo).max(parado_hasta + p.retardo);
        if !cable.meter(cuando, datos[..n].to_vec()) {
            break;
        }
    }
    cable.cerrar();
    let _ = escritor.join();
}

fn puentes(args: &[String]) {
    let inicio = Instant::now();
    let mut todos = Vec::new();
    let total = Caudal::nuevo(args[0].parse().expect("número"));
    for a in args[1..].chunks(9) {
        let n = |i: usize| a[i].parse::<u64>().expect("número");
        let p = Arc::new(Puente {
            escucha: a[0].clone(),
            destino: a[1].clone(),
            bajada: Caudal::nuevo(n(2)),
            total: total.clone(),
            retardo: Duration::from_millis(n(3)),
            atasco: Duration::from_millis(n(4)),
            cada: n(5) * 1024,
            encendida: n(6),
            apagada: n(7),
            al_reves: n(8) == 1,
            pasado: AtomicU64::new(0),
            conexiones: AtomicU64::new(0),
            avisado: AtomicBool::new(false),
        });
        todos.push(p.clone());
        let escucha = TcpListener::bind(format!("127.0.0.1:{}", p.escucha)).expect("puerto");
        std::thread::spawn(move || {
            let vivas: Arc<Mutex<Vec<TcpStream>>> = Arc::default();
            if p.apagada > 0 {
                let (p, vivas) = (p.clone(), vivas.clone());
                std::thread::spawn(move || {
                    loop {
                        std::thread::sleep(Duration::from_millis(20));
                        if !p.abierto(inicio) {
                            for c in vivas.lock().unwrap().drain(..) {
                                let _ = c.shutdown(Shutdown::Both);
                            }
                        }
                    }
                });
            }
            for c in escucha.incoming() {
                let Ok(cliente) = c else { continue };
                if !p.abierto(inicio) {
                    continue;
                }
                let Ok(servidor) = TcpStream::connect(format!("127.0.0.1:{}", p.destino)) else {
                    continue;
                };
                let numero = p.conexiones.fetch_add(1, Ordering::Relaxed);
                let _ = cliente.set_nodelay(true);
                let _ = servidor.set_nodelay(true);
                let par = (cliente.try_clone(), servidor.try_clone());
                let (Ok(cliente2), Ok(servidor2)) = par else { continue };
                if p.apagada > 0 {
                    vivas.lock().unwrap().extend(cliente.try_clone());
                    vivas.lock().unwrap().extend(servidor.try_clone());
                }
                let (p1, p2, revés) = (p.clone(), p.clone(), p.al_reves);
                std::thread::spawn(move || sentido(p1, servidor, cliente, !revés, numero * 7 + 3));
                std::thread::spawn(move || sentido(p2, cliente2, servidor2, revés, numero * 7 + 5));
            }
        });
    }
    println!("listo");
    hasta_que_se_cierre();
    for p in todos {
        let (n, c) = (p.pasado.load(Ordering::Relaxed), p.conexiones.load(Ordering::Relaxed));
        println!("total {} {n} {c}", p.escucha);
    }
}

fn hasta_que_se_cierre() {
    let _ = std::io::stdin().read_to_end(&mut Vec::new());
}

struct Web {
    carpeta: String,
    por_conexion: u64,
    total: Arc<Caudal>,
    retardo: Duration,
    lenta: u64,
    caudal_lenta: u64,
    tope_rango: u64,
    a_la_vez: u64,
    luego: Duration,
    despues: u64,
    espera: u64,
    empezo: OnceLock<Instant>,
    ahora: AtomicU64,
    rechazadas: AtomicU64,
    pedidas: Mutex<HashMap<String, u64>>,
    pasado: AtomicU64,
    avisado: AtomicBool,
}

impl Web {
    /// Las que admite ahora a la vez; 0, sin tope.
    fn caben(&self) -> u64 {
        let desde = self.empezo.get_or_init(Instant::now);
        if !self.luego.is_zero() && desde.elapsed() >= self.luego { self.despues } else { self.a_la_vez }
    }
}

/// Una petición que se está atendiendo.
struct Turno<'a>(&'a Web);

impl<'a> Turno<'a> {
    fn coger(w: &'a Web) -> Self {
        w.ahora.fetch_add(1, Ordering::Relaxed);
        Self(w)
    }
}

impl Drop for Turno<'_> {
    fn drop(&mut self) {
        self.0.ahora.fetch_sub(1, Ordering::Relaxed);
    }
}

fn atender(w: &Web, c: TcpStream) -> std::io::Result<()> {
    c.set_nodelay(true)?;
    let mut lector = BufReader::new(c.try_clone()?);
    let mut c = c;
    loop {
        let mut primera = String::new();
        if lector.read_line(&mut primera)? == 0 {
            return Ok(());
        }
        let mut rango = None;
        loop {
            let mut linea = String::new();
            if lector.read_line(&mut linea)? <= 2 {
                break;
            }
            if let Some(r) = linea.to_ascii_lowercase().strip_prefix("range: bytes=") {
                let (a, b) = r.trim().split_once('-').unwrap_or(("0", ""));
                rango = Some((a.parse::<u64>().unwrap_or(0), b.parse::<u64>().ok()));
            }
        }
        let ruta = primera.split(' ').nth(1).unwrap_or("/").trim_start_matches('/').to_owned();
        // Una petición tarda una ida y una vuelta.
        std::thread::sleep(w.retardo * 2);
        let _turno = Turno::coger(w);
        let caben = w.caben();
        if caben > 0 && w.ahora.load(Ordering::Relaxed) > caben {
            w.rechazadas.fetch_add(1, Ordering::Relaxed);
            let dice = match w.espera {
                0 => "503 Service Unavailable".to_owned(),
                s => format!("429 Too Many Requests\r\nRetry-After: {s}"),
            };
            c.write_all(format!("HTTP/1.1 {dice}\r\nContent-Length: 0\r\n\r\n").as_bytes())?;
            continue;
        }
        let Ok(archivo) = std::fs::File::open(format!("{}/{ruta}", w.carpeta)) else {
            c.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n")?;
            continue;
        };
        let largo = archivo.metadata()?.len();
        let (desde, hasta) = match rango {
            Some((a, b)) => (a, b.unwrap_or(largo - 1).min(largo - 1)),
            None => (0, largo - 1),
        };
        if w.tope_rango > 0 && rango.is_some() && hasta - desde >= w.tope_rango {
            c.write_all(b"HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\n\r\n")?;
            continue;
        }
        let comun = "ETag: \"banco-1\"\r\nAccept-Ranges: bytes\r\n\
                     Content-Type: application/octet-stream\r\n";
        let cuantos = hasta + 1 - desde;
        let cabecera = if rango.is_some() {
            format!(
                "HTTP/1.1 206 Partial Content\r\n{comun}Content-Range: bytes {desde}-{hasta}/{largo}\r\n\
                 Content-Length: {cuantos}\r\n\r\n"
            )
        } else {
            format!("HTTP/1.1 200 OK\r\n{comun}Content-Length: {largo}\r\n\r\n")
        };
        c.write_all(cabecera.as_bytes())?;
        if primera.starts_with("HEAD") {
            continue;
        }
        let numero = {
            let mut pedidas = w.pedidas.lock().unwrap();
            let n = pedidas.entry(ruta).or_default();
            *n += 1;
            *n
        };
        let suyo = Caudal::nuevo(if numero == w.lenta { w.caudal_lenta } else { w.por_conexion });
        let trozo = suyo.trozo().min(w.total.trozo());
        let mut datos = vec![0; trozo];
        let mut p = desde;
        while p <= hasta {
            let n = trozo.min((hasta + 1 - p) as usize);
            archivo.read_exact_at(&mut datos[..n], p)?;
            suyo.pasar(n);
            w.total.pasar(n);
            c.write_all(&datos[..n])?;
            p += n as u64;
            let antes = w.pasado.fetch_add(n as u64, Ordering::Relaxed);
            if antes == 0 && !w.avisado.swap(true, Ordering::Relaxed) {
                println!("primero web {}", ahora_ms());
            }
        }
    }
}

fn web(a: &[String]) {
    let n = |i: usize| a.get(i).map_or(0, |x| x.parse::<u64>().expect("número"));
    let w = Arc::new(Web {
        carpeta: a[1].clone(),
        por_conexion: n(2),
        total: Caudal::nuevo(n(3)),
        retardo: Duration::from_millis(n(4)),
        lenta: n(5),
        caudal_lenta: n(6),
        tope_rango: n(7),
        a_la_vez: n(8),
        luego: Duration::from_millis(n(9)),
        despues: n(10),
        espera: n(11),
        empezo: OnceLock::new(),
        ahora: AtomicU64::new(0),
        rechazadas: AtomicU64::new(0),
        pedidas: Mutex::default(),
        pasado: AtomicU64::new(0),
        avisado: AtomicBool::new(false),
    });
    let conexiones = Arc::new(AtomicU64::new(0));
    let escucha = TcpListener::bind(format!("127.0.0.1:{}", a[0])).expect("puerto");
    let (w2, c2) = (w.clone(), conexiones.clone());
    std::thread::spawn(move || {
        for c in escucha.incoming().flatten() {
            c2.fetch_add(1, Ordering::Relaxed);
            let w = w2.clone();
            std::thread::spawn(move || atender(&w, c));
        }
    });
    println!("listo");
    hasta_que_se_cierre();
    let (n, c) = (w.pasado.load(Ordering::Relaxed), conexiones.load(Ordering::Relaxed));
    println!("total web {n} {c}");
    println!("rechazadas {}", w.rechazadas.load(Ordering::Relaxed));
}

const BLOQUE: usize = 16 * 1024;

/// Lo que comparten los que bajan sin disco.
struct Gloton {
    por_delante: usize,
    hasta: Instant,
    original: std::fs::File,
    largo: u64,
    huella: [u8; 20],
    pieza: u64,
    inicio: Instant,
}

/// Uno que baja: empieza por su sitio y da la vuelta. Conserva por dónde va aunque se vaya y vuelva.
struct Baja {
    siguiente: u64,
    bajado: u64,
    primero: Option<Duration>,
    ultimo: Duration,
}

impl Gloton {
    fn bloques(&self) -> u64 {
        self.largo.div_ceil(BLOQUE as u64)
    }

    fn pedir(&self, c: &mut Vec<u8>, bloque: u64) {
        let desde = bloque * BLOQUE as u64;
        let cuanto = (self.largo - desde).min(BLOQUE as u64);
        c.extend_from_slice(&[0, 0, 0, 13, 6]);
        for n in [desde / self.pieza, desde % self.pieza, cuanto] {
            c.extend_from_slice(&(n as u32).to_be_bytes());
        }
    }

    /// Una conexión, hasta acabar, hasta `vete` o hasta que la corten.
    fn conectar(&self, puerto: u16, yo: usize, b: &mut Baja, vete: Option<Instant>) -> std::io::Result<()> {
        let mut c = TcpStream::connect(("127.0.0.1", puerto))?;
        c.set_nodelay(true)?;
        c.set_read_timeout(Some(Duration::from_millis(250)))?;
        let mut saludo = vec![19];
        saludo.extend_from_slice(b"BitTorrent protocol\0\0\0\0\0\0\0\0");
        saludo.extend_from_slice(&self.huella);
        saludo.extend_from_slice(format!("-GL0001-{yo:06}{:06}", std::process::id() % 1_000_000).as_bytes());
        saludo.extend_from_slice(&[0, 0, 0, 1, 2]);
        c.write_all(&saludo)?;
        let mut lector = BufReader::with_capacity(256 * 1024, c.try_clone()?);
        let caduco = || Instant::now() >= vete.unwrap_or(self.hasta).min(self.hasta);
        // Con un tope de espera, `read_exact` perdería lo leído a medias.
        let leer = |l: &mut BufReader<TcpStream>, datos: &mut [u8]| -> std::io::Result<bool> {
            let mut van = 0;
            while van < datos.len() {
                match l.read(&mut datos[van..]) {
                    Ok(0) => return Err(std::io::ErrorKind::UnexpectedEof.into()),
                    Ok(n) => van += n,
                    Err(e) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => {
                        if caduco() {
                            return Ok(false);
                        }
                    }
                    Err(e) => return Err(e),
                }
            }
            Ok(true)
        };
        if !leer(&mut lector, &mut [0; 68])? {
            return Ok(());
        }
        let (mut libre, mut en_vuelo) = (false, 0_usize);
        // Lo pedido y no llegado se vuelve a pedir al volver.
        let mut pedido = b.bajado.div_ceil(BLOQUE as u64);
        let (mut mensaje, mut original) = (vec![0; BLOQUE + 64], vec![0; BLOQUE]);
        while b.bajado < self.largo && !caduco() {
            if libre && en_vuelo <= self.por_delante / 2 {
                let mut salida = Vec::new();
                while en_vuelo < self.por_delante && pedido < self.bloques() {
                    self.pedir(&mut salida, (b.siguiente + pedido) % self.bloques());
                    pedido += 1;
                    en_vuelo += 1;
                }
                c.write_all(&salida)?;
            }
            let mut largo = [0; 4];
            if !leer(&mut lector, &mut largo)? {
                return Ok(());
            }
            let n = u32::from_be_bytes(largo) as usize;
            if n == 0 {
                continue;
            }
            mensaje.resize(n.max(BLOQUE + 64), 0);
            if !leer(&mut lector, &mut mensaje[..n])? {
                return Ok(());
            }
            match mensaje[0] {
                0 => {
                    // Lo que estaba pedido se pierde.
                    libre = false;
                    pedido -= en_vuelo as u64;
                    en_vuelo = 0;
                }
                1 => libre = true,
                7 => {
                    let num = |i: usize| u32::from_be_bytes(mensaje[i..i + 4].try_into().unwrap()) as u64;
                    let desde = num(1) * self.pieza + num(5);
                    let datos = &mensaje[9..n];
                    self.original.read_exact_at(&mut original[..datos.len()], desde)?;
                    assert!(original[..datos.len()] == *datos, "ha llegado otra cosa");
                    let va = self.inicio.elapsed();
                    b.primero.get_or_insert(va);
                    b.ultimo = va;
                    b.bajado += datos.len() as u64;
                    en_vuelo = en_vuelo.saturating_sub(1);
                }
                _ => {}
            }
        }
        Ok(())
    }
}

fn gloton(a: &[String]) {
    let n = |i: usize| a[i].parse::<u64>().expect("número");
    let original = std::fs::File::open(&a[2]).expect("original");
    let huella: Vec<u8> = (0..20).map(|i| u8::from_str_radix(&a[3][i * 2..i * 2 + 2], 16).expect("huella")).collect();
    println!("listo");
    let mut linea = String::new();
    let _ = std::io::stdin().read_line(&mut linea);
    let inicio = Instant::now();
    let g = Arc::new(Gloton {
        por_delante: n(0) as usize,
        hasta: inicio + Duration::from_secs(n(1)),
        largo: original.metadata().expect("medida").len(),
        original,
        huella: huella.try_into().expect("huella"),
        pieza: n(4),
        inicio,
    });
    let cada = Duration::from_millis(n(5));
    let puertos: Vec<u16> = a[6..].iter().map(|p| p.parse().expect("puerto")).collect();
    let cuantos = puertos.len() as u64;
    let hilos: Vec<_> = puertos
        .into_iter()
        .enumerate()
        .map(|(yo, puerto)| {
            let g = g.clone();
            std::thread::spawn(move || {
                let siguiente = g.bloques() * yo as u64 / cuantos;
                let mut b = Baja { siguiente, bajado: 0, primero: None, ultimo: Duration::ZERO };
                let se_va = !cada.is_zero() && yo % 2 == 1;
                while b.bajado < g.largo && Instant::now() < g.hasta {
                    let vete = se_va.then(|| Instant::now() + cada);
                    let cortada = g.conectar(puerto, yo, &mut b, vete).is_err();
                    if se_va || cortada {
                        std::thread::sleep(if se_va { cada } else { Duration::from_millis(100) });
                    }
                }
                let primero = b.primero.map_or(-1, |d| d.as_millis() as i64);
                println!("bajado {puerto} {} {primero} {}", b.bajado, b.ultimo.as_millis());
            })
        })
        .collect();
    let bien = hilos.into_iter().map(|h| h.join().is_ok()).filter(|b| *b).count();
    println!("hecho {} {bien}", inicio.elapsed().as_millis());
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("puente") => puentes(&args[1..]),
        Some("web") => web(&args[1..]),
        Some("gloton") => gloton(&args[1..]),
        _ => eprintln!("red puente … | red web … | red gloton …"),
    }
}
