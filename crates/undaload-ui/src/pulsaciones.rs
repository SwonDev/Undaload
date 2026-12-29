//! Desde macOS 26, AppKit guarda las pulsaciones y los movimientos hasta el siguiente refresco de la pantalla principal, y
//! no deja que una ventana en una de 120 Hz pase de los que tenga la principal. Rune lo apaga desde su #12521; la revisión
//! que usamos es anterior y se apaga aquí. Al subir Rune, este archivo sobra.

use rune_objc::foundation::{NSDictionary, NSNumber, NSString, NSUserDefaults};

/// Lo que mira AppKit al arrancar. Apple no lo documenta.
const CICLO: &str = "NSApplicationUpdateCycleEnabled";

/// Que lleguen en cuanto se hacen. Tiene que ir antes de que exista la aplicación de AppKit. No se guarda en los ajustes de
/// nadie: vale para este proceso, y lo que la persona haya puesto manda.
pub fn al_momento() {
    rune_objc::autoreleasepool(|| {
        let clave = NSString::from_str(CICLO);
        let no = NSNumber::new_bool(false);
        // SAFETY: una clave `NSString` y un valor `NSNumber` vivos: es lo que piden el diccionario y `registerDefaults:`.
        unsafe {
            let valores =
                NSDictionary::from_pairs(&[clave.as_objc_ptr()], &[no.as_objc_ptr().cast_const()]);
            NSUserDefaults::standard_user_defaults().register_defaults(&valores);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn las_pulsaciones_no_esperan_al_refresco() {
        let clave = NSString::from_str(CICLO);
        let ajustes = NSUserDefaults::standard_user_defaults();
        al_momento();
        assert!(ajustes.object_for_key(&clave).is_some());
        assert!(!ajustes.bool_for_key(&clave));
    }
}
