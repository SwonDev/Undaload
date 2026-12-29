//! La ventana: arriba la web y abajo en qué sitio se está y el botón para acabar. Todo ocurre en el hilo
//! principal de este proceso, que no hace nada más.

use std::cell::{Cell, RefCell};
use std::ffi::{CString, c_void};
use std::io::{BufRead as _, Read as _, Write as _};
use std::ptr;
use std::sync::OnceLock;

use rune_objc::block::{Block, RcBlock};
use rune_objc::class_builder::register_once;
use rune_objc::runtime::{
    AnyObject, BOOL, Class, Imp, NO as NO_OBJC, NSPoint, NSRect, NSSize, Sel, YES,
};
use rune_objc::{class, msg_send, sel};

use crate::sesion::{Galleta, Sesion, servidor_de, servidor_tal_cual};
use crate::{ARGUMENTO, Pedido, Respuesta};

// Sin nada que llamar por su nombre: solo para que se cargue.
#[link(name = "WebKit", kind = "framework")]
unsafe extern "C" {}

type Id = *mut AnyObject;

const ANCHO: f64 = 520.0;
const ALTO: f64 = 760.0;
/// La franja de abajo, con el botón.
const FRANJA: f64 = 60.0;
/// Lo más que se lee de la app: una dirección.
const MAX_PEDIDO: u64 = 64 * 1024;
/// `WKNavigationActionPolicyCancel` y `…Allow`.
const NO: isize = 0;
const SI: isize = 1;

/// Lo que hay en la ventana. Solo lo toca el hilo principal.
#[derive(Clone, Copy)]
struct Puesto {
    vista: Id,
    ventana: Id,
    rotulo: Id,
    a_ciegas: bool,
}

thread_local! {
    static PUESTO: Cell<Option<Puesto>> = const { Cell::new(None) };
    static SERVIDOR: RefCell<String> = const { RefCell::new(String::new()) };
    static CONTESTADO: Cell<bool> = const { Cell::new(false) };
}

/// Si a este proceso le toca enseñar la web de una cuenta, lo hace y devuelve con qué código salir. Va lo
/// primero en `main`.
#[must_use]
pub fn atender() -> Option<i32> {
    if std::env::args_os().nth(1)? != ARGUMENTO {
        return None;
    }
    undaload_idioma::poner_el_del_entorno();
    let mut linea = String::new();
    let mut entrada = std::io::stdin().lock().take(MAX_PEDIDO);
    let leido = std::io::BufReader::new(&mut entrada).read_line(&mut linea);
    let pedido = leido
        .ok()
        .and_then(|_| serde_json::from_str::<Pedido>(&linea).ok());
    let Some((pedido, servidor)) = pedido.and_then(|p| {
        let servidor = servidor_de(&p.url)?;
        Some((p, servidor))
    }) else {
        return Some(1);
    };
    drop(entrada);
    // La entrada se cierra si la app se cierra o ya no la quiere: esta ventana no puede quedarse sola.
    std::thread::spawn(|| {
        let mut nada = [0_u8; 64];
        while std::io::stdin().read(&mut nada).is_ok_and(|n| n > 0) {}
        std::process::exit(0);
    });
    SERVIDOR.with(|s| s.replace(servidor));
    abrir(&pedido);
    Some(0)
}

/// Contesta a la app y sale. Solo la primera vez: cerrar la ventana también pasa por aquí.
fn contestar(respuesta: &Respuesta) -> ! {
    if !CONTESTADO.replace(true)
        && let Ok(linea) = serde_json::to_string(respuesta)
    {
        let mut salida = std::io::stdout().lock();
        let _ = writeln!(salida, "{linea}");
        let _ = salida.flush();
    }
    std::process::exit(0);
}

fn texto(de: &str) -> Id {
    let limpio = CString::new(de.replace('\0', "")).unwrap_or_default();
    // SAFETY: `stringWithUTF8String:` copia la cadena, que acaba en nulo y vive durante la llamada.
    unsafe { msg_send![class!(NSString), stringWithUTF8String: limpio.as_ptr()] }
}

/// Lo que dice un `NSString`; vacío si no hay.
fn leer(cadena: Id) -> String {
    if cadena.is_null() {
        return String::new();
    }
    // SAFETY: es un `NSString` vivo; lo que devuelve `UTF8String` vale mientras viva y se copia aquí mismo.
    unsafe {
        let crudo: *const std::ffi::c_char = msg_send![cadena, UTF8String];
        if crudo.is_null() {
            return String::new();
        }
        std::ffi::CStr::from_ptr(crudo)
            .to_string_lossy()
            .into_owned()
    }
}

fn recta(x: f64, y: f64, ancho: f64, alto: f64) -> NSRect {
    NSRect {
        origin: NSPoint { x, y },
        size: NSSize {
            width: ancho,
            height: alto,
        },
    }
}

fn abrir(pedido: &Pedido) {
    // SAFETY: `atender` es lo primero de `main`: este es el hilo principal, el único que toca AppKit y WebKit
    // en este proceso. Los selectores y sus tipos son los de sus cabeceras. Los objetos creados con `alloc`
    // viven hasta que sale el proceso, a propósito.
    unsafe {
        let app: Id = msg_send![class!(NSApplication), sharedApplication];
        // Con ventana pero sin otro icono en el Dock; a ciegas, ni eso.
        let politica: isize = if pedido.a_ciegas { 2 } else { 1 };
        let _: BOOL = msg_send![app, setActivationPolicy: politica];
        let delegado: Id = msg_send![clase(), new];
        menu_de_edicion(app, delegado);

        let ajustes: Id = msg_send![class!(WKWebViewConfiguration), new];
        // Nada de esta web llega al disco: vive en la memoria de este proceso.
        let almacen: Id = msg_send![class!(WKWebsiteDataStore), nonPersistentDataStore];
        let _: () = msg_send![ajustes, setWebsiteDataStore: almacen];
        // Se dice quién es. Si una web no quiere que se entre desde aquí, no se le engaña.
        let _: () = msg_send![ajustes, setApplicationNameForUserAgent: texto("Undaload")];

        let vista: Id = msg_send![class!(WKWebView), alloc];
        let marco = recta(0.0, FRANJA, ANCHO, ALTO - FRANJA);
        let vista: Id = msg_send![vista, initWithFrame: marco, configuration: ajustes];
        let _: () = msg_send![vista, setNavigationDelegate: delegado];
        let _: () = msg_send![vista, setUIDelegate: delegado];
        // Crece con la ventana.
        let _: () = msg_send![vista, setAutoresizingMask: 2_usize | 16];

        let (mut ventana, mut rotulo): (Id, Id) = (ptr::null_mut(), ptr::null_mut());
        if !pedido.a_ciegas {
            (ventana, rotulo) = montar(vista, delegado);
            let _: () = msg_send![app, activateIgnoringOtherApps: YES];
        }
        PUESTO.set(Some(Puesto {
            vista,
            ventana,
            rotulo,
            a_ciegas: pedido.a_ciegas,
        }));
        decir_donde();

        let direccion: Id = msg_send![class!(NSURL), URLWithString: texto(&pedido.url)];
        if direccion.is_null() {
            contestar(&Respuesta::Dejado);
        }
        let peticion: Id = msg_send![class!(NSURLRequest), requestWithURL: direccion];
        let _: Id = msg_send![vista, loadRequest: peticion];
        let _: () = msg_send![app, run];
    }
}

/// La ventana con la web y su franja. Devuelve la ventana y el rótulo de dónde se está.
///
/// # Safety
/// En el hilo principal, con una vista y un delegado vivos.
unsafe fn montar(vista: Id, delegado: Id) -> (Id, Id) {
    let servidor = SERVIDOR.with(|s| s.borrow().clone());
    // SAFETY: lo mismo que en `abrir`, con los objetos que da quien llama.
    unsafe {
        let ventana: Id = msg_send![class!(NSWindow), alloc];
        // Con título, que se puede cerrar y cambiar de tamaño.
        let estilo: usize = 1 | 2 | 8;
        let ventana: Id = msg_send![
            ventana,
            initWithContentRect: recta(0.0, 0.0, ANCHO, ALTO),
            styleMask: estilo,
            backing: 2_usize,
            defer: NO_OBJC
        ];
        let _: () = msg_send![ventana, setReleasedWhenClosed: NO_OBJC];
        let _: () = msg_send![ventana, setTitle: texto(&undaload_idioma::tf!("Entrar en {servidor} · Undaload"))];
        let _: () = msg_send![ventana, setDelegate: delegado];
        let _: () = msg_send![ventana, setContentMinSize: NSSize { width: 420.0, height: 480.0 }];
        let contenido: Id = msg_send![ventana, contentView];
        let _: () = msg_send![contenido, addSubview: vista];

        let rotulo: Id = msg_send![class!(NSTextField), labelWithString: texto("")];
        let _: () = msg_send![rotulo, setFrame: recta(18.0, 21.0, ANCHO - 230.0, 18.0)];
        // Se estira a lo ancho y se queda abajo; si no cabe, se corta por el principio: lo que importa de una
        // dirección es el final del servidor.
        let _: () = msg_send![rotulo, setAutoresizingMask: 2_usize | 32];
        let _: () = msg_send![rotulo, setLineBreakMode: 3_usize];
        let _: () = msg_send![contenido, addSubview: rotulo];

        let boton: Id = msg_send![
            class!(NSButton),
            buttonWithTitle: texto("Ya he entrado (⌘↩)"),
            target: delegado,
            action: sel!(listo:)
        ];
        let _: () = msg_send![boton, setFrame: recta(ANCHO - 198.0, 14.0, 180.0, 32.0)];
        let _: () = msg_send![boton, setAutoresizingMask: 1_usize | 32];
        let _: () = msg_send![contenido, addSubview: boton];

        let _: () = msg_send![ventana, center];
        let _: () = msg_send![ventana, makeKeyAndOrderFront: ptr::null_mut::<AnyObject>()];
        (ventana, rotulo)
    }
}

/// Sin un menú de edición, ⌘V no pega: y una contraseña casi siempre se pega.
///
/// # Safety
/// En el hilo principal, con la aplicación compartida y un delegado vivo.
unsafe fn menu_de_edicion(app: Id, delegado: Id) {
    // SAFETY: lo mismo que en `abrir`.
    unsafe {
        let nuevo = |titulo: &str| -> Id {
            let menu: Id = msg_send![class!(NSMenu), alloc];
            msg_send![menu, initWithTitle: texto(titulo)]
        };
        let (barra, edicion) = (nuevo(""), nuevo(t!("Edición")));
        for (titulo, accion, tecla) in [
            (t!("Deshacer"), sel!(undo:), "z"),
            (t!("Cortar"), sel!(cut:), "x"),
            (t!("Copiar"), sel!(copy:), "c"),
            (t!("Pegar"), sel!(paste:), "v"),
            (t!("Seleccionar todo"), sel!(selectAll:), "a"),
            (t!("Cerrar"), sel!(performClose:), "w"),
        ] {
            let _: Id = msg_send![
                edicion,
                addItemWithTitle: texto(titulo),
                action: accion,
                keyEquivalent: texto(tecla)
            ];
        }
        // Con el teclado: el tabulador se queda en la web y puede no llegar al botón.
        let acabar: Id = msg_send![
            edicion,
            addItemWithTitle: texto("Ya he entrado"),
            action: sel!(listo:),
            keyEquivalent: texto("\r")
        ];
        let _: () = msg_send![acabar, setTarget: delegado];
        let hueco: Id = msg_send![class!(NSMenuItem), new];
        let _: () = msg_send![barra, addItem: hueco];
        let _: () = msg_send![barra, setSubmenu: edicion, forItem: hueco];
        let _: () = msg_send![app, setMainMenu: barra];
    }
}

/// Escribe en la franja en qué servidor se está: es lo que hay que mirar antes de poner una contraseña.
fn decir_donde() {
    let Some(p) = PUESTO.get().filter(|p| !p.rotulo.is_null()) else {
        return;
    };
    // SAFETY: hilo principal; la vista y el rótulo viven hasta que sale el proceso.
    unsafe {
        let direccion: Id = msg_send![p.vista, URL];
        let donde = if direccion.is_null() {
            String::new()
        } else {
            leer(msg_send![direccion, absoluteString])
        };
        let servidor =
            servidor_tal_cual(&donde).unwrap_or_else(|| SERVIDOR.with(|s| s.borrow().clone()));
        let dicho = if donde.starts_with("http://") {
            tf!("Estás en {servidor}, sin cifrar")
        } else {
            tf!("Estás en {servidor}")
        };
        let _: () = msg_send![p.rotulo, setStringValue: texto(&dicho)];
    }
}

/// Recoge las galletas del sitio y se las da a la app.
fn recoger() {
    let Some(p) = PUESTO.get() else { return };
    // SAFETY: hilo principal; WebKit copia el bloque y lo llama en este mismo hilo con un `NSArray` de
    // `NSHTTPCookie` que vive durante la llamada.
    unsafe {
        galletas_de(p.vista, |leidas| {
            let servidor = SERVIDOR.with(|s| s.borrow().clone());
            contestar(&match Sesion::de(&servidor, leidas) {
                Some(sesion) => Respuesta::Dentro(sesion),
                None => Respuesta::SinSesion,
            });
        });
    }
}

/// Todas las galletas del almacén de esa página.
///
/// # Safety
/// En el hilo principal y con un `WKWebView` vivo.
pub unsafe fn galletas_de(vista: *mut AnyObject, al_tenerlas: impl Fn(Vec<Galleta>) + 'static) {
    // SAFETY: lo garantiza quien llama. `WebKit` copia el bloque y lo llama en este mismo hilo con un `NSArray` de
    // `NSHTTPCookie` que vive durante la llamada.
    unsafe {
        let ajustes: Id = msg_send![vista, configuration];
        let almacen: Id = msg_send![ajustes, websiteDataStore];
        let galletas: Id = msg_send![almacen, httpCookieStore];
        let bloque = RcBlock::new(move |todas: Id| {
            let cuantas: usize = msg_send![todas, count];
            let leidas = (0..cuantas).map(|i| leer_galleta(msg_send![todas, objectAtIndex: i]));
            al_tenerlas(leidas.collect());
        });
        let _: () = msg_send![galletas, getAllCookies: &*bloque];
    }
}

/// # Safety
/// Con un `NSHTTPCookie` vivo.
unsafe fn leer_galleta(g: Id) -> Galleta {
    // SAFETY: son las propiedades públicas de `NSHTTPCookie`; solo la fecha puede ser nula.
    unsafe {
        let fecha: Id = msg_send![g, expiresDate];
        let caduca = (!fecha.is_null()).then(|| {
            let segundos: f64 = msg_send![fecha, timeIntervalSince1970];
            segundos as i64
        });
        let (segura, solo_http): (BOOL, BOOL) = (msg_send![g, isSecure], msg_send![g, isHTTPOnly]);
        Galleta {
            dominio: leer(msg_send![g, domain]),
            ruta: leer(msg_send![g, path]),
            nombre: leer(msg_send![g, name]),
            valor: leer(msg_send![g, value]),
            caduca,
            segura: segura != NO_OBJC,
            solo_http: solo_http != NO_OBJC,
        }
    }
}

// ------------------------------------------------------------------------------------------- el delegado

fn clase() -> &'static Class {
    static CLASE: OnceLock<&'static Class> = OnceLock::new();
    register_once(&CLASE, class!(NSObject), c"UndaloadCuentaDelegado", |c| {
        macro_rules! metodo {
            ($sel:expr, $f:expr, $firma:ty, $tipos:expr) => {
                // SAFETY: la función tiene la convención y los argumentos que dice su cadena de tipos, que son
                // los del protocolo que llama a ese selector.
                unsafe {
                    let f: $firma = $f;
                    let puesto = c.add_method($sel, std::mem::transmute::<$firma, Imp>(f), $tipos);
                    debug_assert!(puesto);
                }
            };
        }
        metodo!(
            sel!(listo:),
            al_pulsar,
            extern "C-unwind" fn(Id, Sel, Id),
            c"v@:@"
        );
        metodo!(
            sel!(windowWillClose:),
            al_cerrar,
            extern "C-unwind" fn(Id, Sel, Id),
            c"v@:@"
        );
        metodo!(
            sel!(webView:didCommitNavigation:),
            al_llegar,
            extern "C-unwind" fn(Id, Sel, Id, Id),
            c"v@:@@"
        );
        metodo!(
            sel!(webView:didFinishNavigation:),
            al_cargar,
            extern "C-unwind" fn(Id, Sel, Id, Id),
            c"v@:@@"
        );
        metodo!(
            sel!(webView:didFailProvisionalNavigation:withError:),
            al_fallar,
            extern "C-unwind" fn(Id, Sel, Id, Id, Id),
            c"v@:@@@"
        );
        metodo!(
            sel!(webView:decidePolicyForNavigationAction:decisionHandler:),
            al_ir,
            extern "C-unwind" fn(Id, Sel, Id, Id, *mut c_void),
            c"v@:@@@?"
        );
        metodo!(
            sel!(webView:createWebViewWithConfiguration:forNavigationAction:windowFeatures:),
            al_abrir_otra,
            extern "C-unwind" fn(Id, Sel, Id, Id, Id, Id) -> Id,
            c"@@:@@@@"
        );
    })
}

extern "C-unwind" fn al_pulsar(_: Id, _: Sel, _: Id) {
    recoger();
}

extern "C-unwind" fn al_cerrar(_: Id, _: Sel, _: Id) {
    contestar(&Respuesta::Dejado);
}

extern "C-unwind" fn al_llegar(_: Id, _: Sel, _: Id, _: Id) {
    decir_donde();
}

extern "C-unwind" fn al_cargar(_: Id, _: Sel, _: Id, _: Id) {
    decir_donde();
    if PUESTO.get().is_some_and(|p| p.a_ciegas) {
        recoger();
    }
}

extern "C-unwind" fn al_fallar(_: Id, _: Sel, _: Id, _: Id, _: Id) {
    match PUESTO.get() {
        Some(p) if p.a_ciegas || p.ventana.is_null() => contestar(&Respuesta::Dejado),
        Some(p) => {
            // SAFETY: hilo principal; el rótulo vive hasta que sale el proceso.
            let _: () = unsafe {
                msg_send![p.rotulo, setStringValue: texto(undaload_idioma::t!("No se ha podido abrir la página"))]
            };
        }
        None => {}
    }
}

/// Solo webs: ni archivos de este Mac ni otras apps.
extern "C-unwind" fn al_ir(_: Id, _: Sel, _: Id, accion: Id, decidir: *mut c_void) {
    // SAFETY: WebKit pasa una acción viva y un bloque `void (^)(WKNavigationActionPolicy)` que hay que llamar
    // una vez, antes de volver o después.
    unsafe {
        let direccion = adonde(accion);
        let vale = ["https://", "http://", "about:"]
            .iter()
            .any(|con| direccion.starts_with(con));
        let bloque = decidir.cast::<Block<dyn Fn(isize)>>();
        if let Some(bloque) = bloque.as_ref() {
            bloque.call((if vale { SI } else { NO },));
        }
    }
}

/// Lo que una web abriría en otra ventana («Entrar con Google») sigue en esta.
extern "C-unwind" fn al_abrir_otra(_: Id, _: Sel, vista: Id, _: Id, accion: Id, _: Id) -> Id {
    // SAFETY: WebKit pasa la vista y la acción vivas; devolver nulo es decir que no se abre otra.
    unsafe {
        let peticion: Id = msg_send![accion, request];
        let _: Id = msg_send![vista, loadRequest: peticion];
    }
    ptr::null_mut()
}

/// # Safety
/// Con un `WKNavigationAction` vivo.
unsafe fn adonde(accion: Id) -> String {
    // SAFETY: son propiedades públicas de `WKNavigationAction` y `NSURLRequest`; la dirección puede ser nula.
    unsafe {
        let peticion: Id = msg_send![accion, request];
        let direccion: Id = msg_send![peticion, URL];
        if direccion.is_null() {
            return String::new();
        }
        leer(msg_send![direccion, absoluteString])
    }
}
