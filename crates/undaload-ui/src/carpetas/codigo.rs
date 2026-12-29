//! Leer una invitación de la foto o la captura de su código. La imagen la abre el taller, encerrado: aquí solo
//! llegan puntos.

use std::path::Path;

use undaload_engines::taller::{self, Limites, Pintar, Taller, Urgencia};

textos! { const NO_HAY: &str = t!("En esa imagen no hay ninguna invitación"); }

/// Lado mayor al que se mira: con más no se lee mejor.
const LADO: f32 = 1_600.0;

/// El enlace que dice el código.
pub(super) fn leer(lanzador: taller::Lanzador, ruta: &Path) -> Result<String, String> {
    let no_abre = || t!("No se puede abrir esa imagen").to_owned();
    let encerrado = Taller::nuevo(lanzador, Limites::default());
    let doc = taller::abrir(&encerrado, ruta).map_err(|_| no_abre())?;
    let medidas = doc
        .medidas(vec![0], Urgencia::Ya)
        .esperar()
        .map_err(|_| no_abre())?;
    let mide = medidas.first().copied().flatten().ok_or_else(no_abre)?;
    let encoge = (LADO / mide.ancho.max(mide.alto)).min(1.0);
    let a = |m: f32| ((m * encoge).round() as u32).max(1);
    let lamina = doc
        .pintar(Pintar::entera(0, a(mide.ancho), a(mide.alto)), Urgencia::Ya)
        .esperar()
        .map_err(|_| no_abre())?;
    let (ancho, alto) = lamina.mide();
    let puntos = lamina.rgba().ok_or_else(no_abre)?;
    descifrar(&puntos, ancho as usize, alto as usize).ok_or_else(|| (*NO_HAY).to_owned())
}

/// La primera invitación que haya entre los códigos de una imagen. Otra cosa, una web por ejemplo, no vale.
fn descifrar(rgba: &[u8], ancho: usize, alto: usize) -> Option<String> {
    let gris = |x: usize, y: usize| -> u8 {
        let Some([r, g, b, a]) = rgba.get((y * ancho + x) * 4..(y * ancho + x) * 4 + 4) else {
            return 255;
        };
        let luz = (u32::from(*r) * 299 + u32::from(*g) * 587 + u32::from(*b) * 114) / 1000;
        // Lo transparente es papel.
        (255 - (255 - luz) * u32::from(*a) / 255) as u8
    };
    let mut imagen = rqrr::PreparedImage::prepare_from_greyscale(ancho, alto, gris);
    imagen
        .detect_grids()
        .into_iter()
        .filter_map(|codigo| codigo.decode().ok())
        .map(|(_, dicho)| dicho)
        .find(|dicho| {
            dicho
                .parse::<undaload_compartir::invitacion::Invitacion>()
                .is_ok()
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use qrcode::{Color, EcLevel, QrCode};

    /// Un código pintado a `punto` píxeles por punto, con su margen.
    fn pintado(texto: &str, punto: usize) -> (Vec<u8>, usize) {
        let qr = QrCode::with_error_correction_level(texto.as_bytes(), EcLevel::M).unwrap();
        let (lado, colores) = (qr.width(), qr.to_colors());
        let mide = (lado + 8) * punto;
        let mut rgba = vec![255; mide * mide * 4];
        for y in 0..lado * punto {
            for x in 0..lado * punto {
                if colores[y / punto * lado + x / punto] == Color::Dark {
                    let i = ((y + 4 * punto) * mide + x + 4 * punto) * 4;
                    rgba[i..i + 3].fill(0);
                }
            }
        }
        (rgba, mide)
    }

    #[test]
    fn se_lee_una_invitacion_y_ninguna_otra_cosa() {
        let enlace = undaload_compartir::invitacion::Invitacion::nueva(
            [3; 32],
            undaload_compartir::invitacion::Secreto([4; 32]),
        )
        .enlace();
        for punto in [3, 7] {
            let (rgba, mide) = pintado(&enlace, punto);
            assert_eq!(descifrar(&rgba, mide, mide).as_ref(), Some(&enlace));
        }
        let (rgba, mide) = pintado("https://ejemplo.org/entra", 5);
        assert_eq!(descifrar(&rgba, mide, mide), None);
        assert_eq!(descifrar(&[0; 400], 10, 10), None);
        assert_eq!(descifrar(&[], 0, 0), None);
    }
}
