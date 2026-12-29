//! Lo que se le pide a macOS con una copia ya hecha.

use std::path::Path;

use rune::{ClipboardContent, ClipboardImage, Tx};
use rune_objc::foundation::NSString;
use rune_objc::{AnyObject, class, msg_send};

/// Deja un PNG en el portapapeles. Da lo que hay que decir.
pub(super) fn copiar(tx: &mut Tx, png: Vec<u8>) -> &'static str {
    let Some(imagen) = ClipboardImage::from_png(png) else {
        return t!("Es demasiado grande para copiarla");
    };
    tx.copy_rich(ClipboardContent::default().with_image(imagen));
    t!("Copiada")
}

/// Pone una imagen de fondo en todas las pantallas. Da lo que hay que decir.
pub(crate) fn poner_de_fondo(ruta: &Path) -> &'static str {
    textos! { const NO: &str = t!("No se ha podido cambiar el escritorio"); }
    let Some(ruta) = ruta.to_str() else {
        return *NO;
    };
    // SAFETY: se llama desde el hilo de la interfaz, que es el principal; son mensajes de AppKit y Foundation
    // con objetos vivos, y los que pueden venir vacíos se comprueban.
    let bien = unsafe {
        let ruta = NSString::from_str(ruta);
        let url: *mut AnyObject = msg_send![class!(NSURL), fileURLWithPath: ruta.as_objc_ptr()];
        let mesa: *mut AnyObject = msg_send![class!(NSWorkspace), sharedWorkspace];
        let pantallas: *mut AnyObject = msg_send![class!(NSScreen), screens];
        let nada: *mut AnyObject = msg_send![class!(NSDictionary), dictionary];
        if url.is_null() || mesa.is_null() || pantallas.is_null() {
            return *NO;
        }
        let cuantas: usize = msg_send![pantallas, count];
        (0..cuantas).fold(cuantas > 0, |bien, i| {
            let pantalla: *mut AnyObject = msg_send![pantallas, objectAtIndex: i];
            let puesta: bool = msg_send![
                mesa,
                setDesktopImageURL: url,
                forScreen: pantalla,
                options: nada,
                error: std::ptr::null_mut::<*mut AnyObject>()
            ];
            bien && puesta
        })
    };
    if bien {
        t!("Ya es el fondo de escritorio")
    } else {
        *NO
    }
}
