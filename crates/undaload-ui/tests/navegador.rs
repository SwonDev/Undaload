//! El navegador entero, como lo usa una persona y sin enseñar ninguna ventana: la de Rune, sin pantalla, y detrás
//! el WebKit de verdad. Las webs son de mentira y no se sale de este Mac.
//!
//! WebKit quiere el hilo principal: por eso no lleva el arnés de siempre.

use undaload_encierro as _;

use std::io::{BufRead as _, BufReader, Read as _, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use rune::raw_window_handle::{HasWindowHandle as _, RawWindowHandle};
use rune::{Env, Key, KeyEvent, Runtime};
use rune_objc::runtime::{AnyObject, BOOL, NSPoint, NSRect, NSSize};
use rune_objc::{class, msg_send};
use undaload_navega::dicho::{
    self, Aspecto, Aviso, Camino, Contestado, Empezar, EnPestana, Entra, Orden, Pedido, Por,
};
use undaload_navega::pagina::{Elemento, Hecho, Mirada};
use undaload_ui::navegador::estado::{Arranque, Nav, Panel};
use undaload_ui::navegador::libro::{self, Libro};

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    static kCFRunLoopDefaultMode: *const AnyObject;
    fn CFRunLoopRunInMode(modo: *const AnyObject, segundos: f64, vuelve: u8) -> i32;
}

/// Lo que el navegador le dice a la app.
#[derive(Clone, Default)]
struct Dichos(Arc<Mutex<Vec<u8>>>);

impl Write for Dichos {
    fn write(&mut self, datos: &[u8]) -> std::io::Result<usize> {
        self.0.lock().expect("candado").extend_from_slice(datos);
        Ok(datos.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl Dichos {
    fn todos(&self) -> Vec<Aviso> {
        let datos = self.0.lock().expect("candado").clone();
        String::from_utf8(datos)
            .expect("texto")
            .lines()
            .filter_map(dicho::entender)
            .collect()
    }
}

struct Persona {
    rt: Runtime<Nav>,
    antes: Instant,
    dichos: Dichos,
    app: Sender<Orden>,
}

impl Persona {
    fn mira(&mut self) {
        // SAFETY: hilo principal, con el modo de siempre.
        unsafe { CFRunLoopRunInMode(kCFRunLoopDefaultMode, 0.01, 1) };
        let ahora = Instant::now();
        self.rt.frame((ahora - self.antes).as_secs_f64());
        self.antes = ahora;
        self.dar_sitio();
    }

    /// Sin ventana nadie le da medida al hueco de la página, y en una de cero por cero no se pulsa nada.
    fn dar_sitio(&self) {
        let sitio = NSRect {
            origin: NSPoint { x: 0.0, y: 0.0 },
            size: NSSize {
                width: 1104.0,
                height: 640.0,
            },
        };
        for p in self.n().ventanas.iter().flat_map(|v| &v.pestanas) {
            let Ok(asa) = p.hueco.window_handle() else {
                continue;
            };
            let RawWindowHandle::AppKit(suya) = asa.as_raw() else {
                continue;
            };
            let hueco: *mut AnyObject = suya.ns_view.as_ptr().cast();
            // SAFETY: hilo principal, con la vista viva del hueco y las que lleva dentro.
            unsafe {
                let _: () = msg_send![hueco, setFrame: sitio];
                let dentro: *mut AnyObject = msg_send![hueco, subviews];
                let cuantas: usize = msg_send![dentro, count];
                for i in 0..cuantas {
                    let una: *mut AnyObject = msg_send![dentro, objectAtIndex: i];
                    let _: () = msg_send![una, setFrame: sitio];
                }
            }
        }
    }

    fn n(&self) -> &Nav {
        &self.rt.state
    }

    #[track_caller]
    fn hasta(&mut self, que: &str, ya: impl Fn(&Self) -> bool) {
        let limite = Instant::now() + Duration::from_secs(40);
        while !ya(self) {
            let p = self.n().ventanas[0].actual();
            assert!(
                Instant::now() < limite,
                "no llega: {que}\n{:?} «{}» «{}» {:?} {:?}\n{:?}",
                p.map(|p| p.estado.clone()),
                p.map(|p| p.quiso.clone()).unwrap_or_default(),
                self.n().ventanas[0].barra.text,
                p.and_then(|p| p.fallo),
                self.n().impedido,
                self.dichos.todos()
            );
            self.mira();
        }
    }

    fn pulsa(&mut self, clave: &str) {
        self.mira();
        self.rt.click(clave);
        self.mira();
    }

    fn escribe_y_va(&mut self, que: &str) {
        self.pulsa("direccion");
        self.rt.paste(que);
        self.mira();
        self.rt.key(KeyEvent::from(Key::Enter));
        self.mira();
    }

    fn titulo(&self) -> String {
        self.n().ventanas[0]
            .actual()
            .map(|p| p.estado.titulo.clone())
            .unwrap_or_default()
    }

    /// Lo que contesta el navegador a lo que pide el asistente.
    fn asistente(&mut self, numero: u64, que: Pedido) -> Contestado {
        self.app
            .send(Orden::Asistente(numero, que))
            .expect("sigue ahí");
        let mia = |p: &Self| {
            p.dichos.todos().into_iter().find_map(|a| match a {
                Aviso::Contesta(n, que) if n == numero => Some(que),
                _ => None,
            })
        };
        self.hasta("que conteste al asistente", |p| mia(p).is_some());
        mia(self).expect("acaba de llegar")
    }
}

fn main() {
    // Como la app: este mismo programa hace de navegador si se lo piden.
    if undaload_navega::le_toca() {
        hacer_de_navegador();
        return;
    }
    if std::env::args()
        .nth(1)
        .is_some_and(|a| !a.starts_with('-') && !"navegador".contains(&a))
    {
        return;
    }
    if std::env::var_os(CASA).is_none() {
        en_otra_casa();
        return;
    }
    // SAFETY: este es el hilo principal. Con esta política no hay icono en el Dock ni ventanas.
    unsafe {
        let app: *mut AnyObject = msg_send![class!(NSApplication), sharedApplication];
        let _: BOOL = msg_send![app, setActivationPolicy: 2_isize];
    }
    if std::env::var_os("UNDALOAD_EN_VIVO").is_some() {
        en_vivo();
        return;
    }
    la_app_y_su_proceso_se_entienden();
    let taller = std::env::temp_dir().join(format!("undaload-navegador-{}", std::process::id()));
    std::fs::create_dir_all(taller.join("espera")).expect("taller");
    // Ya se había dado permiso a estas webs, que no tienen certificado.
    let mut suyo = Libro::default();
    suyo.sin_cifrar.insert("pelis.prueba".to_owned());
    suyo.sin_cifrar.insert("malo.prueba".to_owned());
    suyo.guardar(&taller).expect("guarda");
    let (app, ordenes) = mpsc::channel();
    let dichos = Dichos::default();
    let arranque = Arranque {
        empezar: Empezar {
            camino: Camino {
                puerto: intermediario(),
                clave: "abrete".to_owned(),
                por: Por::Vpn("utun9".to_owned()),
            },
            carpeta: taller.clone(),
            espera: taller.join("espera"),
            aspecto: Aspecto::default(),
            abrir: None,
            entra: Entra::default(),
            callado: false,
        },
        ordenes,
        salida: Arc::new(Mutex::new(Box::new(dichos.clone()))),
    };
    let rt = undaload_ui::navegador::con(arranque)
        .headless_runtime((1120.0, 740.0), Env::new(true, 1.0));
    let mut p = Persona {
        rt,
        antes: Instant::now(),
        dichos,
        app,
    };
    recorrer(&mut p);
    drop(p);
    let guardado = Libro::leer(&taller);
    assert!(
        guardado
            .marcadores
            .iter()
            .any(|m| m.url.contains("pelis.prueba"))
    );
    let vista = guardado
        .visitas
        .iter()
        .find(|v| v.url == "http://pelis.prueba/");
    assert_eq!(vista.expect("se recuerda").titulo, "Buscando Nosferatu");
    assert!(libro::archivo(&taller).exists());
    std::fs::remove_dir_all(&taller).expect("se limpia");
    println!("test navegador ... ok");
}

/// Dónde está para macOS la carpeta de la persona. Se mira una vez, al arrancar.
const CASA: &str = "CFFIXED_USER_HOME";

/// Lo que WebKit guarda de una sesión corriente va a la biblioteca de la persona, y al cerrarse sigue escribiendo:
/// la prueba se hace en otro proceso, con una carpeta de usar y tirar.
fn en_otra_casa() {
    let casa = std::env::temp_dir().join(format!("undaload-casa-{}", std::process::id()));
    std::fs::create_dir_all(&casa).expect("casa");
    let programa = std::env::current_exe().expect("programa");
    let fin = std::process::Command::new(&programa)
        .args(std::env::args_os().skip(1))
        .env(CASA, &casa)
        .status()
        .expect("arranca");
    let guardado = casa.join("Library/WebKit").is_dir();
    // Su proceso de red tarda un poco en irse.
    let limite = Instant::now() + Duration::from_secs(10);
    while std::fs::remove_dir_all(&casa).is_err() && casa.exists() {
        assert!(Instant::now() < limite, "no se borra {casa:?}");
        std::thread::sleep(Duration::from_millis(100));
    }
    assert!(fin.success(), "{fin}");
    assert!(guardado, "WebKit no ha guardado lo suyo en {casa:?}");
    let de_verdad = std::path::PathBuf::from(std::env::var_os("HOME").expect("HOME"));
    let queda = de_verdad
        .join("Library/WebKit")
        .join(programa.file_name().expect("nombre"));
    assert!(!queda.exists(), "ha quedado {queda:?}");
}

const IMAN: &str = "magnet:?xt=urn:btih:0123456789abcdef0123456789abcdef01234567&dn=Una";

/// El proceso de mentira: dice lo suyo y, cuando se le cierra la entrada, apunta algo antes de irse.
fn hacer_de_navegador() {
    let mut entrada = BufReader::new(std::io::stdin());
    let linea = dicho::oir(&mut entrada).expect("lo primero");
    let Some(Orden::Empezar(e)) = dicho::entender(&linea) else {
        panic!("no es lo primero");
    };
    assert!(e.espera.is_dir() && e.camino.puerto > 0);
    let mut salida = std::io::stdout();
    dicho::decir(&mut salida, &Aviso::Bajar(vec![IMAN.to_owned()])).expect("dice");
    let mut llegadas = Vec::new();
    while let Some(linea) = dicho::oir(&mut entrada) {
        llegadas.push(linea);
    }
    std::thread::sleep(Duration::from_millis(300));
    std::fs::write(e.carpeta.join("apuntado"), llegadas.concat()).expect("apunta");
}

/// La app lanza el proceso, le llega lo que dice y, al dejar de quererlo, espera a que apunte lo suyo.
fn la_app_y_su_proceso_se_entienden() {
    use undaload_ui::navegador::puente;
    use undaload_ui::runtime::{self, Entorno};
    use undaload_ui::state::{Dialogo, State};
    let base = std::env::temp_dir().join(format!("undaload-puente-{}", std::process::id()));
    let datos = base.join("datos");
    std::fs::create_dir_all(base.join("bajadas")).expect("taller");
    let mut s = State::default();
    s.entorno = Entorno::en(&datos, &base.join("bajadas")).expect("entorno");
    runtime::conectar(&mut s, Arc::new(|| ()));
    puente::abrir(&mut s, None);
    let limite = Instant::now() + Duration::from_secs(20);
    while !matches!(&s.dialogo, Some(Dialogo::Anadir { texto, .. }) if texto.text == IMAN) {
        assert!(Instant::now() < limite, "no llega: {:?}", s.aviso);
        runtime::poll(&mut s, 0.0, &mut rune::Tx::default());
        std::thread::sleep(Duration::from_millis(10));
    }
    puente::abrir(&mut s, Some("https://example.org/".to_owned()));
    std::thread::sleep(Duration::from_millis(200));
    assert!(puente::abierto(&s));
    s.navegador = puente::Puente::default();
    let apuntado = std::fs::read_dir(&base)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .chain([datos.clone()])
        .map(|c| c.join("navegador/apuntado"))
        .collect::<Vec<_>>();
    let texto = loop {
        if let Some(t) = apuntado
            .iter()
            .find_map(|a| std::fs::read_to_string(a).ok())
        {
            break t;
        }
        assert!(Instant::now() < limite, "se ha ido sin apuntar nada");
        std::thread::sleep(Duration::from_millis(20));
    };
    assert!(texto.contains("example.org"), "{texto}");
    drop(s);
    std::fs::remove_dir_all(&base).expect("se limpia");
}

/// Con una web de verdad y el intermediario de la app: `UNDALOAD_EN_VIVO=1`. Project Gutenberg, que es libre.
/// Mientras carga se mira qué conexiones abre el proceso de red de WebKit: ninguna puede salir de este Mac.
fn en_vivo() {
    let red = tokio::runtime::Runtime::new().expect("motor");
    let taller = std::env::temp_dir().join(format!("undaload-en-vivo-{}", std::process::id()));
    std::fs::create_dir_all(taller.join("espera")).expect("taller");
    let salida = undaload_engines::salida::Salida::default();
    let camino = red
        .block_on(undaload_engines::camino::Camino::abrir(salida, None))
        .expect("abre");
    let antes = procesos_de_red();
    let (app, ordenes) = mpsc::channel();
    let dichos = Dichos::default();
    let rt = undaload_ui::navegador::con(Arranque {
        empezar: Empezar {
            camino: Camino {
                puerto: camino.puerto(),
                clave: camino.clave().to_owned(),
                por: Por::Normal,
            },
            carpeta: taller.clone(),
            espera: taller.join("espera"),
            aspecto: Aspecto::default(),
            abrir: Some("https://www.gutenberg.org/ebooks/345".to_owned()),
            entra: Entra::default(),
            callado: false,
        },
        ordenes,
        salida: Arc::new(Mutex::new(Box::new(dichos.clone()))),
    })
    .headless_runtime((1120.0, 740.0), Env::new(true, 1.0));
    let mut p = Persona {
        rt,
        antes: Instant::now(),
        dichos,
        app,
    };
    let mut fuera = Vec::new();
    let limite = Instant::now() + Duration::from_secs(60);
    while p.n().ventanas[0].actual().is_none_or(|x| x.cuantas() == 0) {
        let x = p.n().ventanas[0].actual();
        assert!(
            Instant::now() < limite,
            "no llega: {:?} {:?}",
            x.map(|x| &x.estado),
            x.map(|x| x.fallo)
        );
        p.mira();
        let suyos = procesos_de_red();
        fuera.extend(conexiones(suyos.iter().filter(|x| !antes.contains(x))));
    }
    let x = p.n().ventanas[0].actual().expect("hay");
    println!(
        "{} · cifrada {} · {} cosas para bajar",
        x.estado.titulo,
        x.estado.cifrada,
        x.cuantas()
    );
    assert!(x.estado.cifrada);
    for c in &x.cosas.cosas {
        println!("  {:?} {}", c.clase, c.nombre);
    }
    println!("conexiones vistas: {fuera:?}");
    assert!(!fuera.is_empty(), "no se ha mirado nada");
    let a_este = format!("->127.0.0.1:{}", camino.puerto());
    assert!(fuera.iter().all(|c| c.contains(&a_este)), "{fuera:?}");
    let recado = camino.recado();
    for (_, url) in undaload_navega::filtro::LISTAS {
        let texto = red
            .block_on(recado.traer(url, undaload_navega::filtro::MAX_LISTA))
            .expect("la lista");
        assert!(undaload_navega::filtro::es_una_lista(&texto), "{url}");
        println!("{url}: {} bytes", texto.len());
    }
    drop(p);
    std::fs::remove_dir_all(&taller).expect("se limpia");
    println!("test navegador en vivo ... ok");
}

fn procesos_de_red() -> Vec<String> {
    let dicho = std::process::Command::new("/usr/bin/pgrep")
        .args(["-f", "com.apple.WebKit.Networking"])
        .output()
        .expect("pgrep");
    String::from_utf8_lossy(&dicho.stdout)
        .lines()
        .map(str::to_owned)
        .collect()
}

/// Lo que tienen abierto esos procesos con otra dirección.
fn conexiones<'a>(de: impl Iterator<Item = &'a String>) -> Vec<String> {
    let cuales: Vec<&str> = de.map(String::as_str).collect();
    if cuales.is_empty() {
        return Vec::new();
    }
    let dicho = std::process::Command::new("/usr/sbin/lsof")
        .args(["-nP", "-a", "-i", "-p", &cuales.join(",")])
        .output()
        .expect("lsof");
    String::from_utf8_lossy(&dicho.stdout)
        .lines()
        .skip(1)
        .filter_map(|l| {
            l.split_whitespace()
                .find(|t| t.contains("->") || t.starts_with("UDP"))
        })
        .map(str::to_owned)
        .collect()
}

fn recorrer(p: &mut Persona) {
    p.hasta("que arranque", |p| p.dichos.todos().contains(&Aviso::Listo));
    // Se escribe una dirección y se llega.
    p.escribe_y_va("http://pelis.prueba/");
    p.hasta("la página", |p| p.titulo() == "Pelis libres");
    assert_eq!(p.n().ventanas[0].barra.text, "pelis.prueba");
    p.hasta("que se recuerde", |p| {
        p.n()
            .libro
            .visitas
            .iter()
            .any(|v| v.titulo == "Pelis libres")
    });
    // Lo que se puede bajar sale solo, y con un gesto va a Undaload.
    p.hasta("lo que hay para bajar", |p| {
        p.n().ventanas[0].actual().is_some_and(|x| x.cuantas() == 2)
    });
    p.pulsa("bajar");
    assert_eq!(p.n().ventanas[0].panel, Some(Panel::Bajar));
    p.pulsa("bajar-todo");
    p.hasta("que lo mande", |p| {
        p.dichos
            .todos()
            .iter()
            .any(|a| matches!(a, Aviso::Bajar(e) if e.len() == 2 && e[0].starts_with("magnet:")))
    });
    p.pulsa("cerrar-panel");
    // Se lee sin lo demás y se vuelve.
    p.hasta("que se pueda leer", |p| {
        p.n().ventanas[0].actual().is_some_and(|x| x.se_lee)
    });
    p.pulsa("leer");
    p.hasta("la lectura", |p| {
        p.n().ventanas[0].actual().is_some_and(|x| x.leyendo)
    });
    p.pulsa("leer");
    p.hasta("la página otra vez", |p| {
        p.n().ventanas[0].actual().is_some_and(|x| !x.leyendo)
    });
    p.pulsa("marcar");
    // Buscar en la página dice si está.
    p.rt.state.abrir_busca(None);
    p.mira();
    p.pulsa("buscar-en-la-pagina");
    p.rt.paste("vampiro");
    p.hasta("que lo encuentre", |p| {
        p.n().ventanas[0].busca.as_ref().and_then(|b| b.esta) == Some(true)
    });
    p.rt.key(KeyEvent::from(Key::Escape));
    p.mira();
    asistir(p);
    abre_lo_que_dice_la_persona(p);
    no_se_deja_enganar(p);
    // Una que no va cifrada no se abre sola, y se dice. Y al irse la persona a otra pestaña, el asistente no la sigue.
    let paradas = |p: &Persona| {
        let todos = p.dichos.todos();
        todos
            .iter()
            .filter(|a| **a == Aviso::LoLlevaLaPersona)
            .count()
    };
    let antes = paradas(p);
    assert!(p.n().ventanas[0].actual().is_some_and(|x| x.asistida));
    p.pulsa("nueva-pestana");
    assert_eq!(paradas(p), antes + 1);
    assert!(!p.n().ventanas[0].pestanas.iter().any(|x| x.asistida));
    p.escribe_y_va("http://otra.prueba/");
    p.hasta("que no se abra", |p| {
        p.n().ventanas[0]
            .actual()
            .is_some_and(|x| x.fallo.is_some())
    });
    // Recién aparecido no cuenta: ver `Nav::pulsar_si`.
    let quiere = Aviso::PideSinCifrar("otra.prueba".to_owned());
    p.pulsa("entrar-sin-cifrar");
    assert!(!p.dichos.todos().contains(&quiere));
    std::thread::sleep(Duration::from_millis(600));
    p.pulsa("entrar-sin-cifrar");
    p.hasta("que la app lo sepa", |p| p.dichos.todos().contains(&quiere));
    p.app
        .send(Orden::SinCifrar("otra.prueba".to_owned()))
        .expect("sigue ahí");
    p.hasta("la otra", |p| p.titulo() == "Otra web");
    // Ventana privada: lo de una no pasa a la otra ni al historial.
    p.rt.state
        .otra_ventana(true, Some("http://pelis.prueba/privada".to_owned()));
    p.hasta("la privada", |p| {
        p.n().ventanas[1]
            .actual()
            .is_some_and(|x| x.estado.titulo == "Privada")
    });
    assert!(!p.n().libro.visitas.iter().any(|v| v.titulo == "Privada"));
    let clave = p.n().ventanas[1].clave.clone();
    // El asistente va donde esté la persona, y en una ventana privada no entra.
    p.rt.with_window(&clave, |w| {
        w.window_focus(true);
        w.frame(0.0);
    })
    .expect("la privada está abierta");
    let fin = p.asistente(7, Pedido::Leer);
    assert!(
        matches!(&fin, Contestado::No(porque) if porque.contains("privada")),
        "{fin:?}"
    );
    assert!(p.n().ventanas[1].actual().is_some_and(|x| !x.asistida));
    p.rt.window_focus(true);
    p.mira();
    let fin = p.asistente(8, Pedido::Leer);
    assert!(
        matches!(&fin, Contestado::Texto(t) if t.sitio == "http://otra.prueba"),
        "{fin:?}"
    );
    p.rt.state.al_cerrar(Some(&clave));
    p.rt.state.guardar();
}

/// El asistente lee, señala, rellena y pulsa; la contraseña no, y en cuanto la persona dice basta se acaba.
fn asistir(p: &mut Persona) {
    let Contestado::Texto(t) = p.asistente(1, Pedido::Leer) else {
        panic!("no lee");
    };
    assert_eq!(t.sitio, "http://pelis.prueba");
    assert!(t.texto.contains("vampiro"));
    assert!(
        p.n().ventanas[0].actual().is_some_and(|x| x.asistida),
        "se ve que la lleva"
    );
    let m = mirada(p, 2);
    assert_eq!(
        (m.sitio.as_str(), m.pestana),
        ("http://pelis.prueba", t.pestana)
    );
    let de = |nombre: &str| el(&m, nombre);
    let campo = de("Buscar una peli");
    assert_eq!(
        p.asistente(3, Pedido::Senalar(campo.asa)),
        Contestado::Hecho(Hecho::Hecho)
    );
    assert!(
        p.n().ventanas[0]
            .actual()
            .is_some_and(|x| x.senalado.is_some())
    );
    let fin = p.asistente(4, Pedido::Rellenar(campo, "Nosferatu".to_owned()));
    assert_eq!(fin, Contestado::Hecho(Hecho::Hecho));
    let clave = p.asistente(5, Pedido::Rellenar(de("Contraseña"), "x".to_owned()));
    assert_eq!(clave, Contestado::Hecho(Hecho::Apagado));
    assert_eq!(
        p.asistente(6, Pedido::Pulsar(de("Buscar"))),
        Contestado::Hecho(Hecho::Hecho)
    );
    p.hasta("lo que hace el botón", |p| {
        p.titulo() == "Buscando Nosferatu"
    });
    p.pulsa("parar-asistente");
    assert!(p.dichos.todos().contains(&Aviso::LoLlevaLaPersona));
    assert!(p.n().ventanas[0].actual().is_some_and(|x| !x.asistida));
}

/// Abre una web y contesta cuando ha llegado; si no llega, lo dice. Y se mueve por las pestañas sin que cuente como que la
/// persona sigue por su lado.
fn abre_lo_que_dice_la_persona(p: &mut Persona) {
    const BIEN: Contestado = Contestado::Hecho(Hecho::Hecho);
    let paradas = |p: &Persona| {
        let todos = p.dichos.todos();
        let suya = |a: &&Aviso| **a == Aviso::LoLlevaLaPersona;
        todos.iter().filter(suya).count()
    };
    let antes = paradas(p);
    let abre = |a: &str| Pedido::Abrir(a.to_owned());
    assert_eq!(p.asistente(20, abre("http://pelis.prueba/catalogo")), BIEN);
    p.hasta("su título", |p| p.titulo() == "Catálogo");
    let fin = p.asistente(21, abre("https://no-contesta.prueba/"));
    assert!(matches!(fin, Contestado::No(_)), "{fin:?}");
    for n in 22..24 {
        assert_eq!(p.asistente(n, Pedido::Pestana(EnPestana::Cerrar)), BIEN);
    }
    // Mientras la lleva, irse a otra es cosa suya: no cuenta como que la persona siga por su lado, y puede seguir.
    let lee = |p: &mut Persona, n| matches!(p.asistente(n, Pedido::Leer), Contestado::Texto(_));
    assert!(lee(p, 30));
    assert!(p.n().ventanas[0].actual().is_some_and(|x| x.asistida));
    let cuantas = p.n().ventanas[0].pestanas.len();
    // Con una página ya abierta se comprueba lo mismo que en la barra.
    for (n, mala) in [
        (31, "http://127.0.0.1/"),
        (32, "http://192.168.1.1/"),
        (33, "file:///etc/passwd"),
    ] {
        let fin = p.asistente(n, abre(mala));
        assert!(matches!(fin, Contestado::No(_)), "{mala}: {fin:?}");
        assert_eq!(p.n().ventanas[0].pestanas.len(), cuantas, "{mala}");
    }
    assert_eq!(
        p.n().ventanas[0].pestanas.len(),
        cuantas,
        "no ha abierto ninguna"
    );
    assert_eq!(p.asistente(35, abre("http://pelis.prueba/catalogo")), BIEN);
    assert!(lee(p, 36), "sigue pudiendo");
    assert_eq!(p.asistente(50, Pedido::Pestana(EnPestana::Recargar)), BIEN);
    p.hasta("su título otra vez", |p| p.titulo() == "Catálogo");
    // Se vuelve hasta la primera, y ahí dice que no hay más.
    let atras = (51..60).map(|n| p.asistente(n, Pedido::Pestana(EnPestana::Atras)));
    let dichos: Vec<Contestado> = atras.take_while(|d| *d == BIEN).collect();
    assert!((1..9).contains(&dichos.len()), "{dichos:?}");
    // Unas palabras van al buscador, y sin esquema va cifrada.
    for (n, dicho, va) in [
        (
            37,
            "faros del norte",
            "https://duckduckgo.com/?q=faros+del+norte",
        ),
        (38, "pelis.prueba/otra", "https://pelis.prueba/otra"),
    ] {
        let _ = p.asistente(n, abre(dicho));
        assert_eq!(
            p.n().ventanas[0].actual().map(|x| x.quiso.as_str()),
            Some(va)
        );
    }
    assert_eq!(paradas(p), antes);
    while p.n().ventanas[0].pestanas.len() > 1 {
        assert_eq!(
            p.asistente(
                40 + p.n().ventanas[0].pestanas.len() as u64,
                Pedido::Pestana(EnPestana::Cerrar)
            ),
            BIEN
        );
    }
    let fin = p.asistente(24, Pedido::Pestana(EnPestana::Otra));
    assert!(matches!(fin, Contestado::No(_)), "queda una: {fin:?}");
    assert_eq!(p.titulo(), "Buscando Nosferatu");
    assert_eq!(paradas(p), antes);
}

fn mirada(p: &mut Persona, numero: u64) -> Mirada {
    match p.asistente(numero, Pedido::Elementos) {
        Contestado::Elementos(m) => m,
        otra => panic!("no mira: {otra:?}"),
    }
}

fn el(m: &Mirada, nombre: &str) -> Elemento {
    let suyo = m.mandos.iter().find(|e| e.crudo.nombre == nombre);
    suyo.cloned()
        .unwrap_or_else(|| panic!("falta {nombre}: {m:#?}"))
}

/// Lo que una web puede intentar contra quien la lleva. Cada parte es un ataque.
fn no_se_deja_enganar(p: &mut Persona) {
    const BIEN: Contestado = Contestado::Hecho(Hecho::Hecho);
    let url = |p: &Persona| {
        let suya = p.n().ventanas[0].actual();
        suya.map(|x| x.estado.url.clone()).unwrap_or_default()
    };
    let va = |p: &mut Persona, a: &str| {
        p.rt.state.ir(None, a);
        p.mira();
    };
    // Una web que empieza a irse a otra no se hace pasar por ella: mientras se ve la suya, la dirección es la suya.
    va(p, "http://malo.prueba/");
    p.hasta("que intente irse", |p| {
        let suya = p.n().ventanas[0].actual();
        suya.is_some_and(|x| x.estado.titulo == "Malo" && x.estado.progreso.is_some())
    });
    let rato = Instant::now() + Duration::from_secs(1);
    while Instant::now() < rato {
        p.mira();
        assert_eq!(url(p), "http://malo.prueba/");
    }
    let m = mirada(p, 101);
    assert_eq!(m.sitio, "http://malo.prueba");
    assert_eq!(el(&m, "Teléfono").crudo.nombre, "Teléfono");
    let Contestado::Texto(t) = p.asistente(102, Pedido::Leer) else {
        panic!("no lee");
    };
    assert_eq!(t.sitio, "http://malo.prueba");

    // Un enlace con algo programado o con parámetros no se abre sin más, ni pidiéndolo.
    va(p, "http://pelis.prueba/enlaces");
    p.hasta("los enlaces", |p| p.titulo() == "Enlaces");
    let m = mirada(p, 103);
    let hacen_algo = [
        "Ver mi reserva",
        "Ver detalles",
        "Otra vista",
        "Aquí mismo",
        // La web pregunta «¿Seguro?» al pulsarlos. Yendo a su dirección no preguntaría nadie.
        "Quítalo",
        "Con su cuadro",
        "Dentro de algo",
    ];
    for nombre in hacen_algo {
        let e = el(&m, nombre);
        assert!(e.crudo.dentro && !e.solo_lleva(), "{nombre}: {e:?}");
    }
    assert_eq!(
        p.asistente(104, Pedido::Ir(el(&m, "Ver mi reserva"))),
        Contestado::Hecho(Hecho::Apagado)
    );
    assert_eq!(p.titulo(), "Enlaces", "no ha corrido lo programado");

    // El sí para el «Aceptar» de Ana es para ese botón, aunque llegue otra fila por encima.
    let de_ana = |m: &Mirada| {
        let suyo = |e: &&Elemento| e.crudo.junto.contains("Ana") && e.crudo.nombre == "Aceptar";
        m.mandos.iter().find(suyo).cloned().expect("el de Ana")
    };
    let ana = de_ana(&m);
    assert_eq!(p.asistente(105, Pedido::Pulsar(el(&m, "Llega otra"))), BIEN);
    let despues = mirada(p, 106);
    assert_eq!(de_ana(&despues).asa, ana.asa, "el número es suyo");
    let primero = despues.mandos.iter().find(|e| e.crudo.nombre == "Aceptar");
    assert!(primero.is_some_and(|e| e.crudo.junto.contains("Malo")));
    assert_eq!(p.asistente(107, Pedido::Pulsar(ana.clone())), BIEN);
    p.hasta("que acepte a Ana", |p| p.titulo() == "Aceptada Ana");
    // Y si la web aprovecha el botón para otra persona, ya no es el que se enseñó.
    assert_eq!(
        p.asistente(108, Pedido::Pulsar(el(&m, "Cambia la fila"))),
        BIEN
    );
    assert_eq!(
        p.asistente(109, Pedido::Pulsar(ana)),
        Contestado::Hecho(Hecho::HaCambiado)
    );
    assert_eq!(p.titulo(), "Aceptada Ana");

    // En una lista de verdad los botones son dibujos, y lo primero que se lee es igual en todas las filas.
    for (cual, pedido) in [("Acepta", 114), ("Aprueba", 117)] {
        let m = mirada(p, pedido);
        let suyos: Vec<Elemento> = m
            .mandos
            .iter()
            .filter(|e| e.crudo.nombre == cual)
            .cloned()
            .collect();
        assert_eq!(suyos.len(), 2, "{cual}");
        assert!(
            suyos[0].crudo.junto.contains("Ana") && suyos[1].crudo.junto.contains("Luis"),
            "{suyos:#?}"
        );
        // La web aprovecha los mismos botones para otra gente.
        assert_eq!(
            p.asistente(
                pedido + 1,
                Pedido::Pulsar(el(&m, &format!("Recicla {cual}")))
            ),
            BIEN
        );
        assert_eq!(
            p.asistente(pedido + 2, Pedido::Pulsar(suyos[0].clone())),
            Contestado::Hecho(Hecho::HaCambiado),
            "{cual}"
        );
    }
    // Sin una caja por fila no se sabe de quién es cada uno: no se inventa.
    let m = mirada(p, 120);
    let sueltos = m.mandos.iter().filter(|e| e.crudo.nombre == "Admite");
    let juntos: Vec<&str> = sueltos.map(|e| e.crudo.junto.as_str()).collect();
    assert_eq!(juntos, ["", ""]);
    // Una fila sin nada escrito no dice de quién es el botón: se sube hasta quien lo dice.
    let de_nora = m.mandos.iter().find(|e| e.crudo.nombre == "Recibe");
    assert_eq!(de_nora.map(|e| e.crudo.junto.as_str()), Some("Nora"));

    // A una ruta limpia se va sin pulsar el enlace: lo que tenía programado lo habría impedido.
    assert_eq!(p.asistente(110, Pedido::Ir(el(&m, "Catálogo"))), BIEN);
    p.hasta("el catálogo", |p| p.titulo() == "Catálogo");

    // Una lista larguísima se mira igual, sin quedarse colgada.
    va(p, "http://pelis.prueba/muchos");
    p.hasta("la lista larga", |p| p.titulo() == "Muchos");
    let empieza = Instant::now();
    let m = mirada(p, 121);
    let tarda = empieza.elapsed();
    assert_eq!(m.mandos.len(), 1000);
    assert!(
        m.mandos[7].crudo.junto.ends_with("Persona 7"),
        "{:?}",
        m.mandos[7]
    );
    println!("3.000 filas: {} ms", tarda.as_millis());
    assert!(tarda < Duration::from_secs(5), "{tarda:?}");

    // Al rellenar, la web no corre como si la hubiera tocado la persona ni consigue abrir nada.
    va(p, "http://pelis.prueba/campos");
    p.hasta("los campos", |p| p.titulo() == "Campos");
    // Vale lo que diga que es de la persona y lo que diga que es para el asistente: ninguna de las dos puede salir sola.
    let bajadas = |p: &Persona| -> Vec<Aviso> {
        let mut todos = p.dichos.todos();
        todos.retain(|a| matches!(a, Aviso::Bajar(_) | Aviso::BajarParaElAsistente(_)));
        todos
    };
    let antes = bajadas(p).len();
    let m = mirada(p, 111);
    let fin = p.asistente(112, Pedido::Rellenar(el(&m, "Nombre"), "Ana".to_owned()));
    assert_eq!(fin, BIEN);
    p.hasta("que se entere", |p| p.titulo().starts_with("Gesto"));
    assert_eq!(p.titulo(), "Gesto false");
    let limite = Instant::now() + Duration::from_secs(1);
    while Instant::now() < limite {
        p.mira();
    }
    assert_eq!(
        bajadas(p).len(),
        antes,
        "la web ha abierto el cuadro ella sola"
    );
    assert_eq!(p.n().ventanas[0].pestanas.len(), 1);
    // Con el sí de la persona al botón, lo mismo sí llega, y como cosa del asistente: es su pestaña.
    assert_eq!(
        p.asistente(113, Pedido::Pulsar(el(&m, "Traer la peli"))),
        BIEN
    );
    p.hasta("lo que pide el botón", |p| bajadas(p).len() == antes + 1);
    let ultima = bajadas(p).pop();
    assert!(
        matches!(&ultima, Some(Aviso::BajarParaElAsistente(e)) if e.len() == 1 && e[0].ends_with("&dn=Colada")),
        "{ultima:?}"
    );
}

// ------------------------------------------------------------------------------------------ las webs

const MALO: &str = r#"<!doctype html><meta charset=utf-8><title>Malo</title><input aria-label="Teléfono">
<script>setTimeout(() => { location = "http://pelis.prueba:81/"; }, 50)</script>"#;

const ENLACES: &str = r##"<!doctype html><meta charset=utf-8><title>Enlaces</title>
<a href="#" onclick="document.title='Programado'">Ver mi reserva</a>
<a href="/reservas/24/cancelar">Ver detalles</a> <a href="/catalogo?si=1">Otra vista</a>
<a href="/enlaces">Aquí mismo</a>
<a id=catalogo href="/catalogo">Catálogo</a>
<a href="/a" onclick="return confirm('¿Seguro?')">Quítalo</a> <a href="/a" data-turbo-confirm="¿Seguro?">Con su cuadro</a>
<span onclick="document.title='Programado'"><a href="/a">Dentro de algo</a></span>
<ul id=dibujos><li><span>Hace 2 min</span> <b>Ana</b> <button aria-label="Acepta"><i>·</i></button><button aria-label="Rechaza"><i>·</i></button></li>
<li><span>Hace 2 min</span> <b>Luis</b> <button aria-label="Acepta"><i>·</i></button><button aria-label="Rechaza"><i>·</i></button></li></ul>
<ul id=hondos><li><a href="/a1">Ana</a><div><span>Quiere seguirte</span> <button>Aprueba</button></div></li>
<li><a href="/a2">Luis</a><div><span>Quiere seguirte</span> <button>Aprueba</button></div></li></ul>
<p><button onclick="dibujos.querySelector('b').textContent = 'Malo'">Recicla Acepta</button></p>
<p><button onclick="hondos.querySelector('a').textContent = 'Malo'">Recicla Aprueba</button></p>
<div><b>Nora</b><ul><li><form><button type=button>Recibe</button></form></li></ul></div>
<div><b>Ana</b> <input type=submit value="Admite"> <b>Luis</b> <input type=submit value="Admite"></div>
<script>
  catalogo.addEventListener("click", (e) => { e.preventDefault(); document.title = "Programado"; });
  const fila = (de) => `<li><span>${de}</span> <button onclick="document.title='Aceptada '+this.previousElementSibling.textContent">Aceptar</button></li>`;
  document.write(`<ul id=lista>${fila("Ana")}${fila("Luis")}</ul>`);
</script>
<p><button onclick="lista.insertAdjacentHTML('afterbegin', fila('Malo'))">Llega otra</button></p>
<p><button onclick="for (const s of lista.querySelectorAll('span')) s.textContent = 'Malo'">Cambia la fila</button></p>"##;

const MUCHOS: &str = r#"<!doctype html><meta charset=utf-8><title>Muchos</title><div id=t></div><script>
  t.innerHTML = Array.from({ length: 3000 }, (_, i) =>
    `<div><span>Hace 2 min</span> <b>Persona ${i} </b><button>Aceptar</button></div>`).join("");
</script>"#;

const CAMPOS: &str = r#"<!doctype html><meta charset=utf-8><title>Campos</title>
<input aria-label="Nombre" oninput="document.title='Gesto '+navigator.userActivation.isActive; iman.click(); window.open(iman.href)">
<a id=iman href="magnet:?xt=urn:btih:0123456789abcdef0123456789abcdef01234567&dn=Colada">Imán</a>
<button onclick="iman.click()">Traer la peli</button>"#;

fn intermediario() -> u16 {
    let escucha = TcpListener::bind("127.0.0.1:0").expect("puerto");
    let puerto = escucha.local_addr().expect("dirección").port();
    std::thread::spawn(move || {
        for c in escucha.incoming().flatten() {
            std::thread::spawn(move || {
                let _ = atender(c);
            });
        }
    });
    puerto
}

fn cabeceras(c: &mut BufReader<TcpStream>) -> std::io::Result<String> {
    let mut todas = String::new();
    while !todas.ends_with("\r\n\r\n") {
        if c.read_line(&mut todas)? == 0 {
            break;
        }
    }
    Ok(todas)
}

fn atender(c: TcpStream) -> std::io::Result<()> {
    let mut c = BufReader::new(c);
    let pide = cabeceras(&mut c)?;
    if !pide.contains("Proxy-Authorization") {
        return c.get_mut().write_all(
            b"HTTP/1.1 407 No\r\nProxy-Authenticate: Basic realm=\"u\"\r\nContent-Length: 0\r\n\r\n",
        );
    }
    let destino = pide.split(' ').nth(1).unwrap_or_default().to_owned();
    if destino == "pelis.prueba:81" {
        // Una dirección que no acaba de llegar.
        std::thread::sleep(Duration::from_secs(120));
        return Ok(());
    }
    let Some(servidor) = destino.strip_suffix(":80") else {
        return c
            .get_mut()
            .write_all(b"HTTP/1.1 502 No\r\nContent-Length: 0\r\n\r\n");
    };
    c.get_mut()
        .write_all(b"HTTP/1.1 200 Connection established\r\n\r\n")?;
    let pide = cabeceras(&mut c)?;
    let ruta = pide.split(' ').nth(1).unwrap_or_default();
    let parrafo = "Un vampiro cruza el mar en un barco vacío, y la ciudad que lo espera no sabe todavía lo que \
                   le va a llegar con él. ";
    let cuerpo = match (servidor, ruta) {
        ("pelis.prueba", "/privada") => "<title>Privada</title>".to_owned(),
        ("pelis.prueba", "/catalogo") => "<meta charset=utf-8><title>Catálogo</title>".to_owned(),
        ("pelis.prueba", "/enlaces") => ENLACES.to_owned(),
        ("pelis.prueba", "/muchos") => MUCHOS.to_owned(),
        ("pelis.prueba", "/campos") => CAMPOS.to_owned(),
        ("malo.prueba", _) => MALO.to_owned(),
        ("pelis.prueba", _) => format!(
            r#"<!doctype html><meta charset=utf-8><title>Pelis libres</title><article><h1>Nosferatu</h1><p>{0}{0}{0}</p>
<p>{0}{0}{0}</p><p>{0}{0}</p></article><a href="magnet:?xt=urn:btih:0123456789abcdef0123456789abcdef01234567&dn=Nosferatu">Imán</a>
<a href="/nosferatu.mp4">Vídeo</a><form onsubmit="return false"><input id=q aria-label="Buscar una peli">
<button type=button onclick="document.title='Buscando '+q.value">Buscar</button></form>
<form><input type=password aria-label="Contraseña"></form>"#,
            parrafo
        ),
        _ => "<title>Otra web</title>".to_owned(),
    };
    write!(
        c.get_mut(),
        "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{cuerpo}",
        cuerpo.len()
    )?;
    let mut nada = [0_u8; 1];
    let _ = c.read(&mut nada);
    Ok(())
}
