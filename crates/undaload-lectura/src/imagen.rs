//! Lo que mide una imagen, por su cabecera y sin decodificarla: hace falta para hacerle sitio en la página.

/// Bytes del principio que bastan casi siempre.
pub(crate) const CABECERA: usize = 256 << 10;

/// Ancho y alto en píxeles.
pub(crate) fn medida(b: &[u8]) -> Option<(u32, u32)> {
    let be16 = |i: usize| {
        Some(u32::from(u16::from_be_bytes(
            b.get(i..i + 2)?.try_into().ok()?,
        )))
    };
    let le16 = |i: usize| {
        Some(u32::from(u16::from_le_bytes(
            b.get(i..i + 2)?.try_into().ok()?,
        )))
    };
    let be32 = |i: usize| Some(u32::from_be_bytes(b.get(i..i + 4)?.try_into().ok()?));
    let le24 = |i: usize| Some(le16(i)? | (u32::from(*b.get(i + 2)?) << 16));
    let (ancho, alto) = if b.starts_with(b"\x89PNG\r\n\x1a\n") {
        (be32(16)?, be32(20)?)
    } else if b.starts_with(b"GIF8") {
        (le16(6)?, le16(8)?)
    } else if b.starts_with(b"BM") {
        (le16(18)?, le16(22)?)
    } else if b.starts_with(b"RIFF") && b.get(8..12) == Some(b"WEBP") {
        match b.get(12..16)? {
            b"VP8X" => (le24(24)? + 1, le24(27)? + 1),
            b"VP8L" => {
                let n = u32::from_le_bytes(b.get(21..25)?.try_into().ok()?);
                ((n & 0x3fff) + 1, ((n >> 14) & 0x3fff) + 1)
            }
            b"VP8 " => (le16(26)? & 0x3fff, le16(28)? & 0x3fff),
            _ => return None,
        }
    } else if b.starts_with(&[0xff, 0xd8]) {
        let mut i = 2;
        loop {
            while *b.get(i)? != 0xff {
                i += 1;
            }
            while *b.get(i)? == 0xff {
                i += 1;
            }
            let marca = *b.get(i)?;
            i += 1;
            if matches!(marca, 0xc0..=0xcf) && !matches!(marca, 0xc4 | 0xc8 | 0xcc) {
                break (be16(i + 5)?, be16(i + 3)?);
            }
            if !matches!(marca, 0x01 | 0xd0..=0xd9) {
                i += be16(i)?.max(2) as usize;
            }
        }
    } else {
        return de_svg(b);
    };
    (ancho > 0 && alto > 0).then_some((ancho, alto))
}

fn de_svg(b: &[u8]) -> Option<(u32, u32)> {
    let principio = String::from_utf8_lossy(&b[..b.len().min(8192)]);
    let etiqueta = &principio[principio.find("<svg")? + 4..];
    let etiqueta = &etiqueta[..etiqueta.find('>')?];
    let vale = |n: f32| (1.0..1e6).contains(&n).then_some(n);
    let lado = |cual: &str| {
        let dicho = crate::html::atributo(etiqueta, cual)?;
        let dicho = dicho.trim();
        let fin = dicho.find(|c: char| !c.is_ascii_digit() && c != '.');
        let (n, unidad) = dicho.split_at(fin.unwrap_or(dicho.len()));
        // «ex» es lo que mide una equis: las fórmulas se miden así.
        let por = match unidad.trim() {
            "" | "px" => 1.0,
            "pt" => 4.0 / 3.0,
            "ex" => 8.0,
            "em" => 16.0,
            _ => return None,
        };
        vale(n.parse::<f32>().ok()? * por)
    };
    let marco = || {
        let dicho = crate::html::atributo(etiqueta, "viewBox")?;
        let n: Vec<f32> = dicho
            .split([' ', ','])
            .filter_map(|n| n.parse().ok())
            .collect();
        Some((vale(*n.get(2)?)?, vale(*n.get(3)?)?))
    };
    let (ancho, alto) = lado("width").zip(lado("height")).or_else(marco)?;
    Some((ancho as u32, alto as u32))
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn se_sabe_lo_que_mide_sin_abrirla() {
        let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
        png.extend([0, 0, 2, 0, 0, 0, 1, 0]);
        assert_eq!(medida(&png), Some((512, 256)));
        let jpeg = [
            0xff, 0xd8, 0xff, 0xe0, 0, 4, 1, 2, 0xff, 0xc0, 0, 17, 8, 0, 100, 0, 200, 3,
        ];
        assert_eq!(medida(&jpeg), Some((200, 100)));
        assert_eq!(
            medida(b"<?xml version='1.0'?><svg viewBox=\"0 0 30 40\" xmlns=\"x\">"),
            Some((30, 40))
        );
        assert_eq!(
            medida(b"<svg width='21.605ex' height=\"6.676ex\" viewBox='0 -1796 9302 2874.4'>"),
            Some((172, 53))
        );
        // Cortadas o mentirosas, no se sabe; no se cae.
        for corte in 0..png.len() {
            let _ = medida(&png[..corte]);
        }
        for corte in 0..jpeg.len() {
            let _ = medida(&jpeg[..corte]);
        }
        assert_eq!(medida(&[0xff, 0xd8, 0xff, 0xff, 0xff]), None);
    }
}
