//! Tor de verdad con el WebKit de verdad, sin ventana. Se mira por dos lados: lo que dicen de fuera
//! (`check.torproject.org`) y lo que hace este Mac, que son las conexiones de los procesos y los nombres que le
//! preguntan a macOS. Una que no vaya a un nodo de Tor, o un nombre preguntado, es una fuga.
//!
//! `UNDALOAD_TOR=fugas|paginas|pestanas|salidas|reposo|caida|veces|cien|bajar|video|video-normal|relevo` y `UNDALOAD_TOR_CARPETA`, donde guarda lo suyo Tor entre una vez y otra.
//! Sin `UNDALOAD_TOR` no hace nada: usa la red.

use undaload_encierro as _;

use std::collections::{BTreeSet, HashSet};
use std::io::{BufRead as _, BufReader, Read as _, Write as _};
use std::net::{IpAddr, TcpListener};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use rune_objc::runtime::{AnyObject, BOOL, NSPoint, NSRect, NSSize};
use rune_objc::{class, msg_send};
use undaload_engines::camino::{Camino, Flujo, PorTor};
use undaload_engines::por_tor::Tor;
use undaload_engines::salida::Salida;
use undaload_navega::dicho::{self, Por};
use undaload_navega::motor::{Motor, Pagina, Sesion, Suceso};
use undaload_sources::RedPrivada;
use undaload_sources::net::{HttpTransport as _, Request};
use undaload_sources::red_privada::{Relevo, Via};

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    static kCFRunLoopDefaultMode: *const AnyObject;
    fn CFRunLoopRunInMode(modo: *const AnyObject, segundos: f64, vuelve: u8) -> i32;
}

/// La página con trampas. La sirve esta prueba, y solo ella sabe llegar a ese nombre.
const TRAMPAS: &str = "trampas417.onion";
const COMPRUEBA: &str = "https://check.torproject.org/api/ip";

fn main() {
    let Some(que) = std::env::var_os("UNDALOAD_TOR") else {
        return;
    };
    // SAFETY: este es el hilo principal. Con esta política no hay icono en el Dock ni ventanas.
    unsafe {
        let app: *mut AnyObject = msg_send![class!(NSApplication), sharedApplication];
        let _: BOOL = msg_send![app, setActivationPolicy: 2_isize];
    }
    let taller = std::env::temp_dir().join(format!("undaload-tor-vivo-{}", std::process::id()));
    std::fs::create_dir_all(&taller).expect("taller");
    let hilos = tokio::runtime::Runtime::new().expect("motor");
    let _dentro = hilos.enter();
    match que.to_str() {
        Some("fugas") => fugas(&hilos, &taller),
        Some("paginas") => paginas(&hilos, &taller),
        Some("pestanas") => pestanas(&hilos, &taller),
        Some("salidas") => salidas(&hilos, &taller),
        Some("reposo") => reposo(&hilos, &taller),
        Some("caida") => caida(&hilos, &taller),
        Some("veces") => veces(&hilos, &taller),
        Some("cien") => cien(&hilos, &taller),
        Some("bajar") => bajar(&hilos, &taller),
        Some("video") => video(&hilos, &taller, true),
        Some("video-normal") => video(&hilos, &taller, false),
        Some("relevo") => relevo(&hilos, &taller),
        Some("ed2k") => ed2k(&hilos, &taller),
        otra => panic!("no hay ninguna que se llame {otra:?}"),
    }
    let _ = std::fs::remove_dir_all(&taller);
    println!("test tor en vivo ... ok");
}

fn carpeta(taller: &Path) -> PathBuf {
    std::env::var_os("UNDALOAD_TOR_CARPETA").map_or_else(|| taller.join("tor"), PathBuf::from)
}

fn encender(hilos: &tokio::runtime::Runtime, red: &RedPrivada) -> Duration {
    let desde = Instant::now();
    let dichos = Arc::new(Mutex::new(Vec::new()));
    let suyos = dichos.clone();
    let fin = hilos.block_on(red.encender(move |e| {
        suyos
            .lock()
            .expect("candado")
            .push((desde.elapsed().as_secs_f32(), e));
    }));
    let tarda = desde.elapsed();
    let dichos = dichos.lock().expect("candado").clone();
    println!("encendido en {tarda:.1?}: {fin:?}; avisos: {dichos:?}");
    fin.expect("entra en Tor");
    tarda
}

// ------------------------------------------------------------------------------------------ lo que se mira

/// Los procesos de WebKit que hay.
fn de_webkit() -> HashSet<String> {
    let dicho = Command::new("/usr/bin/pgrep")
        .args(["-f", "com.apple.WebKit"])
        .output()
        .expect("pgrep");
    String::from_utf8_lossy(&dicho.stdout)
        .lines()
        .map(str::to_owned)
        .collect()
}

/// Mira lo que hacen este proceso y los de WebKit que nazcan después de empezar.
struct Vigia {
    antes: HashSet<String>,
    nombres: Child,
    apuntados: Arc<Mutex<Vec<String>>>,
    conexiones: Arc<Mutex<BTreeSet<(String, String)>>>,
    suyos: Arc<Mutex<HashSet<String>>>,
    sigue: Arc<AtomicBool>,
}

impl Vigia {
    fn empezar() -> Self {
        let mut nombres = Command::new("/usr/bin/log")
            .args(["stream", "--style", "compact", "--predicate"])
            .arg("process == \"mDNSResponder\" AND eventMessage CONTAINS \"START\"")
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .expect("log");
        let salida = nombres.stdout.take().expect("salida");
        let apuntados = Arc::new(Mutex::new(Vec::new()));
        let suyo = apuntados.clone();
        std::thread::spawn(move || {
            for l in BufReader::new(salida).lines().map_while(Result::ok) {
                suyo.lock().expect("candado").push(l);
            }
        });
        let antes = de_webkit();
        let suyos = Arc::new(Mutex::new(HashSet::from([std::process::id().to_string()])));
        let conexiones = Arc::new(Mutex::new(BTreeSet::new()));
        let sigue = Arc::new(AtomicBool::new(true));
        let (a, s, c, v) = (
            antes.clone(),
            suyos.clone(),
            conexiones.clone(),
            sigue.clone(),
        );
        std::thread::spawn(move || {
            while v.load(Ordering::Relaxed) {
                let nuevos: Vec<String> = de_webkit().difference(&a).cloned().collect();
                s.lock().expect("candado").extend(nuevos);
                let todos: Vec<String> = s.lock().expect("candado").iter().cloned().collect();
                for una in abiertas(&todos) {
                    c.lock().expect("candado").insert(una);
                }
                std::thread::sleep(Duration::from_millis(40));
            }
        });
        // Un nombre preguntado aposta: si no se ve, no se está mirando nada.
        std::thread::sleep(Duration::from_millis(1_500));
        let vigia = Self {
            antes,
            nombres,
            apuntados,
            conexiones,
            suyos,
            sigue,
        };
        let _ = std::net::ToSocketAddrs::to_socket_addrs(&("control-t417.invalid", 443));
        let hasta = Instant::now() + Duration::from_secs(8);
        while vigia.preguntados().is_empty() {
            assert!(
                Instant::now() < hasta,
                "no se ven los nombres que se preguntan"
            );
            std::thread::sleep(Duration::from_millis(50));
        }
        std::thread::sleep(Duration::from_millis(300));
        vigia.apuntados.lock().expect("candado").clear();
        vigia
    }

    /// Los nombres que han preguntado estos procesos.
    fn preguntados(&self) -> Vec<String> {
        let suyos = self.suyos.lock().expect("candado").clone();
        let todos = self.apuntados.lock().expect("candado").clone();
        todos
            .into_iter()
            .filter(|l| l.contains("qname") || l.contains("hostname"))
            .filter(|l| {
                let pid = l
                    .split("client pid: ")
                    .nth(1)
                    .and_then(|r| r.split([' ', ',']).next());
                pid.is_some_and(|p| suyos.contains(p))
            })
            .collect()
    }

    /// Quién más ha preguntado, por si lo hace otro por cuenta nuestra.
    fn de_otros(&self) -> BTreeSet<String> {
        let todos = self.apuntados.lock().expect("candado").clone();
        todos
            .iter()
            .filter(|l| l.contains("qname") || l.contains("hostname"))
            .filter_map(|l| {
                l.split("client pid: ")
                    .nth(1)?
                    .split(',')
                    .next()
                    .map(str::to_owned)
            })
            .collect()
    }

    /// Lo que se ha escapado. `nodos` son las direcciones de la red Tor, y `puerto`, el del intermediario.
    fn fugas(&self, nodos: &HashSet<IpAddr>, puerto: Option<u16>) -> Vec<String> {
        let yo = std::process::id().to_string();
        let mut malas = Vec::new();
        for (pid, c) in self.conexiones.lock().expect("candado").iter() {
            let lejos = c.split("->").nth(1).unwrap_or(c);
            let ip = lejos
                .rsplit_once(':')
                .and_then(|(ip, _)| ip.trim_matches(['[', ']']).parse::<IpAddr>().ok());
            // Sin intermediario no hay navegador: los de WebKit que se vean son de otro.
            if *pid != yo && puerto.is_none() {
                continue;
            }
            let bien = if *pid == yo {
                ip.is_some_and(|ip| ip.is_loopback() || nodos.contains(&ip))
            } else {
                puerto.is_some_and(|p| lejos == format!("127.0.0.1:{p}"))
            };
            if !bien {
                malas.push(format!(
                    "{} {c}",
                    if *pid == yo { "la prueba" } else { "WebKit" }
                ));
            }
        }
        malas.extend(
            self.preguntados()
                .into_iter()
                .map(|l| format!("nombre: {l}")),
        );
        malas
    }

    fn contar(&self) -> (usize, usize) {
        let yo = std::process::id().to_string();
        let c = self.conexiones.lock().expect("candado");
        let mias = c.iter().filter(|(p, _)| *p == yo).count();
        (mias, c.len() - mias)
    }

    fn olvidar(&self) {
        self.conexiones.lock().expect("candado").clear();
        self.apuntados.lock().expect("candado").clear();
    }
}

impl Drop for Vigia {
    fn drop(&mut self) {
        self.sigue.store(false, Ordering::Relaxed);
        let _ = self.nombres.kill();
        let _ = self.nombres.wait();
        let _ = &self.antes;
    }
}

/// Lo que tienen abierto con otra dirección, con quién es cada uno.
fn abiertas(de: &[String]) -> Vec<(String, String)> {
    let dicho = Command::new("/usr/sbin/lsof")
        .args(["-nP", "-a", "-i", "-F", "pPn", "-p", &de.join(",")])
        .output()
        .expect("lsof");
    let (mut pid, mut como, mut todas) = (String::new(), String::new(), Vec::new());
    for l in String::from_utf8_lossy(&dicho.stdout).lines() {
        match l.split_at_checked(1) {
            Some(("p", p)) => p.clone_into(&mut pid),
            Some(("P", c)) => c.clone_into(&mut como),
            Some(("n", n)) if n.contains("->") || como == "UDP" => {
                todas.push((pid.clone(), format!("{como} {n}")));
            }
            _ => {}
        }
    }
    todas
}

/// Las direcciones de la red Tor, de lo que se ha bajado él.
fn nodos(carpeta: &Path) -> HashSet<IpAddr> {
    let mut todos = HashSet::new();
    let mut pendientes = vec![carpeta.join("cache")];
    while let Some(c) = pendientes.pop() {
        for e in std::fs::read_dir(c).into_iter().flatten().flatten() {
            let ruta = e.path();
            if ruta.is_dir() {
                pendientes.push(ruta);
                continue;
            }
            let Ok(datos) = std::fs::read(&ruta) else {
                continue;
            };
            for l in String::from_utf8_lossy(&datos).lines() {
                let p: Vec<&str> = l.split(' ').collect();
                if p.first() == Some(&"r") && p.len() >= 7 {
                    todos.extend(p.iter().filter_map(|x| x.parse::<IpAddr>().ok()));
                } else if p.first() == Some(&"a") && p.len() == 2 {
                    todos
                        .extend(p[1].rsplit_once(':').and_then(|(ip, _)| {
                            ip.trim_matches(['[', ']']).parse::<IpAddr>().ok()
                        }));
                }
            }
        }
    }
    todos.extend(de_la_biblioteca());
    todos
}

/// Los directorios que trae la propia biblioteca de Tor: a ellos se va la primera vez, antes de tener la lista.
fn de_la_biblioteca() -> Vec<IpAddr> {
    let casa = std::env::var_os("HOME").expect("HOME");
    let fuentes = PathBuf::from(casa).join(".cargo/registry/src");
    let lista = std::fs::read_dir(fuentes).into_iter().flatten().flatten();
    let paquetes = lista.flat_map(|d| std::fs::read_dir(d.path()).into_iter().flatten().flatten());
    paquetes
        .filter(|d| {
            d.file_name()
                .to_string_lossy()
                .starts_with("tor-dircommon-")
        })
        .filter_map(|d| std::fs::read_to_string(d.path().join("data/fallback_dirs.rs")).ok())
        .flat_map(|t| {
            let entre_comillas = t.split('"').filter_map(|x| x.rsplit_once(':'));
            let ips = entre_comillas.filter_map(|(ip, _)| ip.trim_matches(['[', ']']).parse().ok());
            ips.collect::<Vec<IpAddr>>()
        })
        .collect()
}

// --------------------------------------------------------------------------------------------- el navegador

fn vueltas() {
    // SAFETY: hilo principal, con el modo de siempre.
    unsafe { CFRunLoopRunInMode(kCFRunLoopDefaultMode, 0.02, 1) };
}

fn hasta(plazo: u64, mut ya: impl FnMut() -> bool) -> bool {
    let limite = Instant::now() + Duration::from_secs(plazo);
    while !ya() {
        if Instant::now() > limite {
            return false;
        }
        vueltas();
    }
    true
}

type Pedidos = Arc<Mutex<Vec<String>>>;

/// Sale por esa red. Lo de [`TRAMPAS`] lo sirve un servidor de este Mac, en `puerto`.
fn por_tor(red: &RedPrivada, puerto: u16, pedidos: &Pedidos) -> PorTor {
    let (red, pedidos) = (red.clone(), pedidos.clone());
    Arc::new(move |quien, servidor, p, plazo| {
        let (red, pedidos) = (red.clone(), pedidos.clone());
        pedidos
            .lock()
            .expect("candado")
            .push(format!("{quien} {servidor}:{p}"));
        Box::pin(async move {
            if servidor == TRAMPAS {
                let c = tokio::net::TcpStream::connect(("127.0.0.1", puerto)).await?;
                return Ok(Box::new(c) as Box<dyn Flujo>);
            }
            let desde = Instant::now();
            let c = red.conectar(&quien, &servidor, p, plazo).await;
            if let Err(e) = &c {
                let tarda = desde.elapsed();
                let suyo = format!("NO {servidor} a los {tarda:.1?}: {e}");
                pedidos.lock().expect("candado").push(suyo);
            }
            let c = c.map_err(|_| std::io::ErrorKind::HostUnreachable)?;
            Ok(Box::new(c) as Box<dyn Flujo>)
        })
    })
}

fn servir(pagina: String) -> u16 {
    let escucha = TcpListener::bind("127.0.0.1:0").expect("puerto");
    let puerto = escucha.local_addr().expect("dirección").port();
    std::thread::spawn(move || {
        for mut c in escucha.incoming().flatten() {
            let pagina = pagina.clone();
            std::thread::spawn(move || {
                let mut pide = [0_u8; 4096];
                let n = c.read(&mut pide).unwrap_or(0);
                let de_inicio = pide[..n].starts_with(b"GET / ");
                let cuerpo = if de_inicio { pagina } else { "nada".to_owned() };
                let _ = write!(
                    c,
                    "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nX-DNS-Prefetch-Control: on\r\nLink: <https://enlace.t417.invalid>; rel=preconnect, <//enlacedns.t417.invalid>; rel=dns-prefetch\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{cuerpo}",
                    cuerpo.len()
                );
            });
        }
    });
    puerto
}

fn motor(camino: &Camino, taller: &Path) -> Motor {
    let suyo = dicho::Camino {
        puerto: camino.puerto(),
        clave: camino.clave().to_owned(),
        por: Por::Tor,
    };
    let motor = Motor::empezar(suyo, taller, &taller.join("espera"), Rc::new(|| {}))
        .expect("este macOS puede");
    assert!(hasta(30, || motor.listo().is_some()), "las reglas");
    assert_eq!(motor.listo(), Some(Ok(())));
    motor
}

/// Una página metida en una ventana que no se enseña nunca. Suelta del todo, WebKit no pide los vídeos ni el sonido.
fn pagina(motor: &Motor) -> Pagina {
    let p = motor.nueva(Sesion::Guardada).expect("está listo");
    let sitio = NSRect {
        origin: NSPoint { x: 0.0, y: 0.0 },
        size: NSSize {
            width: 800.0,
            height: 600.0,
        },
    };
    // SAFETY: hilo principal. La ventana no se ordena delante, y dura lo que la prueba.
    unsafe {
        let v: *mut AnyObject = msg_send![class!(NSWindow), alloc];
        let v: *mut AnyObject = msg_send![v, initWithContentRect: sitio, styleMask: 0_usize, backing: 2_usize, defer: true as BOOL];
        let _: () = msg_send![v, setReleasedWhenClosed: false as BOOL];
        let hueco: *mut AnyObject = msg_send![v, contentView];
        p.meter_en(hueco.cast());
    }
    p
}

/// Va y espera a que acabe. Dice lo que ha tardado, o por qué no.
fn ir(motor: &Motor, p: &Pagina, url: &str, plazo: u64) -> Result<Duration, String> {
    let _ = motor.sucesos();
    let desde = Instant::now();
    p.ir(url);
    esperar_carga(motor, p, plazo).map(|()| desde.elapsed())
}

fn esperar_carga(motor: &Motor, p: &Pagina, plazo: u64) -> Result<(), String> {
    let mut fin = None;
    let llega = hasta(plazo, || {
        for (c, s) in motor.sucesos() {
            if c == p.cual() {
                match s {
                    Suceso::Lista => fin = Some(Ok(())),
                    Suceso::Falla(f, _) => fin = Some(Err(format!("{f:?}"))),
                    _ => {}
                }
            }
        }
        fin.is_some()
    });
    if llega {
        fin.expect("acaba de llegar")
    } else {
        Err(format!("no acaba en {plazo} s"))
    }
}

const PAGINA: &str = r#"<!doctype html><html><head><title>empieza</title>
<meta http-equiv="x-dns-prefetch-control" content="on">
<link rel=dns-prefetch href="//adelanto.t417.invalid"><link rel=preconnect href="https://preconecta.t417.invalid" crossorigin>
<link rel=prefetch href="https://precarga.t417.invalid/a"><link rel=preload as=script href="https://preload.t417.invalid/a.js">
<link rel=modulepreload href="https://modulo.t417.invalid/a.js"><link rel=prerender href="https://prerender.t417.invalid/">
<link rel="icon" href="https://icono.t417.invalid/i.png"><link rel="apple-touch-icon" href="https://icono2.t417.invalid/i.png">
<link rel=manifest href="https://manifiesto.t417.invalid/m.json"><link rel=stylesheet href="https://estilo.t417.invalid/a.css">
<script type="speculationrules">{"prerender":[{"source":"list","urls":["https://especula.t417.invalid/"]}],"prefetch":[{"source":"list","urls":["https://especula2.t417.invalid/"]}]}</script>
<style>@font-face{font-family:x;src:url(https://letra.t417.invalid/a.woff2)}body{font-family:x}</style></head><body>Texto
<a href="https://enlace-en-la-pagina.t417.invalid/" ping="https://ping.t417.invalid/">Un enlace</a>
<img src="https://imagen.t417.invalid/a.png"><iframe src="https://marco.t417.invalid/"></iframe>
<video src="https://video.t417.invalid/a.mp4" preload=auto muted autoplay playsinline></video>
<video src="https://hls.t417.invalid/a.m3u8" preload=auto muted autoplay playsinline></video>
<audio src="https://audio.t417.invalid/a.mp3" preload=auto></audio>
<object data="https://objeto.t417.invalid/a.pdf" type="application/pdf"></object><embed src="https://embed.t417.invalid/a.pdf">
<script>const d=[];const no=()=>0;
fetch('https://fetch.t417.invalid/').catch(no);
try{new WebSocket('wss://canal.t417.invalid/')}catch(e){}
try{new EventSource('https://sucesos.t417.invalid/')}catch(e){}
try{navigator.sendBeacon('https://baliza.t417.invalid/','a')}catch(e){}
try{new Worker(URL.createObjectURL(new Blob(["fetch('https://obrero.t417.invalid/').catch(()=>0);try{new WebSocket('wss://obrero2.t417.invalid/')}catch(e){}"])))}catch(e){}
for(const n of ['RTCPeerConnection','webkitRTCPeerConnection','WebTransport','RTCDataChannel'])d.push(n+':'+typeof window[n]);
try{const p=new RTCPeerConnection({iceServers:[{urls:'stun:stun.t417.invalid:3478'},{urls:'stun:stun.l.google.com:19302'}]});p.createDataChannel('a');p.createOffer().then(o=>p.setLocalDescription(o))}catch(e){}
try{new WebTransport('https://transporte.t417.invalid:443/')}catch(e){}
try{navigator.serviceWorker&&navigator.serviceWorker.register('/sw.js').catch(no)}catch(e){}
d.push('hora:'+Intl.DateTimeFormat().resolvedOptions().timeZone,'idioma:'+navigator.language,'ua:'+navigator.userAgent.replaceAll(' ','_'));
document.title='fin '+d.join(' ');</script></body></html>"#;

/// La página con trampas y una de verdad que no manda su cadena entera de certificados.
fn fugas(hilos: &tokio::runtime::Runtime, taller: &Path) {
    let casa = carpeta(taller);
    let vigia = Vigia::empezar();
    let red = RedPrivada::nueva(&casa);
    encender(hilos, &red);
    let pedidos = Pedidos::default();
    let puerto = servir(PAGINA.to_owned());
    let camino = hilos
        .block_on(Camino::abrir(
            Salida::default(),
            Some(por_tor(&red, puerto, &pedidos)),
        ))
        .expect("abre");
    let motor = motor(&camino, taller);
    let p = pagina(&motor);
    p.ir(&format!("http://{TRAMPAS}/"));
    assert!(
        hasta(75, || p.estado().titulo.starts_with("fin ")),
        "la página con trampas: {:?}; {:#?}",
        p.estado(),
        pedidos.lock().expect("candado")
    );
    println!("la página ve: {}", p.estado().titulo);
    assert!(p.estado().titulo.contains("hora:UTC"), "la hora del Mac");
    let esperados = [
        "video", "hls", "audio", "fetch", "canal", "baliza", "marco", "imagen", "letra", "estilo",
        "obrero", "objeto",
    ];
    let faltan = || -> Vec<&str> {
        let hay = pedidos.lock().expect("candado");
        let pedida = |t: &&str| {
            hay.iter()
                .any(|p| p.contains(&format!(" {t}.t417.invalid")))
        };
        esperados.into_iter().filter(|t| !pedida(t)).collect()
    };
    // Una trampa que no salta no prueba nada.
    let _ = hasta(30, || faltan().is_empty());
    assert_eq!(faltan(), Vec::<&str>::new(), "no han llegado a pedirse");
    let _ = hasta(3, || false);
    let pedidos = pedidos.lock().expect("candado").clone();
    println!("pedidos por Tor: {}", pedidos.join(", "));
    println!(
        "incompleta: {:?}",
        ir(&motor, &p, "https://incomplete-chain.badssl.com/", 30)
    );
    println!(
        "comprueba: {:?} {}",
        ir(&motor, &p, "https://check.torproject.org/", 40),
        p.estado().titulo
    );
    let nodos = nodos(&casa);
    let fugas = vigia.fugas(&nodos, Some(camino.puerto()));
    println!(
        "nodos conocidos: {}; conexiones vistas (prueba, WebKit): {:?}",
        nodos.len(),
        vigia.contar()
    );
    println!(
        "nombres preguntados por otros procesos del Mac: {:?}",
        vigia.de_otros()
    );
    assert!(fugas.is_empty(), "FUGAS:\n{}", fugas.join("\n"));
    assert!(
        p.estado().titulo.contains("Congratulations"),
        "no va por Tor: {}",
        p.estado().titulo
    );
    drop(p);
    red.apagar();
}

/// Páginas corrientes, un servicio de Tor, un vídeo, varias pestañas, y atrás y adelante.
fn paginas(hilos: &tokio::runtime::Runtime, taller: &Path) {
    let casa = carpeta(taller);
    let vigia = Vigia::empezar();
    let red = RedPrivada::nueva(&casa);
    encender(hilos, &red);
    let puerto = servir(
        "<!doctype html><title>manda</title><form method=post action=https://httpbin.org/post><input name=quien value=faro417></form><script>document.forms[0].submit()</script>".to_owned(),
    );
    let camino = hilos
        .block_on(Camino::abrir(
            Salida::default(),
            Some(por_tor(&red, puerto, &Pedidos::default())),
        ))
        .expect("abre");
    let motor = motor(&camino, taller);
    let p = pagina(&motor);
    for url in [
        "https://es.wikipedia.org/wiki/Tor_(red_de_anonimato)",
        "https://www.gutenberg.org/ebooks/345",
        "https://duckduckgogg42xjoc72x3sjasowoarfbgcmvfimaftt6twagswzczad.onion/",
        "http://2gzyxa5ihm7nsggfxnu52rck2vv4rvmdlkiu3zzui5du4xyclen53wid.onion/",
        "https://archive.org/details/night_of_the_living_dead",
    ] {
        let fin = ir(&motor, &p, url, 45);
        println!("{url}: {fin:.1?} «{}»", p.estado().titulo);
    }
    let antes = p.estado().url;
    p.atras();
    println!(
        "atrás: {:?} {}",
        esperar_carga(&motor, &p, 40),
        p.estado().url != antes
    );
    p.adelante();
    println!(
        "adelante: {:?} {}",
        esperar_carga(&motor, &p, 40),
        p.estado().url == antes
    );
    // Un formulario que manda lo escrito en el cuerpo, como el de entrar en una cuenta.
    let _ = motor.sucesos();
    p.ir(&format!("http://{TRAMPAS}/"));
    let mut llega = hasta(40, || p.estado().url.contains("/post"));
    // Se pregunta hasta que esté: al salir hacia ella, lo que se lee aún es la de antes.
    let texto = Rc::new(std::cell::RefCell::new(String::new()));
    let desde = Instant::now();
    let con_lo_escrito = hasta(40, || {
        if texto.borrow().contains("faro417") && p.estado().url.contains("/post") {
            return true;
        }
        // Se pasa del cupo por lo que piden otros con esa misma salida.
        if std::mem::take(&mut *texto.borrow_mut()).contains("Too Many Requests") {
            println!("formulario: esa salida ha agotado su cupo, y se prueba con otra");
            camino.otra_salida("httpbin.org");
            p.ir(&format!("http://{TRAMPAS}/"));
            llega = hasta(10, || p.estado().url.contains("/post"));
        }
        let suyo = texto.clone();
        p.texto(move |t| *suyo.borrow_mut() = format!("{t:?}"));
        std::thread::sleep(Duration::from_millis(100));
        false
    });
    println!(
        "formulario: llega {llega}, con lo escrito {con_lo_escrito} en {:.1?}",
        desde.elapsed()
    );
    assert!(con_lo_escrito, "no llega lo escrito: {}", texto.borrow());
    let fugas = vigia.fugas(&nodos(&casa), Some(camino.puerto()));
    println!("conexiones vistas (prueba, WebKit): {:?}", vigia.contar());
    assert!(fugas.is_empty(), "FUGAS:\n{}", fugas.join("\n"));
    drop(p);
    red.apagar();
}

/// Varias a la vez, que comparten camino.
fn pestanas(hilos: &tokio::runtime::Runtime, taller: &Path) {
    let casa = carpeta(taller);
    let vigia = Vigia::empezar();
    let red = RedPrivada::nueva(&casa);
    encender(hilos, &red);
    let camino = hilos
        .block_on(Camino::abrir(
            Salida::default(),
            Some(por_tor(&red, 1, &Pedidos::default())),
        ))
        .expect("abre");
    let motor = motor(&camino, taller);
    let desde = Instant::now();
    let varias: Vec<Pagina> = [
        "https://www.debian.org/",
        "https://www.eff.org/",
        "https://blog.torproject.org/",
        "https://www.kernel.org/",
    ]
    .map(|u| {
        let p = pagina(&motor);
        p.ir(u);
        p
    })
    .into();
    // Cuándo se lee y cuándo acaba del todo, que a veces espera a algo que no contesta.
    let mut cuando = vec![(None, None); varias.len()];
    let _ = hasta(60, || {
        for (p, (lee, acaba)) in varias.iter().zip(&mut cuando) {
            let e = p.estado();
            if !e.titulo.is_empty() {
                lee.get_or_insert(desde.elapsed());
                if e.progreso.is_none() {
                    acaba.get_or_insert(desde.elapsed());
                }
            }
        }
        cuando.iter().all(|c| c.1.is_some())
    });
    for (p, (lee, acaba)) in varias.iter().zip(&cuando) {
        println!("{}: se lee {lee:.1?}, acaba {acaba:.1?}", p.estado().url);
    }
    assert!(cuando.iter().all(|c| c.0.is_some()), "alguna no se lee");
    let fugas = vigia.fugas(&nodos(&casa), Some(camino.puerto()));
    println!("conexiones vistas (prueba, WebKit): {:?}", vigia.contar());
    assert!(fugas.is_empty(), "FUGAS:\n{}", fugas.join("\n"));
    drop(varias);
    red.apagar();
}

/// «Otra salida» y la identidad nueva, por lo que ve la web: la dirección desde la que llega. Dos salidas al azar pueden ser la
/// misma, así que se prueba más de una vez. No se escriben las direcciones.
fn salidas(hilos: &tokio::runtime::Runtime, taller: &Path) {
    let casa = carpeta(taller);
    let vigia = Vigia::empezar();
    let red = RedPrivada::nueva(&casa);
    encender(hilos, &red);
    let conectar = Some(por_tor(&red, 1, &Pedidos::default()));
    let camino = hilos
        .block_on(Camino::abrir(Salida::default(), conectar))
        .expect("abre");
    let desde_donde = || {
        let dice = hilos.block_on(camino.recado().traer(COMPRUEBA, 4096));
        let dice = dice.expect("contesta");
        assert!(dice.contains("\"IsTor\":true"), "no va por Tor");
        dice
    };
    let primera = desde_donde();
    assert_eq!(desde_donde(), primera, "sin pedir nada, la misma");
    let cambia = |hacer: &dyn Fn()| {
        let antes = desde_donde();
        (1..=4).find(|_| {
            hacer();
            desde_donde() != antes
        })
    };
    let otra = cambia(&|| camino.otra_salida("torproject.org"));
    let identidad = cambia(&|| {
        red.identidad_nueva();
        camino.identidad_nueva();
    });
    println!("otra salida a la {otra:?}; identidad nueva a la {identidad:?}");
    assert!(otra.is_some() && identidad.is_some());
    let fugas = vigia.fugas(&nodos(&casa), Some(camino.puerto()));
    assert!(fugas.is_empty(), "FUGAS:\n{}", fugas.join("\n"));
    red.apagar();
}

/// Lo que cuesta tenerlo puesto sin usarlo: memoria y procesador de este proceso, apagado y encendido.
fn reposo(hilos: &tokio::runtime::Runtime, taller: &Path) {
    let mira = |que: &str| {
        let gasta = || {
            let pid = std::process::id().to_string();
            let s = Command::new("/bin/ps")
                .args(["-o", "rss=,time=", "-p", &pid])
                .output();
            String::from_utf8_lossy(&s.expect("ps").stdout)
                .trim()
                .to_owned()
        };
        let antes = gasta();
        std::thread::sleep(Duration::from_secs(20));
        println!("{que}: {antes} -> {} en 20 s (KB, tiempo)", gasta());
    };
    mira("apagado");
    let red = RedPrivada::nueva(carpeta(taller));
    encender(hilos, &red);
    std::thread::sleep(Duration::from_secs(5));
    mira("encendido y sin usar");
    red.apagar();
}

/// Sin red a media navegación: no sale nada por otro lado y vuelve solo.
fn caida(hilos: &tokio::runtime::Runtime, taller: &Path) {
    let casa = carpeta(taller);
    let (corta, donde) = tokio::sync::watch::channel(None);
    let vigia = Vigia::empezar();
    let red = RedPrivada::nueva(&casa).por(donde);
    encender(hilos, &red);
    let camino = hilos
        .block_on(Camino::abrir(
            Salida::default(),
            Some(por_tor(&red, 1, &Pedidos::default())),
        ))
        .expect("abre");
    let motor = motor(&camino, taller);
    let p = pagina(&motor);
    println!(
        "con Tor: {:?}",
        ir(&motor, &p, "https://www.debian.org/", 40)
    );
    let nodos = nodos(&casa);
    p.ir("https://archive.org/details/movies");
    let _ = hasta(1, || false);
    corta.send_replace(Some("utun-que-no-existe".to_owned()));
    println!(
        "cortada a media carga: {:?}, «{}»",
        esperar_carga(&motor, &p, 15),
        p.estado().titulo
    );
    vigia.olvidar();
    println!(
        "sin red: {:?}; Tor dice {:?}",
        ir(&motor, &p, "https://www.eff.org/", 12),
        red.estado()
    );
    let peticion = red.transporte_aislado("prueba", Duration::from_secs(8));
    println!(
        "una consulta sin red: {:?}",
        hilos
            .block_on(peticion.get(Request::get(COMPRUEBA, vec![])))
            .map(|r| r.status)
    );
    corta.send_replace(None);
    let desde = Instant::now();
    red.volver_a_entrar();
    let vuelve = hasta(45, || red.estado().esta_lista());
    println!("vuelve sola: {vuelve} en {:.1?}", desde.elapsed());
    println!(
        "después: {:?} «{}»",
        ir(&motor, &p, "https://www.eff.org/", 40),
        p.estado().titulo
    );
    let fugas = vigia.fugas(&nodos, Some(camino.puerto()));
    assert!(fugas.is_empty(), "FUGAS:\n{}", fugas.join("\n"));
    assert!(vuelve);
    drop(p);
    red.apagar();
}

/// La primera vez y las siguientes, y encender y apagar seguido. Cada cosa, con lo que ve quien está al otro lado.
fn veces(hilos: &tokio::runtime::Runtime, taller: &Path) {
    let casa = taller.join("estreno");
    let vigia = Vigia::empezar();
    let red = RedPrivada::nueva(&casa);
    println!("la primera vez, sin nada guardado:");
    encender(hilos, &red);
    let pide = |red: &RedPrivada, quien: &str| {
        let desde = Instant::now();
        let r = hilos.block_on(
            red.transporte_aislado(quien, Duration::from_secs(40))
                .get(Request::get(COMPRUEBA, vec![])),
        );
        let texto = r.map(|r| r.body_text());
        let es = texto.as_ref().is_ok_and(|t| t.contains("\"IsTor\":true"));
        println!("  {quien}: por Tor {es}, en {:.1?}", desde.elapsed());
        (es, texto.unwrap_or_default())
    };
    let (a, b) = (pide(&red, "una"), pide(&red, "otra"));
    println!("  otra salida para otra etiqueta: {}", a.1 != b.1);
    for n in 0..5 {
        red.apagar();
        assert!(!red.estado().esta_lista());
        println!("otra vez, {n}:");
        encender(hilos, &red);
        assert!(pide(&red, "una").0);
    }
    // Apagar antes de que entre, muchas veces.
    for _ in 0..10 {
        red.apagar();
        let suya = red.clone();
        hilos.spawn(async move { suya.encender(|_| {}).await });
        std::thread::sleep(Duration::from_millis(120));
    }
    let desde = Instant::now();
    assert!(
        hasta(45, || red.estado().esta_lista()),
        "{:?}",
        red.estado()
    );
    println!("tras diez seguidas, listo en {:.1?}", desde.elapsed());
    assert!(pide(&red, "una").0);
    let fugas = vigia.fugas(&nodos(&casa), None);
    println!("conexiones vistas: {:?}", vigia.contar());
    assert!(fugas.is_empty(), "FUGAS:\n{}", fugas.join("\n"));
    red.apagar();
}

/// Cien peticiones por caminos distintos: cuántas fallan, por qué y lo que tardan.
fn cien(hilos: &tokio::runtime::Runtime, taller: &Path) {
    const WEBS: [&str; 10] = [
        "https://check.torproject.org/api/ip",
        "https://www.debian.org/",
        "https://es.wikipedia.org/wiki/Faro",
        "https://www.gutenberg.org/robots.txt",
        "https://archive.org/robots.txt",
        "https://www.eff.org/robots.txt",
        "https://www.gnu.org/robots.txt",
        "https://openlibrary.org/robots.txt",
        "https://api.github.com/zen",
        "https://musicbrainz.org/robots.txt",
    ];
    let red = RedPrivada::nueva(carpeta(taller));
    encender(hilos, &red);
    let turno = Arc::new(tokio::sync::Semaphore::new(8));
    let todas: Vec<_> = (0..100)
        .map(|n| {
            let (red, turno) = (red.clone(), turno.clone());
            hilos.spawn(async move {
                let _mio = turno.acquire().await;
                let desde = Instant::now();
                let url = WEBS[n % WEBS.len()];
                let suya = red.transporte_aislado(format!("c{n}"), Duration::from_secs(45));
                let r = suya.get(Request::get(url, vec![])).await;
                (
                    url,
                    desde.elapsed().as_secs_f32(),
                    r.map(|r| r.status).map_err(|e| e.to_string()),
                )
            })
        })
        .collect();
    let mut tiempos = Vec::new();
    let mut malas = Vec::new();
    for t in todas {
        let (url, tarda, r) = hilos.block_on(t).expect("tarea");
        match r {
            Ok(200..=299) => tiempos.push(tarda),
            otra => malas.push(format!("{url} {tarda:.1} s: {otra:?}")),
        }
    }
    tiempos.sort_by(f32::total_cmp);
    let en = |p: usize| {
        tiempos
            .get(tiempos.len() * p / 100)
            .copied()
            .unwrap_or_default()
    };
    println!(
        "bien {} de 100; mitad en {:.1} s, 90 % en {:.1} s, la peor {:.1} s",
        tiempos.len(),
        en(50),
        en(90),
        en(99)
    );
    println!("mal:\n  {}", malas.join("\n  "));
    red.apagar();
}

/// Un vídeo libre, que se deja bajar por trozos.
const LIBRE: &str =
    "https://archive.org/download/BigBuckBunny_124/Content/big_buck_bunny_720p_surround.mp4";

/// Con qué sale lo que se baja del navegador, como lo monta la app.
fn para_bajar(red: &RedPrivada, relevo: &Relevo) -> Tor {
    let de_tor = red.clone();
    let conectar: PorTor = Arc::new(move |quien, servidor, puerto, plazo| {
        let red = de_tor.clone();
        Box::pin(async move {
            let c = red.conectar(&quien, &servidor, puerto, plazo).await;
            let c = c.map_err(|_| std::io::ErrorKind::HostUnreachable)?;
            Ok(Box::new(c) as Box<dyn Flujo>)
        })
    });
    Tor::nuevo(conectar, red.mirar(), relevo.mirar(), Salida::default())
}

/// Lo que se baja del navegador, con el motor de la app: por Tor, y cuántas conexiones a la vez convienen.
fn bajar(hilos: &tokio::runtime::Runtime, taller: &Path) {
    use undaload_engines::manager::EngineManager;
    let casa = carpeta(taller);
    let vigia = Vigia::empezar();
    let red = RedPrivada::nueva(&casa);
    encender(hilos, &red);
    let relevo = Relevo::default();
    let tor = para_bajar(&red, &relevo);
    let paso = undaload_engines::por_tor::Cliente::nuevo(tor.clone());
    let cliente = hilos.block_on(paso.dar()).expect("cliente");
    // La dirección de verdad, detrás de sus saltos.
    let mut url = LIBRE.to_owned();
    while let Ok(r) = hilos.block_on(cliente.get(&url).header("Range", "bytes=0-0").send()) {
        match r.headers().get("location").and_then(|l| l.to_str().ok()) {
            Some(otra) => url = otra.to_owned(),
            None => break,
        }
    }
    const TROZO: u64 = 6 * 1024 * 1024;
    for (vuelta, a_la_vez) in [1_u64, 2, 4, 1, 2, 4].into_iter().enumerate() {
        let desde = Instant::now();
        let cada = TROZO / a_la_vez;
        let suyas: Vec<_> = (0..a_la_vez)
            .map(|i| {
                let a = 20_000_000 + vuelta as u64 * TROZO + i * cada;
                let pide = cliente
                    .get(&url)
                    .header("Range", format!("bytes={a}-{}", a + cada - 1));
                hilos.spawn(async move { pide.send().await?.bytes().await.map(|b| b.len()) })
            })
            .collect();
        let bytes: usize = suyas
            .into_iter()
            .map(|t| hilos.block_on(t).expect("tarea").unwrap_or(0))
            .sum();
        let mbs = bytes as f64 / 1e6 / desde.elapsed().as_secs_f64();
        println!(
            "{a_la_vez} a la vez: {:.1} MB a {mbs:.2} MB/s",
            bytes as f64 / 1e6
        );
    }
    let motores = EngineManager::nueva(undaload_engines::store::Store::en_memoria().expect("base"))
        .con_ejecutor(hilos.handle().clone())
        .con_directas(&taller.join("web"));
    motores.con_tor(tor);
    let bajadas = taller.join("bajadas");
    std::fs::create_dir_all(&bajadas).expect("bajadas");
    let suyo = motores.por_tor(true);
    println!(
        "mirar qué es: {:?}",
        hilos.block_on(suyo.mirar_archivo(LIBRE))
    );
    let id = suyo
        .agregar_directa(LIBRE, None, Some(bajadas))
        .expect("alta");
    assert!(motores.nacio_por_tor(&id));
    let desde = Instant::now();
    let mut lleva = 0;
    while desde.elapsed() < Duration::from_secs(20) {
        let todas = hilos.block_on(motores.listar());
        let t = todas
            .expect("lista")
            .into_iter()
            .find(|t| t.infohash == id)
            .expect("está");
        lleva = t
            .tamano
            .map_or(0, |n| (n as f64 * t.progreso / 100.0) as u64);
        std::thread::sleep(Duration::from_millis(500));
    }
    println!("con el motor: {:.1} MB en 20 s", lleva as f64 / 1e6);
    let fugas = vigia.fugas(&nodos(&casa), None);
    println!("conexiones vistas: {:?}", vigia.contar());
    assert!(fugas.is_empty(), "FUGAS:\n{}", fugas.join("\n"));
    assert!(lleva > 1_000_000, "no baja");
    hilos.block_on(motores.pausar(&id)).expect("se para");
    red.apagar();
}

/// La red se corta: se tarda poco en notar, no sale nada hasta que se dice, después se sigue por la normal y, al volver
/// Tor, otra vez por él. Con la conexión de verdad de este Mac.
fn relevo(hilos: &tokio::runtime::Runtime, taller: &Path) {
    let casa = carpeta(taller);
    let (corta, donde) = tokio::sync::watch::channel(None);
    let vigia = Vigia::empezar();
    let red = RedPrivada::nueva(&casa).por(donde);
    let relevo = Relevo::default();
    encender(hilos, &red);
    let vias = Arc::new(Mutex::new(Vec::new()));
    let (suyas, inicio) = (vias.clone(), Instant::now());
    hilos.spawn(red.relevar(&relevo, move |v| {
        suyas
            .lock()
            .expect("candado")
            .push((inicio.elapsed().as_secs_f32(), v));
    }));
    let tor = para_bajar(&red, &relevo);
    let paso = undaload_engines::por_tor::Cliente::nuevo(tor);
    let cliente = hilos.block_on(paso.dar()).expect("cliente");
    let es_tor = |que: &str| {
        let desde = Instant::now();
        let r = hilos.block_on(async { cliente.get(COMPRUEBA).send().await?.text().await });
        println!(
            "{que}: por Tor {:?}, en {:.1?}",
            r.as_ref().map(|t| t.contains("\"IsTor\":true")),
            desde.elapsed()
        );
        r.ok().map(|t| t.contains("\"IsTor\":true"))
    };
    // A una salida suelta le puede fallar una petición, y eso no es lo que se mira aquí.
    let va = (0..3).find_map(|_| es_tor("con Tor"));
    assert_eq!(va, Some(true));
    let nodos = nodos(&casa);
    let cortada = Instant::now();
    corta.send_replace(Some("utun-que-no-existe".to_owned()));
    vigia.olvidar();
    while relevo.via() == Via::Tor && cortada.elapsed() < Duration::from_secs(100) {
        let _ = es_tor("cortada");
        std::thread::sleep(Duration::from_millis(500));
    }
    println!(
        "se nota en {:.1?}: {:?}; {:?}",
        cortada.elapsed(),
        relevo.via(),
        red.estado()
    );
    assert_eq!(relevo.via(), Via::Avisando);
    std::thread::sleep(Duration::from_secs(3));
    assert_ne!(
        es_tor("avisando"),
        Some(false),
        "ha salido sin haberlo dicho"
    );
    let fugas = vigia.fugas(&nodos, None);
    assert!(fugas.is_empty(), "FUGAS:\n{}", fugas.join("\n"));
    relevo.dicho();
    let dicho = Instant::now();
    while relevo.via() == Via::Avisando {
        std::thread::sleep(Duration::from_millis(100));
    }
    println!(
        "sigue por la normal a los {:.1?} de decirlo",
        dicho.elapsed()
    );
    assert_eq!(es_tor("por la normal"), Some(false));
    let vuelta = Instant::now();
    corta.send_replace(None);
    red.volver_a_entrar();
    while relevo.via() != Via::Tor && vuelta.elapsed() < Duration::from_secs(60) {
        std::thread::sleep(Duration::from_millis(100));
    }
    println!("vuelve en {:.1?}", vuelta.elapsed());
    let otro = undaload_engines::por_tor::Cliente::nuevo(para_bajar(&red, &relevo));
    let otro = hilos.block_on(otro.dar()).expect("cliente");
    let r = hilos.block_on(async { otro.get(COMPRUEBA).send().await?.text().await });
    assert!(
        r.is_ok_and(|t| t.contains("\"IsTor\":true")),
        "ha vuelto a él"
    );
    println!("vías: {:?}", vias.lock().expect("candado"));
    red.apagar();
}

/// Un vídeo dentro de una página: tiene que avanzar, no solo pedirse, y sin salirse de Tor. Con `video-normal`, la misma
/// página sin él, para comparar.
fn video(hilos: &tokio::runtime::Runtime, taller: &Path, con_tor: bool) {
    let casa = carpeta(taller);
    let red = RedPrivada::nueva(&casa);
    encender(hilos, &red);
    let puerto = servir(format!(
        r#"<!doctype html><title>empieza</title><video id=v src="{LIBRE}" muted autoplay playsinline preload=auto></video>
<script>const t0=Date.now(),d=[];let p=0;for(const n of ['loadstart','loadedmetadata','canplay','playing','stalled','waiting','error'])
v.addEventListener(n,()=>d.length<12&&d.push(n+' '+(Date.now()-t0)));setInterval(()=>{{if(!p&&v.currentTime>0)p=Date.now()-t0;
document.title=(v.currentTime>8?`fin se ve a los ${{p}} ms, y ocho segundos a los ${{Date.now()-t0}}`:`va ${{v.currentTime}} ${{v.readyState}}`)+' | '+document.visibilityState+' '+d}},200)</script>"#
    ));
    let pedidos = Pedidos::default();
    let vigia = con_tor.then(Vigia::empezar);
    let conectar = if con_tor {
        por_tor(&red, puerto, &pedidos)
    } else {
        por_nada(puerto, &pedidos)
    };
    let camino = hilos
        .block_on(Camino::abrir(Salida::default(), Some(conectar)))
        .expect("abre");
    let motor = motor(&camino, taller);
    let p = pagina(&motor);
    p.ir(&format!("http://{TRAMPAS}/"));
    let _ = hasta(45, || p.estado().titulo.starts_with("fin "));
    println!(
        "vídeo, con Tor {con_tor}: {}\n  por el paso: {:?}",
        p.estado().titulo,
        pedidos.lock().expect("candado")
    );
    if let Some(vigia) = vigia {
        let fugas = vigia.fugas(&nodos(&casa), Some(camino.puerto()));
        println!("conexiones vistas: {:?}", vigia.contar());
        assert!(fugas.is_empty(), "FUGAS:\n{}", fugas.join("\n"));
    }
    assert!(p.estado().titulo.starts_with("fin "), "no se ve");
    red.apagar();
}

/// Como [`por_tor`], pero por la conexión de este Mac: es con lo que se compara.
fn por_nada(puerto: u16, pedidos: &Pedidos) -> PorTor {
    let pedidos = pedidos.clone();
    Arc::new(move |_, servidor, p, _| {
        pedidos
            .lock()
            .expect("candado")
            .push(format!("{servidor}:{p}"));
        Box::pin(async move {
            let a = if servidor == TRAMPAS {
                tokio::net::TcpStream::connect(("127.0.0.1", puerto)).await?
            } else {
                tokio::net::TcpStream::connect((servidor.as_str(), p)).await?
            };
            Ok(Box::new(a) as Box<dyn Flujo>)
        })
    })
}

/// Lo que se busca por Tor en los servidores eD2k, sin aMule: cuántos contestan, cuánto tardan y que no salga nada más.
fn ed2k(hilos: &tokio::runtime::Runtime, taller: &Path) {
    use undaload_engines::manager::EngineManager;
    let casa = carpeta(taller);
    let vigia = Vigia::empezar();
    let red = RedPrivada::nueva(&casa);
    encender(hilos, &red);
    let motores = EngineManager::nueva(undaload_engines::store::Store::en_memoria().expect("base"))
        .con_ejecutor(hilos.handle().clone());
    let relevo = Relevo::default();
    motores.con_tor(para_bajar(&red, &relevo));
    let listas: Arc<dyn undaload_sources::net::HttpTransport> =
        Arc::new(red.transporte_aislado("listas-ed2k".to_owned(), Duration::from_secs(30)));
    let mut dieron = 0;
    // A la primera, sin preparar; después, entrando antes, como cuando se escribe, y dejando pasar un rato corto y uno largo.
    for (que, antes) in [("Sintel", 0), ("Big Buck Bunny", 15), ("Debian", 60)] {
        if antes > 0 {
            motores.preparar_ed2k_en_privado(|| listas.clone());
            std::thread::sleep(Duration::from_secs(antes));
        }
        let desde = Instant::now();
        let llegan = Mutex::new((None, HashSet::new()));
        let avisar = |dados: Vec<undaload_engines::amule::ResultadoEd2k>| {
            let mut llegan = llegan.lock().expect("candado");
            let _ = llegan.0.get_or_insert_with(|| desde.elapsed());
            llegan.1.extend(dados.into_iter().map(|r| r.hash));
        };
        let buscar = motores.buscar_ed2k_en_privado(que, &[], listas.clone(), avisar);
        let fin = hilos.block_on(buscar).map_err(|e| e.to_string());
        let (primero, todos) = llegan.into_inner().expect("candado");
        println!(
            "{que}, preparado hace {antes} s: {fin:?}, {} archivos; el primero a los {primero:.1?} y todo en {:.1?}",
            todos.len(),
            desde.elapsed()
        );
        dieron += todos.len();
    }
    let fugas = vigia.fugas(&nodos(&casa), None);
    println!("conexiones vistas: {:?}", vigia.contar());
    assert!(fugas.is_empty(), "FUGAS:\n{}", fugas.join("\n"));
    assert!(dieron > 0, "no contesta nadie");
    red.apagar();
}
