//! Lo que dicen las listas de propiedades de este Mac: la ficha de una app instalada o lo que arranca solo. Las lee el
//! propio macOS, que ya las lee para abrir esas apps. Lo que viene de Internet no pasa por aquí.

use std::path::Path;

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2_foundation::{NSArray, NSDictionary, NSNumber, NSString, NSURL};

/// Más grande que esto no es una ficha.
const MAX_BYTES: u64 = 4 * 1024 * 1024;

/// Una lista de propiedades ya leída.
pub(crate) struct Propiedades(Retained<NSDictionary<NSString, AnyObject>>);

impl Propiedades {
    pub(crate) fn leer(ruta: &Path) -> Option<Self> {
        let m = ruta.metadata().ok()?;
        if !m.is_file() || m.len() > MAX_BYTES {
            return None;
        }
        let url = NSURL::fileURLWithPath(&NSString::from_str(ruta.to_str()?));
        // SAFETY: en una lista de propiedades las claves de un diccionario son siempre textos, y de los valores
        // no se supone nada: cada uno se mira antes de usarlo.
        let suya =
            unsafe { NSDictionary::<NSString, AnyObject>::dictionaryWithContentsOfURL_error(&url) };
        suya.ok().map(Self)
    }

    fn valor(&self, clave: &str) -> Option<Retained<AnyObject>> {
        self.0.objectForKey(&NSString::from_str(clave))
    }

    pub(crate) fn hay(&self, clave: &str) -> bool {
        self.valor(clave).is_some()
    }

    pub(crate) fn texto(&self, clave: &str) -> Option<String> {
        let suyo = self.valor(clave)?.downcast::<NSString>().ok()?;
        limpio(&suyo)
    }

    pub(crate) fn si(&self, clave: &str) -> Option<bool> {
        Some(self.valor(clave)?.downcast::<NSNumber>().ok()?.as_bool())
    }

    pub(crate) fn numero(&self, clave: &str) -> Option<i64> {
        Some(self.valor(clave)?.downcast::<NSNumber>().ok()?.as_i64())
    }

    /// Los textos de una lista; lo que no lo sea se salta.
    pub(crate) fn textos(&self, clave: &str) -> Vec<String> {
        let Some(lista) = self.valor(clave).and_then(|v| v.downcast::<NSArray>().ok()) else {
            return self.texto(clave).into_iter().collect();
        };
        lista
            .iter()
            .filter_map(|v| v.downcast::<NSString>().ok())
            .filter_map(|t| limpio(&t))
            .collect()
    }
}

/// Sin lo que no se ve, y corto: va a la pantalla.
fn limpio(texto: &NSString) -> Option<String> {
    let limpio: String = texto
        .to_string()
        .chars()
        .filter(|c| !c.is_control())
        .take(1_024)
        .collect();
    (!limpio.trim().is_empty()).then_some(limpio)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn se_lee_lo_que_haya_y_lo_raro_no_rompe_nada() {
        let ruta =
            std::env::temp_dir().join(format!("undaload-propiedades-{}.plist", std::process::id()));
        std::fs::write(
            &ruta,
            r#"<?xml version="1.0"?><!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd"><plist version="1.0"><dict><key>Label</key><string>org.faena</string><key>RunAtLoad</key><true/><key>ProgramArguments</key><array><string>/bin/a</string><integer>3</integer><string>-b</string></array><key>StartInterval</key><integer>60</integer><key>Datos</key><data>AAAA</data></dict></plist>"#,
        )
        .expect("escribir");
        let p = Propiedades::leer(&ruta).expect("se entiende");
        assert_eq!(p.texto("Label").as_deref(), Some("org.faena"));
        assert_eq!(p.si("RunAtLoad"), Some(true));
        assert_eq!(p.numero("StartInterval"), Some(60));
        assert_eq!(p.textos("ProgramArguments"), ["/bin/a", "-b"]);
        assert_eq!(p.texto("RunAtLoad"), None);
        assert_eq!(p.texto("Datos"), None);
        assert!(p.hay("Datos") && !p.hay("Nada"));
        std::fs::write(&ruta, "esto no es nada").expect("escribir");
        assert!(Propiedades::leer(&ruta).is_none());
        let _ = std::fs::remove_file(&ruta);
        assert!(Propiedades::leer(&ruta).is_none());
    }
}
