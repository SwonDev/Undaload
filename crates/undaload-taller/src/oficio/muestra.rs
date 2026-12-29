//! La muestra de un tipo de letra. Lo dibuja CoreText aquí dentro: una letra es un programa, y la app no la
//! carga nunca.

use rune_objc::cf::CFData;
use rune_objc::core_graphics::CGContext;
use rune_objc::core_text::{CTFont, CTFontDescriptor, create_font_descriptors_from_data};
use rune_objc::runtime::CGPoint;

use super::lamina::Superficie;
use super::mapa::contexto;
use crate::mensajes::{Fallo, Muestra};

/// Tamaños de letra que se saben enseñar.
const CUERPOS: std::ops::RangeInclusive<f32> = 4.0..=600.0;
const MAX_LETRAS: usize = 4000;

pub(super) fn pintar(bytes: &[u8], m: &Muestra) -> Result<Superficie, Fallo> {
    let hay = create_font_descriptors_from_data(&CFData::from_bytes(bytes)).ok_or(Fallo::Danado)?;
    let cual = hay
        .get_raw((m.cual as usize).min(hay.len().saturating_sub(1)))
        .ok_or(Fallo::Danado)?;
    // SAFETY: lo que trae la lista son descriptores, vivos mientras ella lo esté.
    let suya = unsafe { &*cual.cast::<CTFontDescriptor>() };
    let mut hoja = Superficie::nueva(m.ancho, m.alto)?;
    let (ancho, alto) = (m.ancho as usize, m.alto as usize);
    hoja.escribir(|puntos, paso| {
        puntos.fill(0);
        let c = contexto(puntos, ancho, alto, paso)?;
        let [r, g, b] = m.tinta.map(f64::from);
        c.set_rgb_fill_color(r, g, b, 1.0);
        let mut y = 0.0;
        for linea in &m.lineas {
            if !CUERPOS.contains(&linea.cuerpo) {
                return Err(Fallo::Demasiado);
            }
            let letra = CTFont::with_font_descriptor(suya, f64::from(linea.cuerpo), None)
                .ok_or(Fallo::Danado)?;
            y = renglones(
                &c,
                &letra,
                &linea.texto,
                y,
                f64::from(m.ancho),
                f64::from(m.alto),
            );
            if y >= f64::from(m.alto) {
                break;
            }
        }
        c.flush();
        Ok(())
    })?;
    hoja.transparente = true;
    hoja.separar_opacidad()?;
    Ok(hoja)
}

/// Escribe un texto desde `y`, partiendo por los espacios, y dice por dónde va.
fn renglones(c: &CGContext, letra: &CTFont, texto: &str, mut y: f64, ancho: f64, alto: f64) -> f64 {
    let (sube, baja) = (letra.ascent().abs(), letra.descent().abs());
    let salto = (sube + baja + letra.leading().abs()).clamp(1.0, alto.max(1.0) * 4.0);
    let unidades: Vec<u16> = texto.encode_utf16().take(MAX_LETRAS).collect();
    let mut dibujos = vec![0; unidades.len()];
    // Las que no tiene salen con su dibujo de «no la tengo», que es lo que hay que ver.
    letra.glyphs_for_characters(&unidades, &mut dibujos);
    let anchos: Vec<f64> = dibujos
        .iter()
        .map(|d| {
            letra.advances_for_glyphs(
                rune_objc::core_text::CTFontOrientation::Horizontal,
                &[*d],
                None,
            )
        })
        .map(|n: f64| if n.is_finite() { n.max(0.0) } else { 0.0 })
        .collect();
    let mut i = 0;
    // Un renglón a medias parecería que la letra está mal: el que no cabe entero no se empieza.
    while i < unidades.len() && (y == 0.0 || y + sube + baja <= alto) {
        let (mut fin, mut corte, mut x) = (i, None, 0.0);
        while fin < unidades.len() && (x + anchos[fin] <= ancho || fin == i) {
            x += anchos[fin];
            fin += 1;
            if unidades[fin - 1] == u16::from(b' ') {
                corte = Some(fin);
            }
        }
        if fin < unidades.len() {
            fin = corte.unwrap_or(fin);
        }
        let mut sitios = Vec::with_capacity(fin - i);
        let mut x = 0.0;
        for a in &anchos[i..fin] {
            sitios.push(CGPoint {
                x,
                y: alto - y - sube,
            });
            x += a;
        }
        letra.draw_glyphs(&dibujos[i..fin], &sitios, c);
        y += salto;
        i = fin;
    }
    if i < unidades.len() {
        alto
    } else {
        y + salto * 0.25
    }
}
