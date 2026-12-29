//! A quien WebKit le pregunta y le cuenta. Uno para todas las páginas: cada una se reconoce por su vista.

use std::ffi::c_void;
use std::path::PathBuf;
use std::ptr;
use std::sync::OnceLock;
use std::time::Instant;

use rune_objc::block::{Block, RcBlock};
use rune_objc::class_builder::register_once;
use rune_objc::runtime::{AnyObject, BOOL, Class, Imp, NO, Sel, YES};
use rune_objc::{class, msg_send, sel};
use undaload_sources::veto::enlace_vetado;

use super::objc::{Id, a_archivo, a_url, leer, leer_url, texto};
use super::{Bajando, DENTRO, Espera, Fallo, Pregunta, Puesta, Pulsado, Sesion, Suceso};
use crate::direccion;

/// Lo que se mira de una vista: lo que cambia sin que nadie navegue.
pub(super) const SE_MIRA: [&str; 7] = [
    "URL",
    "title",
    "loading",
    "estimatedProgress",
    "canGoBack",
    "canGoForward",
    "hasOnlySecureContent",
];

/// Con lo que contestan las webs que no dejan entrar a quien va por Tor: prohibido, no admisible, demasiadas preguntas desde
/// esa salida, y no por razones legales.
const NO_DEJAN: [u16; 4] = [403, 406, 429, 451];

/// `WKNavigationActionPolicy` y `WKNavigationResponsePolicy` valen lo mismo.
const NO_IR: isize = 0;
const IR: isize = 1;
const BAJAR: isize = 2;
/// `NSEventModifierFlagCommand`.
const ORDEN: usize = 1 << 20;
/// `NSEventModifierFlagOption`.
const OPCION: usize = 1 << 19;
/// El botón de en medio.
const EN_MEDIO: isize = 4;

/// Qué pide quien pulsa un enlace.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Pide {
    Ir,
    /// Con ⌘ o con el botón de en medio, otra pestaña.
    Aparte,
    /// Con ⌥, descargarlo, como en Safari.
    Bajarlo,
}

fn que_pide(teclas: usize, boton: isize) -> Pide {
    if teclas & ORDEN != 0 || boton == EN_MEDIO {
        Pide::Aparte
    } else if teclas & OPCION != 0 {
        Pide::Bajarlo
    } else {
        Pide::Ir
    }
}

macro_rules! metodo {
    ($c:expr, $sel:expr, $f:expr, $firma:ty, $tipos:expr) => {
        // SAFETY: la función tiene la convención y los argumentos que dice su cadena de tipos, que son los del
        // protocolo que llama a ese selector.
        unsafe {
            let f: $firma = $f;
            let puesto = $c.add_method($sel, std::mem::transmute::<$firma, Imp>(f), $tipos);
            debug_assert!(puesto);
        }
    };
}

type Uno = extern "C-unwind" fn(Id, Sel, Id);
type Dos = extern "C-unwind" fn(Id, Sel, Id, Id);
type Tres = extern "C-unwind" fn(Id, Sel, Id, Id, Id);
type Cuatro = extern "C-unwind" fn(Id, Sel, Id, Id, Id, *mut c_void);
type Decide = extern "C-unwind" fn(Id, Sel, Id, Id, *mut c_void);
type Escribe = extern "C-unwind" fn(Id, Sel, Id, Id, Id, Id, *mut c_void);

pub(super) fn clase() -> &'static Class {
    static CLASE: OnceLock<&'static Class> = OnceLock::new();
    register_once(&CLASE, class!(NSObject), c"UndaloadNavegaDelegado", |c| {
        metodo!(
            c,
            sel!(webView:decidePolicyForNavigationAction:preferences:decisionHandler:),
            al_ir,
            Cuatro,
            c"v@:@@@@?"
        );
        metodo!(
            c,
            sel!(webView:decidePolicyForNavigationResponse:decisionHandler:),
            al_contestar,
            Decide,
            c"v@:@@@?"
        );
        metodo!(
            c,
            sel!(webView:didCommitNavigation:),
            al_llegar,
            Dos,
            c"v@:@@"
        );
        metodo!(
            c,
            sel!(webView:didFinishNavigation:),
            al_terminar,
            Dos,
            c"v@:@@"
        );
        metodo!(
            c,
            sel!(webView:didFailProvisionalNavigation:withError:),
            al_fallar,
            Tres,
            c"v@:@@@"
        );
        metodo!(
            c,
            sel!(webViewWebContentProcessDidTerminate:),
            al_caerse,
            Uno,
            c"v@:@"
        );
        metodo!(
            c,
            sel!(webView:navigationAction:didBecomeDownload:),
            al_bajar,
            Tres,
            c"v@:@@@"
        );
        metodo!(
            c,
            sel!(webView:navigationResponse:didBecomeDownload:),
            al_bajar,
            Tres,
            c"v@:@@@"
        );
        metodo!(
            c,
            sel!(download:decideDestinationUsingResponse:suggestedFilename:completionHandler:),
            donde_dejarlo,
            Cuatro,
            c"v@:@@@@?"
        );
        metodo!(
            c,
            sel!(webView:didReceiveAuthenticationChallenge:completionHandler:),
            pide_entrar,
            Decide,
            c"v@:@@@?"
        );
        metodo!(c, sel!(downloadDidFinish:), bajado, Uno, c"v@:@");
        metodo!(
            c,
            sel!(download:didFailWithError:resumeData:),
            no_bajado,
            Tres,
            c"v@:@@@"
        );
        metodo!(
            c,
            sel!(webView:createWebViewWithConfiguration:forNavigationAction:windowFeatures:),
            al_abrir_otra,
            extern "C-unwind" fn(Id, Sel, Id, Id, Id, Id) -> Id,
            c"@@:@@@@"
        );
        metodo!(c, sel!(webViewDidClose:), al_cerrarse, Uno, c"v@:@");
        metodo!(
            c,
            sel!(webView:runJavaScriptAlertPanelWithMessage:initiatedByFrame:completionHandler:),
            avisa,
            Cuatro,
            c"v@:@@@@?"
        );
        metodo!(
            c,
            sel!(webView:runJavaScriptConfirmPanelWithMessage:initiatedByFrame:completionHandler:),
            confirma,
            Cuatro,
            c"v@:@@@@?"
        );
        metodo!(
            c,
            sel!(webView:runJavaScriptTextInputPanelWithPrompt:defaultText:initiatedByFrame:completionHandler:),
            pide,
            Escribe,
            c"v@:@@@@@?"
        );
        metodo!(
            c,
            sel!(webView:runOpenPanelWithParameters:initiatedByFrame:completionHandler:),
            elige_archivos,
            Cuatro,
            c"v@:@@@@?"
        );
        metodo!(
            c,
            sel!(webView:requestMediaCapturePermissionForOrigin:initiatedByFrame:type:decisionHandler:),
            ni_camara_ni_microfono,
            extern "C-unwind" fn(Id, Sel, Id, Id, Id, isize, *mut c_void),
            c"v@:@@@q@?"
        );
        metodo!(
            c,
            sel!(userContentController:didReceiveScriptMessage:),
            al_contar,
            Dos,
            c"v@:@@"
        );
        // No es pública: si deja de llegar, `Pagina::probar` lo nota y da por hecho que la página quiso hablar.
        metodo!(
            c,
            sel!(_webView:contentRuleListWithIdentifier:performedAction:forURL:),
            al_cumplir_una_regla,
            extern "C-unwind" fn(Id, Sel, Id, Id, Id, Id),
            c"v@:@@@@"
        );
        metodo!(
            c,
            sel!(observeValueForKeyPath:ofObject:change:context:),
            al_cambiar,
            extern "C-unwind" fn(Id, Sel, Id, Id, Id, *mut c_void),
            c"v@:@@@^v"
        );
    })
}

/// Un `WKWebView` con lo nuestro en el menú del botón derecho.
pub(super) fn clase_de_vista() -> &'static Class {
    static CLASE: OnceLock<&'static Class> = OnceLock::new();
    register_once(&CLASE, class!(WKWebView), c"UndaloadNavegaVista", |c| {
        metodo!(
            c,
            sel!(willOpenMenu:withEvent:),
            al_abrir_el_menu,
            Dos,
            c"v@:@@"
        );
        metodo!(c, sel!(undaloadAbrirAparte:), abrir_aparte, Uno, c"v@:@");
        metodo!(c, sel!(undaloadBajarEnlace:), bajar_enlace, Uno, c"v@:@");
        metodo!(c, sel!(undaloadBajarMedio:), bajar_medio, Uno, c"v@:@");
    })
}

fn contar(vista: Id, suceso: Suceso) {
    DENTRO.with(|d| {
        if let Some(p) = d.puesta(vista) {
            d.contar(p.cual, suceso);
        }
    });
}

/// Llama a un bloque que WebKit exige que se llame una vez.
///
/// # Safety
/// `bloque` es un bloque vivo con esos argumentos.
unsafe fn decidir(bloque: *mut c_void, que: isize) {
    // SAFETY: lo garantiza quien llama.
    if let Some(b) = unsafe { bloque.cast::<Block<dyn Fn(isize)>>().as_ref() } {
        b.call((que,));
    }
}

/// Se queda con un bloque para llamarlo después.
///
/// # Safety
/// `bloque` es nulo o un bloque vivo de ese tipo.
unsafe fn guardar<F: ?Sized>(bloque: *mut c_void) -> Option<RcBlock<F>>
where
    Block<F>: Sized,
{
    // SAFETY: lo garantiza quien llama.
    unsafe { bloque.cast::<Block<F>>().as_ref() }.map(Block::copy)
}

// -------------------------------------------------------------------------------------------- navegar

extern "C-unwind" fn al_ir(_: Id, _: Sel, vista: Id, accion: Id, gustos: Id, decide: *mut c_void) {
    let mut politica = que_se_hace(vista, accion);
    // SAFETY: WebKit pasa unas preferencias vivas y un bloque `(WKNavigationActionPolicy, WKWebpagePreferences)`
    // que hay que llamar una vez.
    unsafe {
        if DENTRO.with(|d| d.aislar.get() || d.por_tor()) {
            let _: () = msg_send![gustos, setLockdownModeEnabled: YES];
        }
        // Volver a mandar un formulario es otro pedido u otro mensaje, y WebKit lo hace sin avisar: al recargar y al
        // volver atrás. `WKNavigationTypeFormResubmitted`.
        let clase: isize = msg_send![accion, navigationType];
        if clase == 4
            && politica == IR
            && let Some(p) = DENTRO.with(|d| d.puesta(vista))
        {
            if !p.es_de_la_persona() {
                contar(vista, Suceso::NoReenvia);
                politica = NO_IR;
            } else if let Some(decide) = guardar::<dyn Fn(isize, Id)>(decide) {
                let gustos: Id = msg_send![gustos, retain];
                let de = direccion::sitio(&esta(vista)).unwrap_or_default();
                return preguntar(&p, Espera::Reenvia(decide, gustos), Pregunta::Reenvia, de);
            }
        }
        if let Some(b) = decide.cast::<Block<dyn Fn(isize, Id)>>().as_ref() {
            b.call((politica, gustos));
        }
    }
}

fn que_se_hace(vista: Id, accion: Id) -> isize {
    let Some(p) = DENTRO.with(|d| d.puesta(vista)) else {
        return NO_IR;
    };
    // SAFETY: WebKit pasa una acción viva; son sus propiedades públicas. El marco de destino falta si lo que se
    // pide es otra ventana. `_isUserInitiated` y `_isRedirect` no son públicas y se comprueban.
    let (url, de_pagina, otra, enlace, baja, pide, metodo, quiso, sigue) = unsafe {
        let peticion: Id = msg_send![accion, request];
        let destino: Id = msg_send![accion, targetFrame];
        let principal: BOOL = if destino.is_null() {
            NO
        } else {
            msg_send![destino, isMainFrame]
        };
        let clase: isize = msg_send![accion, navigationType];
        let baja: BOOL = msg_send![accion, shouldPerformDownload];
        let teclas: usize = msg_send![accion, modifierFlags];
        let boton: isize = msg_send![accion, buttonNumber];
        let sabe: BOOL = msg_send![accion, respondsToSelector: sel!(_isUserInitiated)];
        let quiso: BOOL = if sabe == NO {
            NO
        } else {
            msg_send![accion, _isUserInitiated]
        };
        let sabe: BOOL = msg_send![accion, respondsToSelector: sel!(_isRedirect)];
        let sigue: BOOL = if sabe == NO {
            NO
        } else {
            msg_send![accion, _isRedirect]
        };
        (
            leer_url(msg_send![peticion, URL]),
            principal != NO,
            destino.is_null(),
            clase == 0,
            baja != NO,
            que_pide(teclas, boton),
            leer(msg_send![peticion, HTTPMethod]),
            quiso != NO || clase == 0,
            sigue != NO,
        )
    };
    // Lo que manda el servidor a otra parte sigue siendo de quien lo pidió.
    if de_pagina && !sigue {
        p.va_a_lo_pedido.set(p.pedida.take());
    }
    if de_pagina {
        p.adonde.replace(url.clone());
    }
    // Probando un mando, ni la página, ni sus marcos, ni una ventana van a ninguna parte.
    if p.callada.get() && !url.starts_with("about:") {
        p.quiso.set(true);
        return NO_IR;
    }
    if p.sesion == Sesion::Router {
        // Ni descargas, ni otras ventanas con la orden pulsada, ni pasar a cifrado: ir por él, y nada más.
        let vale = url.starts_with("about:") || es_del_router(&url);
        return if vale && !baja { IR } else { NO_IR };
    }
    // La vuelta de una web en la que se ha entrado: es para la app, y lleva un código que solo vale con lo que ella sabe.
    let es_la_vuelta = |v: &mut String| url.split(['?', '#']).next() == Some(v.as_str());
    if de_pagina && p.donde_vuelve.borrow_mut().take_if(es_la_vuelta).is_some() {
        contar(vista, Suceso::Vuelve(url));
        return NO_IR;
    }
    // A este Mac WebKit va derecho, sin pasar por el intermediario, que es quien dice que no.
    if url::Url::parse(&url).is_ok_and(|u| direccion::se_salta_el_camino(&u)) {
        return NO_IR;
    }
    // Ni la página, ni lo que lleve dentro, ni bajarlo.
    if enlace_vetado(&url) {
        return NO_IR;
    }
    // Mientras la rellena el asistente, un enlace que se pulse ella sola no lo ha pulsado nadie.
    let quiso = quiso && p.es_de_la_persona();
    if direccion::es_de_bajar(&url) {
        // Una web no puede abrir cuadros en Undaload por su cuenta.
        if quiso {
            contar(vista, Suceso::Bajar(url));
        }
        return NO_IR;
    }
    // Un enlace que sale de la plataforma se abre sin su sesión. Lo que la propia web manda a otra parte sigue donde está:
    // así es como se entra en ella con la cuenta de otra, y allí sus galletas no llegan.
    if (de_pagina || otra) && enlace && !baja && sale_de_su_plataforma(p.sesion, &esta(vista), &url)
    {
        if p.es_de_la_persona() {
            abrir_con(vista, Sesion::Anonima, &url, true);
        }
        return NO_IR;
    }
    let esquema = url.split(':').next().unwrap_or_default();
    match esquema {
        "https" | "http" => {}
        "about" => return IR,
        // Lo que se ha hecho la propia página: dentro de ella sí, en su lugar no, que ahí se haría pasar por otra.
        "blob" | "data" if baja => return BAJAR,
        "blob" | "data" if !de_pagina => return IR,
        "mailto" if enlace && p.es_de_la_persona() => {
            // SAFETY: con una dirección viva; la abre macOS en la app de correo de la persona.
            unsafe {
                let mac: Id = msg_send![class!(NSWorkspace), sharedWorkspace];
                let _: BOOL = msg_send![mac, openURL: a_url(&url)];
            }
            return NO_IR;
        }
        _ => return NO_IR,
    }
    if pide == Pide::Bajarlo && enlace && p.es_de_la_persona() {
        contar(vista, Suceso::Bajar(url));
        return NO_IR;
    }
    // Una que va por la conexión de la persona es para esa web y nada más: a otra se va por Tor.
    let sale_de_la_suya = || {
        let aqui = esta(vista);
        matches!(p.sesion, Sesion::PorMiConexion(_))
            && !aqui.is_empty()
            && aqui != "about:blank"
            && !direccion::misma_web(&aqui, &url)
    };
    let de_otro_camino = || DENTRO.with(|d| d.es_de_antes(&p)) || sale_de_la_suya();
    // Una ventana que abre otra se hace con su misma sesión: de una de antes no sale ninguna.
    if otra && de_otro_camino() {
        if quiso {
            contar(vista, Suceso::Releva(url));
        }
        return NO_IR;
    }
    if pide == Pide::Aparte && enlace && !otra && p.es_de_la_persona() {
        abrir(vista, &url, false);
        return NO_IR;
    }
    if !de_pagina {
        return if baja { BAJAR } else { IR };
    }
    p.manda_datos.set(metodo != "GET");
    if de_otro_camino() {
        contar(
            vista,
            if metodo == "GET" {
                Suceso::Releva(url)
            } else {
                Suceso::NoManda
            },
        );
        return NO_IR;
    }
    if esquema == "http" && !se_deja_sin_cifrar(&url) {
        let Ok(suya) = url::Url::parse(&url) else {
            return NO_IR;
        };
        p.cifrada_por_nosotros.set(true);
        p.pedida.set(p.va_a_lo_pedido.get());
        let cifrada: String = direccion::cifrada(suya).into();
        // SAFETY: hilo principal, con una vista viva.
        unsafe {
            let peticion: Id = msg_send![class!(NSURLRequest), requestWithURL: a_url(&cifrada)];
            let _: Id = msg_send![vista, loadRequest: peticion];
        }
        return NO_IR;
    }
    if baja {
        return BAJAR;
    }
    DENTRO.with(|d| d.acomodar(&p, &url));
    IR
}

fn es_del_router(url: &str) -> bool {
    let Ok(u) = url::Url::parse(url) else {
        return false;
    };
    matches!(u.scheme(), "http" | "https")
        && u.host_str()
            .is_some_and(|h| DENTRO.with(|d| d.router.borrow().iter().any(|s| s == h)))
}

/// Un servidor pide usuario y clave antes de dar la página. Solo se atiende al router, y la escribe la persona; a los
/// demás, al intermediario y a los certificados se les da el trato de siempre.
extern "C-unwind" fn pide_entrar(_: Id, _: Sel, vista: Id, reto: Id, fin: *mut c_void) {
    /// `NSURLSessionAuthChallengePerformDefaultHandling`.
    const COMO_SIEMPRE: isize = 1;
    // SAFETY: WebKit pasa un reto vivo y un bloque `(NSURLSessionAuthChallengeDisposition, NSURLCredential?)` que hay
    // que llamar una vez, ahora o después.
    let (clase, servidor, de_paso, veces, fin) = unsafe {
        let sitio: Id = msg_send![reto, protectionSpace];
        let de_paso: BOOL = msg_send![sitio, isProxy];
        let veces: isize = msg_send![reto, previousFailureCount];
        (
            leer(msg_send![sitio, authenticationMethod]),
            leer(msg_send![sitio, host]),
            de_paso != NO,
            veces,
            guardar::<dyn Fn(isize, Id)>(fin),
        )
    };
    let Some(fin) = fin else { return };
    let suya = DENTRO.with(|d| {
        d.puesta(vista)
            .filter(|p| p.sesion == Sesion::Router && d.router.borrow().contains(&servidor))
    });
    let la_escribe = matches!(
        clase.as_str(),
        "NSURLAuthenticationMethodDefault"
            | "NSURLAuthenticationMethodHTTPBasic"
            | "NSURLAuthenticationMethodHTTPDigest"
    );
    match suya {
        Some(p) if la_escribe && !de_paso => {
            let otra_vez = veces > 0;
            preguntar(
                &p,
                Espera::Entrar(fin),
                Pregunta::Entrar { otra_vez },
                servidor,
            );
        }
        _ => fin.call((COMO_SIEMPRE, ptr::null_mut())),
    }
}

fn se_deja_sin_cifrar(url: &str) -> bool {
    let Ok(u) = url::Url::parse(url) else {
        return false;
    };
    direccion::es_de_tor(&u)
        || u.host_str()
            .is_some_and(|h| DENTRO.with(|d| d.sin_cifrar.borrow().contains(h)))
}

/// Abre una dirección en otra página de la misma sesión.
fn abrir(vista: Id, url: &str, delante: bool) {
    if let Some(p) = DENTRO.with(|d| d.puesta(vista)) {
        let sale = matches!(p.sesion, Sesion::PorMiConexion(_))
            && !direccion::misma_web(&esta(vista), url);
        let sesion = if sale { Sesion::Guardada } else { p.sesion };
        abrir_con(vista, sesion, url, delante);
    }
}

fn abrir_con(vista: Id, sesion: Sesion, url: &str, delante: bool) {
    DENTRO.with(|d| {
        let Some(p) = d.puesta(vista) else { return };
        let Some((cual, nueva)) = d.nueva(sesion, None) else {
            return;
        };
        d.sueltas.borrow_mut().insert(cual, nueva);
        if let Some(suya) = d.puesta(nueva) {
            suya.pedida.set(true);
        }
        // SAFETY: hilo principal, con la vista recién hecha.
        unsafe {
            let peticion: Id = msg_send![class!(NSURLRequest), requestWithURL: a_url(url)];
            let _: Id = msg_send![nueva, loadRequest: peticion];
        }
        d.contar(p.cual, Suceso::Abre { cual, delante });
    });
}

/// En qué dirección está una página: la de lo que se ve, y no adonde va.
fn esta(vista: Id) -> String {
    // SAFETY: hilo principal, con una vista viva. `_committedURL` no es pública y se comprueba.
    unsafe {
        let sabe: BOOL = msg_send![vista, respondsToSelector: sel!(_committedURL)];
        if sabe == NO {
            leer_url(msg_send![vista, URL])
        } else {
            leer_url(msg_send![vista, _committedURL])
        }
    }
}

/// La dirección que se enseña. Una página puede mandar a otra web que no conteste nunca y quedarse a la vista con el
/// nombre de esa: hasta que llega, se enseña la suya. Si lo ha pedido la persona, adonde va.
pub(super) fn que_ensena(vista: Id) -> String {
    // SAFETY: hilo principal, con una vista viva.
    let va = unsafe { leer_url(msg_send![vista, URL]) };
    let esta = esta(vista);
    let Some(p) = DENTRO.with(|d| d.puesta(vista)) else {
        return va;
    };
    if p.va_a_lo_pedido.get()
        || esta.is_empty()
        || direccion::de_origen(&esta).is_some_and(|o| direccion::de_origen(&va) == Some(o))
    {
        va
    } else {
        esta
    }
}

/// El origen de un marco, dicho por WebKit; vacío si no hay marco.
///
/// # Safety
/// En el hilo principal, con un `WKFrameInfo` vivo o nulo.
unsafe fn origen_del_marco(quien: Id) -> String {
    // SAFETY: lo garantiza quien llama; a un nulo no se le manda nada.
    unsafe {
        if quien.is_null() {
            return String::new();
        }
        let suyo: Id = msg_send![quien, securityOrigin];
        let puerto: isize = msg_send![suyo, port];
        let esquema = leer(msg_send![suyo, protocol]);
        let servidor = leer(msg_send![suyo, host]);
        if puerto > 0 {
            format!("{esquema}://{servidor}:{puerto}")
        } else {
            format!("{esquema}://{servidor}")
        }
    }
}

fn sale_de_su_plataforma(sesion: Sesion, desde: &str, url: &str) -> bool {
    let de_la_red = url.starts_with("https://") || url.starts_with("http://");
    matches!(sesion, Sesion::Plataforma(suya) if de_la_red && suya.admite(desde) && !suya.admite(url))
}

extern "C-unwind" fn al_contestar(_: Id, _: Sel, vista: Id, respuesta: Id, decide: *mut c_void) {
    // SAFETY: WebKit pasa una respuesta viva y un bloque `(WKNavigationResponsePolicy)` que hay que llamar una
    // vez, ahora o después. La cabecera solo se pide si la respuesta es de HTTP.
    unsafe {
        let se_ve: BOOL = msg_send![respuesta, canShowMIMEType];
        let suya: Id = msg_send![respuesta, response];
        let de_http: BOOL = msg_send![suya, isKindOfClass: class!(NSHTTPURLResponse)];
        let de_pagina: BOOL = msg_send![respuesta, isForMainFrame];
        if de_http != NO && de_pagina != NO {
            let codigo: isize = msg_send![suya, statusCode];
            let por_tor = DENTRO.with(|d| {
                let suya = d.puesta(vista);
                d.por_tor()
                    && suya.is_some_and(|p| {
                        !p.relevada && !matches!(p.sesion, Sesion::PorMiConexion(_))
                    })
            });
            if let Ok(codigo) = u16::try_from(codigo)
                && por_tor
                && NO_DEJAN.contains(&codigo)
            {
                contar(vista, Suceso::Rechaza(codigo));
            }
        }
        let como = if de_http == NO {
            String::new()
        } else {
            leer(msg_send![suya, valueForHTTPHeaderField: texto("Content-Disposition")])
        };
        let suelto = como
            .trim_start()
            .to_ascii_lowercase()
            .starts_with("attachment");
        if se_ve != NO && !suelto {
            return decidir(decide, IR);
        }
        let url = leer_url(msg_send![suya, URL]);
        let Some(p) = DENTRO
            .with(|d| d.puesta(vista))
            .filter(|p| p.sesion != Sesion::Router)
        else {
            return decidir(decide, NO_IR);
        };
        // Por Tor lo baja el navegador, por la salida con la que ya se ha entrado. Y lo que ha pedido un formulario no se
        // puede pedir otra vez.
        if !url.starts_with("https://") || p.manda_datos.get() || DENTRO.with(|d| d.por_tor()) {
            return decidir(decide, BAJAR);
        }
        let Some(decide) = guardar::<dyn Fn(isize)>(decide) else {
            return;
        };
        let servidor = url::Url::parse(&url)
            .ok()
            .and_then(|u| u.host_str().map(str::to_owned))
            .unwrap_or_default();
        let ajustes: Id = msg_send![vista, configuration];
        let almacen: Id = msg_send![ajustes, websiteDataStore];
        let galletas: Id = msg_send![almacen, httpCookieStore];
        let cual = p.cual;
        let al_tenerlas = RcBlock::new(move |todas: Id| {
            let cuantas: usize = msg_send![todas, count];
            let con_sesion = (0..cuantas).any(|i| {
                let una: Id = msg_send![todas, objectAtIndex: i];
                let suyo = leer(msg_send![una, domain]);
                let suyo = suyo.trim_start_matches('.');
                servidor == suyo || servidor.ends_with(&format!(".{suyo}"))
            });
            if con_sesion {
                // Solo lo da a quien ha entrado: lo baja el navegador y después lo analiza Undaload.
                decide.call((BAJAR,));
            } else {
                decide.call((NO_IR,));
                DENTRO.with(|d| d.contar(cual, Suceso::Bajar(url.clone())));
            }
        });
        let _: () = msg_send![galletas, getAllCookies: &*al_tenerlas];
    }
}

/// Una regla ha parado algo o ha avisado.
extern "C-unwind" fn al_cumplir_una_regla(_: Id, _: Sel, vista: Id, lista: Id, _: Id, url: Id) {
    let Some(p) = DENTRO.with(|d| d.puesta(vista)) else {
        return;
    };
    // SAFETY: WebKit pasa el nombre de la lista y la dirección, vivos.
    let lista = unsafe { leer(lista) };
    if p.callada.get() && lista.starts_with(super::SIN_HABLAR) {
        // SAFETY: lo mismo.
        if unsafe { leer_url(url) } == super::DE_PRUEBA {
            p.vigilada.set(true);
        } else {
            p.quiso.set(true);
        }
    }
}

extern "C-unwind" fn al_llegar(_: Id, _: Sel, vista: Id, _: Id) {
    DENTRO.with(|d| {
        if let Some(p) = d.puesta(vista) {
            p.vuelta.set(d.otra_vuelta());
            p.va_a_lo_pedido.set(false);
            p.sin_marcos();
            p.cifrada_por_nosotros.set(false);
            d.contar(p.cual, Suceso::Llega);
        }
    });
}

extern "C-unwind" fn al_terminar(_: Id, _: Sel, vista: Id, _: Id) {
    contar(vista, Suceso::Lista);
}

extern "C-unwind" fn al_fallar(_: Id, _: Sel, vista: Id, _: Id, error: Id) {
    let Some(p) = DENTRO.with(|d| d.puesta(vista)) else {
        return;
    };
    // SAFETY: WebKit pasa un `NSError` vivo.
    let (codigo, de) = unsafe {
        let codigo: isize = msg_send![error, code];
        (codigo, leer(msg_send![error, domain]))
    };
    let fallo = match (de.as_str(), codigo) {
        // La ha cortado otra cosa que ya se está abriendo, o se ha convertido en una descarga.
        ("WebKitErrorDomain", _) | ("NSURLErrorDomain", -999) => return,
        ("NSURLErrorDomain", -1009) => Fallo::SinRed,
        _ if p.cifrada_por_nosotros.get() => Fallo::SinCifrar,
        ("NSURLErrorDomain", -1206..=-1200) => Fallo::Certificado,
        _ => Fallo::NoContesta,
    };
    p.cifrada_por_nosotros.set(false);
    contar(vista, Suceso::Falla(fallo, p.adonde.borrow().clone()));
}

extern "C-unwind" fn al_caerse(_: Id, _: Sel, vista: Id) {
    contar(vista, Suceso::Caida);
}

extern "C-unwind" fn al_cambiar(_: Id, _: Sel, _: Id, vista: Id, _: Id, _: *mut c_void) {
    contar(vista, Suceso::Cambia);
}

// ---------------------------------------------------------------------------------------------- bajar

extern "C-unwind" fn al_bajar(yo: Id, _: Sel, vista: Id, _: Id, descarga: Id) {
    let Some(cual) = DENTRO.with(|d| d.puesta(vista)).map(|p| p.cual) else {
        // Nadie va a decir dónde se deja: se corta.
        // SAFETY: WebKit pasa una descarga viva.
        unsafe {
            let _: () = msg_send![descarga, cancel: ptr::null_mut::<AnyObject>()];
        }
        return;
    };
    // SAFETY: WebKit pasa una descarga viva; se retiene hasta que acaba, que es cuando se suelta.
    unsafe {
        let _: Id = msg_send![descarga, retain];
        let _: () = msg_send![descarga, setDelegate: yo];
    }
    DENTRO.with(|d| {
        d.bajando.borrow_mut().insert(
            descarga as usize,
            Bajando {
                cual,
                empezo: Instant::now(),
                ruta: PathBuf::new(),
                nombre: String::new(),
                desde: esta(vista),
            },
        );
    });
}

extern "C-unwind" fn donde_dejarlo(
    _: Id,
    _: Sel,
    descarga: Id,
    respuesta: Id,
    sugerido: Id,
    decide: *mut c_void,
) {
    // SAFETY: WebKit pasa una respuesta y un nombre vivos y un bloque `(NSURL?)` que hay que llamar una vez, ahora o
    // después.
    let (nombre, da, decide) = unsafe {
        let da = leer_url(msg_send![respuesta, URL]);
        (leer(sugerido), da, guardar::<dyn Fn(Id)>(decide))
    };
    let Some(decide) = decide else { return };
    let nombre = nombre_limpio(&nombre);
    let puesta = DENTRO.with(|d| {
        let mut bajando = d.bajando.borrow_mut();
        let suya = bajando.get_mut(&(descarga as usize))?;
        // En una carpeta propia: el nombre lo pone la web, y WebKit no pisa lo que ya exista.
        let carpeta =
            d.espera
                .borrow()
                .join(format!("{}-{:x}", std::process::id(), descarga as usize));
        std::fs::create_dir_all(&carpeta).ok()?;
        suya.ruta = carpeta.join(&nombre);
        suya.nombre.clone_from(&nombre);
        let puesta = d
            .puestas
            .borrow()
            .values()
            .find(|p| p.cual == suya.cual)
            .cloned()?;
        // Lo que se ha hecho la propia página no viene de ningún servidor: es de ella.
        let de = direccion::sitio(&da).or_else(|| direccion::sitio(&suya.desde));
        Some((puesta, suya.ruta.clone(), de.unwrap_or_default()))
    });
    let Some((p, ruta, de)) = puesta else {
        return decide.call((ptr::null_mut(),));
    };
    preguntar(
        &p,
        Espera::Guarda(decide, ruta),
        Pregunta::Guarda(nombre),
        de,
    );
}

/// El nombre que propone una web, sin carpetas ni nada que lo esconda.
fn nombre_limpio(nombre: &str) -> String {
    /// Lo que cabe en el disco es 255.
    const BYTES: usize = 240;
    const LETRAS: usize = 180;
    let limpio: String = nombre
        .chars()
        .map(|c| {
            if c.is_control() || matches!(c, '/' | ':' | '\\') {
                '-'
            } else {
                c
            }
        })
        // Los signos que dan la vuelta al texto hacen pasar «gpj.exe» por «exe.jpg»; los que no se ven, no se ven.
        .filter(|c| !undaload_sources::texto::no_ocupa(*c))
        .collect();
    // Un montón de huecos empuja lo que es de verdad fuera de la vista.
    let junto = limpio.split_whitespace().collect::<Vec<_>>().join(" ");
    let limpio = junto.trim_start_matches('.').trim();
    if limpio.is_empty() {
        return "archivo".to_owned();
    }
    // Al acortarlo se queda lo que dice qué es.
    let (suyo, clase) = limpio
        .rsplit_once('.')
        .filter(|(_, clase)| clase.chars().count() <= 16)
        .map_or((limpio, String::new()), |(suyo, clase)| {
            (suyo, format!(".{clase}"))
        });
    let mut bytes = clase.len();
    let suyo: String = suyo
        .chars()
        .take(LETRAS - clase.chars().count())
        .take_while(|c| {
            bytes += c.len_utf8();
            bytes <= BYTES
        })
        .collect();
    format!("{}{clase}", suyo.trim_end())
}

/// Lo que se sabe de una descarga que ya no sigue.
fn soltar(descarga: Id) -> Option<Bajando> {
    let suyo = DENTRO.with(|d| d.bajando.borrow_mut().remove(&(descarga as usize)))?;
    // SAFETY: se retuvo en `al_bajar` y WebKit ya no avisa más de ella.
    let _: () = unsafe { msg_send![descarga, release] };
    Some(suyo)
}

extern "C-unwind" fn bajado(_: Id, _: Sel, descarga: Id) {
    if let Some(Bajando {
        cual,
        empezo,
        ruta,
        nombre,
        ..
    }) = soltar(descarga)
    {
        let hace = empezo.elapsed();
        DENTRO.with(|d| d.contar(cual, Suceso::Archivo { ruta, nombre, hace }));
    }
}

extern "C-unwind" fn no_bajado(_: Id, _: Sel, descarga: Id, _: Id, _: Id) {
    if let Some(Bajando {
        cual, ruta, nombre, ..
    }) = soltar(descarga)
    {
        if let Some(carpeta) = ruta.parent().filter(|c| !c.as_os_str().is_empty()) {
            let _ = std::fs::remove_dir_all(carpeta);
        }
        // Sin nombre es que la persona dijo que no antes de empezar.
        if !nombre.is_empty() {
            DENTRO.with(|d| d.contar(cual, Suceso::ArchivoFallido(nombre)));
        }
    }
}

// ------------------------------------------------------------------------------------- otras ventanas

extern "C-unwind" fn al_abrir_otra(_: Id, _: Sel, vista: Id, ajustes: Id, accion: Id, _: Id) -> Id {
    // SAFETY: WebKit pasa una acción viva.
    let url = unsafe {
        let peticion: Id = msg_send![accion, request];
        leer_url(msg_send![peticion, URL])
    };
    if DENTRO
        .with(|d| d.puesta(vista))
        .is_some_and(|p| !p.es_de_la_persona())
    {
        return ptr::null_mut();
    }
    if direccion::es_de_bajar(&url) {
        contar(vista, Suceso::Bajar(url));
        return ptr::null_mut();
    }
    DENTRO.with(|d| {
        let Some(p) = d.puesta(vista) else {
            return ptr::null_mut();
        };
        // Con los ajustes que da WebKit, que atan la nueva a esta: «Entrar con…» necesita que se hablen.
        let Some((cual, nueva)) = d.nueva(p.sesion, Some(ajustes)) else {
            return ptr::null_mut();
        };
        if let Some(suya) = d.puesta(nueva) {
            suya.donde_vuelve.replace(p.donde_vuelve.borrow().clone());
        }
        d.sueltas.borrow_mut().insert(cual, nueva);
        d.contar(
            p.cual,
            Suceso::Abre {
                cual,
                delante: true,
            },
        );
        nueva
    })
}

extern "C-unwind" fn al_cerrarse(_: Id, _: Sel, vista: Id) {
    contar(vista, Suceso::SeCierra);
}

// ------------------------------------------------------------------------------------- lo que pregunta

/// Solo una pregunta a la vez: a lo que hubiera se le dice que no. `de` es el sitio de quien la hace.
fn preguntar(p: &Puesta, espera: Espera, que: Pregunta, de: String) {
    super::contestar_a(p, &super::Dicho::No);
    *p.espera.borrow_mut() = Some(espera);
    DENTRO.with(|d| d.contar(p.cual, Suceso::Pregunta(que, de)));
}

/// El sitio de un marco como se lee: un marco de otra web no habla en nombre de la página en la que está.
///
/// # Safety
/// Como [`origen_del_marco`].
unsafe fn sitio_del_marco(quien: Id) -> String {
    // SAFETY: lo garantiza quien llama.
    direccion::sitio(&unsafe { origen_del_marco(quien) }).unwrap_or_default()
}

/// Lo que dice una web en un cuadro, sin que lo llene todo.
///
/// # Safety
/// `mensaje` es nulo o un `NSString` vivo.
unsafe fn corto(mensaje: Id) -> String {
    // SAFETY: lo garantiza quien llama.
    unsafe { leer(mensaje) }.chars().take(600).collect()
}

extern "C-unwind" fn avisa(_: Id, _: Sel, vista: Id, mensaje: Id, quien: Id, fin: *mut c_void) {
    // SAFETY: WebKit pasa un mensaje y un marco vivos y un bloque sin argumentos que hay que llamar una vez.
    let (dice, de, fin) = unsafe {
        (
            corto(mensaje),
            sitio_del_marco(quien),
            guardar::<dyn Fn()>(fin),
        )
    };
    let (Some(p), Some(fin)) = (DENTRO.with(|d| d.puesta(vista)), fin) else {
        return;
    };
    preguntar(&p, Espera::Aviso(fin), Pregunta::Aviso(dice), de);
}

extern "C-unwind" fn confirma(_: Id, _: Sel, vista: Id, mensaje: Id, quien: Id, fin: *mut c_void) {
    // SAFETY: WebKit pasa un mensaje y un marco vivos y un bloque `(BOOL)` que hay que llamar una vez.
    let (dice, de, fin) = unsafe {
        (
            corto(mensaje),
            sitio_del_marco(quien),
            guardar::<dyn Fn(BOOL)>(fin),
        )
    };
    let (Some(p), Some(fin)) = (DENTRO.with(|d| d.puesta(vista)), fin) else {
        return;
    };
    preguntar(&p, Espera::Confirma(fin), Pregunta::Confirma(dice), de);
}

extern "C-unwind" fn pide(
    _: Id,
    _: Sel,
    vista: Id,
    mensaje: Id,
    propone: Id,
    quien: Id,
    fin: *mut c_void,
) {
    // SAFETY: WebKit pasa dos cadenas, la segunda quizá nula, y un bloque `(NSString?)` que hay que llamar una
    // vez.
    let (dice, propone, de, fin) = unsafe {
        let de = sitio_del_marco(quien);
        (
            corto(mensaje),
            corto(propone),
            de,
            guardar::<dyn Fn(Id)>(fin),
        )
    };
    let (Some(p), Some(fin)) = (DENTRO.with(|d| d.puesta(vista)), fin) else {
        return;
    };
    preguntar(
        &p,
        Espera::Escribe(fin),
        Pregunta::Escribe(dice, propone),
        de,
    );
}

/// ¿Es ese el marco que pide el archivo? `era` es el del campo para el que se dijo que sí; sin él, la propia página o
/// uno de su mismo sitio.
///
/// # Safety
/// En el hilo principal, con una vista viva y dos `WKFrameInfo` vivos.
unsafe fn lo_pide(vista: Id, quien: Id, era: Option<Id>) -> bool {
    // SAFETY: lo garantiza quien llama. `_handle` no es pública y se comprueba: sin ella no se sabe cuál es, y no se da.
    unsafe {
        let Some(era) = era else {
            let pide = direccion::de_origen(&origen_del_marco(quien));
            return pide.is_some() && pide == direccion::de_origen(&esta(vista));
        };
        let cual = |info: Id| {
            let sabe: BOOL = msg_send![info, respondsToSelector: sel!(_handle)];
            if sabe == NO {
                ptr::null_mut()
            } else {
                let cual: Id = msg_send![info, _handle];
                cual
            }
        };
        let (uno, otro) = (cual(quien), cual(era));
        if uno.is_null() || otro.is_null() {
            return false;
        }
        let igual: BOOL = msg_send![uno, isEqual: otro];
        igual != NO
    }
}

/// Los archivos los elige la persona en el cuadro de macOS.
extern "C-unwind" fn elige_archivos(
    _: Id,
    _: Sel,
    vista: Id,
    como: Id,
    quien: Id,
    fin: *mut c_void,
) {
    // SAFETY: hilo principal; WebKit pasa unos parámetros vivos y un bloque `(NSArray<NSURL>?)` que hay que
    // llamar una vez. El panel vive mientras esté abierto porque lo retiene AppKit.
    unsafe {
        let Some(fin) = guardar::<dyn Fn(Id)>(fin) else {
            return;
        };
        // Lo sube el asistente: la persona ya ha dicho cuál y a qué web.
        let puesta = DENTRO.with(|d| d.puesta(vista));
        if let Some(p) = puesta.filter(|p| p.para_subir.borrow().is_some()) {
            let suyo = p
                .para_subir
                .borrow_mut()
                .take_if(|s| lo_pide(vista, quien, s.marco.as_ref().map(|m| m.info)));
            // Si lo pide otro, ni el archivo ni el cuadro: el sí era para ese campo.
            let uno: Id = match suyo {
                Some(s) => msg_send![class!(NSArray), arrayWithObject: a_archivo(&s.ruta)],
                None => ptr::null_mut(),
            };
            return fin.call((uno,));
        }
        let ventana: Id = msg_send![vista, window];
        if ventana.is_null() {
            return fin.call((ptr::null_mut(),));
        }
        let varios: BOOL = msg_send![como, allowsMultipleSelection];
        let carpetas: BOOL = msg_send![como, allowsDirectories];
        let panel: Id = msg_send![class!(NSOpenPanel), openPanel];
        let _: () = msg_send![panel, setAllowsMultipleSelection: varios];
        let _: () = msg_send![panel, setCanChooseDirectories: carpetas];
        let al_elegir = RcBlock::new(move |que: isize| {
            // `NSModalResponseOK`.
            let elegidos: Id = if que == 1 {
                msg_send![panel, URLs]
            } else {
                ptr::null_mut()
            };
            fin.call((elegidos,));
        });
        let _: () = msg_send![
            panel,
            beginSheetModalForWindow: ventana,
            completionHandler: &*al_elegir
        ];
    }
}

extern "C-unwind" fn ni_camara_ni_microfono(
    _: Id,
    _: Sel,
    _: Id,
    _: Id,
    _: Id,
    _: isize,
    fin: *mut c_void,
) {
    // SAFETY: WebKit pasa un bloque `(WKPermissionDecision)`; 2 es que no.
    unsafe { decidir(fin, 2) };
}

// ------------------------------------------------------------------------------------ lo que cuenta el guion

#[derive(serde::Deserialize)]
#[serde(rename_all = "snake_case")]
enum Contado {
    Menu(Pulsado),
    Toca(bool),
    /// Es el documento de un marco de otro sitio.
    Marco(bool),
}

extern "C-unwind" fn al_contar(_: Id, _: Sel, _: Id, mensaje: Id) {
    // SAFETY: WebKit pasa un mensaje vivo; su cuerpo se pasa a JSON solo si Cocoa dice que se puede.
    let (vista, dicho) = unsafe {
        let vista: Id = msg_send![mensaje, webView];
        let cuerpo: Id = msg_send![mensaje, body];
        let vale: BOOL = msg_send![class!(NSJSONSerialization), isValidJSONObject: cuerpo];
        if vale == NO {
            return;
        }
        let datos: Id = msg_send![
            class!(NSJSONSerialization),
            dataWithJSONObject: cuerpo,
            options: 0_usize,
            error: ptr::null_mut::<Id>()
        ];
        let en_texto: Id = msg_send![class!(NSString), alloc];
        // `NSUTF8StringEncoding`.
        let en_texto: Id = msg_send![en_texto, initWithData: datos, encoding: 4_usize];
        let dicho = leer(en_texto);
        let _: () = msg_send![en_texto, release];
        (vista, dicho)
    };
    match serde_json::from_str(&dicho) {
        Ok(Contado::Menu(pulsado)) => DENTRO.with(|d| {
            if let Some(p) = d.puesta(vista) {
                *p.pulsado.borrow_mut() = pulsado;
            }
        }),
        Ok(Contado::Toca(true)) => contar(vista, Suceso::Toca),
        Ok(Contado::Marco(true)) => DENTRO.with(|d| {
            if let Some(p) = d.puesta(vista) {
                // SAFETY: el mensaje está vivo y dice en qué marco se ha escrito.
                p.llega_un_marco(unsafe { msg_send![mensaje, frameInfo] });
            }
        }),
        _ => {}
    }
}

// ------------------------------------------------------------------------------------ el botón derecho

/// Lo de WebKit que aquí no sirve: abre ventanas que nadie recoge, o baja sin pasar por Undaload.
const SOBRAN: [&str; 7] = [
    "WKMenuItemIdentifierOpenLinkInNewWindow",
    "WKMenuItemIdentifierOpenImageInNewWindow",
    "WKMenuItemIdentifierOpenMediaInNewWindow",
    "WKMenuItemIdentifierOpenFrameInNewWindow",
    "WKMenuItemIdentifierDownloadLinkedFile",
    "WKMenuItemIdentifierDownloadImage",
    "WKMenuItemIdentifierDownloadMedia",
];

extern "C-unwind" fn al_abrir_el_menu(vista: Id, _: Sel, menu: Id, _: Id) {
    let Some(p) = DENTRO.with(|d| d.puesta(vista)) else {
        return;
    };
    let pulsado = if p.sesion == Sesion::Router {
        // De la página del router no se baja nada ni se abre aparte.
        Pulsado::default()
    } else {
        p.pulsado.borrow().clone()
    };
    // SAFETY: hilo principal; AppKit pasa un menú vivo, que retiene lo que se le pone.
    unsafe {
        let cuantos: isize = msg_send![menu, numberOfItems];
        for i in (0..cuantos).rev() {
            let uno: Id = msg_send![menu, itemAtIndex: i];
            if SOBRAN.contains(&leer(msg_send![uno, identifier]).as_str()) {
                let _: () = msg_send![menu, removeItemAtIndex: i];
            }
        }
        let mut puesto = 0_isize;
        let mut poner = |nombre: &str, hace: Sel| {
            let uno: Id = msg_send![
                menu,
                insertItemWithTitle: texto(nombre),
                action: hace,
                keyEquivalent: texto(""),
                atIndex: puesto
            ];
            let _: () = msg_send![uno, setTarget: vista];
            puesto += 1;
        };
        if direccion::es_de_bajar(&pulsado.enlace) {
            poner(t!("Descargar con Undaload"), sel!(undaloadBajarEnlace:));
        } else if !pulsado.enlace.is_empty() {
            poner(t!("Abrir en otra pestaña"), sel!(undaloadAbrirAparte:));
            poner(
                t!("Descargar el enlace con Undaload"),
                sel!(undaloadBajarEnlace:),
            );
        }
        if !pulsado.medio.is_empty() {
            let nombre = if pulsado.imagen {
                t!("Descargar la imagen con Undaload")
            } else {
                t!("Descargar este vídeo o audio con Undaload")
            };
            poner(nombre, sel!(undaloadBajarMedio:));
        }
        if puesto > 0 {
            let raya: Id = msg_send![class!(NSMenuItem), separatorItem];
            let _: () = msg_send![menu, insertItem: raya, atIndex: puesto];
        }
    }
}

fn pulsado(vista: Id) -> Pulsado {
    DENTRO
        .with(|d| d.puesta(vista))
        .map(|p| p.pulsado.borrow().clone())
        .unwrap_or_default()
}

extern "C-unwind" fn abrir_aparte(vista: Id, _: Sel, _: Id) {
    abrir(vista, &pulsado(vista).enlace, false);
}

extern "C-unwind" fn bajar_enlace(vista: Id, _: Sel, _: Id) {
    contar(vista, Suceso::Bajar(pulsado(vista).enlace));
}

extern "C-unwind" fn bajar_medio(vista: Id, _: Sel, _: Id) {
    contar(vista, Suceso::Bajar(pulsado(vista).medio));
}

#[cfg(test)]
mod tests {
    use super::{EN_MEDIO, OPCION, ORDEN, Pide, nombre_limpio, que_pide, sale_de_su_plataforma};
    use crate::dicho::PlataformaWeb;
    use crate::motor::Sesion;

    #[test]
    fn un_enlace_se_pulsa_como_en_cualquier_navegador() {
        /// `NSEventModifierFlagShift`.
        const MAYUSCULAS: usize = 1 << 17;
        for (teclas, boton, pide) in [
            (0, 1, Pide::Ir),
            (MAYUSCULAS, 1, Pide::Ir),
            (ORDEN, 1, Pide::Aparte),
            (0, EN_MEDIO, Pide::Aparte),
            (OPCION, 1, Pide::Bajarlo),
            (OPCION | ORDEN, 1, Pide::Aparte),
        ] {
            assert_eq!(que_pide(teclas, boton), pide, "{teclas:#x} con {boton}");
        }
    }

    #[test]
    fn el_nombre_de_una_web_no_se_sale_ni_se_disfraza() {
        assert_eq!(nombre_limpio("../../.ssh/config"), "-..-.ssh-config");
        assert_eq!(nombre_limpio(".oculto"), "oculto");
        assert_eq!(nombre_limpio("foto\u{202e}gpj.exe"), "fotogpj.exe");
        assert_eq!(nombre_limpio(" \n "), "-");
        assert_eq!(nombre_limpio(""), "archivo");
        assert!(nombre_limpio(&"a".repeat(900)).len() <= 180);
        // Ni con huecos, saltos o letras que no se ven, ni cortando, se queda fuera lo que dice qué es.
        assert_eq!(
            nombre_limpio(&format!(
                "foto.jpg{}\u{200b}\u{2028}.command",
                " ".repeat(200)
            )),
            "foto.jpg.command"
        );
        assert_eq!(nombre_limpio("foto.jpg\n\n.app"), "foto.jpg--.app");
        for largo in ["a", "電"] {
            let corto = nombre_limpio(&format!("{}.command", largo.repeat(900)));
            assert!(corto.ends_with(&format!("{largo}.command")), "{corto}");
            assert!(
                corto.len() <= 240 && corto.chars().count() <= 180,
                "{corto}"
            );
        }
    }

    #[test]
    fn la_sesion_de_una_plataforma_no_se_va_con_un_enlace() {
        let con = Sesion::Plataforma(PlataformaWeb::Civitai);
        let ficha = "https://civitai.com/models/1";
        for fuera in [
            "https://example.net/",
            "https://civitai.com.example.net/",
            "http://civitai.com/",
        ] {
            assert!(sale_de_su_plataforma(con, ficha, fuera), "{fuera}");
            assert!(!sale_de_su_plataforma(Sesion::Guardada, ficha, fuera));
        }
        for dentro in [ficha, "https://www.civitai.com/user/a", "about:blank"] {
            assert!(!sale_de_su_plataforma(con, ficha, dentro), "{dentro}");
        }
        // Mientras se entra con otra cuenta se está en la página de esa otra, y ahí no se corta nada.
        let entrando = "https://accounts.google.com/signin";
        assert!(!sale_de_su_plataforma(
            con,
            entrando,
            "https://accounts.google.com/ayuda"
        ));
    }
}
