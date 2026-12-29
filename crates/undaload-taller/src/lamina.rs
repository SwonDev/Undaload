//! Los píxeles que llegan del taller, en memoria compartida.

use rune_objc::cf::CfRef;
use rune_objc::io_surface::{IOSurface, IOSurfaceLockOptions};

use crate::mensajes::{LADO_MAXIMO, PUNTOS_LAMINA};

pub(crate) const BGRA: u32 = u32::from_be_bytes(*b"BGRA");

/// Una página, un trozo o una miniatura, ya al tamaño que se pidió y en Display P3. La memoria se suelta al
/// soltarla.
pub struct Lamina {
    suya: CfRef<IOSurface>,
    ancho: u32,
    alto: u32,
    transparente: bool,
}

// SAFETY: una `IOSurface` se puede retener, bloquear, leer y soltar desde cualquier hilo, y el taller no
// vuelve a escribir en ella.
unsafe impl Send for Lamina {}
// SAFETY: como arriba: aquí solo se lee.
unsafe impl Sync for Lamina {}

impl std::fmt::Debug for Lamina {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Lamina({}×{})", self.ancho, self.alto)
    }
}

impl Lamina {
    /// La que dice el taller, si es como dice. Él no es de fiar: ha abierto lo que ha abierto.
    pub(crate) fn de(numero: u32, ancho: u32, alto: u32, transparente: bool) -> Option<Self> {
        let suya = IOSurface::lookup(numero)?;
        let (w, h) = (suya.width(), suya.height());
        let bien = (1..=LADO_MAXIMO as usize).contains(&w)
            && (1..=LADO_MAXIMO as usize).contains(&h)
            && w as u64 * h as u64 <= PUNTOS_LAMINA
            && (w, h) == (ancho as usize, alto as usize)
            && suya.pixel_format() == BGRA
            && suya.bytes_per_row() >= w * 4
            && suya.alloc_size() >= suya.bytes_per_row() * h;
        bien.then_some(Self {
            suya,
            ancho,
            alto,
            transparente,
        })
    }

    /// Ancho y alto, en píxeles.
    #[must_use]
    pub fn mide(&self) -> (u32, u32) {
        (self.ancho, self.alto)
    }

    /// Tiene partes transparentes.
    #[must_use]
    pub fn transparente(&self) -> bool {
        self.transparente
    }

    /// La memoria, para pintarla sin copiarla.
    #[must_use]
    pub fn superficie(&self) -> &IOSurface {
        &self.suya
    }

    /// Una copia de los puntos: rojo, verde, azul y opacidad. Para lo pequeño; lo grande se pinta de
    /// [`Self::superficie`].
    #[must_use]
    pub fn rgba(&self) -> Option<Vec<u8>> {
        let s = &*self.suya;
        // SAFETY: la superficie está viva y se suelta más abajo con las mismas opciones.
        if unsafe { s.lock(IOSurfaceLockOptions::ReadOnly, std::ptr::null_mut()) } != 0 {
            return None;
        }
        let (paso, alto) = (s.bytes_per_row(), self.alto as usize);
        let base = s.base_address().cast::<u8>();
        let copia = (!base.is_null()).then(|| {
            // SAFETY: bloqueada para leer, mide al menos `paso * alto` bytes, como se comprobó al recibirla.
            let puntos = unsafe { std::slice::from_raw_parts(base.cast_const(), paso * alto) };
            let mut copia = Vec::with_capacity(self.ancho as usize * alto * 4);
            for fila in puntos.chunks_exact(paso) {
                for [b, g, r, a] in fila[..self.ancho as usize * 4].as_chunks::<4>().0 {
                    copia.extend([*r, *g, *b, *a]);
                }
            }
            copia
        });
        // SAFETY: la bloqueó este hilo con estas opciones.
        unsafe { s.unlock(IOSurfaceLockOptions::ReadOnly, std::ptr::null_mut()) };
        copia
    }
}
