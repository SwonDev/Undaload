//! Las de juegos y programas de antes: los personajes de MikuMikuDance (PMX) y LightWave (LWO).

use super::{Malla, V3};
use crate::{Falla, Res, trozo};

struct Lector<'a>(&'a [u8], usize);

impl<'a> Lector<'a> {
    fn trozo(&mut self, n: usize) -> Res<&'a [u8]> {
        trozo(self.0, &mut self.1, n)
    }

    fn u8(&mut self) -> Res<u8> {
        Ok(self.trozo(1)?[0])
    }

    fn cuenta(&mut self) -> Res<usize> {
        let t = self.trozo(4)?;
        usize::try_from(i32::from_le_bytes([t[0], t[1], t[2], t[3]])).map_err(|_| Falla::Danado)
    }

    fn terna(&mut self) -> Res<V3> {
        let t = self.trozo(12)?.as_chunks::<4>().0;
        Ok([0, 1, 2].map(|i| f32::from_le_bytes(t[i])))
    }

    fn texto(&mut self) -> Res<()> {
        let n = self.cuenta()?;
        self.trozo(n).map(drop)
    }

    fn indice(&mut self, mide: u8) -> Res<u32> {
        Ok(match self.trozo(usize::from(mide))? {
            [a] => u32::from(*a),
            [a, b] => u32::from(u16::from_le_bytes([*a, *b])),
            [a, b, c, d] => u32::from_le_bytes([*a, *b, *c, *d]),
            _ => return Err(Falla::Danado),
        })
    }
}

pub(super) fn pmx(b: &[u8]) -> Res<Malla> {
    let mut l = Lector(b, 8);
    let n = usize::from(l.u8()?);
    let g = l.trozo(n)?;
    let [_, aparte, de_punto, de_textura, _, de_hueso, ..] = *g else {
        return Err(Falla::Danado);
    };
    for _ in 0..4 {
        l.texto()?;
    }
    let mut m = Malla::nueva(t!("Personaje de MikuMikuDance"));
    for _ in 0..l.cuenta()? {
        let [x, y, z] = l.terna()?;
        // Mira hacia el otro lado que los demás.
        m.punto([x, y, -z])?;
        l.trozo(20 + usize::from(aparte) * 16)?;
        let hueso = usize::from(de_hueso);
        let pesa = match l.u8()? {
            0 => hueso,
            1 => hueso * 2 + 4,
            2 | 4 => hueso * 4 + 16,
            3 => hueso * 2 + 40,
            _ => return Err(Falla::Danado),
        };
        l.trozo(pesa + 4)?;
    }
    let n = l.cuenta()?;
    if n > b.len() {
        return Err(Falla::Danado);
    }
    let mut lados = Vec::with_capacity(n);
    for _ in 0..n {
        lados.push(l.indice(de_punto)?);
    }
    for _ in 0..l.cuenta()? {
        l.texto()?;
    }
    let mut va = 0;
    for _ in 0..l.cuenta()? {
        l.texto()?;
        l.texto()?;
        let color = l.terna()?.map(|n| (n.clamp(0.0, 1.0) * 255.0) as u8);
        l.trozo(4 + 16 + 12 + 1 + 20 + usize::from(de_textura) * 2 + 1)?;
        let propio = l.u8()? == 0;
        l.trozo(if propio { usize::from(de_textura) } else { 1 })?;
        l.texto()?;
        let suyos = l.cuenta()?.min(lados.len() - va);
        for c in lados[va..va + suyos].as_chunks::<3>().0 {
            m.cara([c[0], c[2], c[1]], Some(color))?;
        }
        va += suyos;
    }
    m.reparos.push(t!("se ve sin sus texturas").to_owned());
    m.acabar(false)
}

pub(super) fn lwo(b: &[u8]) -> Res<Malla> {
    let nuevo = b.get(8..12) == Some(b"LWO2");
    let u16_en = |t: &[u8], i: usize| {
        t.get(i..i + 2)
            .map(|t| usize::from(u16::from_be_bytes([t[0], t[1]])))
    };
    let f32_en = |t: &[u8], i: usize| {
        t.get(i..i + 4)
            .map(|t| f32::from_be_bytes([t[0], t[1], t[2], t[3]]))
    };
    // Un índice ocupa dos bytes o, si empieza por 255, cuatro.
    let largo = |t: &[u8], i: &mut usize| -> Option<usize> {
        if t.get(*i)? == &0xFF {
            let n = t.get(*i + 1..*i + 4)?;
            *i += 4;
            return Some(usize::from(n[0]) << 16 | usize::from(n[1]) << 8 | usize::from(n[2]));
        }
        *i += 2;
        u16_en(t, *i - 2)
    };
    let mut m = Malla::nueva(t!("Objeto de LightWave"));
    let (mut base, mut va) = (0, 12);
    // Cada cara, con el número de su superficie; y las superficies, por su nombre.
    let mut caras: Vec<(Vec<u32>, usize)> = Vec::new();
    let mut desde = 0;
    let mut nombres: Vec<Vec<u8>> = Vec::new();
    let mut colores = std::collections::HashMap::new();
    while let Some(cabeza) = b.get(va..va + 8) {
        let mide = u32::from_be_bytes([cabeza[4], cabeza[5], cabeza[6], cabeza[7]]) as usize;
        let t = &b[va + 8..(va + 8).saturating_add(mide).min(b.len())];
        va = (va + 8).saturating_add(mide.next_multiple_of(2));
        match &cabeza[..4] {
            b"PNTS" => {
                base = m.puntos.len() as u32;
                for p in t.as_chunks::<12>().0 {
                    let n = |i| f32_en(p, i).unwrap_or(f32::NAN);
                    m.punto([n(0), n(4), -n(8)])?;
                }
            }
            b"POLS" => {
                desde = caras.len();
                let mut i = if nuevo { 4 } else { 0 };
                if nuevo && !matches!(t.get(..4), Some(b"FACE" | b"PTCH" | b"SUBD")) {
                    continue;
                }
                while let Some(n) = u16_en(t, i) {
                    i += 2;
                    let mut lados = Vec::new();
                    for _ in 0..n & 0x3FF {
                        let v = if nuevo {
                            largo(t, &mut i)
                        } else {
                            i += 2;
                            u16_en(t, i - 2)
                        };
                        lados.push(base + v.ok_or(Falla::Danado)? as u32);
                    }
                    let mut suya = usize::MAX;
                    if !nuevo {
                        let s = u16_en(t, i).ok_or(Falla::Danado)? as u16 as i16;
                        i += 2;
                        suya = usize::from(s.unsigned_abs()).wrapping_sub(1);
                    }
                    lados.reverse();
                    caras.push((lados, suya));
                }
            }
            b"TAGS" | b"SRFS" => {
                nombres = t
                    .split(|c| *c == 0)
                    .filter(|n| !n.is_empty())
                    .map(<[u8]>::to_vec)
                    .collect();
            }
            b"PTAG" if t.starts_with(b"SURF") => {
                let mut i = 4;
                while let Some(cual) = largo(t, &mut i) {
                    let Some(s) = u16_en(t, i) else { break };
                    i += 2;
                    if let Some(c) = caras.get_mut(desde + cual) {
                        c.1 = s;
                    }
                }
            }
            b"SURF" => {
                let fin = t.iter().position(|c| *c == 0).unwrap_or(t.len());
                let mut i = (fin + 1).next_multiple_of(2);
                if nuevo {
                    i += t
                        .get(i..)
                        .and_then(|r| r.iter().position(|c| *c == 0))
                        .map_or(2, |n| (n + 1).next_multiple_of(2));
                }
                while let (Some(cual), Some(n)) = (t.get(i..i + 4), u16_en(t, i + 4)) {
                    if cual == b"COLR" {
                        let c = if nuevo {
                            [0, 4, 8].map(|e| {
                                (f32_en(t, i + 6 + e).unwrap_or(0.7).clamp(0.0, 1.0) * 255.0) as u8
                            })
                        } else {
                            [0, 1, 2].map(|e| t.get(i + 6 + e).copied().unwrap_or(180))
                        };
                        colores.insert(t[..fin].to_vec(), c);
                        break;
                    }
                    i += 6 + n.next_multiple_of(2);
                }
            }
            _ => {}
        }
    }
    for (lados, suya) in caras {
        if lados.len() >= 3 {
            let color = nombres.get(suya).and_then(|n| colores.get(n)).copied();
            m.poligono(&lados, color)?;
        }
    }
    m.acabar(false)
}
