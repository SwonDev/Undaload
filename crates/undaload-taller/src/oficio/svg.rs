//! SVG con AppKit: solo trazos. Sus guiones no se ejecutan, y lo que enlaza no se puede abrir desde la caja.

use std::borrow::Cow;
use std::ffi::c_void;

use rune_objc::app_kit::{NSGraphicsContext, NSImage};
use rune_objc::cf::CfRef;
use rune_objc::core_graphics::CGContext;
use rune_objc::foundation::NSData;
use rune_objc::runtime::CGRect;
use rune_objc::{Retained, autoreleasepool, class, msg_send};

use super::guardar::poner;
use super::mapa::rect;
use super::sistema::{
    CGContextBeginPage, CGContextEndPage, CGDataConsumerCreate, CGPDFContextClose,
    CGPDFContextCreate, Escribir,
};
use crate::mensajes::{Fallo, Medida};

/// Un dibujo por trazos más grande no es un dibujo.
pub(super) const TAMANO_MAXIMO: u64 = 64 << 20;
/// `NSCompositingOperationSourceOver`.
const ENCIMA: usize = 2;

pub(super) struct Svg(Retained<NSImage>);

// SAFETY: `NSImage` se puede pasar de un hilo a otro; quien lo tiene lo usa desde uno a la vez.
unsafe impl Send for Svg {}

/// ¿Empieza como un SVG?
pub(super) fn lo_es(principio: &[u8]) -> bool {
    let sin_marca = principio.strip_prefix(b"\xef\xbb\xbf").unwrap_or(principio);
    sin_marca.trim_ascii_start().starts_with(b"<")
        && sin_marca
            .windows(4)
            .any(|v| v.eq_ignore_ascii_case(b"<svg"))
}

/// AppKit no hace caso del `transform` de un `<use>`, y las fórmulas de Wikipedia ponen así los exponentes: se le pasa a
/// un grupo que lo envuelve, que es lo mismo.
fn con_usos_envueltos(bytes: &[u8]) -> Cow<'_, [u8]> {
    const CIERRE: &str = "</use>";
    let Ok(texto) = std::str::from_utf8(bytes) else {
        return Cow::Borrowed(bytes);
    };
    let mut hecho = String::new();
    let mut resto = texto;
    while let Some(i) = resto.find("<use ") {
        let Some(fin) = resto[i..].find('>').map(|n| i + n) else {
            break;
        };
        let (dentro, cerrado) = match resto[i + 5..fin].strip_suffix('/') {
            Some(dentro) => (dentro, true),
            None => (&resto[i + 5..fin], false),
        };
        let sigue = &resto[fin + 1..];
        let tras = if cerrado {
            Some(sigue)
        } else {
            sigue.trim_start().strip_prefix(CIERRE)
        };
        if let (Some((antes, orden, despues)), Some(tras)) = (sin_transform(dentro), tras) {
            hecho.push_str(&resto[..i]);
            hecho.push_str(&format!("<g {orden}><use {antes}{despues}/></g>"));
            resto = tras;
        } else {
            hecho.push_str(&resto[..=fin]);
            resto = sigue;
        }
    }
    if hecho.is_empty() {
        return Cow::Borrowed(bytes);
    }
    hecho.push_str(resto);
    Cow::Owned(hecho.into_bytes())
}

/// Lo de antes, el `transform="…"` entero y lo de después.
fn sin_transform(atributos: &str) -> Option<(&str, &str, &str)> {
    const NOMBRE: &str = "transform=";
    let de = atributos.find(NOMBRE)?;
    if !atributos[..de].is_empty() && !atributos[..de].ends_with(char::is_whitespace) {
        return None;
    }
    let valor = de + NOMBRE.len();
    let comilla = atributos[valor..]
        .chars()
        .next()
        .filter(|c| "\"'".contains(*c))?;
    let a = valor + 1 + atributos[valor + 1..].find(comilla)? + 1;
    Some((&atributos[..de], &atributos[de..a], &atributos[a..]))
}

impl Svg {
    pub fn abrir(bytes: &[u8]) -> Result<Self, Fallo> {
        let bytes = con_usos_envueltos(bytes);
        autoreleasepool(|| NSImage::with_data(&NSData::with_bytes(&bytes)))
            .map(Self)
            .ok_or(Fallo::Danado)
    }

    pub fn medida(&self) -> Medida {
        /// Lo que mide uno que no lo dice.
        const DE_SERIE: f64 = 512.0;
        let mide = self.0.size();
        let lado = |n: f64| {
            if n.is_finite() && n >= 1.0 {
                n.min(20_000.0) as f32
            } else {
                DE_SERIE as f32
            }
        };
        Medida {
            ancho: lado(mide.width),
            alto: lado(mide.height),
        }
    }

    pub fn pintar(&self, c: &CGContext, donde: CGRect) {
        autoreleasepool(|| {
            let clase = class!(NSGraphicsContext);
            // SAFETY: el contexto de memoria está vivo, y el de AppKit que lo envuelve, que es prestado,
            // dura hasta el final de este bloque.
            unsafe {
                let suyo: *mut NSGraphicsContext = msg_send![
                    clase,
                    graphicsContextWithCGContext: std::ptr::from_ref(c).cast_mut().cast::<c_void>(),
                    flipped: false
                ];
                if suyo.is_null() {
                    return;
                }
                NSGraphicsContext::set_current_context(Some(&*suyo));
                let nada = CGRect::default();
                let () = msg_send![
                    self.0.as_objc_ptr(),
                    drawInRect: donde,
                    fromRect: nada,
                    operation: ENCIMA,
                    fraction: 1.0_f64
                ];
            }
            NSGraphicsContext::set_current_context(None);
        });
        c.flush();
    }
}

/// Pinta unos SVG, cada uno en su página de un PDF: ancho y alto en puntos, y el dibujo.
pub(super) fn en_pdf(
    hojas: impl Iterator<Item = (f64, f64, String)>,
    archivo: &std::fs::File,
) -> Result<(), Fallo> {
    /// Lo que puede ocupar.
    const MAX_PDF: u64 = 1 << 30;
    let mut salida = std::io::BufWriter::new(archivo);
    let mut donde: &mut dyn std::io::Write = &mut salida;
    let como = Escribir {
        poner: Some(poner),
        acabar: None,
    };
    // SAFETY: quien escribe vive hasta que se cierra el PDF, que es dentro de este bloque; el sistema copia la tabla. El
    // contexto es nuestro y se suelta al salir, también si una página no se entiende.
    unsafe {
        let suyo = std::ptr::from_mut(&mut donde).cast();
        let escribe = CfRef::from_create_rule(CGDataConsumerCreate(suyo, &raw const como))
            .ok_or(Fallo::NoSeGuarda)?;
        let c = CGPDFContextCreate(escribe.as_ptr(), std::ptr::null(), std::ptr::null());
        let c = CfRef::from_create_rule(c).ok_or(Fallo::NoSeGuarda)?;
        for (ancho, alto, svg) in hojas {
            let caja = rect(0.0, 0.0, ancho, alto);
            CGContextBeginPage(c.as_ptr().cast_mut(), &raw const caja);
            // Una que no se entienda sale en blanco: las demás siguen.
            if let Ok(dibujo) = Svg::abrir(svg.as_bytes()) {
                dibujo.pintar(&c, caja);
            }
            CGContextEndPage(c.as_ptr().cast_mut());
        }
        CGPDFContextClose(c.as_ptr().cast_mut());
    }
    std::io::Write::flush(&mut salida).map_err(|_| Fallo::Demasiado)?;
    let ocupa = archivo.metadata().map_err(|_| Fallo::Danado)?.len();
    if ocupa > MAX_PDF {
        return Err(Fallo::Demasiado);
    }
    Ok(())
}

#[cfg(test)]
mod pruebas {
    use super::super::mapa::{contexto, rect};
    use super::*;

    #[test]
    fn lo_que_mueve_un_use_pasa_a_un_grupo() {
        let pasa = |s: &str| {
            String::from_utf8(con_usos_envueltos(s.as_bytes()).into_owned()).expect("texto")
        };
        assert_eq!(
            pasa(
                r##"<g><use transform="scale(0.7)" xlink:href="#a" x="7"></use><use x="1" transform='scale(2)' href="#b"/></g>"##
            ),
            r##"<g><g transform="scale(0.7)"><use  xlink:href="#a" x="7"/></g><g transform='scale(2)'><use x="1"  href="#b"/></g></g>"##
        );
        // Lo que no lo lleva, lo que tiene algo dentro y lo cortado se quedan igual.
        for igual in [
            r##"<use href="#a" x="7"></use>"##,
            r##"<use transform="scale(2)" href="#a"><title>a</title></use>"##,
            r##"<use gradientTransform="scale(2)"/>"##,
            r##"<use transform="scale(2)"##,
            "<use transform=",
            "<use transform=>",
        ] {
            assert_eq!(pasa(igual), igual);
        }
    }

    #[test]
    fn un_exponente_sale_pequeno() {
        let dibujo = r##"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="100" height="100"><defs><rect id="a" width="100" height="100"/></defs><use transform="scale(0.5)" xlink:href="#a"/></svg>"##;
        let svg = Svg::abrir(dibujo.as_bytes()).expect("svg");
        let mut puntos = vec![0; 100 * 100 * 4];
        let c = contexto(&mut puntos, 100, 100, 400).expect("contexto");
        svg.pintar(&c, rect(0.0, 0.0, 100.0, 100.0));
        drop(c);
        let pintados = puntos
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|p| p[3] > 128)
            .count();
        assert_eq!(pintados, 50 * 50, "la mitad de ancho y la mitad de alto");
    }
}
