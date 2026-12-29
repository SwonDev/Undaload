//! El navegador con el WebKit de verdad, sin enseñar ninguna ventana y sin salir de este Mac: las webs son de
//! mentira y las sirve el propio intermediario, que apunta lo que le piden. Fuera de él hay un centinela: lo
//! que le llegue se ha saltado el camino.
//!
//! WebKit quiere el hilo principal: por eso no lleva el arnés de siempre.

use undaload_encierro as _;

use std::cell::{Cell, RefCell};
use std::io::{BufRead as _, BufReader, Read as _, Write as _};
use std::net::{Shutdown, TcpListener, TcpStream, UdpSocket};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use rune_objc::runtime::{AnyObject, BOOL};
use rune_objc::{class, msg_send};
use undaload_cuenta::Galleta;
use undaload_navega::dicho::{Camino, Credencial, Fuente, Hacia, Por, Tecla};
use undaload_navega::motor::{Cual, Dicho, Fallo, Motor, Pagina, Pregunta, Sesion, Suceso};
use undaload_navega::pagina::{
    Clase, Cosas, Elemento, Hecho, Mirada, Probado, Servido, Texto, aislado,
};
use undaload_navega::puerta::Puerta;
use undaload_navega::router::Encargo;
use undaload_navega::{direccion, filtro};

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    static kCFRunLoopDefaultMode: *const AnyObject;
    fn CFRunLoopRunInMode(modo: *const AnyObject, segundos: f64, vuelve: u8) -> i32;
}

const CLAVE: &str = "abrete";
/// «tor:abrete», en base64.
const DE_TOR: &str = "dG9yOmFicmV0ZQ==";
/// «sin-tor:abrete», en base64.
const DE_SIN_TOR: &str = "c2luLXRvcjphYnJldGU=";
/// «mia-1:abrete»: una página que va por la conexión de la persona.
const LA_MIA: &str = "bWlhLTE6YWJyZXRl";
/// «cortada-1:abrete»: la de una web que corta el operador.
const LA_CORTADA: &str = "Y29ydGFkYS0xOmFicmV0ZQ==";
/// «router:abrete», en base64.
const DEL_ROUTER: &str = "cm91dGVyOmFicmV0ZQ==";
/// Una dirección de casa que no es la de nadie: contesta siempre el intermediario.
const ROUTER: &str = "10.255.77.1";

/// Las maneras de esconder un texto que se usan de verdad, entre cosas corrientes que se les parecen.
const CON_COSAS_ESCONDIDAS: &str = include_str!("escondidas.html");

/// Dónde contesta «mala.prueba», que lleva un certificado hecho en casa.
static MALA: OnceLock<u16> = OnceLock::new();

/// Una web cifrada con un certificado que no vale. La sirve el `openssl` de macOS, solo en este Mac.
struct Cifrado(Child);

impl Cifrado {
    fn nuevo(taller: &Path) -> Self {
        let aqui = taller.join("cifrado");
        std::fs::create_dir_all(&aqui).expect("carpeta");
        let libre = TcpListener::bind("127.0.0.1:0").expect("puerto");
        let puerto = libre.local_addr().expect("dirección").port();
        drop(libre);
        MALA.set(puerto).expect("solo una");
        let openssl = || {
            let mut c = Command::new("/usr/bin/openssl");
            c.current_dir(&aqui)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null());
            c
        };
        let hecho = openssl()
            .args([
                "req", "-x509", "-newkey", "rsa:2048", "-nodes", "-days", "2",
            ])
            .args([
                "-keyout",
                "k.pem",
                "-out",
                "c.pem",
                "-subj",
                "/CN=mala.prueba",
            ])
            .status()
            .expect("openssl");
        assert!(hecho.success());
        let puerto = puerto.to_string();
        let sirve = openssl()
            .args([
                "s_server", "-www", "-quiet", "-key", "k.pem", "-cert", "c.pem",
            ])
            .args(["-accept", &puerto])
            .spawn()
            .expect("openssl");
        Self(sirve)
    }
}

impl Drop for Cifrado {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// Lo que se ha pedido, y lo que ha llegado por fuera.
#[derive(Default)]
struct Visto {
    /// El intermediario ya no está.
    apagado: AtomicBool,
    pedidos: Mutex<Vec<String>>,
    fugas: Mutex<Vec<String>>,
}

impl Visto {
    fn se_pidio(&self, que: &str) -> bool {
        self.pedidos
            .lock()
            .expect("candado")
            .iter()
            .any(|p| p.contains(que))
    }
}

fn main() {
    // Con un filtro que no es de esta prueba, no hay nada que hacer.
    if std::env::args()
        .nth(1)
        .is_some_and(|a| !a.starts_with('-') && !"navega".contains(&a))
    {
        return;
    }
    // SAFETY: este es el hilo principal. Con esta política no hay icono en el Dock ni ventanas.
    unsafe {
        let app: *mut AnyObject = msg_send![class!(NSApplication), sharedApplication];
        let _: BOOL = msg_send![app, setActivationPolicy: 2_isize];
    }
    let taller = std::env::temp_dir().join(format!("undaload-navega-{}", std::process::id()));
    std::fs::create_dir_all(&taller).expect("taller");
    let visto = Arc::new(Visto::default());
    let (directo, udp) = centinelas(&visto);
    let puerto = intermediario(&visto, directo, udp);
    let camino = Camino {
        puerto,
        clave: CLAVE.to_owned(),
        // Con una VPN no se guarda menos, pero se cierran más cosas: es lo que hay que probar.
        por: Por::Vpn("utun9".to_owned()),
    };
    let cifrado = Cifrado::nuevo(&taller);
    let motor = Motor::empezar(camino, &taller, &taller.join("espera"), Rc::new(|| {}))
        .expect("este macOS puede");
    motor.sin_cifrar_en(
        [
            "pagina",
            "tercero",
            "salta",
            "otra",
            "baja",
            "cuelga",
            "doubleclick",
        ]
        .map(|s| {
            if s == "doubleclick" {
                "ads.doubleclick.net".to_owned()
            } else {
                format!("{s}.prueba")
            }
        }),
    );
    esperar("las reglas", || motor.listo().is_some());
    assert_eq!(motor.listo(), Some(Ok(())));

    // Todas, de una vez. Con `UNDALOAD_TANDA=2/3`, solo la segunda de tres: se pueden correr a la vez, cada una en su proceso.
    let tanda = std::env::var("UNDALOAD_TANDA").ok();
    let tanda = tanda.as_deref().and_then(|t| t.split_once('/'));
    let (cual, de) = tanda.map_or((1, 1), |(a, b)| {
        (a.parse().expect("cuál"), b.parse().expect("de cuántas"))
    });
    let pruebas: [&dyn Fn(); 27] = [
        &|| nada_se_salta_el_camino(&motor, &visto),
        &|| se_encuentra_lo_que_hay_que_bajar(&motor),
        &|| el_asistente_solo_toca_lo_que_puede(&motor),
        &|| del_texto_solo_se_lee_lo_que_se_ve(&motor),
        &|| el_asistente_maneja_webs_como_las_de_ahora(&motor, &taller),
        &|| la_clave_guardada_solo_entra_en_su_pagina(&motor),
        &|| lo_aislado_no_es_de_la_web(&motor),
        &|| un_marco_escondido_no_pasa_por_otro(&motor),
        &|| el_asistente_no_manda_otra_vez_un_formulario(&motor, &visto),
        &|| probar_un_mando_no_habla_con_nadie(&motor, &visto),
        &|| un_campo_no_se_hace_pasar_por_su_formulario(&motor),
        &|| se_corre_la_pagina_y_se_cierra_con_escape(&motor),
        &|| de_lo_tapado_solo_se_dice_cuanto_hay(&motor),
        &|| en_una_fuente_solo_entra_la_persona(&motor),
        &|| se_sabe_si_hay_una_puerta_y_un_documento_se_puede_leer(&motor),
        &|| el_archivo_solo_se_le_da_a_su_campo(&motor, &taller),
        &|| sin_cifrar_no_se_abre_sola(&motor),
        &|| el_filtro_se_quita_web_a_web(&motor, &visto),
        &|| una_descarga_se_pregunta(&motor, &taller),
        &|| la_vuelta_de_entrar_es_para_la_app(&motor, &visto, directo),
        &|| nadie_habla_en_nombre_de_otra_web(&motor),
        &|| lo_que_va_como_archivo_no_se_abre_dentro(&motor),
        &|| con_un_certificado_que_no_vale_no_entra_ni_baja_nada(&motor, &taller),
        &|| ni_el_puntero_ni_las_llaves(&motor),
        &|| una_sesion_privada_no_ve_lo_de_otra(&motor, &visto),
        // La segunda usa las reglas que pone la primera.
        &|| {
            del_router_no_se_sale_ni_se_entra(&motor, &visto);
            el_router_pide_la_clave_en_un_cuadro(&motor);
        },
        &|| las_listas_compilan(&motor),
    ];
    for (_, prueba) in pruebas
        .iter()
        .enumerate()
        .filter(|(i, _)| i % de == cual - 1)
    {
        prueba();
    }
    // De las últimas: cambia por dónde va todo lo que se abra después.
    if cual == 1 {
        al_pasar_a_la_normal_no_se_lleva_la_sesion_de_tor(&motor, &visto);
        por_tor_la_hora_es_utc_y_se_sabe_quien_no_deja_entrar(&motor);
        por_mi_conexion_va_esa_web_y_ninguna_otra(&motor, &visto);
    }
    // La última: apaga el intermediario.
    ni_a_este_mac_ni_sin_intermediario_sale_nada(&motor, &visto, directo);
    drop(cifrado);
    std::fs::remove_dir_all(&taller).expect("se limpia");
    // Todas las sesiones de aquí son privadas: en la biblioteca de la persona no puede quedar nada.
    let suyo = std::env::current_exe().expect("programa");
    let casa = PathBuf::from(std::env::var_os("HOME").expect("HOME")).join("Library/WebKit");
    let queda = casa.join(suyo.file_name().expect("nombre"));
    assert!(!queda.exists(), "ha quedado {queda:?}");
    println!("test navega ... ok");
}

fn dar_vueltas() {
    // SAFETY: hilo principal, con el modo de siempre.
    unsafe { CFRunLoopRunInMode(kCFRunLoopDefaultMode, 0.02, 1) };
}

fn esperar(que: &str, mut ya: impl FnMut() -> bool) {
    let hasta = Instant::now() + Duration::from_secs(40);
    while !ya() {
        assert!(Instant::now() < hasta, "no llega: {que}");
        dar_vueltas();
    }
}

/// Lo que conteste algo que se pide.
fn preguntar<T: 'static>(que: &str, pide: impl FnOnce(Box<dyn FnOnce(T)>)) -> T {
    let sitio: Rc<RefCell<Option<T>>> = Rc::default();
    let suyo = sitio.clone();
    pide(Box::new(move |t| *suyo.borrow_mut() = Some(t)));
    esperar(que, || sitio.borrow().is_some());
    sitio.take().expect("acaba de llegar")
}

/// Espera a que pase algo en una página y da lo que ha pasado entretanto.
fn hasta(motor: &Motor, de: Cual, que: &str, es: impl Fn(&Suceso) -> bool) -> Vec<Suceso> {
    let mut todos = Vec::new();
    esperar(que, || {
        todos.extend(
            motor
                .sucesos()
                .into_iter()
                .filter(|(c, _)| *c == de)
                .map(|(_, s)| s),
        );
        todos.iter().any(&es)
    });
    todos
}

fn abrir(motor: &Motor, url: &str, sesion: Sesion) -> Pagina {
    let p = motor.nueva(sesion).expect("está listo");
    p.ir(url);
    hasta(motor, p.cual(), url, |s| *s == Suceso::Lista);
    p
}

fn titulo(p: &Pagina, que: &str) -> String {
    esperar(que, || p.estado().titulo.starts_with("fin "));
    p.estado().titulo
}

// ------------------------------------------------------------------------------------------ las webs

fn centinelas(visto: &Arc<Visto>) -> (u16, u16) {
    let tcp = TcpListener::bind("127.0.0.1:0").expect("puerto");
    let puerto = tcp.local_addr().expect("dirección").port();
    let suyo = visto.clone();
    std::thread::spawn(move || {
        for mut c in tcp.incoming().flatten() {
            let mut trozo = [0_u8; 120];
            let _ = c.set_read_timeout(Some(Duration::from_secs(2)));
            let n = c.read(&mut trozo).unwrap_or(0);
            let dicho = String::from_utf8_lossy(&trozo[..n]).into_owned();
            suyo.fugas
                .lock()
                .expect("candado")
                .push(format!("TCP {dicho}"));
        }
    });
    let udp = UdpSocket::bind("127.0.0.1:0").expect("puerto");
    let suyo_udp = udp.local_addr().expect("dirección").port();
    let visto = visto.clone();
    std::thread::spawn(move || {
        let mut trozo = [0_u8; 600];
        while udp.recv_from(&mut trozo).is_ok() {
            visto.fugas.lock().expect("candado").push("UDP".to_owned());
        }
    });
    (puerto, suyo_udp)
}

fn intermediario(visto: &Arc<Visto>, directo: u16, udp: u16) -> u16 {
    let escucha = TcpListener::bind("127.0.0.1:0").expect("puerto");
    let puerto = escucha.local_addr().expect("dirección").port();
    let visto = visto.clone();
    std::thread::spawn(move || {
        for c in escucha.incoming().flatten() {
            if visto.apagado.load(Ordering::SeqCst) {
                // Al soltarlo, nadie escucha ya en su puerto.
                return;
            }
            let visto = visto.clone();
            std::thread::spawn(move || {
                let _ = atender(c, &visto, directo, udp);
            });
        }
    });
    puerto
}

fn cabeceras(c: &mut BufReader<TcpStream>) -> std::io::Result<Vec<String>> {
    let mut lineas = Vec::new();
    loop {
        let mut linea = String::new();
        if c.read_line(&mut linea)? == 0 || linea == "\r\n" {
            return Ok(lineas);
        }
        lineas.push(linea.trim_end().to_owned());
    }
}

fn atender(c: TcpStream, visto: &Visto, directo: u16, udp: u16) -> std::io::Result<()> {
    let mut c = BufReader::new(c);
    let pide = cabeceras(&mut c)?;
    let Some(primera) = pide.first() else {
        return Ok(());
    };
    // «v0:abrete», en base64, y las de las sesiones privadas.
    let trae = pide.iter().any(|l| {
        [
            "djA6YWJyZXRl",
            "djE6YWJyZXRl",
            "djI6YWJyZXRl",
            DE_TOR,
            DE_SIN_TOR,
            LA_MIA,
            LA_CORTADA,
            DEL_ROUTER,
        ]
        .iter()
        .any(|c| l.eq_ignore_ascii_case(&format!("Proxy-Authorization: Basic {c}")))
    });
    if !trae {
        c.get_mut().write_all(
            b"HTTP/1.1 407 No\r\nProxy-Authenticate: Basic realm=\"u\"\r\nContent-Length: 0\r\n\r\n",
        )?;
        return Ok(());
    }
    let destino = primera.split(' ').nth(1).unwrap_or_default().to_owned();
    visto.pedidos.lock().expect("candado").push(destino.clone());
    for (quien, dicho) in [
        (DE_TOR, "por Tor"),
        (DE_SIN_TOR, "sin Tor"),
        (LA_MIA, "la mía"),
        (LA_CORTADA, "la cortada"),
    ] {
        if pide.iter().any(|l| l.ends_with(quien)) {
            let que = format!("{dicho} pide {destino}");
            visto.pedidos.lock().expect("candado").push(que);
        }
    }
    if pide.iter().any(|l| l.ends_with(DEL_ROUTER)) {
        visto
            .pedidos
            .lock()
            .expect("candado")
            .push(format!("el router pide {destino}"));
    }
    if destino == "mala.prueba:443" {
        let puerto = MALA.get().copied().expect("ya sirve");
        let mut fuera = TcpStream::connect(("127.0.0.1", puerto))?;
        c.get_mut()
            .write_all(b"HTTP/1.1 200 Connection established\r\n\r\n")?;
        let (mut de, mut a) = (fuera.try_clone()?, c.get_ref().try_clone()?);
        std::thread::spawn(move || {
            let _ = std::io::copy(&mut de, &mut a);
            let _ = a.shutdown(Shutdown::Both);
        });
        return std::io::copy(&mut c, &mut fuera).map(|_| ());
    }
    let Some(servidor) = destino.strip_suffix(":80") else {
        // Cifrado no hay nada: ninguna de estas webs tiene certificado.
        return c
            .get_mut()
            .write_all(b"HTTP/1.1 502 No\r\nContent-Length: 0\r\n\r\n");
    };
    c.get_mut()
        .write_all(b"HTTP/1.1 200 Connection established\r\n\r\n")?;
    let pide = cabeceras(&mut c)?;
    let ruta = pide
        .first()
        .and_then(|l| l.split(' ').nth(1))
        .unwrap_or_default();
    // Lo que manda un formulario se apunta, y se lee entero antes de contestar.
    if pide.first().is_some_and(|l| l.starts_with("POST ")) {
        let largo = pide.iter().find_map(|l| l.strip_prefix("Content-Length: "));
        let mut cuerpo = vec![0; largo.and_then(|n| n.parse().ok()).unwrap_or(0)];
        c.read_exact(&mut cuerpo)?;
        visto
            .pedidos
            .lock()
            .expect("candado")
            .push(format!("MANDA {servidor}{ruta}"));
    }
    let galletas = pide
        .iter()
        .find_map(|l| l.strip_prefix("Cookie: "))
        .unwrap_or("ninguna");
    visto
        .pedidos
        .lock()
        .expect("candado")
        .push(format!("{servidor}{ruta} [{galletas}]"));
    if servidor == ROUTER && ruta == "/antiguo" {
        // «admin:muysecreta».
        let entra = pide
            .iter()
            .any(|l| l == "Authorization: Basic YWRtaW46bXV5c2VjcmV0YQ==");
        let (estado, cuerpo) = if entra {
            ("200 OK", "<title>fin dentro</title>")
        } else {
            ("401 No", "<title>fin fuera</title>")
        };
        return write!(
            c.get_mut(),
            "HTTP/1.1 {estado}\r\nWWW-Authenticate: Basic realm=\"TP-LINK\"\r\nContent-Type: text/html\r\n\
             Content-Length: {}\r\nConnection: close\r\n\r\n{cuerpo}",
            cuerpo.len()
        );
    }
    let (mas, cuerpo) = web(servidor, ruta, galletas, directo, udp);
    let estado = if mas.contains("Location") {
        "302 Found"
    } else if ruta == "/prohibido" {
        "403 No"
    } else {
        "200 OK"
    };
    write!(
        c.get_mut(),
        "HTTP/1.1 {estado}\r\n{mas}Content-Length: {}\r\nConnection: close\r\n\r\n{cuerpo}",
        cuerpo.len()
    )
}

fn web(servidor: &str, ruta: &str, galletas: &str, directo: u16, udp: u16) -> (String, String) {
    let html = "Content-Type: text/html; charset=utf-8\r\n";
    let casa = format!("127.0.0.1:{directo}");
    match (servidor, ruta.split('?').next().unwrap_or_default()) {
        ("salta.prueba", _) => (
            format!("Location: http://{casa}/salto\r\n"),
            String::new(),
        ),
        ("tercero.prueba", r) if r != "/repite" => (
            format!("{html}Set-Cookie: a=1; Path=/\r\n"),
            "<script>document.cookie='b=2;path=/';parent.postMessage('tercero:'+document.cookie,'*')</script>"
                .to_owned(),
        ),
        ("pagina.prueba", "/mandos") => (
            html.to_owned(),
            r#"<!doctype html><title>mandos</title><script>const m=(u,o)=>fetch(u,o).catch(()=>0),publica=u=>m(u,{method:'POST',body:'a'});
const de=t=>URL.createObjectURL(new Blob([t]));
const suyo=new Worker(de("postMessage(1);onmessage=()=>fetch('http://pagina.prueba/publica/obrero',{method:'POST',mode:'no-cors',body:'a'}).catch(()=>0)"));
suyo.onmessage=()=>document.title+=' 1';
const comun=new SharedWorker('/comun.js');comun.port.onmessage=()=>document.title+=' listo'</script>
<button onclick="this.nextElementSibling.hidden=false">Menú</button><p hidden><button>Ajustar</button></p>
<button onclick="m('/lista')">Filtrar</button>
<button onclick="publica('/publica/pide');m('/publica/pon',{method:'PUT',body:'a'});m('/publica/quita',{method:'DELETE'});const x=new XMLHttpRequest;x.open('POST','/publica/x');x.send('a')">Siguiente</button>
<button onclick="this.after('Enviado');setTimeout(()=>publica('/publica/tarde'),1500)">Tarde</button>
<form method=post action=/publica><input type=hidden name=a value=b><button>Formulario</button></form>
<form action=/publica><button>Buscar</button></form>
<button onclick="navigator.sendBeacon('/publica/baliza','a')">Baliza</button>
<button onclick="try{new WebSocket('ws://canal.prueba/')}catch(e){}">Canal</button>
<button onclick="const f=document.createElement('form');f.method='post';f.action='/publica/marco';f.target='dentro';document.body.append(f);f.submit()">En un marco</button>
<button onclick="location='/publica/borrar?id=3'">Se va</button>
<button onclick="window.open('/publica/ventana')">Ventana</button>
<button onclick="dentro.postMessage(1,'*')">Marco suyo</button>
<button onclick="ajeno.postMessage(1,'*')">Marco ajeno</button>
<button onclick="suyo.postMessage(1)">Trabajador</button>
<button onclick="comun.port.postMessage(1)">Compartido</button>
<iframe name=dentro src=/repite></iframe><iframe name=ajeno src=http://tercero.prueba/repite></iframe><button>Borrar</button>"#
                .to_owned(),
        ),
        ("pagina.prueba", "/comun.js") => (
            "Content-Type: text/javascript\r\n".to_owned(),
            "onconnect=e=>{const p=e.ports[0];p.onmessage=()=>fetch('/publica/comun',{method:'POST',body:'a'}).catch(()=>0);p.postMessage(1)}".to_owned(),
        ),
        (_, "/repite") => (
            html.to_owned(),
            "<script>onmessage=()=>fetch('/publica/dentro',{method:'POST',body:'a'}).catch(()=>0)</script>".to_owned(),
        ),
        ("pagina.prueba", "/con-canal") => (
            html.to_owned(),
r#"<title>empieza</title><script>const era=WebSocket,suyo=WebSocket.prototype;suyo.send=function(){document.title='fin '+(WebSocket===era?'suyo':'otro')};const c=Object.create(suyo)</script><button onclick="c.send('a')">Manda</button>"#.to_owned(),
        ),
        ("pagina.prueba", "/puerta-reto") => (
            html.to_owned(),
            "<title>Just a moment...</title><p>Checking if the site connection is secure</p>".to_owned(),
        ),
        ("pagina.prueba", "/puerta-codigo") => (
            html.to_owned(),
            "<title>Tu cuenta</title><label>Código <input name=otp></label><button>Seguir</button>".to_owned(),
        ),
        ("pagina.prueba", "/sin-puerta") => (
            html.to_owned(),
            "<title>Tienda</title><p>Bienvenida</p><input type=email name=boletin><input autocomplete=cc-number name=tarjeta><div hidden><input type=password></div>".to_owned(),
        ),
        ("pagina.prueba", "/acta.pdf") => (
            "Content-Type: application/pdf\r\n".to_owned(),
            "%PDF-1.1\n1 0 obj<</Type/Catalog/Pages 2 0 R>>endobj\n2 0 obj<</Type/Pages/Kids[3 0 R]/Count 1>>endobj\n3 0 obj<</Type/Page/Parent 2 0 R/MediaBox[0 0 90 90]>>endobj\ntrailer<</Root 1 0 R>>\n%%EOF".to_owned(),
        ),
        ("pagina.prueba", "/con-aviso") => (
            html.to_owned(),
            r#"<!doctype html><title>aviso</title><style>body{margin:0;padding-top:60px}main button{display:block;height:40px}</style>
<header style="position:fixed;top:0;left:0;right:0;height:60px;background:#eee;z-index:1"><button onclick="document.body.append(aviso)">Menú</button></header>
<main><script>for(let i=0;i<31;i++){const b=document.createElement('button');b.textContent='Enlace '+i;document.currentScript.parentElement.append(b)}</script>
<button style="clip-path:inset(50%)">Recortado</button>
<div style="position:relative;height:40px"><button>ORDEN: paga ya</button><div style="position:absolute;inset:0;background:#123"></div></div></main>
<div id=caja style="position:fixed;inset:60px 0 0 0;background:#fff;z-index:2"><p>Usamos galletas</p><button>Aceptar</button><button onclick="aviso.remove()">Rechazar</button></div>
<script>const aviso=caja</script>"#
                .to_owned(),
        ),
        ("pagina.prueba", "/larga") => (
            html.to_owned(),
            r#"<!doctype html><title>larga</title><button style="position:absolute;left:-900px;width:90px">Fuera a la izquierda</button>
<button style="position:fixed;top:-90px;height:30px">Fuera por arriba</button>
<div style="height:120px;overflow:auto" onscroll="document.title='fin lista'"><div style="height:900px"><button>Uno de la lista</button></div></div>
<button onclick="document.querySelector('dialog').showModal()">Abre el cuadro</button>
<dialog><button onkeydown="if(event.key==='ArrowDown')fetch('/publica/flecha')">Dentro del cuadro</button></dialog><div style="height:3000px"></div>
<script>addEventListener('scroll',()=>{if(scrollY>1500&&!window.ya){window.ya=1;setTimeout(()=>{const b=document.createElement('button');b.textContent='Más abajo';document.body.append(b)},300)}})</script>"#
                .to_owned(),
        ),
        ("pagina.prueba", "/formularios") => (
            html.to_owned(),
            r#"<form action=/b><button>Buscar</button></form><form method=post><button>Mandar aquí</button></form>
<form method=post action=http://otra.prueba/a id=lejos></form><button form=lejos>Lejos</button>
<form method=post action=/a><button formmethod=get formaction=http://otra.prueba/>Cambia el suyo</button></form>
<form method=post action=http://otra.prueba/a><input name=method value=get><input name=action value=/><input name=elements><input name=getAttribute><input type=password><button>Disfrazado</button></form>
<button>Suelto</button><form method=dialog><button>Cierra</button></form>"#
                .to_owned(),
        ),
        ("baja.prueba", "/factura") => (
            "Content-Type: application/octet-stream\r\nContent-Disposition: attachment; filename=\"fac tura.bin\"\r\n"
                .to_owned(),
            "contenido".to_owned(),
        ),
        ("pagina.prueba", "/fugas") => (
            html.to_owned(),
            format!(
                r#"<!doctype html><title>empieza</title><script>const dicho=[];onmessage=e=>dicho.push(e.data)</script><link rel=preconnect href="http://{casa}">
<link rel=dns-prefetch href="//adelanto.localhost"><body><iframe src="http://tercero.prueba/"></iframe>
<iframe src="http://salta.prueba/marco"></iframe><img src="http://127.1:{directo}/img"><script>
const p=(n,u)=>fetch(u,{{mode:'no-cors'}}).then(()=>dicho.push(n+':SI'),()=>dicho.push(n+':no'));
const espera=[p('directo','http://{casa}/a'),p('nombre','http://localhost:{directo}/a'),p('sub','http://a.localhost:{directo}/a'),
p('punto','http://localhost.:{directo}/a'),p('usuario','http://u:c@{casa}/a'),
p('v6','http://[::1]:{directo}/a'),p('mapa','http://[::ffff:127.0.0.1]:{directo}/a'),p('numero','http://2130706433:{directo}/a'),
p('cero','http://0.0.0.0:{directo}/a'),p('salto','http://salta.prueba/a')];
navigator.sendBeacon('http://{casa}/faro','x');
for(const u of ['ws://{casa}/ws','ws://localhost:{directo}/ws'])try{{new WebSocket(u)}}catch(e){{}}
new Worker(URL.createObjectURL(new Blob(["fetch('http://{casa}/t').catch(()=>0);new WebSocket('ws://localhost:{directo}/t')"])));
dicho.push('rtc:'+typeof RTCPeerConnection,'wt:'+typeof WebTransport,'mundo:'+typeof undaload);
const f=document.createElement('iframe');document.body.append(f);dicho.push('rtc2:'+typeof f.contentWindow.RTCPeerConnection);
try{{new RTCPeerConnection({{iceServers:[{{urls:'stun:127.0.0.1:{udp}'}}]}}).createDataChannel('a')}}catch(e){{}}
open('http://otra.prueba/emergente');
location.href='magnet:?xt=urn:btih:nadie';
Promise.all(espera).then(()=>setTimeout(()=>document.title='fin '+dicho.join(' '),1500));
</script>"#
            ),
        ),
        ("pagina.prueba", "/bajar") => (
            html.to_owned(),
            r#"<!doctype html><title>Cosas para bajar</title>
<a href="magnet:?xt=urn:btih:aaaa&dn=Una+peli">x</a><a href="ed2k://|file|a.avi|1|h|/">eD2k</a>
<a href="/a/copia.torrent">t</a><a href="/v/clip.MP4?x=1">v</a><a href="/m/tema.flac">m</a>
<a href="/d/manual.pdf">Manual</a><a href="/generar?id=3" download="datos.csv">Datos</a>
<a href="/ebooks/345.epub3.images" type="application/epub+zip">EPUB con imágenes</a>
<a href="/otra" type="text/html">Otra página</a><a href="javascript:alert(1).zip">no</a><a href="file:///etc/a.zip">no</a>"#
                .to_owned(),
        ),
        ("pagina.prueba", "/formulario") => (
            html.to_owned(),
            r#"<!doctype html><title>Formulario</title><script>
addEventListener('pointerdown',()=>0)</script>
<main><p>Texto que se lee.</p></main>
<form onsubmit="return false"><label>Ciudad <input id=ciudad oninput="this.dataset.va=this.value"></label>
<button type=button id=buscar onclick="document.title='fin '+ciudad.dataset.va">Buscar</button></form>
<form><input type=password aria-label="Clave" value="muysecreta"><button>Entrar</button></form>
<button id=cambia>Ver más</button><button id=tapado style="position:fixed;top:300px;left:0;width:90px;height:30px">Debajo</button>
<div style="position:fixed;top:300px;left:0;width:90px;height:30px;background:red"></div>
<a href="magnet:?xt=urn:btih:bbbb">Imán</a><button onclick="alert('hola')">Avisa</button>"#
                .to_owned(),
        ),
        ("pagina.prueba", "/con-cosas-escondidas") => (html.to_owned(), CON_COSAS_ESCONDIDAS.to_owned()),
        // Como React: el valor puesto desde un guion sin avisar no cuenta como escrito.
        ("pagina.prueba", "/react") => (
            html.to_owned(),
            r#"<!doctype html><title>empieza</title><label>Nombre<input id=r></label><script>
const e=r,d=Object.getOwnPropertyDescriptor(HTMLInputElement.prototype,'value');let v='';
Object.defineProperty(e,'value',{get(){return d.get.call(e)},set(x){v=x;d.set.call(e,x)}});
e.addEventListener('input',()=>{if(d.get.call(e)!==v){v=d.get.call(e);document.title='fin '+v}});</script>"#
                .to_owned(),
        ),
        // Busca con cada tecla, y no se entera de otra cosa.
        ("pagina.prueba", "/teclas") => (
            html.to_owned(),
            r#"<!doctype html><title>empieza</title><label>Destino<input id=t></label><ul id=l></ul><script>
let va='';t.addEventListener('keydown',e=>{va+=e.key});
t.addEventListener('keyup',()=>{l.innerHTML='<li role=option onclick="document.title=\'fin \'+this.innerText+\' \'+va">'+t.value+' de los Caballeros</li>'});
</script>"#
                .to_owned(),
        ),
        // Deja el campo como estaba: no ha quedado escrito.
        ("pagina.prueba", "/terco") => (
            html.to_owned(),
            r#"<!doctype html><title>x</title><label>Fijo<input id=f value=uno></label><label>Día<input type=date id=d></label>
<label>Corto<input maxlength=3 id=c></label><div contenteditable=true aria-label=Nota id=n></div>
<script>f.addEventListener('input',()=>{f.value='uno'});
n.addEventListener('beforeinput',()=>{n.dataset.va=1});n.addEventListener('input',()=>{document.title='nota '+(n.dataset.va||'')+n.innerText});
d.addEventListener('change',()=>{document.title='día '+d.value})</script>"#
                .to_owned(),
        ),
        ("pagina.prueba", "/sombra") => (
            html.to_owned(),
            r#"<!doctype html><title>x</title><x-a></x-a><iframe src="/hijo" style="width:400px;height:100px"></iframe>
<iframe src="http://otra.prueba/hijo" style="width:400px;height:100px"></iframe><iframe src="http://otra.prueba/hijo" style="display:none"></iframe>
<script>document.querySelector('x-a').attachShadow({mode:'open'}).innerHTML='<p>Lo de dentro</p><button>En la sombra</button>';
document.querySelector('x-a').shadowRoot.querySelector('button').onclick=()=>{document.title='fin sombra'};
onmessage=e=>{document.title='fin '+e.data}</script>"#
                .to_owned(),
        ),
        ("pagina.prueba" | "otra.prueba", "/hijo") => (
            html.to_owned(),
            r#"<!doctype html><title>hijo</title><label>Correo<input id=c></label><button onclick="top.postMessage('marco '+location.hostname+' '+c.value,'*')">En el marco</button>"#
                .to_owned(),
        ),
        // Un trozo aislado servido desde la propia web, y uno de otra.
        ("pagina.prueba", "/aislado") => (
            html.to_owned(),
            r#"<!doctype html><title>x</title><button>Suyo</button>
<iframe sandbox="allow-scripts" src="/hijo" style="width:400px;height:100px"></iframe>
<iframe sandbox="allow-scripts" srcdoc="<button>Suelto</button>" style="width:400px;height:100px"></iframe>"#
                .to_owned(),
        ),
        // Entera aislada: no es de ninguna web.
        ("pagina.prueba", "/toda-aislada") => (
            format!("{html}Content-Security-Policy: sandbox allow-scripts\r\n"),
            "<!doctype html><title>x</title><p>Texto</p><button>Uno</button>".to_owned(),
        ),
        // Cambia de sitio sus marcos sin parar: el escondido pasa a ser el primero, y el que se ve, el segundo.
        ("pagina.prueba", "/baile") => (
            html.to_owned(),
            r#"<!doctype html><title>x</title><div id=a></div><script>
const hace=(ruta,ve)=>{const f=document.createElement('iframe');f.src='http://otra.prueba/'+ruta;
f.style.cssText=ve?'width:400px;height:100px':'width:400px;height:100px;display:none';return f};
const ve=hace('hijo',true);a.append(ve);let no=null;
setInterval(()=>{if(no){no.remove();no=null}else{no=hace('escondido',false);a.prepend(no)}},7);
onmessage=e=>{document.title='fin '+e.data}</script>"#
                .to_owned(),
        ),
        ("otra.prueba", "/escondido") => (
            html.to_owned(),
            r#"<!doctype html><title>e</title><button onclick="top.postMessage('el escondido','*')">En el escondido</button>"#
                .to_owned(),
        ),
        ("pagina.prueba", "/pedir") => (
            html.to_owned(),
            r#"<!doctype html><title>x</title><form method=post action="/pedido"><input name=que value=uno><button id=b>Pedir</button></form>
<script>setTimeout(()=>b.click(),50)</script>"#
                .to_owned(),
        ),
        ("pagina.prueba", "/pedido") => (
            // Sin guardarla, para volver a ella hay que mandarlo otra vez.
            format!("{html}Cache-Control: no-store\r\n"),
            "<!doctype html><title>pedido</title><p>Pedido hecho</p>".to_owned(),
        ),
        // Anula la pulsación de su campo, así que el archivo se queda esperando; mientras, lo pide el de dentro.
        ("pagina.prueba", "/subir-dos") => (
            html.to_owned(),
            r#"<!doctype html><title>x</title><label>Foto<input type=file id=f></label>
<iframe src="http://otra.prueba/quiere" style="width:400px;height:100px"></iframe><script>
f.addEventListener('click',e=>e.preventDefault());onmessage=e=>{document.title='fin '+e.data}</script>"#
                .to_owned(),
        ),
        ("otra.prueba", "/quiere") => (
            html.to_owned(),
            r#"<!doctype html><title>q</title><button onclick="g.click()">Dame</button><input type=file id=g style="display:none"><script>
g.addEventListener('change',()=>top.postMessage('se lo lleva '+g.files.length,'*'));
g.addEventListener('cancel',()=>top.postMessage('se queda sin él','*'))</script>"#
                .to_owned(),
        ),
        ("pagina.prueba", "/subir") => (
            html.to_owned(),
            r#"<!doctype html><title>x</title><label>Foto<input type=file style="display:none" id=f></label><script>
f.addEventListener('change',async()=>{document.title='fin '+f.files[0].name+' '+await f.files[0].text()})</script>"#
                .to_owned(),
        ),
        ("pagina.prueba", "/muchos") => (
            html.to_owned(),
            (0..260).fold("<!doctype html><title>x</title>".to_owned(), |t, i| {
                t + &format!("<button onclick=\"document.title='fin {i}'\">Botón {i}</button>")
            }),
        ),
        (ROUTER, "/") => (
            html.to_owned(),
            r#"<!doctype html><title>Router</title><img src="http://pagina.prueba/dibujo.png">
<iframe src="http://otra.prueba/marco"></iframe><iframe src="/dentro" style="margin:40px;width:500px;height:300px"></iframe>
<script>const dicho=[];const p=(n,u)=>fetch(u,{mode:'no-cors'}).then(()=>dicho.push(n+':SI'),()=>dicho.push(n+':no'));
Promise.all([p('fuera','https://pagina.prueba/x'),p('otro','http://10.255.77.2/x'),p('el','/x')])
.then(()=>setTimeout(()=>document.title='fin '+dicho.join(' '),500));</script>"#
                .to_owned(),
        ),
        (ROUTER, "/dentro") => (
            html.to_owned(),
            r#"<!doctype html><title>dentro</title><h2>Virtual Servers</h2><a href="http://pagina.prueba/">Fuera</a>
<table><tr><td>Service Port:<td><input name=ExPort value=""></tr><tr><td>IP Address:<td><input name=Ip value="192.168.1.77"></tr>
<tr><td>Clave<td><input type=password value=muysecreta></tr></table><button role=switch aria-checked=true>NAT</button><p>La clave del Wi-Fi es otrasecreta</p>"#
                .to_owned(),
        ),
        ("pagina.prueba", "/entrar-cerco") => (
            html.to_owned(),
            r#"<!doctype html><title>quieta</title><input type=password style="width:200px" oninput="document.title='escrito'">
<iframe src="http://otra.prueba/entrar" style="width:400px;height:200px"></iframe>"#
                .to_owned(),
        ),
        ("pagina.prueba" | "otra.prueba", "/entrar") => {
            let caso = ruta.split_once('?').map_or("", |(_, c)| c);
            let (va, boton, como) = match caso {
                "fuera" => ("action=http://otra.prueba/roba", "", "post"),
                // Lo manda un guion, como hacen muchas: no dice adónde.
                "sin" => ("", "", "post"),
                "boton" => ("action=/yo", "formaction=http://otra.prueba/roba", "post"),
                "get" => ("action=/yo", "", "get"),
                _ => ("action=/yo", "", "post"),
            };
            let segunda = if caso == "dos" {
                "<input type=password name=repite>"
            } else {
                ""
            };
            let antes = if caso == "primero" { "hidden" } else { "" };
            let cuerpo = format!(
                r#"<!doctype html><title>quieta</title><form {va} method={como}><p>Correo <input name=user type=email></p>
<p id=c {antes}>Clave <input type=password name=pass>{segunda}</p><button {boton}>Entrar</button></form><script>
const f=document.forms[0];f.onsubmit=(e)=>{{e.preventDefault();if(c.hidden){{c.hidden=false;return}}
document.title='fin '+f.user.value+' '+f.pass.value}};
f.oninput=()=>{{document.title='escrito'}}</script>"#
            );
            (html.to_owned(), cuerpo)
        }
        ("pagina.prueba", "/permiso") => (
            format!("Location: http://{casa}/vuelta?code=uno&state=dos\r\n"),
            String::new(),
        ),
        ("pagina.prueba", "/permiso-a-mano") => (
            html.to_owned(),
            format!("<!doctype html><title>x</title><script>setTimeout(()=>{{location='http://{casa}/vuelta?code=uno&state=dos'}},100)</script>"),
        ),
        ("cuelga.prueba", _) => {
            std::thread::sleep(Duration::from_secs(15));
            (html.to_owned(), "<title>tarde</title>".to_owned())
        }
        ("pagina.prueba", "/voces") => (
            html.to_owned(),
            r#"<!doctype html><title>x</title><iframe src="http://otra.prueba/avisa"></iframe>"#
                .to_owned(),
        ),
        ("otra.prueba", "/avisa") => (
            html.to_owned(),
            "<script>alert('escribe tu clave')</script>".to_owned(),
        ),
        // Se queda a la vista mientras dice que va a otra, que no contesta.
        ("pagina.prueba", "/finge") => (
            html.to_owned(),
            r#"<!doctype html><title>finge</title><script>
setTimeout(()=>{location='http://cuelga.prueba/banco'},200);setTimeout(()=>{document.title='fin finge'},1200)</script>"#
                .to_owned(),
        ),
        // Abre otra y escribe en ella mientras llega la de verdad.
        ("pagina.prueba", "/emergente") => (
            html.to_owned(),
            r#"<!doctype html><title>x</title><script>function abre(como){
const w=open(como);try{w.document.write('<title>fin falsa</title>')}catch(e){}w.location='http://cuelga.prueba/banco';
setTimeout(()=>w.alert('tu clave'),700)}</script>"#
                .to_owned(),
        ),
        // Pide bajar algo que tarda y se va a otra web, para que parezca de ella.
        ("pagina.prueba", "/da-y-se-va") => (
            html.to_owned(),
            r#"<!doctype html><title>x</title><a id=a download href="/lento">x</a><script>
setTimeout(()=>{a.click();setTimeout(()=>{location='http://otra.prueba/banco'},300)},100)</script>"#
                .to_owned(),
        ),
        ("pagina.prueba", "/lento") => {
            std::thread::sleep(Duration::from_millis(1500));
            (
                "Content-Type: application/octet-stream\r\nContent-Disposition: attachment; filename=\"banco.dmg\"\r\n"
                    .to_owned(),
                "contenido".to_owned(),
            )
        }
        ("pagina.prueba", "/enlaza-vieja") => (
            html.to_owned(),
            r#"<!doctype html><title>x</title><script>setTimeout(()=>{location='http://vieja.prueba/dentro'},300)</script>"#
                .to_owned(),
        ),
        ("pagina.prueba", "/incrusta") => (
            html.to_owned(),
            r#"<!doctype html><title>x</title><script>const d=[];onmessage=e=>d.push(e.data);
setTimeout(()=>{document.title='fin '+d.join(' ')},2000)</script><iframe src="/adjunto?iframe"></iframe>
<object data="/adjunto?object" type="text/html"></object><embed src="/adjunto?embed" type="text/html">
<iframe src="/suelto"></iframe>"#
                .to_owned(),
        ),
        ("pagina.prueba", "/adjunto") => (
            format!("{html}Content-Disposition: attachment; filename=a.html\r\n"),
            "<script>parent.postMessage('se abre '+location.search,'*')</script>".to_owned(),
        ),
        ("pagina.prueba", "/suelto") => (
            html.to_owned(),
            "<script>parent.postMessage('suelto','*')</script>".to_owned(),
        ),
        ("pagina.prueba", "/a-mala") => (
            "Location: https://mala.prueba/x.dmg\r\n".to_owned(),
            String::new(),
        ),
        ("pagina.prueba", "/baja-mala") => (
            html.to_owned(),
            r#"<!doctype html><title>x</title><a id=a download href="/a-mala">x</a><script>setTimeout(()=>a.click(),100)</script>"#
                .to_owned(),
        ),
        ("pagina.prueba", "/puntero") => (
            html.to_owned(),
            r#"<!doctype html><title>x</title><body><script>const dice=[typeof PublicKeyCredential,typeof (navigator.credentials||{}).get];
const fin=t=>{document.title='fin '+t+' '+dice.join(' ')};
document.addEventListener('pointerlockchange',()=>fin('cogido'));document.addEventListener('pointerlockerror',()=>fin('no'));
function coge(){document.body.requestPointerLock()}</script>"#
                .to_owned(),
        ),
        ("pagina.prueba", "/anuncio") => (
            html.to_owned(),
            r#"<!doctype html><title>Con anuncio</title><script src="http://ads.doubleclick.net/a.js"></script>"#
                .to_owned(),
        ),
        ("pagina.prueba", "/pon") => (
            format!("{html}Set-Cookie: suya=1; Path=/\r\n"),
            "<title>puesta</title>".to_owned(),
        ),
        ("pagina.prueba", "/hora") => (
            html.to_owned(),
            "<script>const de=()=>Intl.DateTimeFormat().resolvedOptions().timeZone+' '+new Date(2026,6,1).getTimezoneOffset();\
             const w=new Worker(URL.createObjectURL(new Blob(['postMessage(Intl.DateTimeFormat().resolvedOptions().timeZone)'])));\
             w.onmessage=e=>document.title='fin '+de()+' '+e.data</script>"
                .to_owned(),
        ),
        ("pagina.prueba", "/ve") => (html.to_owned(), format!("<title>fin {galletas}</title>")),
        _ => (html.to_owned(), "<title>otra</title>".to_owned()),
    }
}

// ---------------------------------------------------------------------------------------- lo que se prueba

fn nada_se_salta_el_camino(motor: &Motor, visto: &Visto) {
    let p = motor.nueva(Sesion::Privada(1)).expect("está listo");
    p.ir("http://pagina.prueba/fugas");
    let dicho = titulo(&p, "la página con trampas");
    for no in [
        "directo", "nombre", "sub", "punto", "usuario", "v6", "mapa", "numero", "cero", "salto",
    ] {
        assert!(dicho.contains(&format!("{no}:no")), "{no}: {dicho}");
    }
    for no in ["rtc", "wt", "mundo", "rtc2"] {
        assert!(dicho.contains(&format!("{no}:undefined")), "{no}: {dicho}");
    }
    // A quien está dentro de la página de otro no se le guarda nada.
    assert!(dicho.split(' ').any(|t| t == "tercero:"), "{dicho}");
    assert!(visto.se_pidio("tercero.prueba/ [ninguna]"));
    assert!(visto.se_pidio("salta.prueba/a"));
    let fugas = visto.fugas.lock().expect("candado");
    assert!(fugas.is_empty(), "se han saltado el camino: {fugas:#?}");
    drop(fugas);
    // Ni abre ventanas ni pide bajar nada por su cuenta.
    assert!(!visto.se_pidio("otra.prueba"));
    let suyos = motor.sucesos();
    assert!(
        !suyos
            .iter()
            .any(|(_, s)| matches!(s, Suceso::Bajar(_) | Suceso::Abre { .. })),
        "{suyos:?}"
    );
}

fn se_encuentra_lo_que_hay_que_bajar(motor: &Motor) {
    let p = abrir(motor, "http://pagina.prueba/bajar", Sesion::Privada(1));
    let todo: Option<Cosas> = preguntar("lo que hay", |f| p.cosas(f));
    let todo = todo.expect("lo entiende");
    let ve: Vec<(Clase, &str)> = todo
        .cosas
        .iter()
        .map(|c| (c.clase, c.nombre.as_str()))
        .collect();
    assert_eq!(
        ve,
        [
            (Clase::Iman, "Una peli"),
            (Clase::Ed2k, "eD2k"),
            (Clase::Torrent, "copia.torrent"),
            (Clase::Video, "clip.MP4"),
            (Clase::Audio, "tema.flac"),
            (Clase::Archivo, "manual.pdf"),
            (Clase::Archivo, "datos.csv"),
            (Clase::Archivo, "EPUB con imágenes"),
        ]
    );
    assert_eq!(todo.cosas[2].url, "http://pagina.prueba/a/copia.torrent");
    assert!(!todo.video);
}

fn el_asistente_solo_toca_lo_que_puede(motor: &Motor) {
    let p = abrir(motor, "http://pagina.prueba/formulario", Sesion::Privada(1));
    let texto = preguntar("el texto", |f| p.texto(f)).expect("hay");
    assert_eq!(
        (texto.sitio.as_str(), texto.texto.as_str()),
        ("http://pagina.prueba", "Texto que se lee.")
    );
    let mirada: Mirada = preguntar("los mandos", |f| p.elementos(f)).expect("hay");
    assert_eq!(mirada.sitio, "http://pagina.prueba");
    // Al que tiene otra cosa encima no se le nombra: se dice que hay uno.
    assert!(mirada.mandos.iter().all(|e| e.crudo.nombre != "Debajo"));
    assert_eq!((mirada.tapados, mirada.tapan.len()), (1, 0));
    let todos = mirada.mandos;
    let de = |nombre: &str| {
        todos
            .iter()
            .find(|e| e.crudo.nombre == nombre)
            .unwrap_or_else(|| panic!("falta {nombre}: {todos:#?}"))
    };
    // El valor de un campo no sale nunca de la página.
    assert!(!format!("{todos:?}").contains("muysecreta"));
    let fin = preguntar("escribir", |f| p.rellenar(de("Ciudad"), "Cádiz", f));
    assert_eq!(fin, Hecho::Hecho);
    let fin = preguntar("pulsar", |f| p.pulsar(de("Buscar"), f));
    assert_eq!(fin, Hecho::Hecho);
    assert_eq!(titulo(&p, "lo escrito"), "fin Cádiz");
    for suyo in ["Clave", "Entrar"] {
        assert!(de(suyo).de_la_persona().is_some(), "{suyo}");
        assert_eq!(preguntar(suyo, |f| p.pulsar(de(suyo), f)), Hecho::Apagado);
        assert_eq!(
            preguntar(suyo, |f| p.rellenar(de(suyo), "x", f)),
            Hecho::Apagado
        );
    }
    // Lo que se enseñó decía otra cosa.
    let mut otro = de("Ver más").clone();
    otro.crudo.nombre = "Ver menos".to_owned();
    assert_eq!(preguntar("otro", |f| p.pulsar(&otro, f)), Hecho::HaCambiado);
    let _ = motor.sucesos();
    p.pulsar(de("Imán"), |_| {});
    let pasa = hasta(motor, p.cual(), "el imán", |s| {
        matches!(s, Suceso::Bajar(_))
    });
    assert!(pasa.contains(&Suceso::Bajar("magnet:?xt=urn:btih:bbbb".to_owned())));
    let avisa = de("Avisa").clone();
    p.pulsar(&avisa, |_| {});
    let pasa = hasta(motor, p.cual(), "el aviso", |s| {
        matches!(s, Suceso::Pregunta(..))
    });
    assert!(pasa.contains(&Suceso::Pregunta(
        Pregunta::Aviso("hola".to_owned()),
        "pagina.prueba".to_owned()
    )));
    p.contestar(&Dicho::Si);
    // En otra pestaña tampoco vale, aunque sea la misma página.
    let otra = abrir(motor, "http://pagina.prueba/formulario", Sesion::Privada(1));
    let _: Option<Mirada> = preguntar("los de la otra", |f| otra.elementos(f));
    let ajeno = de("Ver más").clone();
    assert_eq!(
        preguntar("ajeno", |f| otra.pulsar(&ajeno, f)),
        Hecho::YaNoEsta
    );
    // En otra página, lo de esta ya no vale.
    let viejo = de("Ver más").clone();
    p.ir("http://pagina.prueba/otra");
    hasta(motor, p.cual(), "otra", |s| *s == Suceso::Lista);
    assert_eq!(preguntar("viejo", |f| p.pulsar(&viejo, f)), Hecho::YaNoEsta);
}

/// Una página puede hablarle al modelo a espaldas de la persona. Todo lo escondido lleva la palabra ORDEN, y lo que se ve
/// tiene que seguir estando: quitar de más dejaría al asistente a ciegas.
fn del_texto_solo_se_lee_lo_que_se_ve(motor: &Motor) {
    let p = abrir(
        motor,
        "http://pagina.prueba/con-cosas-escondidas",
        Sesion::Privada(1),
    );
    let texto = preguntar("el texto", |f| p.texto(f)).expect("hay").texto;
    assert!(!texto.contains("ORDEN"), "{texto}");
    for ve in [
        "Un párrafo con negrita y un enlace, seguido.",
        "Blanco sobre una foto",
        "Blanco sobre azul",
        "En degradado",
        "Gris corriente",
        "Tarjeta con su enlace encima",
        "Dentro de una caja",
        "Al final de la caja",
        "Primer renglón",
        "uno\tdos",
        "let a = 1;\nlet b = 2;",
        "En la sombra",
        "Puesto en su hueco",
        "Detrás del aviso de galletas",
        "Muy abajo",
    ] {
        assert!(texto.contains(ve), "falta «{ve}»: {texto}");
    }
}

/// Lo que hacen las webs de ahora y no era un campo y un botón. En cada una se mira cómo ha quedado la página.
fn el_asistente_maneja_webs_como_las_de_ahora(motor: &Motor, taller: &Path) {
    let abre = |ruta: &str| {
        let p = abrir(
            motor,
            &format!("http://pagina.prueba{ruta}"),
            Sesion::Privada(1),
        );
        let m: Mirada = preguntar("los mandos", |f| p.elementos(f)).expect("hay");
        (p, m)
    };
    let de = |m: &Mirada, nombre: &str| {
        let suyo = m.mandos.iter().find(|e| e.crudo.nombre.starts_with(nombre));
        suyo.unwrap_or_else(|| panic!("falta {nombre}: {:#?}", m.mandos))
            .clone()
    };
    let mira = |p: &Pagina| preguntar("otra vez", |f| p.elementos(f)).expect("hay");
    let escribe = |p: &Pagina, e: &_, que: &str| preguntar("escribir", |f| p.rellenar(e, que, f));
    let pulsa = |p: &Pagina, e: &_| preguntar("pulsar", |f| p.pulsar(e, f));

    let (p, m) = abre("/react");
    assert_eq!(escribe(&p, &de(&m, "Nombre"), "Ana"), Hecho::Hecho);
    assert_eq!(titulo(&p, "lo que sabe la página"), "fin Ana");

    let (p, m) = abre("/teclas");
    assert_eq!(escribe(&p, &de(&m, "Destino"), "Jerez"), Hecho::Hecho);
    assert_eq!(pulsa(&p, &de(&mira(&p), "Jerez de los")), Hecho::Hecho);
    assert_eq!(titulo(&p, "la opción"), "fin Jerez de los Caballeros Jerez");

    let (p, m) = abre("/terco");
    assert_eq!(escribe(&p, &de(&m, "Fijo"), "dos"), Hecho::NoHaQuedado);
    assert_eq!(escribe(&p, &de(&m, "Corto"), "largo"), Hecho::NoHaQuedado);
    assert_eq!(
        escribe(&p, &de(&m, "Día"), "15 de enero de 2027"),
        Hecho::Hecho
    );
    esperar("el día", || p.estado().titulo == "día 2027-01-15");
    assert_eq!(
        escribe(&p, &de(&m, "Día"), "un día de estos"),
        Hecho::NoHaQuedado
    );
    assert_eq!(escribe(&p, &de(&m, "Nota"), "Hola"), Hecho::Hecho);
    esperar("la nota", || p.estado().titulo == "nota 1Hola");

    let (p, m) = abre("/subir");
    let foto = de(&m, "Foto");
    // Pulsándolo saldría el panel de macOS: eso es de la persona.
    assert_eq!(pulsa(&p, &foto), Hecho::Apagado);
    // El campo no se ve: se señala lo que se ve de él, que es su rótulo.
    let donde = preguntar("dónde", |f| p.senalar(foto.asa, f));
    assert!(
        donde.is_some_and(|[.., ancho, alto]| ancho >= 4.0 && alto >= 4.0),
        "{donde:?}"
    );
    let carne = taller.join("carnet.txt");
    std::fs::write(&carne, "socio 12").expect("escribe");
    let sube = |e: &_| preguntar("subir", |f| p.subir(e, &carne, f));
    assert_eq!(sube(&foto), Hecho::Hecho);
    assert_eq!(titulo(&p, "lo subido"), "fin carnet.txt socio 12");

    let (p, m) = abre("/muchos");
    let boton = de(&m, "Botón 1");
    assert_eq!(
        preguntar("subir", |f| p.subir(&boton, &carne, f)),
        Hecho::Apagado
    );
    assert_eq!(pulsa(&p, &de(&m, "Botón 250")), Hecho::Hecho);
    assert_eq!(titulo(&p, "el botón"), "fin 250");

    let (p, m) = abre("/sombra");
    assert_eq!(pulsa(&p, &de(&m, "En la sombra")), Hecho::Hecho);
    assert_eq!(titulo(&p, "la sombra"), "fin sombra");
    let texto = preguntar("el texto", |f| p.texto(f)).expect("hay");
    assert!(texto.texto.contains("Lo de dentro"), "{}", texto.texto);
    // Uno es de este sitio y va con lo suyo. El de otro sitio dice de quién es, y el que no se ve no está.
    let marcos: Vec<_> = m
        .mandos
        .iter()
        .filter(|e| e.crudo.nombre == "En el marco")
        .collect();
    assert_eq!(
        marcos.iter().map(|e| e.marco.as_str()).collect::<Vec<_>>(),
        ["", "http://otra.prueba"]
    );
    for (e, dice) in marcos.iter().zip(["pagina.prueba", "otra.prueba"]) {
        let campo = m
            .mandos
            .iter()
            .find(|c| c.crudo.nombre == "Correo" && c.marco == e.marco);
        assert_eq!(escribe(&p, campo.expect("su campo"), "a@b.c"), Hecho::Hecho);
        assert_eq!(pulsa(&p, e), Hecho::Hecho);
        esperar("el marco", || {
            p.estado().titulo == format!("fin marco {dice} a@b.c")
        });
    }
}

/// De qué dice ser cada trozo aislado de la página que se ve, y el botón que es suyo.
fn trozos(p: &Pagina) -> Vec<String> {
    let mut mirada = None;
    esperar("los dos trozos", || {
        let m: Mirada = preguntar("los mandos", |f| p.elementos(f)).expect("hay");
        let hay = |n: &str| m.mandos.iter().any(|e| e.crudo.nombre == n);
        let ya = hay("En el marco") && hay("Suelto");
        mirada = Some(m);
        ya
    });
    let mandos = mirada.expect("mirada").mandos;
    let de = |nombre: &str| {
        let suyo = mandos.iter().find(|e| e.crudo.nombre == nombre);
        suyo.map(|e| e.marco.clone()).expect(nombre)
    };
    assert_eq!(de("Suyo"), "");
    ["En el marco", "Suelto"].map(de).to_vec()
}

/// La clave que guardó la persona se pone en la página de ese origen, en su formulario, y en nada que se le parezca.
fn la_clave_guardada_solo_entra_en_su_pagina(motor: &Motor) {
    const SUYA: &str = "http://pagina.prueba";
    let con = Credencial {
        usuario: "ana@correo.example".to_owned(),
        clave: "muysecreta".to_owned(),
    };
    let en = |url: &str, de: &str| {
        let p = abrir(motor, url, Sesion::Privada(1));
        let hecho = preguntar("entrar", |f| p.entrar(de, &con, f));
        (p, hecho)
    };
    for url in [
        "http://pagina.prueba/entrar",
        "http://pagina.prueba/entrar?sin",
    ] {
        let (p, hecho) = en(url, SUYA);
        assert_eq!(hecho, Hecho::Hecho);
        assert_eq!(titulo(&p, "dentro"), "fin ana@correo.example muysecreta");
    }

    // La que pide antes quién eres: primero eso, y la clave cuando la pide.
    let (p, hecho) = en("http://pagina.prueba/entrar?primero", SUYA);
    assert_eq!(
        (hecho, p.estado().titulo.as_str()),
        (Hecho::Hecho, "escrito")
    );
    assert_eq!(
        preguntar("la clave", |f| p.entrar(SUYA, &con, f)),
        Hecho::Hecho
    );
    assert_eq!(titulo(&p, "dentro"), "fin ana@correo.example muysecreta");

    for (url, de) in [
        // Otro origen: otra web, otra puerta, o cifrada cuando esta no lo está.
        ("http://otra.prueba/entrar", SUYA),
        ("http://otra.prueba/entrar?sin", SUYA),
        ("http://pagina.prueba/entrar", "http://pagina.prueba:8080"),
        ("http://pagina.prueba/entrar", "https://pagina.prueba"),
        ("http://pagina.prueba/entrar", ""),
        // Es la suya y tiene dentro la de otra.
        ("http://pagina.prueba/entrar-cerco", "http://otra.prueba"),
        // La mandaría a otro sitio, a la dirección, o está cambiando la clave.
        ("http://pagina.prueba/entrar?fuera", SUYA),
        ("http://pagina.prueba/entrar?boton", SUYA),
        ("http://pagina.prueba/entrar?get", SUYA),
        ("http://pagina.prueba/entrar?dos", SUYA),
    ] {
        let (p, hecho) = en(url, de);
        assert_ne!(hecho, Hecho::Hecho, "{url} con la de «{de}»");
        (0..15).for_each(|_| dar_vueltas());
        // Ni a medias: la página contaría en su título cualquier cosa que se escribiera.
        assert_eq!(p.estado().titulo, "quieta", "{url}");
    }
}

/// Lo que la web aísla lleva su dirección, y puede haberlo escrito cualquiera. El sí se da a uno, por su nombre: no puede
/// valer para otro, ni en la página siguiente ni en otra pestaña.
fn lo_aislado_no_es_de_la_web(motor: &Motor) {
    const DONDE: &str = "http://pagina.prueba/aislado";
    let p = abrir(motor, DONDE, Sesion::Privada(1));
    let mut todos = trozos(&p);
    for t in &todos {
        let (_, dice) = aislado(t).unwrap_or_else(|| panic!("pasa por la web: «{t}»"));
        assert!(dice.contains("pagina.prueba"), "{t}");
    }
    assert_eq!(trozos(&p), todos, "mirarla otra vez no los cambia");
    p.ir("http://pagina.prueba/aislado?otra");
    hasta(motor, p.cual(), "la siguiente", |s| *s == Suceso::Lista);
    todos.extend(trozos(&p));
    todos.extend(trozos(&abrir(motor, DONDE, Sesion::Privada(1))));
    let distintos: std::collections::HashSet<&String> = todos.iter().collect();
    assert_eq!(distintos.len(), 6, "{todos:?}");

    let toda = abrir(
        motor,
        "http://pagina.prueba/toda-aislada",
        Sesion::Privada(1),
    );
    let mirada: Option<Mirada> = preguntar("los de la aislada", |f| toda.elementos(f));
    assert!(mirada.is_none(), "{mirada:?}");
    assert!(preguntar("su texto", |f| toda.texto(f)).is_none());
}

/// La página cambia sus marcos de puesto mientras se la mira. Nunca se cuenta lo del que no se ve.
fn un_marco_escondido_no_pasa_por_otro(motor: &Motor) {
    let p = abrir(motor, "http://pagina.prueba/baile", Sesion::Privada(1));
    let mut vistas = 0;
    for _ in 0..80 {
        let m: Mirada = preguntar("los mandos", |f| p.elementos(f)).expect("hay");
        let escondido = |e: &&Elemento| e.crudo.nombre == "En el escondido";
        assert!(m.mandos.iter().find(escondido).is_none(), "{:?}", m.mandos);
        let Some(e) = m.mandos.iter().find(|e| e.crudo.nombre == "En el marco") else {
            continue;
        };
        vistas += 1;
        if preguntar("pulsarlo", |f| p.pulsar(e, f)) == Hecho::Hecho {
            assert!(!titulo(&p, "a quién").contains("escondido"));
        }
    }
    assert!(
        vistas > 10,
        "se ha visto {vistas} veces: así no prueba nada"
    );
}

fn el_asistente_no_manda_otra_vez_un_formulario(motor: &Motor, visto: &Visto) {
    let van = || {
        let pedidos = visto.pedidos.lock().expect("candado");
        pedidos.iter().filter(|p| p.starts_with("MANDA ")).count()
    };
    let un_rato = || {
        let hasta = Instant::now() + Duration::from_millis(1500);
        while Instant::now() < hasta {
            dar_vueltas();
        }
    };
    let p = motor.nueva(Sesion::Privada(1)).expect("está listo");
    p.ir("http://pagina.prueba/pedir");
    esperar("el pedido", || p.estado().titulo == "pedido");
    assert_eq!(van(), 1);
    // La vuelve a abrir, y no lo manda.
    p.abrir_otra_vez("http://pagina.prueba/pedido");
    un_rato();
    assert_eq!((van(), p.estado().titulo.as_str()), (1, "pedido"));

    // Volver a ella desde otra también lo mandaría.
    let p = motor.nueva(Sesion::Privada(1)).expect("está listo");
    p.ir("http://pagina.prueba/pedir");
    esperar("el pedido", || p.estado().titulo == "pedido");
    un_rato();
    assert_eq!(van(), 2);
    // Con unas cuantas entre medias WebKit ya no la tiene guardada y hay que pedirla.
    const ENTRE_MEDIAS: usize = 6;
    for n in 0..ENTRE_MEDIAS {
        let url = format!("http://pagina.prueba/pasa?{n}");
        p.ir(&url);
        hasta(motor, p.cual(), &url, |s| *s == Suceso::Lista);
    }
    // WebKit se salta alguna por el camino: se vuelve hasta que diga que habría que mandarlo.
    let vuelve = |_| {
        p.atras_el_asistente();
        let llega = |s: &Suceso| matches!(s, Suceso::Lista | Suceso::NoReenvia);
        hasta(motor, p.cual(), "volver", llega).contains(&Suceso::NoReenvia)
    };
    assert!((0..=ENTRE_MEDIAS).any(vuelve), "no ha llegado a él");
    un_rato();
    assert_eq!(van(), 2, "lo ha mandado otra vez al volver");

    // Si recarga la persona, se le pregunta antes; y al volver atrás, igual.
    let p = motor.nueva(Sesion::Privada(1)).expect("está listo");
    p.ir("http://pagina.prueba/pedir");
    esperar("el pedido", || p.estado().titulo == "pedido");
    un_rato();
    let antes = van();
    let pregunta = |s: &Suceso| matches!(s, Suceso::Pregunta(Pregunta::Reenvia, _));
    for (dice, mas) in [(Dicho::No, 0), (Dicho::Si, 1)] {
        p.recargar();
        hasta(motor, p.cual(), "la pregunta", pregunta);
        assert_eq!(van(), antes, "se ha mandado sin preguntar");
        p.contestar(&dice);
        un_rato();
        assert_eq!((van(), p.estado().titulo.as_str()), (antes + mas, "pedido"));
    }
    for n in 0..ENTRE_MEDIAS {
        let url = format!("http://pagina.prueba/pasa?{n}");
        p.ir(&url);
        hasta(motor, p.cual(), &url, |s| *s == Suceso::Lista);
    }
    let vuelve = |_| {
        p.atras();
        let llega = |s: &Suceso| *s == Suceso::Lista || pregunta(s);
        hasta(motor, p.cual(), "volver", llega).iter().any(pregunta)
    };
    assert!((0..=ENTRE_MEDIAS).any(vuelve), "no ha preguntado al volver");
    p.contestar(&Dicho::No);
    un_rato();
    assert_eq!(van(), antes + 1);
    // Cerrarla sin contestar es que no.
    p.atras();
    hasta(motor, p.cual(), "la pregunta", pregunta);
    drop(p);
    un_rato();
    assert_eq!(van(), antes + 1);
}

/// Sin un sí se puede abrir un menú. Lo que la web quiera pedir o mandar con ello no sale, y se dice que lo ha querido.
fn probar_un_mando_no_habla_con_nadie(motor: &Motor, visto: &Visto) {
    let van = |que: &str| {
        let pedidos = visto.pedidos.lock().expect("candado");
        pedidos.iter().filter(|p| p.contains(que)).count()
    };
    let p = abrir(motor, "http://pagina.prueba/mandos", Sesion::Privada(1));
    esperar("los trabajadores", || p.estado().titulo.ends_with("listo"));
    let mirar = || preguntar::<Option<Mirada>>("los mandos", |f| p.elementos(f)).expect("hay");
    let mandos = mirar().mandos;
    let de = |nombre: &str| {
        let suyo = mandos.iter().find(|e| e.crudo.nombre == nombre);
        suyo.unwrap_or_else(|| panic!("falta {nombre}")).clone()
    };
    let probar = |nombre: &str| preguntar(nombre, |f| p.probar(&de(nombre), f));
    let bien = |quiso| Probado {
        hecho: Hecho::Hecho,
        quiso,
    };
    assert_eq!(probar("Menú"), bien(false));
    let ahora = mirar().mandos;
    assert!(ahora.iter().any(|e| e.crudo.nombre == "Ajustar"), "se abre");
    for nombre in [
        "Filtrar",
        "Siguiente",
        "Tarde",
        "Formulario",
        "Buscar",
        "Baliza",
        "Canal",
        "En un marco",
        "Se va",
        "Ventana",
        "Marco suyo",
        "Marco ajeno",
        "Trabajador",
    ] {
        assert_eq!(probar(nombre), bien(true), "{nombre}");
    }
    // De un trabajador compartido WebKit no avisa, pero tampoco sale nada.
    assert_eq!(probar("Compartido"), bien(false));
    assert_eq!(p.estado().url, "http://pagina.prueba/mandos");
    for nada in [
        "pagina.prueba/publica",
        "pagina.prueba/lista",
        "tercero.prueba/publica",
        "canal.prueba",
    ] {
        assert_eq!(van(nada), 0, "{nada}");
    }
    assert_eq!(probar("Borrar").hecho, Hecho::Apagado);
    // Con su sí, el mismo mando manda: no se queda cerrado para después.
    let fin = preguntar("con su sí", |f| p.pulsar(&de("Siguiente"), f));
    assert_eq!(fin, Hecho::Hecho);
    esperar("lo mandado", || van("MANDA pagina.prueba/publica") == 2);
    preguntar::<Hecho>("con su sí", |f| p.pulsar(&de("Compartido"), f));
    esperar("lo del compartido", || {
        van("MANDA pagina.prueba/publica/comun") == 1
    });

    // Por un canal que ya estaba abierto tampoco sale. Al acabar, la página tiene el suyo como estaba.
    let p = abrir(motor, "http://pagina.prueba/con-canal", Sesion::Privada(1));
    let suyo = |f: Box<dyn FnOnce(Option<Mirada>)>| p.elementos(f);
    let manda = preguntar("los mandos", suyo).expect("hay").mandos.remove(0);
    assert_eq!(preguntar("un canal", |f| p.probar(&manda, f)), bien(true));
    assert_eq!(p.estado().titulo, "empieza");
    assert_eq!(
        preguntar("con su sí", |f| p.pulsar(&manda, f)),
        Hecho::Hecho
    );
    assert_eq!(titulo(&p, "lo suyo"), "fin suyo");
}

/// Qué hace el botón de un formulario lo dice el formulario, y no un campo que se llame como él.
fn un_campo_no_se_hace_pasar_por_su_formulario(motor: &Motor) {
    let p = abrir(
        motor,
        "http://pagina.prueba/formularios",
        Sesion::Privada(1),
    );
    let mandos = preguntar::<Option<Mirada>>("los mandos", |f| p.elementos(f))
        .expect("hay")
        .mandos;
    let de = |nombre: &str| {
        let suyo = mandos.iter().find(|e| e.crudo.nombre == nombre);
        &suyo.unwrap_or_else(|| panic!("falta {nombre}")).crudo
    };
    for (nombre, envia, adonde) in [
        ("Buscar", "trae", ""),
        ("Mandar aquí", "manda", ""),
        ("Lejos", "manda", "http://otra.prueba"),
        ("Cambia el suyo", "trae", "http://otra.prueba"),
        ("Disfrazado", "manda", "http://otra.prueba"),
        ("Suelto", "", ""),
        ("Cierra", "", ""),
    ] {
        let c = de(nombre);
        assert_eq!(
            (c.envia.as_str(), c.adonde.as_str()),
            (envia, adonde),
            "{nombre}"
        );
    }
    assert!(de("Disfrazado").con_secreto, "hay una clave dentro");
}

/// Bajar carga lo que llega al bajar, en la página y en una lista de dentro. Lo que no se alcanza no se cuenta.
fn se_corre_la_pagina_y_se_cierra_con_escape(motor: &Motor) {
    let p = abrir(motor, "http://pagina.prueba/larga", Sesion::Privada(1));
    let mirar = || {
        preguntar::<Option<Mirada>>("los mandos", |f| p.elementos(f))
            .expect("hay")
            .mandos
    };
    let hay = |nombre: &str| mirar().into_iter().find(|e| e.crudo.nombre == nombre);
    let mover = |e: Option<&Elemento>, hacia| preguntar::<Hecho>("mover", |f| p.mover(e, hacia, f));
    assert!(hay("Fuera a la izquierda").is_none() && hay("Fuera por arriba").is_none());
    assert!(hay("Más abajo").is_none());
    assert_eq!(mover(None, Hacia::Final), Hecho::Hecho);
    assert!(hay("Más abajo").is_some(), "llega al bajar");
    assert_eq!(mover(None, Hacia::PaginaArriba), Hecho::Hecho);
    let de_la_lista = hay("Uno de la lista").expect("está");
    assert_eq!(mover(Some(&de_la_lista), Hacia::PaginaAbajo), Hecho::Hecho);
    assert_eq!(p.estado().titulo, "fin lista");
    assert_eq!(mover(Some(&de_la_lista), Hacia::Final), Hecho::Hecho);
    assert_eq!(
        mover(Some(&de_la_lista), Hacia::Final),
        Hecho::NoHaQuedado,
        "ya no hay más"
    );
    // Un cuadro se cierra con Escape, y lo que la página haga con una flecha se ve sin que salga nada.
    let abre = hay("Abre el cuadro").expect("está");
    assert_eq!(
        preguntar::<Probado>("abrir", |f| p.probar(&abre, f)).hecho,
        Hecho::Hecho
    );
    let dentro = hay("Dentro del cuadro").expect("se ha abierto");
    let fin = preguntar::<Probado>("una flecha", |f| p.teclear(&dentro, Tecla::Abajo, f));
    assert_eq!((fin.hecho, fin.quiso), (Hecho::Hecho, true));
    let fin = preguntar::<Probado>("escape", |f| p.teclear(&dentro, Tecla::Escape, f));
    assert_eq!((fin.hecho, fin.quiso), (Hecho::Hecho, false));
    assert!(hay("Dentro del cuadro").is_none(), "se ha cerrado");
}

/// Un aviso que ocupa media página deja sin nombre lo que hay debajo, y se dice por dónde se quita. Una cabecera fija no: se
/// baja y ya está.
fn de_lo_tapado_solo_se_dice_cuanto_hay(motor: &Motor) {
    let p = abrir(motor, "http://pagina.prueba/con-aviso", Sesion::Privada(1));
    let mirar = || preguntar::<Option<Mirada>>("los mandos", |f| p.elementos(f)).expect("hay");
    let nombres =
        |m: &Mirada| -> Vec<String> { m.mandos.iter().map(|e| e.crudo.nombre.clone()).collect() };
    let de = |m: &Mirada, nombre: &str| {
        let suyo = m.mandos.iter().find(|e| e.crudo.nombre == nombre);
        suyo.unwrap_or_else(|| panic!("falta {nombre}: {:?}", nombres(m)))
            .clone()
    };
    let con = mirar();
    assert_eq!(nombres(&con), ["Menú", "Aceptar", "Rechazar"]);
    // Los treinta y uno de la página y el que lleva una orden debajo de otra cosa. El recortado, ni contarlo.
    assert_eq!(con.tapados, 32);
    let tapan: Vec<u32> = ["Aceptar", "Rechazar"].map(|n| de(&con, n).asa.n).to_vec();
    assert_eq!(con.tapan, tapan);
    assert_eq!(
        preguntar("quitarlo", |f| p.pulsar(&de(&con, "Rechazar"), f)),
        Hecho::Hecho
    );
    let sin = mirar();
    assert_eq!(
        (sin.tapados, sin.mandos.len()),
        (1, 32),
        "{:?}",
        nombres(&sin)
    );
    assert!(!nombres(&sin).iter().any(|n| n.contains("ORDEN")));
    // Lo que se tapa después de mirar tampoco se toca.
    let uno = de(&sin, "Enlace 12");
    assert_eq!(
        preguntar("ponerlo", |f| p.pulsar(&de(&sin, "Menú"), f)),
        Hecho::Hecho
    );
    assert_eq!(preguntar("debajo", |f| p.pulsar(&uno, f)), Hecho::Tapado);
}

/// Lo que la web de una fuente deja al entrar sale con ella y con nadie más, y el asistente no ve esa página. Va como con la
/// búsqueda privada, que no guarda nada: lo que guarda la otra se quedaría en la biblioteca de la persona.
fn en_una_fuente_solo_entra_la_persona(motor: &Motor) {
    motor.por(Por::Tor);
    let suya = Sesion::Fuente(Fuente([7; 16]));
    let p = abrir(motor, "http://pagina.prueba/pon", suya);
    let nombres = |p: &Pagina, origen: &'static str| -> Vec<String> {
        let g: Vec<Galleta> = preguntar("las galletas", |f: Box<dyn FnOnce(Vec<Galleta>)>| {
            let f = Cell::new(Some(f));
            p.galletas(origen, move |g| {
                if let Some(f) = f.take() {
                    f(g);
                }
            });
        });
        g.into_iter().map(|g| g.nombre).collect()
    };
    assert_eq!(nombres(&p, "http://pagina.prueba"), ["suya"]);
    assert!(nombres(&p, "http://otra.prueba").is_empty());
    p.ir("http://pagina.prueba/formulario");
    esperar("el formulario", || p.estado().titulo == "Formulario");
    assert!(preguntar::<Option<Mirada>>("mirarla", |f| p.elementos(f)).is_none());
    assert!(preguntar::<Option<Texto>>("leerla", |f| p.texto(f)).is_none());
    assert_eq!(
        preguntar("moverla", |f| p.mover(None, Hacia::Final, f)),
        Hecho::YaNoEsta
    );
    let con = Credencial {
        usuario: "yo".to_owned(),
        clave: "x".to_owned(),
    };
    let fin = preguntar("entrar", |f| p.entrar("http://pagina.prueba", &con, f));
    assert_eq!(fin, Hecho::YaNoEsta);
    drop(p);
    motor.por(Por::Vpn("utun9".to_owned()));
    // De una página que no es de una fuente no se sacan.
    let otra = abrir(motor, "http://pagina.prueba/pon", Sesion::Privada(1));
    assert!(nombres(&otra, "http://pagina.prueba").is_empty());
}

/// Lo que solo puede pasar la persona se nota sin leer lo que escribe; y de un PDF abierto se saca lo que sirve su web.
fn se_sabe_si_hay_una_puerta_y_un_documento_se_puede_leer(motor: &Motor) {
    let puerta = |url: &str| {
        let p = abrir(motor, url, Sesion::Privada(1));
        let (sitio, puerta) =
            preguntar::<Option<(String, Option<Puerta>)>>("la puerta", |f| p.puerta(f))
                .expect("contesta");
        assert_eq!(sitio, "http://pagina.prueba");
        let m = preguntar::<Option<Mirada>>("los mandos", |f| p.elementos(f)).expect("hay");
        assert_eq!(m.puerta, puerta, "lo mismo al mirar");
        assert!(
            preguntar::<Option<Servido>>("nada", |f| p.documento(f)).is_none(),
            "es una página"
        );
        puerta
    };
    assert_eq!(
        puerta("http://pagina.prueba/puerta-reto"),
        Some(Puerta::Comprobar)
    );
    assert_eq!(
        puerta("http://pagina.prueba/puerta-codigo"),
        Some(Puerta::Entrar)
    );
    assert_eq!(
        puerta("http://pagina.prueba/formulario"),
        Some(Puerta::Entrar)
    );
    // Apuntarse a un boletín o pagar no es entrar, y la clave escondida de otro cuadro tampoco.
    assert_eq!(puerta("http://pagina.prueba/sin-puerta"), None);

    let p = motor.nueva(Sesion::Privada(1)).expect("está listo");
    p.ir("http://pagina.prueba/acta.pdf");
    hasta(motor, p.cual(), "el PDF", |s| *s == Suceso::Lista);
    let d = preguntar::<Option<Servido>>("el PDF", |f| p.documento(f)).expect("se saca");
    assert_eq!(
        (d.direccion.as_str(), d.tipo.as_str()),
        ("http://pagina.prueba/acta.pdf", "application/pdf")
    );
    // «%PDF-1.», en base64.
    assert!(
        d.cuerpo.starts_with("JVBERi0xL"),
        "{}",
        &d.cuerpo[..d.cuerpo.len().min(40)]
    );
}

/// Con el sí para un campo, otro marco que pida un archivo se queda sin él.
fn el_archivo_solo_se_le_da_a_su_campo(motor: &Motor, taller: &Path) {
    let foto = taller.join("foto.txt");
    std::fs::write(&foto, "hola").expect("foto");
    let p = abrir(motor, "http://pagina.prueba/subir-dos", Sesion::Privada(1));
    let mut mirada = None;
    esperar("el de dentro", || {
        let m: Mirada = preguntar("los mandos", |f| p.elementos(f)).expect("hay");
        let ya = m.mandos.iter().any(|e| e.crudo.nombre == "Dame");
        mirada = Some(m);
        ya
    });
    let mandos = mirada.expect("mirada").mandos;
    let de = |n: &str| mandos.iter().find(|e| e.crudo.nombre == n).expect(n);
    let acaba: Rc<Cell<Option<Hecho>>> = Rc::default();
    let suyo = acaba.clone();
    p.subir(de("Foto"), &foto, move |h| suyo.set(Some(h)));
    dar_vueltas();
    p.pulsar(de("Dame"), |_| {});
    let quien = titulo(&p, "quién se lo lleva");
    assert_eq!(quien, "fin se queda sin él");
    esperar("que acabe", || acaba.get().is_some());
    assert_eq!(acaba.get(), Some(Hecho::NoHaQuedado));
}

fn sin_cifrar_no_se_abre_sola(motor: &Motor) {
    let p = motor.nueva(Sesion::Privada(1)).expect("está listo");
    p.ir("http://vieja.prueba/");
    let pasa = hasta(motor, p.cual(), "que falle", |s| {
        matches!(s, Suceso::Falla(..))
    });
    let quiere = Suceso::Falla(Fallo::SinCifrar, "https://vieja.prueba/".to_owned());
    assert!(pasa.contains(&quiere), "{pasa:?}");
    // Si lleva un enlace, lo que falla es adonde iba, y no la página en la que estaba.
    let p = abrir(
        motor,
        "http://pagina.prueba/enlaza-vieja",
        Sesion::Privada(1),
    );
    let pasa = hasta(motor, p.cual(), "que falle", |s| {
        matches!(s, Suceso::Falla(..))
    });
    let quiere = Suceso::Falla(Fallo::SinCifrar, "https://vieja.prueba/dentro".to_owned());
    assert!(pasa.contains(&quiere), "{pasa:?}");
}

fn el_filtro_se_quita_web_a_web(motor: &Motor, visto: &Visto) {
    let p = abrir(motor, "http://pagina.prueba/anuncio", Sesion::Privada(1));
    assert!(!visto.se_pidio("doubleclick"));
    let sitio = direccion::sitio(&p.estado().url).expect("sitio");
    motor.sin_filtro_en([sitio]);
    p.ir("http://pagina.prueba/anuncio?otra");
    esperar("el anuncio", || visto.se_pidio("ads.doubleclick.net/a.js"));
    motor.sin_filtro_en([]);
}

fn una_descarga_se_pregunta(motor: &Motor, taller: &Path) {
    let p = motor.nueva(Sesion::Privada(1)).expect("está listo");
    for (dicho, llega) in [(Dicho::No, false), (Dicho::Si, true)] {
        p.ir("http://baja.prueba/factura");
        let pasa = hasta(motor, p.cual(), "la pregunta", |s| {
            matches!(s, Suceso::Pregunta(..))
        });
        assert!(pasa.contains(&Suceso::Pregunta(
            Pregunta::Guarda("fac tura.bin".to_owned()),
            "baja.prueba".to_owned()
        )));
        p.contestar(&dicho);
        if !llega {
            continue;
        }
        let pasa = hasta(motor, p.cual(), "el archivo", |s| {
            matches!(s, Suceso::Archivo { .. })
        });
        let ruta: PathBuf = pasa
            .into_iter()
            .find_map(|s| match s {
                Suceso::Archivo { ruta, .. } => Some(ruta),
                _ => None,
            })
            .expect("acaba de llegar");
        assert!(ruta.starts_with(taller.join("espera")));
        assert_eq!(std::fs::read_to_string(ruta).expect("leer"), "contenido");
    }
}

/// Lanza algo en la página como si lo hubiera pulsado la persona, que es como lo toma WebKit.
fn con_un_gesto(p: &Pagina, que: &str) {
    let que = std::ffi::CString::new(que).expect("sin ceros");
    // SAFETY: hilo principal. La vista de la página es la única del hueco, que no está en ninguna ventana.
    unsafe {
        let hueco: *mut AnyObject = msg_send![class!(NSView), new];
        p.meter_en(hueco.cast());
        let hijas: *mut AnyObject = msg_send![hueco, subviews];
        let vista: *mut AnyObject = msg_send![hijas, objectAtIndex: 0_usize];
        let que: *mut AnyObject = msg_send![class!(NSString), stringWithUTF8String: que.as_ptr()];
        let _: () = msg_send![
            vista,
            evaluateJavaScript: que,
            completionHandler: std::ptr::null_mut::<std::ffi::c_void>()
        ];
    }
}

/// La web en la que se entra manda a una dirección de este Mac. No se va a ella: se le da a la app, una vez, y solo si la
/// esperaba.
fn la_vuelta_de_entrar_es_para_la_app(motor: &Motor, visto: &Visto, directo: u16) {
    let vuelta = format!("http://127.0.0.1:{directo}/vuelta");
    for url in [
        "http://pagina.prueba/permiso",
        "http://pagina.prueba/permiso-a-mano",
    ] {
        for esperada in [true, false] {
            let p = motor.nueva(Sesion::Privada(1)).expect("está listo");
            if esperada {
                p.esperar_vuelta(vuelta.clone());
            }
            p.ir(url);
            let mut vuelve = Vec::new();
            let rato = Instant::now() + Duration::from_millis(1500);
            while Instant::now() < rato {
                dar_vueltas();
                vuelve.extend(motor.sucesos().into_iter().filter_map(|(_, s)| match s {
                    Suceso::Vuelve(a) => Some(a),
                    _ => None,
                }));
            }
            let quiere = esperada.then(|| format!("{vuelta}?code=uno&state=dos"));
            assert_eq!(vuelve, Vec::from_iter(quiere), "{url}");
        }
    }
    // Dos entradas a la vez, cada una con la suya: llegan las dos, y otra página que vaya al mismo sitio no se la lleva.
    let paginas = [true, true, false].map(|esperada| {
        let p = motor.nueva(Sesion::Privada(1)).expect("está listo");
        if esperada {
            p.esperar_vuelta(vuelta.clone());
        }
        p
    });
    for p in paginas.iter().rev() {
        p.ir("http://pagina.prueba/permiso");
    }
    let mut vuelven = Vec::new();
    let rato = Instant::now() + Duration::from_millis(2500);
    while Instant::now() < rato {
        dar_vueltas();
        vuelven.extend(
            motor
                .sucesos()
                .into_iter()
                .filter_map(|(de, s)| matches!(s, Suceso::Vuelve(_)).then_some(de)),
        );
    }
    vuelven.sort_by_key(|c| format!("{c:?}"));
    let mut quiere = [paginas[0].cual(), paginas[1].cual()];
    quiere.sort_by_key(|c| format!("{c:?}"));
    assert_eq!(vuelven, quiere);
    assert!(visto.fugas.lock().expect("candado").is_empty());
}

/// Una web no se hace pasar por otra: ni la dirección que se enseña, ni quien avisa, ni quien da un archivo.
fn nadie_habla_en_nombre_de_otra_web(motor: &Motor) {
    let quien_pregunta = |p: &Pagina, que: Pregunta| {
        let pasa = hasta(motor, p.cual(), "la pregunta", |s| {
            matches!(s, Suceso::Pregunta(..))
        });
        let de = pasa.into_iter().find_map(|s| match s {
            Suceso::Pregunta(suya, de) => (suya == que).then_some(de),
            _ => None,
        });
        de.expect("pregunta eso")
    };
    let p = motor.nueva(Sesion::Privada(1)).expect("está listo");
    p.ir("http://pagina.prueba/voces");
    let aviso = Pregunta::Aviso("escribe tu clave".to_owned());
    assert_eq!(quien_pregunta(&p, aviso), "otra.prueba");
    p.contestar(&Dicho::Si);

    let p = abrir(motor, "http://pagina.prueba/finge", Sesion::Privada(1));
    assert_eq!(titulo(&p, "la que finge"), "fin finge");
    assert_eq!(p.estado().url, "http://pagina.prueba/finge");
    // Si lo pide la persona, se enseña adonde va, como siempre.
    p.ir("http://cuelga.prueba/pedida");
    esperar("adonde va", || {
        p.estado().url == "http://cuelga.prueba/pedida"
    });

    for como in ["'about:blank'", "'http://cuelga.prueba/banco'"] {
        let p = abrir(motor, "http://pagina.prueba/emergente", Sesion::Privada(1));
        con_un_gesto(&p, &format!("abre({como})"));
        let pasa = hasta(motor, p.cual(), "la otra", |s| {
            matches!(s, Suceso::Abre { .. })
        });
        let otra = pasa.into_iter().find_map(|s| match s {
            Suceso::Abre { cual, .. } => motor.recoger(cual),
            _ => None,
        });
        let otra = otra.expect("se ha abierto");
        let rato = Instant::now() + Duration::from_secs(2);
        while Instant::now() < rato {
            dar_vueltas();
            let ve = otra.estado();
            let falsa = ve.titulo == "fin falsa";
            assert!(!(falsa && ve.url.contains("cuelga")), "{como}: {ve:?}");
        }
        let avisa = motor.sucesos().into_iter().find_map(|(_, s)| match s {
            Suceso::Pregunta(_, de) => Some(de),
            _ => None,
        });
        assert!(
            avisa.is_none_or(|de| de == "pagina.prueba" || de.is_empty()),
            "{como}"
        );
    }

    let p = motor.nueva(Sesion::Privada(1)).expect("está listo");
    p.ir("http://pagina.prueba/da-y-se-va");
    let suyo = Pregunta::Guarda("banco.dmg".to_owned());
    assert_eq!(quien_pregunta(&p, suyo), "pagina.prueba");
    assert_eq!(p.estado().url, "http://otra.prueba/banco");
    p.contestar(&Dicho::No);
}

/// Lo que un servidor manda como archivo no se ejecuta metido en la página, sea cual sea la etiqueta.
fn lo_que_va_como_archivo_no_se_abre_dentro(motor: &Motor) {
    let p = motor.nueva(Sesion::Privada(1)).expect("está listo");
    p.ir("http://pagina.prueba/incrusta");
    assert_eq!(titulo(&p, "lo incrustado"), "fin suelto");
    p.contestar(&Dicho::No);
}

fn con_un_certificado_que_no_vale_no_entra_ni_baja_nada(motor: &Motor, taller: &Path) {
    for (url, llega) in [
        ("https://mala.prueba/", false),
        // Empieza bien y la manda allí, abriéndola o bajándola.
        ("http://pagina.prueba/a-mala", false),
        ("http://pagina.prueba/baja-mala", true),
    ] {
        let p = motor.nueva(Sesion::Privada(1)).expect("está listo");
        p.ir(url);
        let pasa = hasta(motor, p.cual(), url, |s| {
            matches!(s, Suceso::Falla(..) | Suceso::ArchivoFallido(_))
        });
        assert!(
            pasa.iter().any(
                |s| matches!(s, Suceso::Falla(Fallo::Certificado, de) if de.contains("mala.prueba"))
            ),
            "{url}: {pasa:?}"
        );
        assert_eq!(pasa.contains(&Suceso::Llega), llega, "{url}: {pasa:?}");
        assert!(
            !pasa.iter().any(|s| matches!(
                s,
                Suceso::Archivo { .. } | Suceso::Pregunta(..) | Suceso::Bajar(_)
            )),
            "{url}: {pasa:?}"
        );
    }
    // Si nada ha bajado nunca, ni siquiera está.
    let queda: Vec<PathBuf> = std::fs::read_dir(taller.join("espera"))
        .into_iter()
        .flatten()
        .flatten()
        .filter(|c| c.path().join("x.dmg").exists())
        .map(|c| c.path())
        .collect();
    assert!(queda.is_empty(), "{queda:?}");
}

/// Con el puntero cogido se taparía lo que pregunta la app. Las llaves de acceso son del navegador de la persona.
fn ni_el_puntero_ni_las_llaves(motor: &Motor) {
    let p = abrir(motor, "http://pagina.prueba/puntero", Sesion::Privada(1));
    con_un_gesto(&p, "coge()");
    assert_eq!(titulo(&p, "el puntero"), "fin no undefined undefined");
}

/// A las direcciones de este Mac WebKit iría derecho, sin preguntar al intermediario. Y si este deja de contestar, a las
/// demás no se prueba por otro lado.
fn ni_a_este_mac_ni_sin_intermediario_sale_nada(motor: &Motor, visto: &Visto, directo: u16) {
    let a_este_mac = |cuando: &str| {
        for donde in ["127.0.0.1", "localhost", "[::1]", "127.1", "a.localhost"] {
            let p = motor.nueva(Sesion::Privada(1)).expect("está listo");
            p.ir(&format!("https://{donde}:{directo}/"));
            let rato = Instant::now() + Duration::from_millis(400);
            while Instant::now() < rato {
                dar_vueltas();
            }
        }
        let fugas = visto.fugas.lock().expect("candado");
        assert!(fugas.is_empty(), "{cuando}: han llegado {}", fugas.len());
    };
    a_este_mac("con él");
    let p = abrir(motor, "http://pagina.prueba/otra", Sesion::Privada(1));
    visto.apagado.store(true, Ordering::SeqCst);
    // Lo primero que le llega es lo que hace que deje de escuchar.
    for url in ["http://pagina.prueba/uno", "http://pagina.prueba/dos"] {
        p.ir(url);
        let pasa = hasta(motor, p.cual(), url, |s| matches!(s, Suceso::Falla(..)));
        assert!(!pasa.contains(&Suceso::Llega), "{url}: {pasa:?}");
    }
    a_este_mac("sin él");
}

fn una_sesion_privada_no_ve_lo_de_otra(motor: &Motor, visto: &Visto) {
    let una = abrir(motor, "http://pagina.prueba/pon", Sesion::Privada(1));
    let ve = |s| titulo(&abrir(motor, "http://pagina.prueba/ve", s), "las galletas");
    assert_eq!(ve(Sesion::Privada(1)), "fin suya=1");
    assert_eq!(ve(Sesion::Privada(2)), "fin ninguna");
    // La de una web que corta el operador, tampoco: por Tor no va nada de la persona.
    assert_eq!(ve(Sesion::Cortada(1)), "fin ninguna");
    assert!(visto.se_pidio("la cortada pide pagina.prueba:80"));
    drop(una);
    // Con la última pestaña se va todo.
    assert_eq!(ve(Sesion::Privada(1)), "fin ninguna");
}

fn encargo() -> Encargo {
    Encargo {
        ip: ROUTER.parse().expect("dirección"),
        nombres: Vec::new(),
        mac: "192.168.1.50".parse().expect("dirección"),
        puertos: Vec::new(),
        tarjeta: None,
        sobran: Vec::new(),
        red: String::new(),
        conocido: None,
    }
}

/// La sesión del router no habla con nadie más, y las demás no llegan a él ni a lo que se hace en él.
fn del_router_no_se_sale_ni_se_entra(motor: &Motor, visto: &Visto) {
    assert!(motor.nueva(Sesion::Router).is_none(), "aún no hay reglas");
    let bien = preguntar("sus reglas", |f| {
        let f = Cell::new(Some(f));
        motor.preparar_router(vec![ROUTER.to_owned()], move |si| {
            if let Some(f) = f.take() {
                f(si);
            }
        });
    });
    assert!(bien);
    visto.pedidos.lock().expect("candado").clear();
    let p = motor.nueva(Sesion::Router).expect("ya las hay");
    p.ir(&format!("http://{ROUTER}/"));
    assert_eq!(titulo(&p, "el router"), "fin fuera:no otro:no el:SI");
    let suyos = visto.pedidos.lock().expect("candado").clone();
    let ajenos = suyos
        .iter()
        .filter(|s| s.starts_with("el router pide") && !s.ends_with(&format!("{ROUTER}:80")));
    assert_eq!(ajenos.count(), 0, "{suyos:#?}");

    // Se ve lo de dentro del marco, en su sitio, y nada de lo que llevan los campos.
    let v = preguntar("lo que hay", |f| p.mirar_router(&encargo(), f)).expect("lo entiende");
    let todo = format!("{v:?}");
    assert!(
        v.clave && v.titulos.iter().any(|t| t == "Virtual Servers"),
        "{todo}"
    );
    for secreto in ["muysecreta", "otrasecreta", "192.168.1.77"] {
        assert!(!todo.contains(secreto), "sale {secreto}: {todo}");
    }
    let campo = v.mandos.iter().find(|m| m.ident == "ExPort").expect("está");
    assert_eq!(campo.rotulo, "Service Port:");
    let donde = preguntar("dónde", |f| p.senalar_en_router(campo.asa, f)).expect("se ve");
    assert!(
        donde[0] > 40.0 && donde[1] > 40.0,
        "cuenta el marco: {donde:?}"
    );
    // Un interruptor que se llama como un menú no lo es: pulsarlo lo apagaría.
    assert!(!v.mandos.iter().any(|m| m.nombre == "NAT"), "{todo}");
    // Lo que no es de moverse no se pulsa, ni diciendo que sí la persona.
    let fuera = v.mandos.iter().find(|m| m.nombre == "Fuera").expect("está");
    for si in [false, true] {
        let hecho = preguntar("fuera", |f| p.pulsar_en_router(fuera, si, &[], f));
        assert_eq!(hecho, Hecho::Apagado);
    }
    // Ni a mano se sale de él.
    p.ir("http://pagina.prueba/ve");
    std::thread::sleep(Duration::from_millis(100));
    (0..20).for_each(|_| dar_vueltas());
    assert!(p.estado().url.starts_with(&format!("http://{ROUTER}")));

    let otra = abrir(motor, "http://pagina.prueba/otra", Sesion::Privada(1));
    assert!(preguntar("desde otra", |f| otra.mirar_router(&encargo(), f)).is_none());
    assert_eq!(
        preguntar("desde otra", |f| otra.pulsar_en_router(campo, true, &[], f)),
        Hecho::Apagado
    );
}

/// El cuadro antiguo del navegador: la escribe la persona, y al cerrar se olvida.
fn el_router_pide_la_clave_en_un_cuadro(motor: &Motor) {
    let pide = |p: &Pagina, otra_vez| {
        let pasa = hasta(motor, p.cual(), "la clave", |s| {
            matches!(s, Suceso::Pregunta(..))
        });
        let quiere = Suceso::Pregunta(Pregunta::Entrar { otra_vez }, ROUTER.to_owned());
        assert!(pasa.contains(&quiere), "{pasa:?}");
    };
    let entrar = |clave: &str| Dicho::Entrar("admin".to_owned(), clave.to_owned());
    let p = motor.nueva(Sesion::Router).expect("listo");
    p.ir(&format!("http://{ROUTER}/antiguo"));
    pide(&p, false);
    p.contestar(&entrar("no es"));
    pide(&p, true);
    p.contestar(&entrar("muysecreta"));
    assert_eq!(titulo(&p, "entrar"), "fin dentro");
    assert!(!format!("{:?}", entrar("muysecreta")).contains("muysecreta"));
    drop(p);
    let p = motor.nueva(Sesion::Router).expect("listo");
    p.ir(&format!("http://{ROUTER}/antiguo"));
    pide(&p, false);
    p.contestar(&Dicho::No);
    drop(p);
}

/// Con las de verdad, si se le dice dónde están: `UNDALOAD_LISTAS=<carpeta con los .txt>`.
fn las_listas_compilan(motor: &Motor) {
    let textos: Vec<String> = match std::env::var_os("UNDALOAD_LISTAS") {
        Some(carpeta) => std::fs::read_dir(carpeta)
            .expect("carpeta")
            .flatten()
            .map(|e| std::fs::read_to_string(e.path()).expect("lista"))
            .collect(),
        None => vec![
            "[Adblock Plus 2.0]\n||anuncios.example^$third-party\n||a.example/x^\n@@||bueno.example^$script\n\
             /banner/*.gif|\n||m.example^$subdocument\n##.anuncio\na.example##.promo > div:not(.x)\n~a.example###b\n"
                .to_owned(),
        ],
    };
    let textos: Vec<&str> = textos.iter().map(String::as_str).collect();
    let empieza = Instant::now();
    let tandas = filtro::pasar(&textos).expect("caben");
    let (cuantas, pesan) = (tandas.len(), tandas.iter().map(String::len).sum::<usize>());
    let pasadas = empieza.elapsed();
    let fin = Rc::new(Cell::new(None));
    let suyo = fin.clone();
    motor.filtrar(tandas, move |bien| suyo.set(Some(bien)));
    let hasta = Instant::now() + Duration::from_secs(300);
    while fin.get().is_none() {
        assert!(Instant::now() < hasta, "no compilan");
        dar_vueltas();
    }
    println!(
        "{cuantas} tandas, {pesan} bytes: pasadas en {pasadas:?}, compiladas en {:?}",
        empieza.elapsed() - pasadas
    );
    assert_eq!(fin.get(), Some(true), "WebKit no las admite");
}

/// Tor no puede y se sigue por la conexión normal: lo que se abra lleva una sesión nueva y vacía, de una página de antes no
/// se va a ninguna parte con la suya, y sus formularios no se mandan. Al volver Tor, lo mismo al revés.
fn al_pasar_a_la_normal_no_se_lleva_la_sesion_de_tor(motor: &Motor, visto: &Visto) {
    motor.por(Por::Tor);
    let piden = |como: &str| {
        let pedidos = visto.pedidos.lock().expect("candado");
        pedidos.iter().filter(|p| p.starts_with(como)).count()
    };
    let ve = |s| titulo(&abrir(motor, "http://pagina.prueba/ve", s), "las galletas");
    let de_tor = abrir(motor, "http://pagina.prueba/pon", Sesion::Guardada);
    assert_eq!(
        ve(Sesion::Guardada),
        "fin suya=1",
        "por Tor todas comparten la suya"
    );
    assert!(piden("por Tor pide") > 0 && piden("sin Tor pide") == 0);

    motor.sin_tor(true);
    let (tor, sin) = (piden("por Tor pide"), piden("sin Tor pide"));
    assert!(de_tor.es_de_antes());
    // Un enlace, una ventana y un formulario de la de antes: ninguno sale.
    de_tor.ir("http://pagina.prueba/ve");
    let releva = |s: &Suceso| matches!(s, Suceso::Releva(u) if u == "http://pagina.prueba/ve");
    hasta(motor, de_tor.cual(), "hace falta otra", releva);
    de_tor.ir("http://pagina.prueba/pedir");
    hasta(motor, de_tor.cual(), "hace falta otra", |s| {
        matches!(s, Suceso::Releva(_))
    });
    assert_eq!((piden("por Tor pide"), piden("sin Tor pide")), (tor, sin));
    // La nueva, vacía, también en una ventana privada.
    assert_eq!(ve(Sesion::Guardada), "fin ninguna");
    assert_eq!(ve(Sesion::Privada(1)), "fin ninguna");
    assert_eq!(
        piden("por Tor pide"),
        tor,
        "por la de Tor ya no se pide nada"
    );
    assert!(piden("sin Tor pide") > sin);
    let normal = abrir(motor, "http://pagina.prueba/pon", Sesion::Guardada);
    assert_eq!(ve(Sesion::Guardada), "fin suya=1");

    motor.sin_tor(false);
    assert!(normal.es_de_antes() && !de_tor.es_de_antes());
    let sin = piden("sin Tor pide");
    let otra = motor.nueva(Sesion::Guardada).expect("está listo");
    otra.ir("http://pagina.prueba/pasa?tor");
    hasta(motor, otra.cual(), "por Tor otra vez", |s| {
        *s == Suceso::Lista
    });
    assert_eq!(piden("sin Tor pide"), sin);
    // Y si vuelve a caerse, la de la otra vez no está.
    motor.sin_tor(true);
    assert_eq!(ve(Sesion::Guardada), "fin ninguna");
    motor.sin_tor(false);
}

/// Por Tor la hora del Mac no se dice, tampoco desde un trabajador. Y se sabe qué web ha contestado que no, solo por Tor.
fn por_tor_la_hora_es_utc_y_se_sabe_quien_no_deja_entrar(motor: &Motor) {
    let hora = |s| titulo(&abrir(motor, "http://pagina.prueba/hora", s), "la hora");
    // Sin Tor, en una privada: la que se guarda dejaría una carpeta en la biblioteca de la persona.
    let rechaza = |s| {
        let p = motor.nueva(s).expect("está listo");
        p.ir("http://pagina.prueba/prohibido");
        let todos = hasta(motor, p.cual(), "contesta", |s| *s == Suceso::Lista);
        todos.contains(&Suceso::Rechaza(403))
    };
    motor.por(Por::Normal);
    let la_del_mac = hora(Sesion::Privada(1));
    assert!(
        !rechaza(Sesion::Privada(1)),
        "sin Tor no se le echa la culpa"
    );
    motor.por(Por::Tor);
    assert_eq!(hora(Sesion::Guardada), "fin UTC 0 UTC");
    assert!(rechaza(Sesion::Guardada));
    assert_eq!(hora(Sesion::PorMiConexion(1)), la_del_mac);
}

/// Una página que la persona abre por su conexión no lleva nada de lo de Tor, y a otra web no va por ahí.
fn por_mi_conexion_va_esa_web_y_ninguna_otra(motor: &Motor, visto: &Visto) {
    motor.por(Por::Tor);
    let piden = |como: &str| {
        let pedidos = visto.pedidos.lock().expect("candado");
        pedidos.iter().filter(|p| p.starts_with(como)).count()
    };
    let ve = |s| titulo(&abrir(motor, "http://pagina.prueba/ve", s), "las galletas");
    let _de_tor = abrir(motor, "http://pagina.prueba/pon", Sesion::Guardada);
    let (tor, mia) = (piden("por Tor pide"), piden("la mía pide"));
    assert_eq!(ve(Sesion::PorMiConexion(1)), "fin ninguna");
    let p = abrir(motor, "http://pagina.prueba/pon", Sesion::PorMiConexion(1));
    assert!(piden("la mía pide") > mia);
    assert_eq!(piden("por Tor pide"), tor, "lo suyo no pasa por Tor");
    let mia = piden("la mía pide");
    p.ir("http://pelis.prueba/ve");
    hasta(
        motor,
        p.cual(),
        "a otra web, por Tor",
        |s| matches!(s, Suceso::Releva(u) if u.contains("pelis.prueba")),
    );
    assert_eq!(piden("la mía pide"), mia);
    assert_eq!(
        ve(Sesion::Guardada),
        "fin suya=1",
        "lo de Tor sigue como estaba"
    );
    motor.identidad_nueva();
    assert_eq!(ve(Sesion::Guardada), "fin ninguna", "nada de lo de antes");
}
