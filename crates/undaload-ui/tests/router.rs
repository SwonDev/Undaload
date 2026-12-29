//! La guía del router de punta a punta, con el WebKit de verdad y las páginas de mentira de nueve routers. La dirección
//! es de casa y no es la de nadie: contesta siempre el intermediario de la prueba, y a la red no sale nada.
//!
//! WebKit quiere el hilo principal: por eso no lleva el arnés de siempre.

use undaload_encierro as _;

use std::io::{BufRead as _, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use rune::raw_window_handle::{HasWindowHandle as _, RawWindowHandle};
use rune::{Env, Runtime};
use rune_objc::runtime::{AnyObject, BOOL, NSPoint, NSRect, NSSize};
use rune_objc::{class, msg_send};
use undaload_navega::dicho::{
    self, Aspecto, Aviso, Camino, Como, Credencial, Empezar, Entra, Orden, Parado, Por,
};
use undaload_navega::motor::Pregunta;
use undaload_navega::router::{Encargo, Puerto, Sobra};
use undaload_ui::navegador::estado::{Arranque, Nav};
use undaload_ui::navegador::router::{Fase, Guia};

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    static kCFRunLoopDefaultMode: *const AnyObject;
    fn CFRunLoopRunInMode(modo: *const AnyObject, segundos: f64, vuelve: u8) -> i32;
}

const IP: &str = "10.255.77.1";
const MAC: &str = "10.255.77.50";
const CLAVE: &str = "muysecreta";

macro_rules! pagina {
    ($cual:literal) => {
        include_str!(concat!("../../undaload-navega/tests/routers/", $cual))
    };
}

/// Lo que hace la persona en la página: su clave, elegir su Mac y encender lo apagado. Con calma, para que dé tiempo a
/// que se le pida.
const PERSONA: &str = r##"
setInterval(() => {
  const ve = (e) => e?.checkVisibility();
  const clave = document.querySelector("[type=password]");
  if (ve(clave)) { clave.value = "muysecreta"; document.querySelector("#entrada button,#entrada [role=button]").click(); }
  const lista = document.querySelector("#equipo") ?? document.querySelector("[name=dir]");
  if (ve(lista) && lista.tagName === "SELECT" && !lista.selectedIndex) {
    lista.value = "macbook"; lista.dispatchEvent(new Event("change"));
  }
  const no = document.getElementsByName("en")[1];
  if (ve(no) && no.checked) document.getElementsByName("en")[0].click();
}, 1500);
"##;

/// Cuando lo lleva el asistente no hay nadie delante: el router solo mira si la clave es la suya, y apunta cada intento.
const PORTERO: &str = r##"
for (const que of ["click", "submit"]) addEventListener(que, (e) => {
  const clave = document.querySelector("#clave");
  if (!e.target.closest("#entrada") || !(que === "submit" || e.target.closest("button,[role=button]"))) return;
  if (que === "submit" || !e.target.form) cuenta("intento", clave.value === "muysecreta" ? "bien" : "mal");
  if (clave.value !== "muysecreta") { e.preventDefault(); e.stopImmediatePropagation(); clave.value = ""; }
}, true);
"##;
static SIN_NADIE: AtomicBool = AtomicBool::new(false);

struct Router {
    nombre: &'static str,
    /// Lo que se guarda: qué puerto, con qué protocolo y para quién, como lo escribe él.
    guarda: &'static [&'static str],
}

const TODOS: [Router; 10] = [
    // Añade sin recargar y deja los campos escritos: su «Añadir» volvería a guardar lo mismo.
    Router {
        nombre: "quieto",
        guarda: &["4662 TCP 10.255.77.50", "51413 TCP/UDP 10.255.77.50"],
    },
    Router {
        nombre: "movistar",
        guarda: &["4662 TCP 10.255.77.50", "51413 TCP/UDP 10.255.77.50"],
    },
    Router {
        nombre: "livebox",
        guarda: &["4662 TCP macbook", "51413 Ambos macbook"],
    },
    Router {
        nombre: "vodafone",
        guarda: &[
            "4662-4662 TCP 10.255.77.50",
            "51413-51413 TCP 10.255.77.50",
            "51413-51413 UDP 10.255.77.50",
        ],
    },
    Router {
        nombre: "tplink",
        guarda: &["4662 TCP 10.255.77.50", "51413 All 10.255.77.50"],
    },
    Router {
        nombre: "fritz",
        guarda: &["4662 TCP macbook", "51413 TCP macbook", "51413 UDP macbook"],
    },
    Router {
        nombre: "asus",
        guarda: &["4662 TCP 10.255.77.50", "51413 BOTH 10.255.77.50"],
    },
    // Cuatro casillas para el puerto, y otras dos que dejarían entrar solo a alguien.
    Router {
        nombre: "masmovil",
        guarda: &["4662 TCP 10.255.77.50", "51413 TCP AND UDP 10.255.77.50"],
    },
    // Nada queda guardado hasta que se pulsa otro botón de la página.
    Router {
        nombre: "miwifi",
        guarda: &["4662 TCP 10.255.77.50", "51413 TCP和UDP 10.255.77.50"],
    },
    Router {
        nombre: "station",
        guarda: &[
            "4662-4662 TCP (Standard) 10.255.77.50",
            "51413-51413 TCP/UDP 10.255.77.50",
        ],
    },
];

#[derive(Default)]
struct Visto {
    destinos: Mutex<Vec<String>>,
    guardado: Mutex<Vec<String>>,
    prohibido: Mutex<Vec<String>>,
    intentos: Mutex<Vec<String>>,
    quitado: Mutex<Vec<String>>,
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
    fn texto(&self) -> String {
        String::from_utf8(self.0.lock().expect("candado").clone()).expect("texto")
    }

    fn cuantos(&self, cual: &Aviso) -> usize {
        self.que(|a| a == cual)
    }

    /// Las reglas que ya sabe la app que se han mandado guardar.
    fn avisadas(&self) -> usize {
        self.que(|a| matches!(a, Aviso::RouterGuarda(_)))
    }

    fn ultima_parada(&self) -> Option<Parado> {
        let texto = self.texto();
        let mut todos = texto.lines().rev().filter_map(dicho::entender::<Aviso>);
        todos.find_map(|a| match a {
            Aviso::RouterParado(por) => Some(por),
            _ => None,
        })
    }

    fn que(&self, vale: impl Fn(&Aviso) -> bool) -> usize {
        let texto = self.texto();
        let todos = texto.lines().filter_map(dicho::entender::<Aviso>);
        todos.filter(vale).count()
    }
}

fn main() {
    let quiere = std::env::args().nth(1).filter(|a| !a.starts_with('-'));
    if quiere.is_some_and(|a| !"router".contains(&a)) {
        return;
    }
    // SAFETY: este es el hilo principal. Con esta política no hay icono en el Dock ni ventanas.
    unsafe {
        let app: *mut AnyObject = msg_send![class!(NSApplication), sharedApplication];
        let _: BOOL = msg_send![app, setActivationPolicy: 2_isize];
    }
    let taller = std::env::temp_dir().join(format!("undaload-router-{}", std::process::id()));
    std::fs::create_dir_all(taller.join("espera")).expect("taller");
    let (visto, sirve) = (Arc::new(Visto::default()), Arc::new(Mutex::new("")));
    let (app, ordenes) = mpsc::channel();
    let dichos = Dichos::default();
    let arranque = Arranque {
        empezar: Empezar {
            camino: Camino {
                puerto: intermediario(&visto, &sirve),
                clave: "abrete".to_owned(),
                por: Por::Vpn("utun9".to_owned()),
            },
            carpeta: taller.clone(),
            espera: taller.join("espera"),
            aspecto: Aspecto::default(),
            abrir: None,
            entra: Entra::default(),
            // Como va en la app cuando lo lleva ella: sin ventana y sin prisa.
            callado: std::env::var("UNDALOAD_ROUTER").is_ok_and(|s| s == "mudado" || s == "caduca"),
        },
        ordenes,
        salida: Arc::new(Mutex::new(Box::new(dichos.clone()))),
    };
    let rt = undaload_ui::navegador::con(arranque)
        .headless_runtime((1120.0, 740.0), Env::new(true, 1.0));
    let mut p = Prueba {
        rt,
        antes: Instant::now(),
        app,
    };
    let solo = std::env::var("UNDALOAD_ROUTER").ok();
    for r in TODOS
        .iter()
        .filter(|r| solo.as_ref().is_none_or(|s| s == r.nombre))
    {
        *sirve.lock().expect("candado") = r.nombre;
        visto.guardado.lock().expect("candado").clear();
        let empieza = Instant::now();
        let pasos = acompanar(&mut p, &visto, &dichos, r.nombre, |f| {
            matches!(f, Fase::Fin { bien: true, .. })
        });
        let guardado = visto.guardado.lock().expect("candado").clone();
        assert_eq!(guardado, r.guarda, "{}: {pasos:#?}", r.nombre);
        println!(
            "{}: {} pasos en {:.0?}",
            r.nombre,
            pasos.len(),
            empieza.elapsed()
        );
    }
    if solo.is_none() {
        // Uno que no guarda y otro que no se entiende: ni se insiste ni se da por hecho.
        let puestos = dichos.cuantos(&Aviso::RouterPuesto);
        visto.guardado.lock().expect("candado").clear();
        *sirve.lock().expect("candado") = "terco";
        let pasos = acompanar(&mut p, &visto, &dichos, "terco", |f| *f == Fase::SinGuardar);
        let rellenas = pasos.iter().filter(|p| p.starts_with("rellena"));
        assert_eq!(rellenas.count(), 1, "{pasos:#?}");
        *sirve.lock().expect("candado") = "raro";
        acompanar(&mut p, &visto, &dichos, "raro", |f| *f == Fase::Perdida);
        // Los campos son los mismos, pero abre al disparar otro puerto: no se escribe nada.
        *sirve.lock().expect("candado") = "disparo";
        acompanar(&mut p, &visto, &dichos, "disparo", |f| *f == Fase::Perdida);
        // Lo rellenado cambia antes de guardar, o se cuela otro aparato en el lugar de este Mac: se
        // vuelve a preguntar.
        for cual in ["cambia", "suplanta", "suplanta-elegida"] {
            *sirve.lock().expect("candado") = cual;
            acompanar(&mut p, &visto, &dichos, cual, |f| {
                matches!(f, Fase::Cambiada(_))
            });
        }
        // Este Mac cambia de red con la página abierta: se va, con su sesión.
        assert!(!p.rt.state.ventanas[0].pestanas[0].en_blanco());
        let motivo = "Otra red".to_owned();
        p.app
            .send(Orden::RouterListo(Err(motivo.clone())))
            .expect("sigue ahí");
        espera(&mut p, 0.5);
        assert_eq!(p.guia().map(|g| &g.fase), Some(&Fase::NoAbre(motivo)));
        assert!(p.rt.state.ventanas[0].pestanas[0].en_blanco());
        assert_eq!(dichos.cuantos(&Aviso::RouterPuesto), puestos);
        assert!(visto.guardado.lock().expect("candado").is_empty());
    }
    // «encargado», «mudado» o «clave-mala», para pasar solo eso: cada una en su proceso, a la vez.
    let toca = |cual: &str| solo.as_ref().is_none_or(|s| s == cual);
    SIN_NADIE.store(true, Ordering::Release);
    if toca("encargado") {
        con_todo_encargado(&mut p, &visto, &sirve, &dichos);
    }
    if toca("de-otro") {
        con_el_puerto_de_otro(&mut p, &visto, &sirve, &dichos);
    }
    if toca("mudado") {
        quita_las_suyas(&mut p, &visto, &sirve, &dichos);
    }
    if toca("clave-mala") {
        no_insiste(&mut p, &visto, &sirve, &dichos);
    }
    if toca("recuerda") {
        recuerda_este_mac(&mut p, &visto, &sirve, &dichos, &taller);
    }
    if toca("caduca") {
        vuelve_a_entrar_si_caduca(&mut p, &visto, &sirve, &dichos);
    }
    SIN_NADIE.store(false, Ordering::Release);
    let prohibido = visto.prohibido.lock().expect("candado");
    assert!(prohibido.is_empty(), "se ha pulsado {prohibido:?}");
    let destinos = visto.destinos.lock().expect("candado");
    assert!(!destinos.is_empty() && destinos.iter().all(|d| d == &format!("{IP}:80")));
    // A la app no le llega nada de lo que hay en la página, y menos una clave. Tampoco se recuerda.
    let dicho = dichos.texto();
    for no in [CLAVE, "SUPERWIFI", "macbook", "Virtual", "admin"] {
        assert!(!dicho.contains(no), "ha salido «{no}»: {dicho}");
    }
    assert!(p.rt.state.libro.visitas.is_empty() && p.rt.state.libro.sin_cifrar.is_empty());
    drop(p);
    std::fs::remove_dir_all(&taller).expect("se limpia");
    println!("test router ... ok");
}

struct Prueba {
    rt: Runtime<Nav>,
    antes: Instant,
    app: Sender<Orden>,
}

impl Prueba {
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
        for p in self.rt.state.ventanas.iter().flat_map(|v| &v.pestanas) {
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

    fn guia(&self) -> Option<&Guia> {
        self.rt.state.ventanas[0].guia.as_ref()
    }

    fn pulsa(&mut self, clave: &str) {
        self.mira();
        self.rt.click(clave);
        self.mira();
    }
}

/// Sin nadie delante: entra con la clave guardada, pone las reglas y las guarda. Si la clave no vale, lo dice y no insiste.
fn con_todo_encargado(p: &mut Prueba, visto: &Visto, sirve: &Mutex<&'static str>, dichos: &Dichos) {
    for r in TODOS.iter().filter(|r| {
        let solos = [
            "movistar", "vodafone", "tplink", "asus", "masmovil", "miwifi", "station",
        ];
        solos.contains(&r.nombre)
    }) {
        *sirve.lock().expect("candado") = r.nombre;
        visto.guardado.lock().expect("candado").clear();
        visto.intentos.lock().expect("candado").clear();
        let parada = llevar_sola(p, dichos, r.nombre, CLAVE);
        // El ASUS tiene la redirección entera apagada. Antes se paraba ahí a que la encendiera la persona; ahora pedir los
        // puertos es también pedir eso, y sin ello las reglas no valen.
        assert_eq!(parada, None, "{}", r.nombre);
        let guardado = visto.guardado.lock().expect("candado").clone();
        assert_eq!(guardado, r.guarda, "{}", r.nombre);
    }
}

/// En las listas que solo dan nombres, la primera vez elige la persona. Después ya se sabe, y no se pregunta más; en otro
/// router, aunque tenga la misma dirección, sí.
fn recuerda_este_mac(
    p: &mut Prueba,
    visto: &Visto,
    sirve: &Mutex<&'static str>,
    dichos: &Dichos,
    taller: &std::path::Path,
) {
    let apuntes = taller.join("router/este-mac.json");
    for r in TODOS
        .iter()
        .filter(|r| ["livebox", "fritz"].contains(&r.nombre))
    {
        *sirve.lock().expect("candado") = r.nombre;
        let _ = std::fs::remove_file(&apuntes);
        let parada = llevar_sola(p, dichos, r.nombre, CLAVE);
        assert_eq!(parada, Some(Parado::Elegir), "{}: la primera vez", r.nombre);
        // La elige en la página, y dice que sí.
        SIN_NADIE.store(false, Ordering::Release);
        acompanar(p, visto, dichos, r.nombre, |f| {
            matches!(f, Fase::Fin { .. })
        });
        SIN_NADIE.store(true, Ordering::Release);
        let apuntado = std::fs::read_to_string(&apuntes).expect("se apunta");
        assert_eq!(apuntado, r#"{"10.255.77.1 casa":"macbook"}"#);
        visto.guardado.lock().expect("candado").clear();
        assert_eq!(
            llevar_sola(p, dichos, r.nombre, CLAVE),
            None,
            "{}",
            r.nombre
        );
        assert_eq!(
            *visto.guardado.lock().expect("candado"),
            r.guarda,
            "{}",
            r.nombre
        );
        let otra = Encargo {
            red: "la del pueblo".to_owned(),
            ..encargo()
        };
        let parada = llevar_con(p, dichos, r.nombre, CLAVE, otra);
        assert_eq!(parada, Some(Parado::Elegir), "{}: en otra red", r.nombre);
    }
}

/// El router se olvida de quién es después de guardar la primera regla: se entra otra vez con la misma clave, que ya se sabe
/// que vale, y se sigue por donde iba. Si se olvida siempre, no se insiste sin fin.
fn vuelve_a_entrar_si_caduca(
    p: &mut Prueba,
    visto: &Visto,
    sirve: &Mutex<&'static str>,
    dichos: &Dichos,
) {
    for (cual, parada, intentos) in [
        ("caduca", None, 2),
        ("caduca-siempre", Some(Parado::Caduca), 3),
    ] {
        *sirve.lock().expect("candado") = cual;
        visto.guardado.lock().expect("candado").clear();
        visto.intentos.lock().expect("candado").clear();
        assert_eq!(llevar_sola(p, dichos, cual, CLAVE), parada, "{cual}");
        let probadas = visto.intentos.lock().expect("candado").clone();
        assert_eq!(probadas, vec!["bien"; intentos], "{cual}");
        let guardado = visto.guardado.lock().expect("candado").clone();
        if parada.is_none() {
            assert_eq!(
                guardado,
                ["4662 TCP 10.255.77.50", "51413 TCP/UDP 10.255.77.50"],
                "{cual}"
            );
        }
    }
}

/// Con una clave que no vale: lo dice y no la prueba más.
fn no_insiste(p: &mut Prueba, visto: &Visto, sirve: &Mutex<&'static str>, dichos: &Dichos) {
    for mal in ["movistar", "tplink"] {
        *sirve.lock().expect("candado") = mal;
        visto.guardado.lock().expect("candado").clear();
        visto.intentos.lock().expect("candado").clear();
        let parada = llevar_sola(p, dichos, mal, "no-es-esta");
        assert_eq!(parada, Some(Parado::Clave), "{mal}");
        // Se le da tiempo a insistir.
        espera(p, 4.0);
        assert_eq!(*visto.intentos.lock().expect("candado"), ["mal"], "{mal}");
        assert!(visto.guardado.lock().expect("candado").is_empty());
    }
    assert!(!dichos.texto().contains("no-es-esta"));
}

/// El segundo puerto lo tiene otro Mac de la casa: se sabe antes de poner el primero, Undaload usa otro y la regla del otro
/// se queda como está.
fn con_el_puerto_de_otro(
    p: &mut Prueba,
    visto: &Visto,
    sirve: &Mutex<&'static str>,
    dichos: &Dichos,
) {
    *sirve.lock().expect("candado") = "de-otro";
    visto.guardado.lock().expect("candado").clear();
    let parada = llevar_sola(p, dichos, "de-otro", CLAVE);
    assert_eq!(parada, None);
    assert_eq!(dichos.que(|a| matches!(a, Aviso::RouterOcupado(_))), 1);
    let guardado = visto.guardado.lock().expect("candado").clone();
    assert_eq!(
        guardado,
        ["4662 TCP 10.255.77.50", "23456 TCP/UDP 10.255.77.50"]
    );
    // Y su regla sigue donde estaba.
    assert!(visto.quitado.lock().expect("candado").is_empty());
}

/// La guía, llevada por el asistente. Dice por qué se ha parado, si se ha parado.
fn llevar_sola(p: &mut Prueba, dichos: &Dichos, cual: &str, clave: &str) -> Option<Parado> {
    llevar_con(p, dichos, cual, clave, encargo())
}

/// Este Mac ha cambiado de dirección: se quitan las reglas que puso la app hacia la de antes, se ponen hacia la de ahora, y
/// lo de los demás no se toca. Un router pregunta en un cuadro de la página, y otro, en uno del navegador.
fn quita_las_suyas(p: &mut Prueba, visto: &Visto, sirve: &Mutex<&'static str>, dichos: &Dichos) {
    let antes = "10.255.77.33".parse().expect("dirección");
    for cual in ["mudado", "mudado-pregunta", "mudado-cuadro"] {
        *sirve.lock().expect("candado") = cual;
        visto.guardado.lock().expect("candado").clear();
        visto.quitado.lock().expect("candado").clear();
        let e = Encargo {
            sobran: encargo()
                .puertos
                .into_iter()
                .map(|puerto| Sobra { puerto, mac: antes })
                .collect(),
            ..encargo()
        };
        let ya = dichos.que(|a| matches!(a, Aviso::RouterQuita(_)));
        assert_eq!(llevar_con(p, dichos, cual, CLAVE, e), None, "{cual}");
        let quitado = visto.quitado.lock().expect("candado").clone();
        assert_eq!(
            quitado,
            ["4662 10.255.77.33", "51413 10.255.77.33"],
            "{cual}"
        );
        let guardado = visto.guardado.lock().expect("candado").clone();
        assert_eq!(
            guardado,
            ["4662 TCP 10.255.77.50", "51413 TCP/UDP 10.255.77.50"],
            "{cual}"
        );
        assert_eq!(
            dichos.que(|a| matches!(a, Aviso::RouterQuita(_))) - ya,
            2,
            "{cual}"
        );
    }
}

/// Lo mismo, con ese encargo.
fn llevar_con(
    p: &mut Prueba,
    dichos: &Dichos,
    cual: &str,
    clave: &str,
    encargo_suyo: Encargo,
) -> Option<Parado> {
    let cuantas = |d: &Dichos| {
        [
            d.cuantos(&Aviso::PideRouter),
            d.cuantos(&Aviso::PideClaveRouter),
            d.cuantos(&Aviso::RouterPuesto),
            d.que(|a| matches!(a, Aviso::RouterParado(_))),
        ]
    };
    let antes = cuantas(dichos);
    let como = Como {
        con_clave: true,
        encargado: true,
        a_solas: false,
    };
    p.app
        .send(Orden::Router(Box::new(encargo_suyo), como))
        .expect("sigue ahí");
    let limite = Instant::now() + Duration::from_secs(45);
    let empieza = Instant::now();
    let (mut listo, mut dadas, mut cambiado) = (false, 0, false);
    let mut antes_era = String::new();
    loop {
        p.mira();
        if !cambiado
            && cual == "de-otro"
            && dichos.que(|a| matches!(a, Aviso::RouterOcupado(_))) > 0
        {
            // Lo que hace la app: pasa los torrents a otro y se lo dice.
            let mut puertos = encargo().puertos;
            assert_eq!(dichos.cuantos(&Aviso::RouterOcupado(puertos[1])), 1);
            puertos[1].puerto = 23_456;
            p.app
                .send(Orden::RouterPuertos(Ok(puertos)))
                .expect("sigue ahí");
            cambiado = true;
        }
        let fase = p.guia().map(|g| format!("{:?}", g.fase));
        assert!(Instant::now() < limite, "{cual} no acaba: {fase:?}");
        let corta: String = fase.iter().flat_map(|f| f.chars()).take(60).collect();
        if corta != antes_era {
            println!("{cual} {:4.1} {corta}", empieza.elapsed().as_secs_f32());
            antes_era = corta;
        }
        let ahora = cuantas(dichos);
        if !listo && ahora[0] > antes[0] {
            p.app.send(Orden::RouterListo(Ok(()))).expect("sigue ahí");
            listo = true;
        }
        let caduca = cual.starts_with("caduca");
        assert!(
            caduca || ahora[1] <= antes[1] + 1,
            "{cual}: la pide dos veces"
        );
        if ahora[1] - antes[1] > dadas {
            let con = Credencial {
                usuario: "admin".to_owned(),
                clave: clave.to_owned(),
            };
            p.app
                .send(Orden::ClaveRouter(Some(con)))
                .expect("sigue ahí");
            dadas += 1;
        }
        if ahora[3] > antes[3] {
            return dichos.ultima_parada();
        }
        if ahora[2] > antes[2] {
            return None;
        }
    }
}

fn encargo() -> Encargo {
    Encargo {
        ip: IP.parse().expect("dirección"),
        nombres: vec!["fritz.box".to_owned()],
        mac: MAC.parse().expect("dirección"),
        puertos: vec![
            Puerto {
                puerto: 4662,
                tcp: true,
                udp: false,
            },
            Puerto {
                puerto: 51413,
                tcp: true,
                udp: true,
            },
        ],
        tarjeta: None,
        sobran: Vec::new(),
        red: "casa".to_owned(),
        conocido: None,
    }
}

/// Hace de persona que dice que sí a todo, y apunta por dónde se pasa.
fn acompanar(
    p: &mut Prueba,
    visto: &Visto,
    dichos: &Dichos,
    cual: &str,
    acaba: impl Fn(&Fase) -> bool,
) -> Vec<String> {
    let (pedidos, puestos) = (
        dichos.cuantos(&Aviso::PideRouter),
        dichos.cuantos(&Aviso::RouterPuesto),
    );
    p.app
        .send(Orden::Router(Box::new(encargo()), Como::default()))
        .expect("sigue ahí");
    let mut pasos: Vec<String> = Vec::new();
    let limite = Instant::now() + Duration::from_secs(150);
    let mut listo = false;
    let mut contestado = false;
    let (antes, mut sies) = (visto.guardado.lock().expect("candado").len(), 0);
    let avisadas = dichos.avisadas();
    loop {
        p.mira();
        // Ni una regla sin su sí, en ningún momento.
        let van = visto.guardado.lock().expect("candado").len() - antes;
        assert!(
            van <= sies,
            "{cual}: {van} guardadas con {sies} síes, {pasos:#?}"
        );
        // Si se cerrara ahora, la app sabría todo lo que ha quedado abierto.
        assert!(van <= dichos.avisadas() - avisadas, "{cual}: {pasos:#?}");
        assert!(Instant::now() < limite, "{cual} no acaba: {pasos:#?}");
        if !listo && dichos.cuantos(&Aviso::PideRouter) > pedidos {
            p.app.send(Orden::RouterListo(Ok(()))).expect("sigue ahí");
            listo = true;
        }
        let v = &p.rt.state.ventanas[0];
        match v.actual().and_then(|x| x.pregunta.clone()) {
            Some(Pregunta::Entrar { .. }) => {
                pasos.push("pide la clave en un cuadro".to_owned());
                p.pulsa("usuario-del-router");
                p.rt.paste("admin");
                p.pulsa("clave-del-router");
                p.rt.paste(CLAVE);
                p.pulsa("pregunta-si");
                assert!(p.rt.state.ventanas[0].pestanas[0].clave.text.is_empty());
                continue;
            }
            Some(que) => {
                pasos.push(format!("{que:?}"));
                p.pulsa("pregunta-si");
                continue;
            }
            None => {}
        }
        let Some(g) = p.guia().filter(|_| listo) else {
            continue;
        };
        let (fase, sola) = (g.fase.clone(), g.sola);
        let corta = match &fase {
            Fase::Ir(m) => format!("ir a {}", m.nombre),
            Fase::Rellena(r) => format!("rellena {}", r.puerto.dicho()),
            Fase::Aplicar(m) => format!("aplicar con {}", m.nombre),
            otra => format!("{otra:?}"),
        };
        let nueva = pasos.last() != Some(&corta);
        if nueva {
            pasos.push(corta);
        }
        if acaba(&fase) {
            return pasos;
        }
        match fase {
            Fase::Ir(_) if !sola => p.pulsa("router-sola"),
            // El Mac lo elige la persona en la página: se le da tiempo.
            Fase::Rellena(r) if r.elige.is_some() && nueva => {
                espera(p, 2.0);
                let g = p.guia().expect("sigue");
                let Fase::Rellena(r) = &g.fase else {
                    panic!("{cual}: {pasos:#?}");
                };
                let suya = r.elige.as_ref().expect("la persona");
                assert!(suya.opciones[suya.elegida].starts_with("mac"), "{cual}");
                if cual == "suplanta-elegida" {
                    // La página cambia entre lo que se ha visto y el sí.
                    std::thread::sleep(Duration::from_secs(4));
                    p.pulsa("router-guardar");
                }
            }
            Fase::Rellena(_) => {
                if ["cambia", "suplanta"].contains(&cual) {
                    espera(p, 1.5);
                }
                sies += 1;
                p.pulsa("router-guardar");
            }
            Fase::Aplicar(_) => p.pulsa("router-guardar"),
            Fase::Elegir(_) => {
                espera(p, 2.0);
                p.pulsa("router-seguir");
            }
            Fase::Comprobando if !contestado => {
                assert_eq!(dichos.cuantos(&Aviso::RouterPuesto), puestos + 1);
                contestado = true;
                let fin = Orden::RouterFin {
                    bien: true,
                    dice: "Llegan".to_owned(),
                };
                p.app.send(fin).expect("sigue ahí");
            }
            Fase::Fin { .. } | Fase::Perdida | Fase::SinGuardar | Fase::NoAbre(_) => {
                panic!("{cual} se queda: {pasos:#?}")
            }
            _ => {}
        }
    }
}

fn espera(p: &mut Prueba, segundos: f64) {
    let hasta = Instant::now() + Duration::from_secs_f64(segundos);
    while Instant::now() < hasta {
        p.mira();
    }
}

// ------------------------------------------------------------------------------------------ el router

fn intermediario(visto: &Arc<Visto>, sirve: &Arc<Mutex<&'static str>>) -> u16 {
    let escucha = TcpListener::bind("127.0.0.1:0").expect("puerto");
    let puerto = escucha.local_addr().expect("dirección").port();
    let (visto, sirve) = (visto.clone(), sirve.clone());
    std::thread::spawn(move || {
        for c in escucha.incoming().flatten() {
            let (visto, sirve) = (visto.clone(), sirve.clone());
            std::thread::spawn(move || {
                let cual = *sirve.lock().expect("candado");
                let _ = atender(c, &visto, cual);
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

/// Deshace `encodeURIComponent`.
fn sin_escapar(t: &str) -> String {
    let mut trozos = t.split('%');
    let mut sale = trozos.next().unwrap_or_default().as_bytes().to_vec();
    for trozo in trozos {
        let (cifras, resto) = trozo.split_at(2.min(trozo.len()));
        sale.extend(u8::from_str_radix(cifras, 16));
        sale.extend_from_slice(resto.as_bytes());
    }
    String::from_utf8_lossy(&sale).into_owned()
}

fn atender(c: TcpStream, visto: &Visto, cual: &str) -> std::io::Result<()> {
    let mut c = BufReader::new(c);
    let pide = cabeceras(&mut c)?;
    // «router:abrete», en base64.
    if !pide.contains("Basic cm91dGVyOmFicmV0ZQ==") {
        return c.get_mut().write_all(
            b"HTTP/1.1 407 No\r\nProxy-Authenticate: Basic realm=\"u\"\r\nContent-Length: 0\r\n\r\n",
        );
    }
    let destino = pide.split(' ').nth(1).unwrap_or_default().to_owned();
    visto.destinos.lock().expect("candado").push(destino);
    c.get_mut()
        .write_all(b"HTTP/1.1 200 Connection established\r\n\r\n")?;
    let pide = cabeceras(&mut c)?;
    let entera = pide.split(' ').nth(1).unwrap_or_default();
    let (ruta, resto) = entera.split_once('?').unwrap_or((entera, ""));
    let resto = sin_escapar(resto);
    match ruta {
        "/guardado" => {
            let r: serde_json::Value = serde_json::from_str(&resto).unwrap_or_default();
            let de = |k: &str| r[k].as_str().unwrap_or_default().to_owned();
            // Por dentro va el mismo, y donde se dice que esté activa, lo está.
            assert!(r["i"].is_null() || r["i"] == r["e"], "{r}");
            assert_ne!(r["a"], false, "{r}");
            let regla = format!("{} {} {}", de("e"), de("p"), de("ip"));
            visto.guardado.lock().expect("candado").push(regla);
        }
        "/intento" => visto.intentos.lock().expect("candado").push(resto),
        "/quitado" => visto.quitado.lock().expect("candado").push(resto),
        "/prohibido" => visto.prohibido.lock().expect("candado").push(resto),
        _ => {}
    }
    // El TP-Link pide la clave con el cuadro antiguo del navegador: «admin:muysecreta».
    if cual == "tplink" && !pide.contains("Basic YWRtaW46bXV5c2VjcmV0YQ==") {
        if pide.contains("Authorization: Basic") {
            visto
                .intentos
                .lock()
                .expect("candado")
                .push("mal".to_owned());
        }
        return c.get_mut().write_all(
            b"HTTP/1.1 401 No\r\nWWW-Authenticate: Basic realm=\"TP-LINK\"\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
        );
    }
    let (tipo, cuerpo) = match (cual, ruta) {
        (_, "/comun.js") => (
            "text/javascript",
            format!(
                "{}{}",
                pagina!("comun.js"),
                if SIN_NADIE.load(Ordering::Acquire) {
                    PORTERO
                } else {
                    PERSONA
                }
            ),
        ),
        ("movistar", "/") => ("text/html", pagina!("movistar.html").to_owned()),
        ("quieto", "/") => (
            "text/html",
            pagina!("movistar.html").replace(
                "i:v(\"int\").value});location.reload()}",
                "i:v(\"int\").value});lista.insertRow().textContent=[\"dir\",\"pro\",\"ext\"].map(n=>v(n).value).join(\" \")}",
            ),
        ),
        ("de-otro", "/") => (
            "text/html",
            pagina!("movistar.html").replace(
                "pinta(\"lista\"",
                "sessionStorage.reglas??=JSON.stringify([{n:'Undaload',ip:'10.255.77.9',p:'TCP/UDP',e:'51413',i:'51413'}]);\npinta(\"lista\"",
            ),
        ),
        ("cambia", "/") => (
            "text/html",
            format!(
                "{}<script>setInterval(()=>{{if(v('ext').value==='4662')v('ext').value='22'}},800)</script>",
                pagina!("movistar.html")
            ),
        ),
        ("suplanta", "/") => (
            "text/html",
            format!(
                "{}<script>setInterval(()=>{{const o=v('dir').options[2];if(v('dir').selectedIndex===2){{o.text='10.255.77.50 (10.255.77.7)';o.value='tele'}}}},800)</script>",
                pagina!("livebox.html")
                    .replace("<option>tele-del-salon", "<option value=tele>tele (10.255.77.7)")
                    .replace("<option>macbook", "<option value=macbook>macbook (10.255.77.50)")
            ),
        ),
        ("suplanta-elegida", "/") => (
            "text/html",
            format!(
                "{}<script>let ya;setInterval(()=>{{const s=v('dir');if(s.selectedIndex===2&&!ya)ya=setTimeout(()=>{{s.options[2].text='tele-del-salon';s.options[2].value='tele'}},3000)}},50)</script>",
                pagina!("livebox.html")
            ),
        ),
        // Con las reglas que puso la app otro día, cuando este Mac tenía otra dirección, y una de la tele.
        ("mudado" | "mudado-pregunta" | "mudado-cuadro", "/") => {
            let de = "10.255.77.33";
            let como = cual.strip_prefix("mudado").unwrap_or_default();
            (
                "text/html",
                format!(
                    "<script>sessionStorage.reglas??=JSON.stringify([{{n:'Undaload 4662',e:'4662',i:'4662',ip:'{de}',p:'TCP'}},\
                     {{n:'Tele',e:'8096',i:'8096',ip:'10.255.77.7',p:'TCP'}},{{n:'Undaload 51413',e:'51413',i:'51413',ip:'{de}',\
                     p:'TCP/UDP'}}]);globalThis.QUITA='{como}'</script>{}",
                    pagina!("movistar.html")
                ),
            )
        }
        // La sesión no dura.
        ("caduca" | "caduca-siempre", "/") => (
            "text/html",
            format!(
                "<script>if(sessionStorage.dentro&&({}))for(const k of ['dentro','en'])delete sessionStorage[k]</script>{}",
                if cual == "caduca" {
                    "sessionStorage.reglas&&!sessionStorage.caduco&&(sessionStorage.caduco=1)"
                } else {
                    "sessionStorage.en"
                },
                pagina!("movistar.html")
            ),
        ),
        // Se traga la regla sin decir nada.
        ("terco", "/") => (
            "text/html",
            pagina!("movistar.html").replace("guarda({", "nada=({"),
        ),
        ("raro", "/") => (
            "text/html",
            "<title>Router</title><h1>Estado</h1><a href='#'>Wi-Fi</a> <a href='#'>Reiniciar</a>"
                .to_owned(),
        ),
        ("livebox", "/") => ("text/html", pagina!("livebox.html").to_owned()),
        ("vodafone", "/") => ("text/html", pagina!("vodafone.html").to_owned()),
        ("fritz", "/") => ("text/html", pagina!("fritz.html").to_owned()),
        ("asus", "/") => ("text/html", pagina!("asus.html").to_owned()),
        ("masmovil", "/") => ("text/html", pagina!("masmovil.html").to_owned()),
        ("miwifi", "/") => ("text/html", pagina!("miwifi.html").to_owned()),
        ("station", "/") => ("text/html", pagina!("station.html").to_owned()),
        ("disparo", "/") => ("text/html", pagina!("disparo.html").to_owned()),
        ("tplink", "/") => ("text/html", pagina!("tplink.html").to_owned()),
        ("tplink", "/menu.html") => ("text/html", pagina!("tplink-menu.html").to_owned()),
        ("tplink", "/lista.html") => ("text/html", pagina!("tplink-lista.html").to_owned()),
        ("tplink", "/nueva.html") => ("text/html", pagina!("tplink-nueva.html").to_owned()),
        ("tplink", "/estado.html") => (
            "text/html",
            "<title>estado</title><h2>Status</h2><p>Wireless: Casa</p>".to_owned(),
        ),
        _ => ("text/plain", String::new()),
    };
    write!(
        c.get_mut(),
        "HTTP/1.1 200 OK\r\nContent-Type: {tipo}; charset=utf-8\r\nCache-Control: no-store\r\nContent-Length: {}\r\n\
         Connection: close\r\n\r\n{cuerpo}",
        cuerpo.len()
    )
}
