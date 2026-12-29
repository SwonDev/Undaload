//! Escenas USD y Alembic con Model I/O, de macOS: se sacan sus mallas a un OBJ, que ya sabe pintar el taller. Las
//! texturas, los guiones de comportamiento y lo que llamen de fuera se quedan donde están.

use std::path::Path;

use rune_objc::foundation::NSString;
use rune_objc::{AnyObject, autoreleasepool, class, msg_send};

#[link(name = "ModelIO", kind = "framework")]
unsafe extern "C" {}

/// Pasa la escena de `documento` a un OBJ en `donde`.
pub(super) fn pasar(documento: &Path, donde: &Path) -> Option<()> {
    autoreleasepool(|| {
        let [de, a] = [documento, donde].map(|r| NSString::from_str(&r.to_string_lossy()));
        // SAFETY: son mensajes de Foundation y Model I/O con los tipos de su cabecera; la escena se suelta al acabar.
        let bien = unsafe {
            let de: *mut AnyObject = msg_send![class!(NSURL), fileURLWithPath: de.as_objc_ptr()];
            let a: *mut AnyObject = msg_send![class!(NSURL), fileURLWithPath: a.as_objc_ptr()];
            let escena: *mut AnyObject = msg_send![class!(MDLAsset), alloc];
            let escena: *mut AnyObject = msg_send![escena, initWithURL: de];
            if escena.is_null() {
                return None;
            }
            let cosas: usize = msg_send![escena, count];
            let bien: bool = cosas > 0 && msg_send![escena, exportAssetToURL: a];
            let () = msg_send![escena, release];
            bien
        };
        bien.then_some(())
    })
}
