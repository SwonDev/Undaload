//! La memoria compartida en la que se le dejan a la app los píxeles.

use std::ffi::c_void;
use std::ptr::{from_ref, null_mut};

use rune_objc::cf::{CFDictionary, CFNumber, CfRef, kCFBooleanTrue};
use rune_objc::io_surface::{
    IOSurface, IOSurfaceLockOptions, kIOSurfaceBytesPerElement, kIOSurfaceHeight,
    kIOSurfaceIsGlobal, kIOSurfacePixelFormat, kIOSurfaceWidth,
};

use crate::lamina::BGRA;
use crate::mensajes::Fallo;

pub(super) struct Superficie {
    suya: CfRef<IOSurface>,
    pub transparente: bool,
}

// SAFETY: una `IOSurface` se puede retener, bloquear, escribir y soltar desde cualquier hilo.
unsafe impl Send for Superficie {}

impl Superficie {
    pub fn nueva(ancho: u32, alto: u32) -> Result<Self, Fallo> {
        let numeros = [ancho as i32, alto as i32, 4, BGRA as i32].map(CFNumber::from_i32);
        // SAFETY: son constantes del sistema que valen siempre. Global es lo que deja encontrarla desde la
        // app por su número.
        let (claves, si) = unsafe {
            (
                [
                    kIOSurfaceWidth,
                    kIOSurfaceHeight,
                    kIOSurfaceBytesPerElement,
                    kIOSurfacePixelFormat,
                    kIOSurfaceIsGlobal,
                ]
                .map(|c| c.cast::<c_void>()),
                kCFBooleanTrue.cast::<c_void>(),
            )
        };
        let mut valores: Vec<*const c_void> = numeros
            .iter()
            .map(|n| from_ref::<CFNumber>(n).cast())
            .collect();
        valores.push(si);
        // SAFETY: claves y valores son objetos vivos, del tipo que espera cada clave.
        let suya = unsafe { IOSurface::create(&CFDictionary::from_pairs(&claves, &valores)) };
        Ok(Self {
            suya: suya.ok_or(Fallo::Demasiado)?,
            transparente: false,
        })
    }

    pub fn numero(&self) -> u32 {
        self.suya.id()
    }

    pub fn mide(&self) -> (u32, u32) {
        (self.suya.width() as u32, self.suya.height() as u32)
    }

    /// Deja escribir en ella. Se le dice lo que ocupa cada fila.
    pub fn escribir(
        &mut self,
        escribir: impl FnOnce(&mut [u8], usize) -> Result<(), Fallo>,
    ) -> Result<(), Fallo> {
        let s = &*self.suya;
        // SAFETY: la superficie está viva y se suelta más abajo con las mismas opciones.
        if unsafe { s.lock(IOSurfaceLockOptions(0), null_mut()) } != 0 {
            return Err(Fallo::Demasiado);
        }
        let paso = s.bytes_per_row();
        let base = s.base_address().cast::<u8>();
        let fin = if base.is_null() || s.alloc_size() < paso * s.height() {
            Err(Fallo::Demasiado)
        } else {
            // SAFETY: bloqueada para escribir, mide `paso * alto` bytes desde `base`, y nadie más la tiene.
            let puntos = unsafe { std::slice::from_raw_parts_mut(base, paso * s.height()) };
            escribir(puntos, paso)
        };
        // SAFETY: la bloqueó este hilo hace un momento.
        unsafe { s.unlock(IOSurfaceLockOptions(0), null_mut()) };
        fin
    }

    /// Deshace la opacidad ya multiplicada: quien la pinta la multiplica él.
    pub fn separar_opacidad(&mut self) -> Result<(), Fallo> {
        self.escribir(|puntos, _| {
            for p in puntos.as_chunks_mut::<4>().0 {
                let opaco = u32::from(p[3]);
                if opaco > 0 && opaco < 255 {
                    for canal in &mut p[..3] {
                        *canal = ((u32::from(*canal) * 255 + opaco / 2) / opaco).min(255) as u8;
                    }
                }
            }
            Ok(())
        })
    }
}
