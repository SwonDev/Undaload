//! PDF con CoreGraphics. No ejecuta guiones, no abre enlaces y no rellena formularios, que lo hace `papel.rs`: solo pinta
//! páginas.

use std::ffi::CString;
use std::fs::File;
use std::sync::Arc;

use rune_objc::cf::CfRef;
use rune_objc::core_graphics::CGContext;
use rune_objc::runtime::CGRect;

use super::imagen::proveedor;
use super::mapa::Postura;
use super::sistema::*;
use crate::mensajes::{Fallo, MAX_PAGINAS, Medida};

pub(super) struct Pdf(CfRef<CGPDFDocument>);

// SAFETY: CoreGraphics no ata un PDF a su hilo; quien lo tiene lo usa desde uno a la vez.
unsafe impl Send for Pdf {}

impl Pdf {
    pub fn abrir(archivo: &Arc<File>, clave: &str) -> Result<Self, Fallo> {
        let clave = CString::new(clave).map_err(|_| Fallo::ConClave)?;
        let datos = proveedor(archivo)?;
        // SAFETY: el proveedor está vivo y el documento lo retiene. La clave acaba en cero.
        unsafe {
            let suyo = CfRef::from_create_rule(CGPDFDocumentCreateWithProvider(datos.as_ptr()))
                .ok_or(Fallo::Danado)?;
            if !CGPDFDocumentIsUnlocked(suyo.as_ptr())
                && !CGPDFDocumentUnlockWithPassword(suyo.as_ptr(), clave.as_ptr())
            {
                return Err(Fallo::ConClave);
            }
            Ok(Self(suyo))
        }
    }

    pub(super) fn suyo(&self) -> *const CGPDFDocument {
        self.0.as_ptr()
    }

    pub fn paginas(&self) -> u32 {
        // SAFETY: el documento está vivo.
        let n = unsafe { CGPDFDocumentGetNumberOfPages(self.0.as_ptr()) };
        u32::try_from(n).unwrap_or(MAX_PAGINAS).min(MAX_PAGINAS)
    }

    /// La página, su caja y sus cuartos de vuelta.
    fn pagina(&self, cual: u32) -> Result<(*const CGPDFPage, CGRect, u8), Fallo> {
        if cual >= self.paginas() {
            return Err(Fallo::NoEsta);
        }
        // SAFETY: el documento está vivo, la página es suya y dura lo que él.
        let (pagina, caja, giro) = unsafe {
            let pagina = CGPDFDocumentGetPage(self.0.as_ptr(), cual as usize + 1);
            if pagina.is_null() {
                return Err(Fallo::Danado);
            }
            (
                pagina,
                CGPDFPageGetBoxRect(pagina, RECORTADA),
                CGPDFPageGetRotationAngle(pagina),
            )
        };
        let cabe = |n: f64| n.is_finite() && (1.0..=100_000.0).contains(&n);
        if !cabe(caja.size.width) || !cabe(caja.size.height) {
            return Err(Fallo::Danado);
        }
        Ok((pagina, caja, (giro / 90).rem_euclid(4) as u8))
    }

    pub fn medida(&self, cual: u32) -> Result<Medida, Fallo> {
        let (_, caja, cuartos) = self.pagina(cual)?;
        let (ancho, alto) = (caja.size.width as f32, caja.size.height as f32);
        Ok(if cuartos % 2 == 1 {
            Medida {
                ancho: alto,
                alto: ancho,
            }
        } else {
            Medida { ancho, alto }
        })
    }

    /// ¿Lleva encima notas, sellos o casillas? CoreGraphics no los pinta.
    pub fn con_notas(&self, cual: u32) -> bool {
        let Ok((pagina, ..)) = self.pagina(cual) else {
            return false;
        };
        let mut notas = std::ptr::null();
        // SAFETY: la página está viva, y su diccionario y la lista son suyos.
        unsafe {
            CGPDFDictionaryGetArray(
                CGPDFPageGetDictionary(pagina),
                c"Annots".as_ptr(),
                &raw mut notas,
            ) && CGPDFArrayGetCount(notas) > 0
        }
    }

    /// Pinta la página llenando `donde`, sobre papel blanco.
    pub fn pintar(&self, cual: u32, c: &CGContext, donde: CGRect) -> Result<(), Fallo> {
        let (pagina, caja, cuartos) = self.pagina(cual)?;
        c.save_gstate();
        c.set_rgb_fill_color(1.0, 1.0, 1.0, 1.0);
        // SAFETY: el contexto y la página están vivos.
        unsafe { CGContextFillRect(c, donde) };
        Postura::de(false, cuartos).aplicar(c, donde);
        c.scale_ctm(1.0 / caja.size.width, 1.0 / caja.size.height);
        c.translate_ctm(-caja.origin.x, -caja.origin.y);
        // SAFETY: como arriba.
        unsafe {
            CGContextClipToRect(c, caja);
            CGContextSetInterpolationQuality(c, SUAVE);
            CGContextDrawPDFPage(c, pagina);
        }
        c.restore_gstate();
        c.flush();
        Ok(())
    }
}
