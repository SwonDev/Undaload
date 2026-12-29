//! Las etiquetas del Finder: son del archivo, y las ve cualquier app.

use std::path::Path;

use objc2::rc::autoreleasepool;
use objc2::runtime::AnyObject;
use objc2_foundation::{NSArray, NSString, NSURL, NSURLTagNamesKey};

use super::atributo;
use crate::Result;

/// Las que tiene. Se mira antes si tiene alguna, que cuesta mucho menos.
pub fn leer(ruta: &Path) -> Vec<String> {
    if atributo(ruta, "com.apple.metadata:_kMDItemUserTags").is_none() {
        return Vec::new();
    }
    autoreleasepool(|_| {
        let Some(url) = url_de(ruta) else {
            return Vec::new();
        };
        let mut valor = None;
        // SAFETY: la clave es una constante de Foundation, y su valor es una lista de textos o nada: se
        // comprueba al leerlo.
        let leido = unsafe { url.getResourceValue_forKey_error(&mut valor, NSURLTagNamesKey) };
        let lista = valor
            .filter(|_| leido.is_ok())
            .and_then(|v| v.downcast::<NSArray>().ok());
        lista.map_or_else(Vec::new, |lista| {
            lista
                .iter()
                .filter_map(|t| t.downcast::<NSString>().ok())
                .map(|t| t.to_string())
                .collect()
        })
    })
}

/// Le deja justo estas. Las que la persona ya usa conservan su color.
///
/// # Errors
/// Si no se puede escribir en el archivo o su disco no las admite.
pub fn poner(ruta: &Path, etiquetas: &[String]) -> Result<()> {
    autoreleasepool(|_| {
        let url = url_de(ruta).ok_or("su nombre no se puede leer")?;
        let textos: Vec<_> = etiquetas.iter().map(|e| NSString::from_str(e)).collect();
        let lista = NSArray::from_retained_slice(&textos);
        let lista: &AnyObject = &lista;
        // SAFETY: la clave es una constante de Foundation que pide una lista de textos, que es lo que se le da.
        unsafe { url.setResourceValue_forKey_error(Some(lista), NSURLTagNamesKey) }
            .map_err(|e| crate::fallos::ajeno(por_que_no(ruta), e.localizedDescription()))
    })
}

/// macOS lo dice en su idioma y con un número: aquí, con palabras.
fn por_que_no(ruta: &Path) -> &'static str {
    match ruta.metadata() {
        Err(_) => "ya no está donde se guardó",
        Ok(m) if m.permissions().readonly() => "no hay permiso para cambiarlo",
        Ok(_) => "macOS no ha dejado, o su disco no las admite",
    }
}

fn url_de(ruta: &Path) -> Option<objc2::rc::Retained<NSURL>> {
    Some(NSURL::fileURLWithPath(&NSString::from_str(ruta.to_str()?)))
}
