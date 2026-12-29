//! Si un grupo de procesos tiene una ventana a la vista. No lee lo que hay en ella: para eso haría falta un permiso.

use std::ffi::c_void;

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2_foundation::{NSArray, NSDictionary, NSNumber, NSString};

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGWindowListCopyWindowInfo(que: u32, desde: u32) -> *const c_void;
}

/// Lo menos que mide la ventana de un juego. El motor saca un cartelito de 316 por 100 con el atajo para cerrar.
const MINIMO: (f64, f64) = (200.0, 120.0);

/// Lo que mide la ventana más grande del grupo que esté a la vista.
pub(super) fn de(grupo: i32) -> Option<(u32, u32)> {
    const A_LA_VISTA: u32 = 1;
    // SAFETY: devuelve una lista nuestra, que se suelta sola, o nulo si no hay sesión gráfica. Un `CFArray` es un
    // `NSArray`, y macOS documenta que lleva diccionarios con texto por clave.
    let lista: Retained<NSArray<NSDictionary<NSString, AnyObject>>> =
        unsafe { Retained::from_raw(CGWindowListCopyWindowInfo(A_LA_VISTA, 0).cast_mut().cast())? };
    let [dueno, sitio, ancho, alto] =
        ["kCGWindowOwnerPID", "kCGWindowBounds", "Width", "Height"].map(NSString::from_str);
    lista
        .iter()
        .filter(|v| {
            let pid = v
                .objectForKey(&dueno)
                .and_then(|p| p.downcast::<NSNumber>().ok())
                .map(|p| p.as_i32());
            // SAFETY: solo pregunta de qué grupo es.
            pid.is_some_and(|p| unsafe { libc::getpgid(p) } == grupo)
        })
        .filter_map(|v| {
            let caja = v.objectForKey(&sitio)?.downcast::<NSDictionary>().ok()?;
            let lado = |clave: &NSString| {
                let clave: &AnyObject = clave;
                Some(
                    caja.objectForKey(clave)?
                        .downcast::<NSNumber>()
                        .ok()?
                        .as_f64(),
                )
            };
            Some((lado(&ancho)?, lado(&alto)?))
        })
        .filter(|(an, al)| *an >= MINIMO.0 && *al >= MINIMO.1)
        .max_by(|a, b| (a.0 * a.1).total_cmp(&(b.0 * b.1)))
        .map(|(an, al)| (an as u32, al as u32))
}

#[cfg(test)]
mod tests {
    #[test]
    fn un_grupo_sin_ventanas_no_tiene() {
        assert_eq!(super::de(i32::MAX), None);
    }
}
