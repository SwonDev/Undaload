//! Word de 97 a 2003. Lo sabe leer macOS, como TextEdit, desde sus bytes y dentro de la caja: ni macros, ni
//! objetos incrustados, ni nada enlazado. De ahí sale un RTF, que sigue el camino de los demás.

use rune_objc::foundation::{NSData, NSString};
use rune_objc::runtime::NSRange;
use rune_objc::{AnyObject, autoreleasepool, class, msg_send};
use undaload_lectura::Lectura;

use super::lectura::en_claro;
use crate::mensajes::Fallo;

/// Valores de `NSDocFormatTextDocumentType` y `NSRTFTextDocumentType`, con la clave en la que van.
const CLAVE: &str = "DocumentType";
const DOC: &str = "NSDocFormat";
const RTF: &str = "NSRTF";

pub(super) fn leer(bytes: &[u8]) -> Result<Lectura, Fallo> {
    let rtf = autoreleasepool(|| en_rtf(bytes)).ok_or(Fallo::Danado)?;
    undaload_lectura::de_rtf(&rtf, "Word 97-2003").map_err(en_claro)
}

fn en_rtf(bytes: &[u8]) -> Option<Vec<u8>> {
    let datos = NSData::with_bytes(bytes);
    let clave = NSString::from_str(CLAVE);
    let [de, a] = [DOC, RTF].map(NSString::from_str);
    let nada = std::ptr::null_mut::<*mut AnyObject>();
    // SAFETY: son mensajes de Foundation y AppKit con los tipos de su cabecera. Lo que se crea aquí se suelta aquí,
    // y los bytes se copian antes de soltar a su dueño.
    unsafe {
        let como: *mut AnyObject = msg_send![
            class!(NSDictionary),
            dictionaryWithObject: de.as_objc_ptr(),
            forKey: clave.as_objc_ptr()
        ];
        let texto: *mut AnyObject = msg_send![class!(NSAttributedString), alloc];
        let texto: *mut AnyObject = msg_send![
            texto,
            initWithData: datos.as_objc_ptr(),
            options: como,
            documentAttributes: nada,
            error: nada
        ];
        if texto.is_null() {
            return None;
        }
        let largo: usize = msg_send![texto, length];
        let como: *mut AnyObject = msg_send![
            class!(NSDictionary),
            dictionaryWithObject: a.as_objc_ptr(),
            forKey: clave.as_objc_ptr()
        ];
        let todo = NSRange {
            location: 0,
            length: largo,
        };
        let sale: *mut AnyObject = msg_send![
            texto,
            dataFromRange: todo,
            documentAttributes: como,
            error: nada
        ];
        let rtf = (!sale.is_null() && largo > 0).then(|| {
            let cuantos: usize = msg_send![sale, length];
            let base: *const u8 = msg_send![sale, bytes];
            if base.is_null() {
                Vec::new()
            } else {
                std::slice::from_raw_parts(base, cuantos).to_vec()
            }
        });
        let () = msg_send![texto, release];
        rtf
    }
}
