//! Si un PDF va firmado. No se comprueba de quién es la firma ni si vale: solo que la hay, porque cambiarlo la rompe.

use std::ffi::{CStr, c_void};
use std::ptr::null;

use super::pdf::Pdf;
use super::sistema::*;

/// Campos que se miran: el que firma no suele ser el último de tantos.
const MAX_CAMPOS: usize = 20_000;
const MAX_HONDO: u8 = 16;

pub(super) fn hay(pdf: &Pdf) -> bool {
    // SAFETY: el documento está vivo, y lo que da es suyo y dura lo que él.
    unsafe {
        let (mut formulario, mut campos, mut quedan) = (null(), null(), MAX_CAMPOS);
        CGPDFDictionaryGetDictionary(
            CGPDFDocumentGetCatalog(pdf.suyo()),
            c"AcroForm".as_ptr(),
            &raw mut formulario,
        ) && CGPDFDictionaryGetArray(formulario, c"Fields".as_ptr(), &raw mut campos)
            && en(campos, false, 0, &mut quedan)
    }
}

/// ¿Hay alguno firmado en esa lista? `de_firma` es lo que hereda de quien los reúne.
///
/// # Safety
/// `campos` es una lista de un PDF vivo.
unsafe fn en(campos: *const c_void, de_firma: bool, hondo: u8, quedan: &mut usize) -> bool {
    // SAFETY: lo asegura quien llama; lo que da cada una es del mismo PDF, y el nombre acaba en cero.
    unsafe {
        for i in 0..CGPDFArrayGetCount(campos) {
            if *quedan == 0 {
                return false;
            }
            *quedan -= 1;
            let mut campo = null();
            if !CGPDFArrayGetDictionary(campos, i, &raw mut campo) {
                continue;
            }
            let mut tipo = null();
            let suyo = if CGPDFDictionaryGetName(campo, c"FT".as_ptr(), &raw mut tipo) {
                CStr::from_ptr(tipo) == c"Sig"
            } else {
                de_firma
            };
            // Sin valor es el hueco para firmar.
            let mut firma = null();
            if suyo && CGPDFDictionaryGetDictionary(campo, c"V".as_ptr(), &raw mut firma) {
                return true;
            }
            let mut hijos = null();
            if hondo < MAX_HONDO
                && CGPDFDictionaryGetArray(campo, c"Kids".as_ptr(), &raw mut hijos)
                && en(hijos, suyo, hondo + 1, quedan)
            {
                return true;
            }
        }
        false
    }
}
