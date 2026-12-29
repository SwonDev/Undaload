//! El intermediario de un almacén de WebKit y lo que se apaga para que nada se lo salte.

use std::ffi::{CString, c_char, c_void};
use std::ptr;

use rune_objc::runtime::{BOOL, NO, YES};
use rune_objc::{class, msg_send, sel};

use super::objc::{Id, leer};
use crate::dicho::Camino;

#[link(name = "Network", kind = "framework")]
unsafe extern "C" {
    fn nw_endpoint_create_host(servidor: *const c_char, puerto: *const c_char) -> Id;
}

type Crear = unsafe extern "C" fn(Id, Id) -> Id;
type Credencial = unsafe extern "C" fn(Id, *const c_char, *const c_char);
type SinAtajo = unsafe extern "C" fn(Id, bool);

/// Busca algo que solo está desde macOS 14: enlazado, la app no abriría en uno anterior.
fn buscar(nombre: &std::ffi::CStr) -> Option<*mut c_void> {
    // SAFETY: el nombre acaba en nulo; `RTLD_DEFAULT` busca en lo que ya está cargado.
    let hallado = unsafe { libc::dlsym(libc::RTLD_DEFAULT, nombre.as_ptr()) };
    (!hallado.is_null()).then_some(hallado)
}

/// Hace que todo lo de `almacen` pase por el intermediario, sin otra salida si no contesta. `quien` separa lo
/// de una sesión privada de lo demás: por Tor, cada una lleva sus circuitos.
///
/// Dice si se ha podido.
///
/// # Safety
/// En el hilo principal, con un `WKWebsiteDataStore` vivo.
pub(super) unsafe fn poner(almacen: Id, camino: &Camino, quien: &str) -> bool {
    let (Some(crear), Some(credencial), Some(sin_atajo)) = (
        buscar(c"nw_proxy_config_create_http_connect"),
        buscar(c"nw_proxy_config_set_username_and_password"),
        buscar(c"nw_proxy_config_set_failover_allowed"),
    ) else {
        return false;
    };
    let (Ok(puerto), Ok(quien), Ok(clave)) = (
        CString::new(camino.puerto.to_string()),
        CString::new(quien),
        CString::new(camino.clave.as_str()),
    ) else {
        return false;
    };
    // SAFETY: las tres funciones son las de `Network/proxy_config.h`, con esos argumentos. Los objetos de
    // Network son de Objective-C y los guarda la lista; el selector se comprueba antes de llamarlo.
    unsafe {
        let crear: Crear = std::mem::transmute::<*mut c_void, Crear>(crear);
        let credencial: Credencial = std::mem::transmute::<*mut c_void, Credencial>(credencial);
        let sin_atajo: SinAtajo = std::mem::transmute::<*mut c_void, SinAtajo>(sin_atajo);
        let sabe: BOOL = msg_send![almacen, respondsToSelector: sel!(setProxyConfigurations:)];
        if sabe == NO {
            return false;
        }
        let extremo = nw_endpoint_create_host(c"127.0.0.1".as_ptr(), puerto.as_ptr());
        if extremo.is_null() {
            return false;
        }
        let paso = crear(extremo, ptr::null_mut());
        if paso.is_null() {
            return false;
        }
        credencial(paso, quien.as_ptr(), clave.as_ptr());
        sin_atajo(paso, false);
        let lista: Id = msg_send![class!(NSArray), arrayWithObject: paso];
        let _: () = msg_send![almacen, setProxyConfigurations: lista];
        let _: () = msg_send![paso, release];
        let _: () = msg_send![extremo, release];
        let puestos: Id = msg_send![almacen, proxyConfigurations];
        let cuantos: usize = msg_send![puestos, count];
        cuantos == 1
    }
}

/// Lo que se apaga y se enciende en WebKit. Lo primero va por UDP y no pasa por el intermediario: con ello
/// una web sabría la dirección de verdad de quien va por una VPN.
const GUSTOS: [(&str, bool); 4] = [
    ("PeerConnectionEnabled", false),
    ("WebTransportEnabled", false),
    ("LinkPrefetchEnabled", false),
    ("AllowsPictureInPictureMediaPlayback", true),
];

/// Aplica [`GUSTOS`]. Dice si se ha apagado todo lo que se salta el intermediario; si no, hay que abrir las
/// páginas en modo de aislamiento, que también lo apaga y sí es de la API pública.
///
/// # Safety
/// En el hilo principal, con un `WKPreferences` vivo.
pub(super) unsafe fn cerrar_atajos(preferencias: Id) -> bool {
    let mut cerrados = 0;
    // SAFETY: no son selectores públicos: se comprueba que existan. `_features` da una lista de objetos con
    // una propiedad `key`, y `_setEnabled:forFeature:` admite uno de ellos.
    unsafe {
        let clase = class!(WKPreferences);
        let hay: BOOL = msg_send![clase, respondsToSelector: sel!(_features)];
        let pone: BOOL = msg_send![preferencias, respondsToSelector: sel!(_setEnabled:forFeature:)];
        if hay == NO || pone == NO {
            return false;
        }
        let todas: Id = msg_send![clase, _features];
        let cuantas: usize = msg_send![todas, count];
        for i in 0..cuantas {
            let una: Id = msg_send![todas, objectAtIndex: i];
            let sabe: BOOL = msg_send![una, respondsToSelector: sel!(key)];
            if sabe == NO {
                return false;
            }
            let clave = leer(msg_send![una, key]);
            let Some((_, puesto)) = GUSTOS.iter().find(|(c, _)| *c == clave) else {
                continue;
            };
            let valor = if *puesto { YES } else { NO };
            let _: () = msg_send![preferencias, _setEnabled: valor, forFeature: una];
            if ["PeerConnectionEnabled", "WebTransportEnabled"].contains(&clave.as_str()) {
                cerrados += 1;
            }
        }
    }
    cerrados == 2
}

/// Que los relojes de la página vayan a su paso aunque no se vea: la del router se lleva sin enseñarla, y con el freno una
/// espera de un segundo dura cinco. Si WebKit deja de tener estos ajustes, solo tarda más.
///
/// # Safety
/// En el hilo principal, con un `WKPreferences` vivo.
pub unsafe fn sin_frenar(gustos: Id) {
    // SAFETY: lo garantiza quien llama, y cada selector se comprueba antes.
    unsafe {
        let sabe: BOOL =
            msg_send![gustos, respondsToSelector: sel!(_setHiddenPageDOMTimerThrottlingEnabled:)];
        if sabe != NO {
            let _: () = msg_send![gustos, _setHiddenPageDOMTimerThrottlingEnabled: NO];
        }
        let sabe: BOOL = msg_send![gustos, respondsToSelector: sel!(_setPageVisibilityBasedProcessSuppressionEnabled:)];
        if sabe != NO {
            let _: () = msg_send![gustos, _setPageVisibilityBasedProcessSuppressionEnabled: NO];
        }
    }
}
