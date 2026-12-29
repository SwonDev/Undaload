//! Lo justo de un tipo de letra: qué dibujo le toca a cada letra y cuánto mide. No se pinta nada con él.

/// Un tipo de letra, ya suelto de su colección.
pub(crate) struct Letra {
    b: Vec<u8>,
    por_eme: f64,
    /// Dónde están los anchos y cuántos hay; los demás miden como el último.
    anchos: (usize, usize),
    /// Dónde está la tabla de letras a dibujos.
    letras: Option<usize>,
}

fn n16(b: &[u8], i: usize) -> Option<usize> {
    Some(usize::from(u16::from_be_bytes(
        b.get(i..i + 2)?.try_into().ok()?,
    )))
}

fn n32(b: &[u8], i: usize) -> Option<usize> {
    Some(u32::from_be_bytes(b.get(i..i + 4)?.try_into().ok()?) as usize)
}

impl Letra {
    pub(crate) fn leer(b: Vec<u8>, cara: usize) -> Option<Self> {
        let b = if b.starts_with(b"ttcf") {
            suelta(&b, cara)?
        } else {
            b
        };
        let bien = [&b"\0\x01\0\0"[..], b"true", b"OTTO"];
        if !bien.iter().any(|m| b.starts_with(m)) {
            return None;
        }
        let (cabeza, _) = tabla(&b, 0, b"head")?;
        let (fila, _) = tabla(&b, 0, b"hhea")?;
        let (anchos, mide) = tabla(&b, 0, b"hmtx")?;
        let por_eme = n16(&b, cabeza + 18).filter(|n| *n > 0)? as f64;
        let cuantos = n16(&b, fila + 34)?.min(mide / 4);
        let letras = tabla(&b, 0, b"cmap").and_then(|(i, _)| mejor(&b, i));
        Some(Self {
            anchos: (anchos, cuantos),
            por_eme,
            letras,
            b,
        })
    }

    pub(crate) fn bytes(&self) -> &[u8] {
        &self.b
    }

    /// Sus dibujos van como los de PostScript.
    pub(crate) fn de_postscript(&self) -> bool {
        self.b.starts_with(b"OTTO")
    }

    /// Lo que mide un dibujo, en milésimas del cuerpo.
    pub(crate) fn ancho(&self, cual: u16) -> f64 {
        let (donde, cuantos) = self.anchos;
        let i = usize::from(cual).min(cuantos.saturating_sub(1));
        n16(&self.b, donde + i * 4)
            .filter(|_| cuantos > 0)
            .unwrap_or(0) as f64
            * 1000.0
            / self.por_eme
    }

    /// El dibujo de una letra; el cero es el hueco de las que no tiene.
    pub(crate) fn dibujo(&self, c: char) -> u16 {
        let suyo = self.letras.and_then(|i| {
            let c = c as usize;
            // Los de signos ponen los suyos en una zona aparte.
            busca(&self.b, i, c).or_else(|| (c < 256).then(|| busca(&self.b, i, 0xF000 + c))?)
        });
        suyo.unwrap_or(0) as u16
    }
}

fn tabla(b: &[u8], desde: usize, cual: &[u8; 4]) -> Option<(usize, usize)> {
    (0..n16(b, desde + 4)?).find_map(|i| {
        let i = desde + 12 + i * 16;
        (b.get(i..i + 4)? == cual).then_some(())?;
        let (donde, mide) = (n32(b, i + 8)?, n32(b, i + 12)?);
        (donde.checked_add(mide)? <= b.len()).then_some((donde, mide))
    })
}

/// Una de las letras de una colección, en un archivo para ella sola.
fn suelta(b: &[u8], cara: usize) -> Option<Vec<u8>> {
    let cara = cara.min(n32(b, 8)?.checked_sub(1)?);
    let desde = n32(b, cara.checked_mul(4)? + 12)?;
    let cuantas = n16(b, desde + 4)?.min(64);
    let mut sale = b.get(desde..desde + 4)?.to_vec();
    sale.extend((cuantas as u16).to_be_bytes());
    sale.extend(b.get(desde + 6..desde + 12)?);
    let mut cuerpo = Vec::new();
    let empieza = 12 + cuantas * 16;
    for i in 0..cuantas {
        let i = desde + 12 + i * 16;
        let (donde, mide) = (n32(b, i + 8)?, n32(b, i + 12)?);
        let suya = b.get(donde..donde.checked_add(mide)?)?;
        sale.extend(b.get(i..i + 8)?);
        sale.extend(((empieza + cuerpo.len()) as u32).to_be_bytes());
        sale.extend((mide as u32).to_be_bytes());
        cuerpo.extend(suya);
        cuerpo.resize(cuerpo.len().next_multiple_of(4), 0);
        // Las tablas pueden citarse muchas veces: no más de lo que ocupa la colección entera.
        if cuerpo.len() > b.len() * 2 {
            return None;
        }
    }
    sale.extend(cuerpo);
    Some(sale)
}

/// La tabla que más letras sabe de las que se entienden aquí.
fn mejor(b: &[u8], cmap: usize) -> Option<usize> {
    (0..n16(b, cmap + 2)?.min(64))
        .filter_map(|i| {
            let i = cmap + 4 + i * 8;
            let (quien, como) = (n16(b, i)?, n16(b, i + 2)?);
            let donde = cmap.checked_add(n32(b, i + 4)?)?;
            let vale = match (n16(b, donde)?, quien, como) {
                (12, ..) => 4,
                (4, 3, 1) | (4, 0, _) => 3,
                (4, ..) => 2,
                (0 | 6, ..) => 1,
                _ => return None,
            };
            Some((vale, donde))
        })
        .max_by_key(|(vale, _)| *vale)
        .map(|(_, donde)| donde)
}

fn busca(b: &[u8], t: usize, c: usize) -> Option<usize> {
    let sale = match n16(b, t)? {
        0 => usize::from(*b.get(t + 6 + c).filter(|_| c < 256)?),
        6 => {
            let i = c.checked_sub(n16(b, t + 6)?)?;
            (i < n16(b, t + 8)?).then(|| n16(b, t + 10 + i * 2))??
        }
        4 => {
            let dobles = n16(b, t + 6)?;
            let fines = t + 14;
            let i = (0..dobles / 2).find(|i| n16(b, fines + i * 2).is_some_and(|f| f >= c))?;
            let en = |cual: usize| n16(b, fines + 2 + dobles * cual + i * 2);
            let (empieza, suma, salto) = (en(1)?, en(2)?, en(3)?);
            let suyo = c.checked_sub(empieza)?;
            if salto == 0 {
                (c + suma) & 0xFFFF
            } else {
                match n16(b, fines + 2 + dobles * 3 + i * 2 + salto + suyo * 2)? {
                    0 => 0,
                    g => (g + suma) & 0xFFFF,
                }
            }
        }
        12 => {
            let cuantos = n32(b, t + 12)?;
            let (mut a, mut z) = (0, cuantos.min(b.len() / 12));
            while a < z {
                let m = usize::midpoint(a, z);
                let i = t + 16 + m * 12;
                if n32(b, i + 4)? < c {
                    a = m + 1;
                } else {
                    z = m;
                }
            }
            let i = t + 16 + a * 12;
            (a < cuantos).then_some(())?;
            n32(b, i + 8)?.checked_add(c.checked_sub(n32(b, i)?)?)?
        }
        _ => return None,
    };
    (1..=0xFFFF).contains(&sale).then_some(sale)
}
