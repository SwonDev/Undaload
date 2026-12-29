//! Qué hay en una imagen, según Vision de macOS: caras, letras, dónde se va la vista y la figura separada del
//! fondo. Todo pasa en este Mac, y lo que recibe son puntos ya abiertos, nunca el archivo que llegó de fuera.

use crate::{Mirada, Zona};

/// Lo que se ve en una imagen RGBA. Si Vision no puede con algo, eso queda vacío.
#[must_use]
pub fn mirar(ancho: usize, alto: usize, rgba: &[u8]) -> Mirada {
    if ancho == 0 || alto == 0 || rgba.len() != ancho * alto * 4 {
        return Mirada::default();
    }
    rune_objc::autoreleasepool(|| vision::mirar(&en_bmp(ancho, alto, rgba)))
}

/// Qué cosas se reconocen en una imagen RGBA, lo más seguro primero, con los nombres que les da Vision: «beach»,
/// «dog». Solo lo que acierta nueve de cada diez veces.
#[must_use]
pub fn que_se_ve(ancho: usize, alto: usize, rgba: &[u8]) -> Vec<String> {
    if ancho == 0 || alto == 0 || rgba.len() != ancho * alto * 4 {
        return Vec::new();
    }
    rune_objc::autoreleasepool(|| vision::que_se_ve(&en_bmp(ancho, alto, rgba)))
}

/// Un BMP sin comprimir: lo que menos cuesta escribir y Vision abre.
fn en_bmp(ancho: usize, alto: usize, rgba: &[u8]) -> Vec<u8> {
    const CABECERA: usize = 54;
    let fila = (ancho * 3).next_multiple_of(4);
    let total = CABECERA + fila * alto;
    let mut bmp = Vec::with_capacity(total);
    let cuatro = |n: usize| (n as u32).to_le_bytes();
    bmp.extend(b"BM");
    bmp.extend(cuatro(total));
    bmp.extend(cuatro(0));
    bmp.extend(cuatro(CABECERA));
    bmp.extend(cuatro(40));
    bmp.extend(cuatro(ancho));
    bmp.extend(cuatro(alto));
    // Un plano, 24 bits por punto y sin comprimir.
    bmp.extend([1, 0, 24, 0]);
    bmp.extend([0; 24]);
    for suya in rgba.chunks_exact(ancho * 4).rev() {
        let de = bmp.len();
        for p in suya.as_chunks::<4>().0 {
            bmp.extend([p[2], p[1], p[0]]);
        }
        bmp.resize(de + fila, 0);
    }
    bmp
}

mod vision {
    use std::ffi::c_void;

    use rune_objc::foundation::NSString;
    use rune_objc::runtime::{BOOL, CGRect};
    use rune_objc::{AnyObject, Retained, class, msg_send};

    use super::{Mirada, Zona};

    #[link(name = "Vision", kind = "framework")]
    unsafe extern "C" {}

    #[link(name = "CoreVideo", kind = "framework")]
    unsafe extern "C" {
        fn CVPixelBufferLockBaseAddress(bufer: *const c_void, modo: u64) -> i32;
        fn CVPixelBufferUnlockBaseAddress(bufer: *const c_void, modo: u64) -> i32;
        fn CVPixelBufferGetBaseAddress(bufer: *const c_void) -> *const u8;
        fn CVPixelBufferGetBytesPerRow(bufer: *const c_void) -> usize;
        fn CVPixelBufferGetWidth(bufer: *const c_void) -> usize;
        fn CVPixelBufferGetHeight(bufer: *const c_void) -> usize;
        fn CVPixelBufferGetPixelFormatType(bufer: *const c_void) -> u32;
    }

    /// Solo para leer.
    const LECTURA: u64 = 1;
    /// Un byte por punto.
    const DE_UN_BYTE: u32 = u32::from_be_bytes(*b"L008");
    /// Las letras y los objetos que se miran, como mucho.
    const TOPE: usize = 64;

    /// Una petición de esa clase, si este macOS la tiene.
    fn peticion(clase: &std::ffi::CStr) -> Option<Retained<AnyObject>> {
        let clase = rune_objc::lookup_class(clase)?;
        // SAFETY: `new` da un objeto propio o nada, y `from_retained` se queda con esa propiedad.
        unsafe {
            let suya: *mut AnyObject = msg_send![clase, new];
            Retained::from_retained(suya)
        }
    }

    /// Los resultados de una petición ya hecha.
    ///
    /// # Safety
    ///
    /// `de` tiene que ser una petición de Vision viva, y lo que se da vale mientras ella no cambie.
    unsafe fn resultados(de: &AnyObject) -> Vec<*mut AnyObject> {
        // SAFETY: `results` es un NSArray o nada, y se pide cada uno por debajo de su cuenta.
        unsafe {
            let hay: *mut AnyObject = msg_send![de, results];
            if hay.is_null() {
                return Vec::new();
            }
            let n: usize = msg_send![hay, count];
            (0..n.min(TOPE))
                .map(|i| msg_send![hay, objectAtIndex: i])
                .collect()
        }
    }

    /// Vision cuenta desde abajo; aquí, desde arriba.
    ///
    /// # Safety
    ///
    /// `de` tiene que ser una observación con rectángulo, viva.
    unsafe fn zona(de: *mut AnyObject) -> Zona {
        // SAFETY: todas las observaciones con rectángulo contestan a `boundingBox`.
        let r: CGRect = unsafe { msg_send![de, boundingBox] };
        let (w, h) = (r.size.width as f32, r.size.height as f32);
        [r.origin.x as f32, 1.0 - r.origin.y as f32 - h, w, h]
    }

    /// La figura: cada punto que no es fondo.
    ///
    /// # Safety
    ///
    /// `de` tiene que ser una `VNInstanceMaskObservation` viva.
    unsafe fn figura(de: *mut AnyObject) -> Option<(usize, usize, Vec<u8>)> {
        // SAFETY: el búfer vive lo que la observación; se lee entre abrirlo y cerrarlo, dentro de sus filas, y
        // solo si es de un byte por punto.
        unsafe {
            let bufer: *const c_void = msg_send![de, instanceMask];
            if bufer.is_null()
                || CVPixelBufferGetPixelFormatType(bufer) != DE_UN_BYTE
                || CVPixelBufferLockBaseAddress(bufer, LECTURA) != 0
            {
                return None;
            }
            let (w, h) = (CVPixelBufferGetWidth(bufer), CVPixelBufferGetHeight(bufer));
            let (base, fila) = (
                CVPixelBufferGetBaseAddress(bufer),
                CVPixelBufferGetBytesPerRow(bufer),
            );
            let puntos = (!base.is_null() && fila >= w && w > 0 && h > 0).then(|| {
                (0..h)
                    .flat_map(|y| std::slice::from_raw_parts(base.add(y * fila), w))
                    .map(|v| if *v > 0 { 255 } else { 0 })
                    .collect()
            });
            CVPixelBufferUnlockBaseAddress(bufer, LECTURA);
            Some((w, h, puntos?))
        }
    }

    pub(super) fn que_se_ve(bmp: &[u8]) -> Vec<String> {
        /// Con esta precisión, y sin exigir que las encuentre todas.
        const PRECISION: f32 = 0.9;
        const COBERTURA: f32 = 0.01;
        let Some(una) = peticion(c"VNClassifyImageRequest") else {
            return Vec::new();
        };
        // SAFETY: mensajes a objetos vivos de Vision y Foundation, en este hilo y dentro de su autoreleasepool; los
        // resultados de esta petición son `VNClassificationObservation`, que contestan a lo que se les pide.
        unsafe {
            let datos: *mut AnyObject = msg_send![class!(NSData), dataWithBytes: bmp.as_ptr().cast::<c_void>(), length: bmp.len()];
            let nada: *mut AnyObject = msg_send![class!(NSDictionary), dictionary];
            let vacio: *mut AnyObject = msg_send![class!(VNImageRequestHandler), alloc];
            let quien: *mut AnyObject = msg_send![vacio, initWithData: datos, options: nada];
            let Some(quien) = Retained::from_retained(quien) else {
                return Vec::new();
            };
            let lista: *mut AnyObject = msg_send![class!(NSArray), arrayWithObject: una.as_ptr()];
            let _: BOOL = msg_send![
                &*quien,
                performRequests: lista,
                error: std::ptr::null_mut::<*mut AnyObject>()
            ];
            let mut hay: Vec<(f32, String)> = resultados(&una)
                .into_iter()
                .filter(|o| {
                    let vale: bool =
                        msg_send![*o, hasMinimumRecall: COBERTURA, forPrecision: PRECISION];
                    vale
                })
                .filter_map(|o| {
                    let nombre: *mut AnyObject = msg_send![o, identifier];
                    let nombre = NSString::retain_ptr(nombre.cast())?.to_string();
                    let seguro: f32 = msg_send![o, confidence];
                    Some((seguro, nombre))
                })
                .collect();
            hay.sort_by(|a, b| b.0.total_cmp(&a.0));
            hay.into_iter().map(|(_, n)| n).collect()
        }
    }

    pub(super) fn mirar(bmp: &[u8]) -> Mirada {
        let mut hay = Mirada::default();
        let caras = peticion(c"VNDetectFaceRectanglesRequest");
        let letras = peticion(c"VNDetectTextRectanglesRequest");
        let llama = peticion(c"VNGenerateAttentionBasedSaliencyImageRequest");
        // La figura separada llegó con macOS 14.
        let figuras = peticion(c"VNGenerateForegroundInstanceMaskRequest");
        // SAFETY: mensajes a objetos vivos de Vision y Foundation, todos en este hilo y dentro de su
        // autoreleasepool; los que pueden venir vacíos se comprueban antes de usarlos.
        unsafe {
            let datos: *mut AnyObject = msg_send![class!(NSData), dataWithBytes: bmp.as_ptr().cast::<c_void>(), length: bmp.len()];
            let nada: *mut AnyObject = msg_send![class!(NSDictionary), dictionary];
            let vacio: *mut AnyObject = msg_send![class!(VNImageRequestHandler), alloc];
            let quien: *mut AnyObject = msg_send![vacio, initWithData: datos, options: nada];
            let Some(quien) = Retained::from_retained(quien) else {
                return hay;
            };
            // De una en una: si este Mac no puede con la última, las demás valen.
            for una in [&caras, &letras, &llama, &figuras].into_iter().flatten() {
                let lista: *mut AnyObject =
                    msg_send![class!(NSArray), arrayWithObject: una.as_ptr()];
                let _: BOOL = msg_send![
                    &*quien,
                    performRequests: lista,
                    error: std::ptr::null_mut::<*mut AnyObject>()
                ];
            }
            let zonas = |de: &Option<Retained<AnyObject>>| -> Vec<Zona> {
                de.iter()
                    .flat_map(|r| resultados(r))
                    .map(|o| zona(o))
                    .collect()
            };
            hay.caras = zonas(&caras);
            hay.letras = zonas(&letras);
            for o in llama.iter().flat_map(|r| resultados(r)) {
                let objetos: *mut AnyObject = msg_send![o, salientObjects];
                if objetos.is_null() {
                    continue;
                }
                let n: usize = msg_send![objetos, count];
                hay.llama
                    .extend((0..n.min(TOPE)).map(|i| zona(msg_send![objetos, objectAtIndex: i])));
            }
            hay.figura = figuras
                .iter()
                .flat_map(|r| resultados(r))
                .next()
                .and_then(|o| figura(o));
        }
        hay
    }
}
