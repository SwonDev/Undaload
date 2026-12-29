//! Copias de una imagen en otro archivo, que abre la app: aquí no se puede crear ninguno.

use std::ffi::c_void;
use std::fs::File;
use std::io::Write;
use std::ptr::null;

use rune_objc::cf::{CFDictionary, CFNumber, CFString, CfRef};
use rune_objc::core_graphics::CGImage;

use super::mapa::{Mapa, Postura, contexto, rect};
use super::sistema::*;
use crate::mensajes::{Fallo, Formato, Guardar};

/// Lo que escribe macOS, donde diga quien lo llama: `suyo` es un `&mut dyn Write`.
pub(super) unsafe extern "C" fn poner(
    suyo: *mut c_void,
    datos: *const c_void,
    cuanto: usize,
) -> usize {
    // SAFETY: `suyo` es el escritor de `escribir`, que vive más que el destino y solo se usa desde aquí mientras
    // tanto, y los datos son `cuanto` bytes.
    let (donde, datos) = unsafe {
        (
            &mut *suyo.cast::<&mut dyn Write>(),
            std::slice::from_raw_parts(datos.cast::<u8>(), cuanto),
        )
    };
    match donde.write_all(datos) {
        Ok(()) => cuanto,
        Err(_) => 0,
    }
}

fn tipo(formato: Formato) -> &'static str {
    match formato {
        Formato::Jpeg => "public.jpeg",
        Formato::Png => "public.png",
        Formato::Heic => "public.heic",
        Formato::Avif => "public.avif",
        Formato::Tiff => "public.tiff",
    }
}

fn escribir(
    imagen: &CGImage,
    formato: Formato,
    calidad: f32,
    mut donde: &mut dyn Write,
) -> Result<(), Fallo> {
    let como = Escribir {
        poner: Some(poner),
        acabar: None,
    };
    let calidad = CFNumber::from_f64(f64::from(calidad.clamp(0.05, 1.0)));
    let tipo = CFString::from_str(tipo(formato));
    // SAFETY: quien escribe, la imagen y las propiedades viven hasta que se acaba de escribir, que es dentro de
    // este bloque; el sistema copia la tabla.
    let bien = unsafe {
        let suyo = std::ptr::from_mut(&mut donde).cast();
        let salida = CfRef::from_create_rule(CGDataConsumerCreate(suyo, &raw const como))
            .ok_or(Fallo::NoSeGuarda)?;
        let destino = CfRef::from_create_rule(CGImageDestinationCreateWithDataConsumer(
            salida.as_ptr(),
            tipo.as_ptr(),
            1,
            null(),
        ))
        .ok_or(Fallo::NoSeGuarda)?;
        let con = CFDictionary::from_pairs(
            &[kCGImageDestinationLossyCompressionQuality.cast()],
            &[calidad.as_type_ref()],
        );
        CGImageDestinationAddImage(destino.as_ptr(), imagen, con.as_ptr());
        CGImageDestinationFinalize(destino.as_ptr())
    };
    if bien { Ok(()) } else { Err(Fallo::NoSeGuarda) }
}

/// Lo que mide la copia: la zona, girada y sin pasar del lado que se pide.
pub(super) fn medida(g: &Guardar, ancho: f64, alto: f64) -> (usize, usize) {
    let [_, _, w, h] = g.zona;
    let (w, h) = ((w * ancho).round().max(1.0), (h * alto).round().max(1.0));
    let (w, h) = if g.giro % 2 == 1 { (h, w) } else { (w, h) };
    let k = g
        .lado
        .map_or(1.0, |lado| f64::from(lado.max(1)) / w.max(h))
        .min(1.0);
    (
        (w * k).round().max(1.0) as usize,
        (h * k).round().max(1.0) as usize,
    )
}

/// Guarda lo que hay en `mapa`, que ya es solo la zona que se quiere.
pub(super) fn guardar(mapa: &Mapa, g: &Guardar, archivo: &File) -> Result<(u32, u32), Fallo> {
    let entera = Guardar {
        zona: [0.0, 0.0, 1.0, 1.0],
        ..*g
    };
    let (ancho, alto) = medida(&entera, mapa.ancho as f64, mapa.alto as f64);
    let mut puntos = vec![0; ancho * alto * 4];
    let c = contexto(&mut puntos, ancho, alto, ancho * 4)?;
    if !mapa.transparente || g.formato == Formato::Jpeg {
        // JPEG no sabe de transparencias: sobre blanco, y no sobre negro.
        c.set_rgb_fill_color(1.0, 1.0, 1.0, 1.0);
        // SAFETY: el contexto está vivo.
        unsafe { CGContextFillRect(&*c, rect(0.0, 0.0, ancho as f64, alto as f64)) };
    }
    Postura::de(g.espejo, g.giro).aplicar(&c, rect(0.0, 0.0, ancho as f64, alto as f64));
    mapa.pintar(&c, rect(0.0, 0.0, 1.0, 1.0))?;
    let imagen = c.create_image().ok_or(Fallo::Demasiado)?;
    let mut suyo = archivo;
    escribir(&imagen, g.formato, g.calidad, &mut suyo)?;
    archivo.sync_all().map_err(|_| Fallo::NoSeGuarda)?;
    Ok((ancho as u32, alto as u32))
}

/// Una imagen entera en JPEG, sobre blanco, para meterla en un libro.
pub(super) fn en_jpeg(mapa: &Mapa) -> Result<Vec<u8>, Fallo> {
    const CALIDAD: f32 = 0.86;
    let (ancho, alto) = (mapa.ancho, mapa.alto);
    let mut puntos = vec![0; ancho * alto * 4];
    let c = contexto(&mut puntos, ancho, alto, ancho * 4)?;
    let todo = rect(0.0, 0.0, ancho as f64, alto as f64);
    c.set_rgb_fill_color(1.0, 1.0, 1.0, 1.0);
    // SAFETY: el contexto está vivo.
    unsafe { CGContextFillRect(&*c, todo) };
    mapa.pintar(&c, todo)?;
    let imagen = c.create_image().ok_or(Fallo::Demasiado)?;
    let mut sale = Vec::new();
    escribir(&imagen, Formato::Jpeg, CALIDAD, &mut sale)?;
    Ok(sale)
}
