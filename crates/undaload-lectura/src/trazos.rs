//! Dibujos de Windows (WMF y EMF): las órdenes con las que se pintaron, pasadas a un SVG.

use crate::{Falla, Fuente, Res};

const MAX_ARCHIVO: u64 = 64 << 20;
const MAX_SVG: usize = 128 << 20;

pub fn lo_es(cabeza: &[u8]) -> bool {
    es_emf(cabeza)
        || cabeza.starts_with(&[0xD7, 0xCD, 0xC6, 0x9A])
        || cabeza.starts_with(&[1, 0, 9, 0, 0, 3])
        || cabeza.starts_with(&[2, 0, 9, 0, 0, 3])
}

fn es_emf(cabeza: &[u8]) -> bool {
    cabeza.starts_with(&[1, 0, 0, 0]) && cabeza.get(40..44) == Some(b" EMF")
}

pub fn dibujar(fuente: &mut dyn Fuente) -> Res<String> {
    let tamano = fuente.seek(std::io::SeekFrom::End(0))?;
    fuente.rewind()?;
    let b = crate::entero(fuente, tamano, MAX_ARCHIVO)?;
    let svg = if es_emf(&b) {
        emf_core::converter::convert_to_svg(&b[..]).map_err(|_| Falla::Danado)?
    } else {
        wmf_core::converter::convert_to_svg(&b[..]).map_err(|_| Falla::Danado)?
    };
    if svg.len() > MAX_SVG {
        return Err(Falla::Demasiado);
    }
    let mut svg = String::from_utf8(svg).map_err(|_| Falla::Danado)?;
    if let Some((ancho, alto)) = ventana(&b)
        && let Some(i) = svg.find("viewBox=\"")
        && let Some(fin) = svg[i + 9..].find('"')
    {
        svg.replace_range(i + 9..i + 9 + fin, &format!("0 0 {ancho} {alto}"));
    }
    con_medida(&svg)
}

/// Los que dicen cuánto miden en el papel dibujan en otra medida, la de su ventana, que llena ese papel. Aquí solo
/// importa la segunda. Nada si no la dice o no empieza en el cero.
fn ventana(b: &[u8]) -> Option<(i16, i16)> {
    if !b.starts_with(&[0xD7, 0xCD, 0xC6, 0x9A]) {
        return None;
    }
    let n = |i: usize| Some(i16::from_le_bytes(b.get(i..i + 2)?.try_into().ok()?));
    let (mut va, mut desde) = (22 + 18, None);
    for _ in 0..64 {
        let mide = u32::from_le_bytes(b.get(va..va + 4)?.try_into().ok()?) as usize;
        match n(va + 4)? {
            0x020B => desde = Some((n(va + 8)?, n(va + 6)?)),
            0x020C if desde == Some((0, 0)) => {
                let suya = (n(va + 8)?, n(va + 6)?);
                return Some(suya).filter(|v| v.0 > 0 && v.1 > 0);
            }
            0x020C => return None,
            _ => {}
        }
        va = va.checked_add(mide.max(3).checked_mul(2)?)?;
    }
    None
}

/// Solo trae sus proporciones: sin una medida, macOS lo pintaría del tamaño de un sello.
fn con_medida(svg: &str) -> Res<String> {
    const LADO: f64 = 1200.0;
    let caja = svg
        .split_once("viewBox=\"")
        .and_then(|r| r.1.split_once('"'))
        .ok_or(Falla::Vacio)?
        .0;
    let n: Vec<f64> = caja
        .split_whitespace()
        .filter_map(|n| n.parse().ok())
        .collect();
    let [_, _, ancho, alto] = n[..] else {
        return Err(Falla::Danado);
    };
    // Sin nada dentro no hay dibujo, aunque el archivo esté bien.
    let vacio = ![
        "<path", "<image", "<text", "<poly", "<rect", "<line", "<ellipse", "<circle",
    ]
    .iter()
    .any(|e| svg.contains(e));
    if vacio || !(ancho > 0.0 && alto > 0.0) {
        return Err(Falla::Vacio);
    }
    let k = LADO / ancho.max(alto);
    let medida = format!(
        "<svg width=\"{:.0}\" height=\"{:.0}\" ",
        (ancho * k).max(1.0),
        (alto * k).max(1.0)
    );
    Ok(svg.replacen("<svg ", &medida, 1))
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use std::io::Cursor;

    /// Un cuadrado de un trazo, en las órdenes de Windows 3.
    fn wmf() -> Vec<u8> {
        let mut b = vec![0xD7, 0xCD, 0xC6, 0x9A, 0, 0];
        for n in [0_i16, 0, 100, 50, 96] {
            b.extend(n.to_le_bytes());
        }
        b.extend([0; 4]);
        let suma = b
            .as_chunks::<2>()
            .0
            .iter()
            .fold(0, |s, w| s ^ u16::from_le_bytes(*w));
        b.extend(suma.to_le_bytes());
        let ordenes: [(u16, &[i16]); 4] = [
            (0x020B, &[0, 0]),
            (0x020C, &[50, 100]),
            (0x041B, &[40, 90, 10, 10]),
            (0, &[]),
        ];
        let palabras: usize = ordenes.iter().map(|o| 3 + o.1.len()).sum();
        b.extend([1, 0, 9, 0, 0, 3]);
        b.extend((palabras as u32 + 9).to_le_bytes());
        b.extend([0, 0]);
        b.extend(7_u32.to_le_bytes());
        b.extend([0, 0]);
        for (que, con) in ordenes {
            b.extend((3 + con.len() as u32).to_le_bytes());
            b.extend(que.to_le_bytes());
            for n in con {
                b.extend(n.to_le_bytes());
            }
        }
        b
    }

    #[test]
    fn un_dibujo_de_windows_sale_en_trazos_y_con_medida() {
        let b = wmf();
        assert!(lo_es(&b));
        let svg = dibujar(&mut Cursor::new(b.clone())).expect("se dibuja");
        assert!(
            svg.starts_with("<svg width=\"1200\" height=\"600\""),
            "{svg}"
        );
        assert!(dibujar(&mut Cursor::new(b[..30].to_vec())).is_err());
    }
}
