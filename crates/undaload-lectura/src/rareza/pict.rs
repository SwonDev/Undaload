//! PICT, la imagen de los Mac de antes: una lista de órdenes de dibujo que casi siempre es una sola foto.

use super::Mapa;
use crate::{Falla, Res, trozo};

struct Lector<'a>(&'a [u8], usize);

impl<'a> Lector<'a> {
    fn trozo(&mut self, n: usize) -> Res<&'a [u8]> {
        trozo(self.0, &mut self.1, n)
    }

    fn u16(&mut self) -> Res<usize> {
        let t = self.trozo(2)?;
        Ok(usize::from(t[0]) << 8 | usize::from(t[1]))
    }

    fn u32(&mut self) -> Res<usize> {
        Ok(self.u16()? << 16 | self.u16()?)
    }

    /// Arriba, izquierda, abajo y derecha.
    fn caja(&mut self) -> Res<[i32; 4]> {
        let mut c = [0; 4];
        for c in &mut c {
            *c = i32::from(self.u16()? as u16 as i16);
        }
        Ok(c)
    }
}

/// Los de disco llevan delante 512 bytes que no dicen nada.
const DELANTE: usize = 512;

pub fn lo_es(cabeza: &[u8]) -> bool {
    cabeza.get(DELANTE + 10..DELANTE + 14) == Some(&[0, 0x11, 2, 0xFF])
        || cabeza.get(DELANTE + 10..DELANTE + 12) == Some(&[0x11, 1])
}

/// Lo que sale: puntos, o una foto que ya viene en otro formato.
pub enum Sale {
    Puntos(Mapa),
    Foto(Vec<u8>),
}

pub fn leer(b: &[u8]) -> Res<Sale> {
    let mut l = Lector(b, DELANTE + 2);
    let [y0, x0, y1, x1] = l.caja()?;
    let (ancho, alto) = (usize::try_from(x1 - x0), usize::try_from(y1 - y0));
    let (Ok(ancho), Ok(alto)) = (ancho, alto) else {
        return Err(Falla::Danado);
    };
    let nuevo = b.get(DELANTE + 10) == Some(&0);
    l.trozo(if nuevo { 4 } else { 2 })?;
    let mut m = Mapa::nuevo(ancho, alto)?;
    m.puntos.fill(255);
    let mut hay = false;
    while let Ok(op) = if nuevo {
        l.u16()
    } else {
        l.trozo(1).map(|t| usize::from(t[0]))
    } {
        let salta = match op {
            0xFF => break,
            0x00
            | 0x1C
            | 0x1E
            | 0x38..=0x3C
            | 0x48..=0x4C
            | 0x58..=0x5C
            | 0x78..=0x7C
            | 0x88..=0x8C
            | 0x17..=0x19 => 0,
            0x03..=0x05 | 0x08 | 0x0D | 0x15 | 0x16 | 0xA0 | 0x23 => 2,
            0x68..=0x6C | 0x06 | 0x07 | 0x0B | 0x0C | 0x0E | 0x0F | 0x21 => 4,
            0x60..=0x64 => 12,
            0x1A | 0x1B | 0x1D | 0x1F | 0x22 => 6,
            0x02 | 0x09 | 0x0A | 0x10 | 0x20 | 0x30..=0x34 | 0x40..=0x44 | 0x50..=0x54 => 8,
            0x01 | 0x70..=0x77 | 0x80..=0x87 => l.u16()?.saturating_sub(2),
            0x28 => {
                l.trozo(4)?;
                usize::from(l.trozo(1)?[0])
            }
            0x29 | 0x2A => {
                l.trozo(1)?;
                usize::from(l.trozo(1)?[0])
            }
            0x2B => {
                l.trozo(2)?;
                usize::from(l.trozo(1)?[0])
            }
            0x24..=0x27 | 0x2C..=0x2F => l.u16()?,
            0x90 | 0x91 | 0x98..=0x9B => {
                puntos(&mut l, op, &mut m, (x0, y0))?;
                hay = true;
                0
            }
            0xA1 => {
                l.trozo(2)?;
                l.u16()?
            }
            0x0C00 => 24,
            0x8200 => {
                // Una foto tal cual, detrás de su ficha.
                let mide = l.u32()?;
                let t = l.trozo(mide)?;
                let i = t
                    .windows(3)
                    .position(|v| v == b"\xff\xd8\xff")
                    .ok_or(Falla::NoEs)?;
                return Ok(Sale::Foto(t[i..].to_vec()));
            }
            0xD0..=0xFE | 0x8100..=0xFFFF => l.u32()?,
            0x0100..=0x7FFF => op >> 8 << 1,
            _ => return Err(Falla::NoEs),
        };
        l.trozo(salta)?;
        if nuevo && l.1 & 1 != 0 {
            l.1 += 1;
        }
    }
    if hay {
        Ok(Sale::Puntos(m))
    } else {
        Err(Falla::NoEs)
    }
}

/// Un trozo de foto: su paleta, si la tiene, y sus filas apretadas.
fn puntos(l: &mut Lector<'_>, op: usize, m: &mut Mapa, (x0, y0): (i32, i32)) -> Res<()> {
    let directo = op & 0xFE == 0x9A;
    if directo {
        l.trozo(4)?;
    }
    let fila = l.u16()?;
    let en_color = directo || fila & 0x8000 != 0;
    let fila = fila & 0x7FFF;
    let caja = l.caja()?;
    let (mut bits, mut canales, mut apretado) = (1, 1, 0);
    let mut paleta = vec![[255_u8; 3], [0; 3]];
    if en_color {
        l.trozo(2)?;
        apretado = l.u16()?;
        l.trozo(14)?;
        bits = l.u16()?;
        canales = l.u16()?;
        l.trozo(14)?;
        if !directo {
            l.trozo(6)?;
            let n = l.u16()? + 1;
            paleta = vec![[0; 3]; 256];
            for i in 0..n {
                let cual = l.u16()?;
                let c = l.trozo(6)?;
                // Sin sus números, van seguidos.
                let cual = if cual & 0x8000 != 0 { i } else { cual };
                if let Some(p) = paleta.get_mut(cual) {
                    *p = [c[0], c[2], c[4]];
                }
            }
        }
    }
    let _de = l.caja()?;
    let a = l.caja()?;
    l.trozo(2)?;
    if op & 1 != 0 {
        // La forma por la que se recorta: se pinta entera.
        let mide = l.u16()?;
        l.trozo(mide.saturating_sub(2))?;
    }
    let ancho = usize::try_from(caja[3] - caja[1]).map_err(|_| Falla::Danado)?;
    let alto = usize::try_from(caja[2] - caja[0]).map_err(|_| Falla::Danado)?;
    let suelta = fila < 8 || apretado == 1;
    let de_dos = bits == 16;
    let mut linea = Vec::new();
    for y in 0..alto {
        if suelta {
            linea.clear();
            linea.extend(l.trozo(fila)?);
        } else {
            let mide = if fila > 250 {
                l.u16()?
            } else {
                usize::from(l.trozo(1)?[0])
            };
            soltar(l.trozo(mide)?, de_dos, &mut linea);
        }
        let byte = |i: usize| linea.get(i).copied().unwrap_or(0);
        for x in 0..ancho {
            let color = match bits {
                32 if suelta || apretado == 2 => {
                    let paso = if apretado == 2 { 3 } else { 4 };
                    let i = x * paso + paso - 3;
                    [byte(i), byte(i + 1), byte(i + 2)]
                }
                // Cada fila lleva seguido todo el rojo, luego el verde y luego el azul.
                32 => {
                    let i = (canales.max(3) - 3) * ancho + x;
                    [byte(i), byte(i + ancho), byte(i + 2 * ancho)]
                }
                16 => {
                    let v = usize::from(byte(x * 2)) << 8 | usize::from(byte(x * 2 + 1));
                    [v >> 10, v >> 5, v].map(|c| ((c & 31) * 255 / 31) as u8)
                }
                1 | 2 | 4 | 8 => {
                    let bit = x * bits;
                    let v = byte(bit / 8) >> (8 - bits - bit % 8) & ((1_u16 << bits) - 1) as u8;
                    paleta.get(usize::from(v)).copied().unwrap_or_default()
                }
                _ => return Err(Falla::NoEs),
            };
            let (px, py) = (a[1] - x0 + x as i32, a[0] - y0 + y as i32);
            if let (Ok(px), Ok(py)) = (usize::try_from(px), usize::try_from(py)) {
                m.poner(px, py, [color[0], color[1], color[2], 255]);
            }
        }
    }
    Ok(())
}

/// PackBits: tantos iguales, o tantos distintos. En las de 16 bits se cuenta de dos en dos.
fn soltar(b: &[u8], de_dos: bool, sale: &mut Vec<u8>) {
    sale.clear();
    let (paso, mut i) = (1 + usize::from(de_dos), 0);
    while let Some(n) = b.get(i) {
        i += 1;
        let n = *n as i8;
        if n == -128 {
            continue;
        }
        if n < 0 {
            let t = b.get(i..i + paso).unwrap_or_default();
            for _ in 0..1 - i32::from(n) {
                sale.extend(t);
            }
            i += paso;
        } else {
            let mide = (usize::from(n as u8) + 1) * paso;
            sale.extend(b.get(i..i + mide).unwrap_or(b.get(i..).unwrap_or_default()));
            i += mide;
        }
    }
}
