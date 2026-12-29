//! Qué se puede saber de la imagen de un juego sin que nadie la mire: si está toda negra y si se ha quedado quieta. Las
//! fotos las hace el propio motor de su ventana y de ninguna otra; se miden y se borran.

use std::io::BufReader;
use std::path::{Path, PathBuf};

/// Lo que se lee de una: la luz de unos cuantos puntos, repartidos.
type Luces = Vec<u8>;

/// Los puntos que se miran por lado.
const POR_LADO: usize = 64;
/// Lo que mide como mucho una que se abre.
const TOPE: u32 = 16_384;

/// Lo que dicen dos fotos seguidas.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Aspecto {
    pub negra: Option<bool>,
    pub quieta: Option<bool>,
}

/// Compara dos tandas de fotos, y las borra.
#[must_use]
pub fn medir(antes: &[PathBuf], ahora: &[PathBuf]) -> Aspecto {
    let (a, b) = (la_grande(antes), la_grande(ahora));
    for r in antes.iter().chain(ahora) {
        let _ = std::fs::remove_file(r);
    }
    let negra = b
        .as_ref()
        .map(|b| b.iter().filter(|l| **l > 10).count() * 200 < b.len());
    let quieta = a.zip(b).map(|(a, b)| {
        let cambian = a
            .iter()
            .zip(&b)
            .filter(|(x, y)| x.abs_diff(**y) > 6)
            .count();
        cambian * 500 < a.len()
    });
    Aspecto { negra, quieta }
}

/// La del juego es la más grande. Las que hace de lo que pinta la tarjeta no llevan la barra de la ventana.
fn la_grande(rutas: &[PathBuf]) -> Option<Luces> {
    let pintada = |r: &&PathBuf| r.to_string_lossy().contains("-frame");
    let pintadas: Vec<&PathBuf> = rutas.iter().filter(pintada).collect();
    let (que, barra) = if pintadas.is_empty() {
        (rutas.iter().collect(), true)
    } else {
        (pintadas, false)
    };
    let grande = que
        .into_iter()
        .max_by_key(|r| r.metadata().map_or(0, |m| m.len()))?;
    luces(grande, barra)
}

fn luces(ruta: &Path, con_barra: bool) -> Option<Luces> {
    let mut lector = png::Decoder::new(BufReader::new(crate::dentro::abrir_suelto(ruta).ok()?));
    lector.set_transformations(png::Transformations::normalize_to_color8());
    let mut lector = lector.read_info().ok()?;
    let (ancho, alto) = (lector.info().width, lector.info().height);
    if ancho == 0 || alto == 0 || ancho > TOPE || alto > TOPE {
        return None;
    }
    let mut puntos = vec![0; lector.output_buffer_size()?];
    let datos = lector.next_frame(&mut puntos).ok()?;
    let (canales, linea) = (datos.color_type.samples(), datos.line_size);
    let (ancho, alto) = (ancho as usize, alto as usize);
    // La barra de título es clara y engañaría.
    let desde = if con_barra { alto / 8 } else { 0 };
    let mut luces = Vec::with_capacity(POR_LADO * POR_LADO);
    for i in 0..POR_LADO {
        let y = desde + (alto - desde) * i / POR_LADO;
        for j in 0..POR_LADO {
            let punto = puntos.get(y * linea + ancho * j / POR_LADO * canales..)?;
            let color = &punto[..canales.min(3)];
            luces.push(color.iter().copied().max()?);
        }
    }
    Some(luces)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::File;

    fn foto(nombre: &str, luz: impl Fn(u32, u32) -> u8) -> PathBuf {
        let r =
            std::env::temp_dir().join(format!("undaload-foto-{nombre}-{}.png", std::process::id()));
        let mut e = png::Encoder::new(File::create(&r).expect("archivo"), 320, 200);
        e.set_color(png::ColorType::Rgb);
        let datos: Vec<u8> = (0..200)
            .flat_map(|y| (0..320).map(move |x| (x, y)))
            .flat_map(|(x, y)| [luz(x, y); 3])
            .collect();
        let mut e = e.write_header().expect("cabecera");
        e.write_image_data(&datos).expect("puntos");
        r
    }

    #[test]
    fn distingue_negra_quieta_y_en_marcha() {
        let negro = |_, _| 0;
        let dibujo = |x: u32, _| (x % 256) as u8;
        let movido = |x: u32, _| ((x + 40) % 256) as u8;
        let de = |a: PathBuf, b: PathBuf| {
            let fin = medir(std::slice::from_ref(&a), std::slice::from_ref(&b));
            assert!(!a.exists() && !b.exists(), "se borran");
            (fin.negra, fin.quieta)
        };
        let si_no = |a, b| (Some(a), Some(b));
        assert_eq!(
            de(foto("a-frame", negro), foto("b-frame", negro)),
            si_no(true, true)
        );
        assert_eq!(
            de(foto("c-frame", dibujo), foto("d-frame", dibujo)),
            si_no(false, true)
        );
        assert_eq!(
            de(foto("e-frame", dibujo), foto("f-frame", movido)),
            si_no(false, false)
        );
        // Con la ventana entera, la barra de arriba no cuenta.
        let con_barra = |_, y: u32| if y < 20 { 230 } else { 0 };
        assert_eq!(
            de(foto("g", con_barra), foto("h", con_barra)),
            si_no(true, true)
        );
    }

    #[test]
    fn sin_foto_no_se_dice_nada() {
        assert_eq!(medir(&[], &[]), Aspecto::default());
        let rota =
            std::env::temp_dir().join(format!("undaload-foto-rota-{}.png", std::process::id()));
        std::fs::write(&rota, "no es una foto").expect("escribir");
        assert_eq!(medir(&[], &[rota]), Aspecto::default());
    }
}
