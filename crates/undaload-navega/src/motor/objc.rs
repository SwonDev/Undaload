//! Cadenas, listas y rectángulos de Cocoa.

use std::ffi::{CStr, CString, c_char};

use rune_objc::runtime::{AnyObject, NSPoint, NSRect, NSSize};
use rune_objc::{class, msg_send};

pub(super) type Id = *mut AnyObject;

/// Un `NSString` de los que se sueltan solos.
pub(super) fn texto(de: &str) -> Id {
    let limpio = CString::new(de.replace('\0', "")).unwrap_or_default();
    // SAFETY: `stringWithUTF8String:` copia la cadena, que acaba en nulo y vive durante la llamada.
    unsafe { msg_send![class!(NSString), stringWithUTF8String: limpio.as_ptr()] }
}

/// Lo que dice un `NSString`; vacío si no hay.
///
/// # Safety
/// `cadena` es nula o un `NSString` vivo.
pub(super) unsafe fn leer(cadena: Id) -> String {
    if cadena.is_null() {
        return String::new();
    }
    // SAFETY: es un `NSString` vivo; lo que devuelve `UTF8String` vale mientras viva y se copia aquí mismo.
    unsafe {
        let crudo: *const c_char = msg_send![cadena, UTF8String];
        if crudo.is_null() {
            return String::new();
        }
        CStr::from_ptr(crudo).to_string_lossy().into_owned()
    }
}

/// La dirección de un `NSURL`; vacía si no hay.
///
/// # Safety
/// `url` es nula o un `NSURL` vivo.
pub(super) unsafe fn leer_url(url: Id) -> String {
    if url.is_null() {
        return String::new();
    }
    // SAFETY: es un `NSURL` vivo.
    unsafe { leer(msg_send![url, absoluteString]) }
}

/// Un `NSURL` de una dirección de la web. Nulo si no se entiende.
pub(super) fn a_url(de: &str) -> Id {
    // SAFETY: con una cadena viva; devuelve nulo si no es una dirección.
    unsafe { msg_send![class!(NSURL), URLWithString: texto(de)] }
}

/// Un `NSURL` de un archivo de este Mac.
pub(super) fn a_archivo(de: &std::path::Path) -> Id {
    // SAFETY: con una cadena viva.
    unsafe {
        msg_send![class!(NSURL), fileURLWithPath: texto(&de.to_string_lossy()), isDirectory: rune_objc::runtime::NO]
    }
}

/// Un `NSURL` de una carpeta de este Mac.
pub(super) fn a_carpeta(de: &std::path::Path) -> Id {
    // SAFETY: con una cadena viva.
    unsafe {
        msg_send![class!(NSURL), fileURLWithPath: texto(&de.to_string_lossy()), isDirectory: rune_objc::runtime::YES]
    }
}

pub(super) fn recta(x: f64, y: f64, ancho: f64, alto: f64) -> NSRect {
    NSRect {
        origin: NSPoint { x, y },
        size: NSSize {
            width: ancho,
            height: alto,
        },
    }
}
