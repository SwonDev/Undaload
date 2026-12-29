//! Aseprite, el dibujo de puntos de los juegos: capas, cuadros y paleta. Sale como un PNG que se mueve si tiene varios
//! cuadros. Los modos de mezcla raros se ven como el normal.

use std::io::{Read as _, Write as _};

use super::MAX_PUNTOS;
use crate::{Falla, Res, trozo};

const MAX_CUADROS: usize = 2_000;
const MAX_CAPAS: usize = 4_000;

struct Lector<'a>(&'a [u8], usize);

impl<'a> Lector<'a> {
    fn trozo(&mut self, n: usize) -> Res<&'a [u8]> {
        trozo(self.0, &mut self.1, n)
    }

    fn u8(&mut self) -> Res<u8> {
        Ok(self.trozo(1)?[0])
    }

    fn u16(&mut self) -> Res<u16> {
        let t = self.trozo(2)?;
        Ok(u16::from_le_bytes([t[0], t[1]]))
    }

    fn i16(&mut self) -> Res<i32> {
        self.u16().map(|n| i32::from(n as i16))
    }

    fn u32(&mut self) -> Res<usize> {
        let t = self.trozo(4)?;
        Ok(u32::from_le_bytes([t[0], t[1], t[2], t[3]]) as usize)
    }
}

struct Capa {
    se_ve: bool,
    opaca: u8,
    /// La que se hace con baldosas, y de qué juego.
    baldosas: Option<usize>,
}

#[derive(Clone)]
struct Trozo {
    capa: usize,
    x: i32,
    y: i32,
    opaco: u8,
    ancho: usize,
    puntos: Vec<u8>,
    baldosas: bool,
}

struct Juego {
    ancho: usize,
    alto: usize,
    puntos: Vec<u8>,
}

fn suelto(b: &[u8], mide: usize) -> Res<Vec<u8>> {
    let mut sale = Vec::new();
    flate2::read::ZlibDecoder::new(b)
        .take(mide as u64)
        .read_to_end(&mut sale)?;
    // De uno cortado, lo que haya: el resto, transparente.
    sale.resize(mide, 0);
    Ok(sale)
}

pub fn lo_es(cabeza: &[u8]) -> bool {
    cabeza.len() > 128 && cabeza[4..6] == [0xE0, 0xA5]
}

pub fn leer(b: &[u8]) -> Res<Vec<u8>> {
    if !lo_es(b) {
        return Err(Falla::Danado);
    }
    let mut l = Lector(b, 6);
    let (cuadros, ancho, alto) = (
        usize::from(l.u16()?),
        usize::from(l.u16()?),
        usize::from(l.u16()?),
    );
    let por_punto = match l.u16()? {
        32 => 4,
        16 => 2,
        8 => 1,
        _ => return Err(Falla::Danado),
    };
    let con_opacidad = l.u32()? & 1 != 0;
    let transparente = b[28];
    let puntos = ancho * alto;
    if puntos == 0 || cuadros == 0 {
        return Err(Falla::Vacio);
    }
    if cuadros > MAX_CUADROS || puntos.saturating_mul(cuadros) > MAX_PUNTOS {
        return Err(Falla::Demasiado);
    }
    let mut paleta = [[0, 0, 0, 255_u8]; 256];
    let mut capas: Vec<Capa> = Vec::new();
    // Un grupo que no se ve esconde lo que lleva dentro.
    let mut grupos: Vec<bool> = Vec::new();
    let mut juegos: Vec<Juego> = Vec::new();
    let mut antes: Vec<Vec<Trozo>> = Vec::new();
    let mut sale: Vec<(Vec<u8>, u16)> = Vec::new();
    let tope = |ancho: usize, alto: usize| -> Res<usize> {
        ancho
            .checked_mul(alto)
            .filter(|n| *n <= MAX_PUNTOS / 4)
            .ok_or(Falla::Demasiado)
    };
    l.1 = 128;
    for _ in 0..cuadros {
        let desde = l.1;
        let Ok(mide) = l.u32() else { break };
        if l.u16()? != 0xF1FA {
            return Err(Falla::Danado);
        }
        let (pocos, dura) = (usize::from(l.u16()?), l.u16()?);
        l.trozo(2)?;
        let cuantos = match l.u32()? {
            0 => pocos,
            n => n,
        };
        let mut suyos: Vec<Trozo> = Vec::new();
        for _ in 0..cuantos {
            let principio = l.1;
            let Ok(mide) = l.u32() else { break };
            let que = l.u16()?;
            let fin = principio.checked_add(mide.max(6)).ok_or(Falla::Danado)?;
            let mut t = Lector(b.get(..fin.min(b.len())).ok_or(Falla::Danado)?, l.1);
            match que {
                0x2004 => {
                    let (marcas, clase, hondo) = (t.u16()?, t.u16()?, usize::from(t.u16()?));
                    t.trozo(6)?;
                    let opaca = t.u8()?;
                    t.trozo(3)?;
                    let n = usize::from(t.u16()?);
                    t.trozo(n)?;
                    let baldosas = if clase == 2 { Some(t.u32()?) } else { None };
                    grupos.truncate(hondo);
                    let se_ve = marcas & 1 != 0 && grupos.iter().all(|g| *g);
                    grupos.push(se_ve);
                    capas.push(Capa {
                        se_ve,
                        opaca: if con_opacidad { opaca } else { 255 },
                        baldosas,
                    });
                    if capas.len() > MAX_CAPAS {
                        return Err(Falla::Demasiado);
                    }
                }
                0x2005 => {
                    let (capa, x, y, opaco) = (usize::from(t.u16()?), t.i16()?, t.i16()?, t.u8()?);
                    let clase = t.u16()?;
                    t.trozo(7)?;
                    if clase == 1 {
                        // El mismo que en otro cuadro.
                        let cual = usize::from(t.u16()?);
                        if let Some(c) = antes
                            .get(cual)
                            .and_then(|c| c.iter().find(|c| c.capa == capa))
                        {
                            suyos.push(c.clone());
                        }
                    } else {
                        let (ancho, alto) = (usize::from(t.u16()?), usize::from(t.u16()?));
                        let n = tope(ancho, alto)?;
                        let puntos = match clase {
                            0 => t.trozo(n * por_punto)?.to_vec(),
                            2 => suelto(&t.0[t.1..], n * por_punto)?,
                            _ => {
                                let bits = t.u16()?;
                                if bits != 32 {
                                    return Err(Falla::NoEs);
                                }
                                t.trozo(26)?;
                                suelto(&t.0[t.1..], n * 4)?
                            }
                        };
                        suyos.push(Trozo {
                            capa,
                            x,
                            y,
                            opaco,
                            ancho,
                            puntos,
                            baldosas: clase == 3,
                        });
                    }
                }
                0x2019 => {
                    let (_, primero, ultimo) = (t.u32()?, t.u32()?, t.u32()?);
                    t.trozo(8)?;
                    for color in paleta
                        .iter_mut()
                        .take(ultimo.saturating_add(1))
                        .skip(primero)
                    {
                        let marcas = t.u16()?;
                        let c = t.trozo(4)?;
                        *color = [c[0], c[1], c[2], c[3]];
                        if marcas & 1 != 0 {
                            let n = usize::from(t.u16()?);
                            t.trozo(n)?;
                        }
                    }
                }
                0x0004 => {
                    let mut i = 0;
                    for _ in 0..t.u16()? {
                        i += usize::from(t.u8()?);
                        let n = match t.u8()? {
                            0 => 256,
                            n => usize::from(n),
                        };
                        for _ in 0..n {
                            let c = t.trozo(3)?;
                            if let Some(p) = paleta.get_mut(i) {
                                *p = [c[0], c[1], c[2], 255];
                            }
                            i += 1;
                        }
                    }
                }
                0x2023 => {
                    let (_, marcas, n) = (t.u32()?, t.u32()?, t.u32()?);
                    let (ancho, alto) = (usize::from(t.u16()?), usize::from(t.u16()?));
                    t.trozo(16)?;
                    let nombre = usize::from(t.u16()?);
                    t.trozo(nombre)?;
                    if marcas & 1 != 0 {
                        t.trozo(8)?;
                    }
                    let mut puntos = Vec::new();
                    if marcas & 2 != 0 {
                        t.u32()?;
                        let todas = tope(ancho, alto.checked_mul(n).ok_or(Falla::Demasiado)?)?;
                        puntos = suelto(&t.0[t.1..], todas * por_punto)?;
                    }
                    juegos.push(Juego {
                        ancho,
                        alto,
                        puntos,
                    });
                }
                _ => {}
            }
            l.1 = fin;
        }
        // Se pintan de abajo arriba.
        suyos.sort_by_key(|c| c.capa);
        let mut lienzo = vec![0_u8; puntos * 4];
        for c in &suyos {
            let Some(capa) = capas.get(c.capa).filter(|c| c.se_ve) else {
                continue;
            };
            let opaco = u32::from(c.opaco) * u32::from(capa.opaca) / 255;
            let mut poner = |x: i32, y: i32, crudo: &[u8]| {
                let (Ok(x), Ok(y)) = (usize::try_from(x), usize::try_from(y)) else {
                    return;
                };
                if x >= ancho || y >= alto {
                    return;
                }
                let color = match *crudo {
                    [r, g, b, a] => [r, g, b, a],
                    [v, a] => [v, v, v, a],
                    [i] if i == transparente => return,
                    [i] => paleta[usize::from(i)],
                    _ => return,
                };
                let i = (y * ancho + x) * 4;
                encima(&mut lienzo[i..i + 4], color, opaco);
            };
            if !c.baldosas {
                for (i, p) in c.puntos.chunks_exact(por_punto).enumerate() {
                    poner(c.x + (i % c.ancho) as i32, c.y + (i / c.ancho) as i32, p);
                }
                continue;
            }
            let Some(j) = capa.baldosas.and_then(|n| juegos.get(n)) else {
                continue;
            };
            let (una, tira) = (j.ancho * j.alto * por_punto, j.ancho.max(1));
            for (i, n) in c.puntos.as_chunks::<4>().0.iter().enumerate() {
                let n = u32::from_le_bytes(*n) as usize & 0x1FFF_FFFF;
                let Some(p) = n.checked_mul(una).and_then(|d| j.puntos.get(d..d + una)) else {
                    continue;
                };
                // Más allá del lienzo no se ve nada, y serían millones de puntos para nada.
                let (bx, by) = (
                    c.x as i64 + (i % c.ancho * j.ancho) as i64,
                    c.y as i64 + (i / c.ancho * j.alto) as i64,
                );
                if n == 0 || bx >= ancho as i64 || by >= alto as i64 {
                    continue;
                }
                for (k, p) in p.chunks_exact(por_punto).enumerate() {
                    poner(
                        bx as i32 + (k % tira) as i32,
                        by as i32 + (k / tira) as i32,
                        p,
                    );
                }
            }
        }
        sale.push((lienzo, dura));
        antes.push(suyos);
        l.1 = desde.checked_add(mide).ok_or(Falla::Danado)?;
    }
    if sale.is_empty() {
        return Err(Falla::Danado);
    }
    en_png(ancho, alto, &sale)
}

/// Pone un color encima de lo que haya.
fn encima(d: &mut [u8], [r, g, b, a]: [u8; 4], opaco: u32) {
    let a = u32::from(a) * opaco / 255;
    let debajo = u32::from(d[3]) * (255 - a) / 255;
    let queda = a + debajo;
    if queda == 0 {
        return;
    }
    for (d, c) in d.iter_mut().zip([r, g, b]) {
        *d = ((u32::from(c) * a + u32::from(*d) * debajo) / queda) as u8;
    }
    d[3] = queda as u8;
}

/// Un PNG, que se mueve si trae varios cuadros. Lo que duran va en milésimas.
fn en_png(ancho: usize, alto: usize, cuadros: &[(Vec<u8>, u16)]) -> Res<Vec<u8>> {
    let mut b = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut poner = |que: &[u8; 4], datos: &[u8]| {
        b.extend((datos.len() as u32).to_be_bytes());
        let mut suma = flate2::Crc::new();
        suma.update(que);
        suma.update(datos);
        b.extend(que);
        b.extend(datos);
        b.extend(suma.sum().to_be_bytes());
    };
    let medida = [(ancho as u32).to_be_bytes(), (alto as u32).to_be_bytes()].concat();
    poner(b"IHDR", &[&medida[..], &[8, 6, 0, 0, 0]].concat());
    let varios = cuadros.len() > 1;
    if varios {
        poner(
            b"acTL",
            &[(cuadros.len() as u32).to_be_bytes(), [0; 4]].concat(),
        );
    }
    let mut van = 0_u32;
    for (i, (puntos, dura)) in cuadros.iter().enumerate() {
        if varios {
            let mut c = van.to_be_bytes().to_vec();
            van += 1;
            c.extend(&medida);
            c.extend([0; 8]);
            c.extend(dura.to_be_bytes());
            c.extend(1000_u16.to_be_bytes());
            // Cada cuadro borra el de antes y no se mezcla con él.
            c.extend([1, 0]);
            poner(b"fcTL", &c);
        }
        let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::fast());
        for fila in puntos.chunks_exact(ancho * 4) {
            z.write_all(&[0])?;
            z.write_all(fila)?;
        }
        let z = z.finish()?;
        if i == 0 {
            poner(b"IDAT", &z);
        } else {
            let numerado = [&van.to_be_bytes()[..], &z].concat();
            van += 1;
            poner(b"fdAT", &numerado);
        }
    }
    poner(b"IEND", &[]);
    Ok(b)
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn cuadro(trozos: &[(u16, Vec<u8>)]) -> Vec<u8> {
        let mut c = Vec::new();
        for (que, t) in trozos {
            c.extend((t.len() as u32 + 6).to_le_bytes());
            c.extend(que.to_le_bytes());
            c.extend(t);
        }
        let mut f = (c.len() as u32 + 16).to_le_bytes().to_vec();
        f.extend(0xF1FA_u16.to_le_bytes());
        f.extend((trozos.len() as u16).to_le_bytes());
        f.extend(100_u16.to_le_bytes());
        f.extend([0; 6]);
        f.extend(c);
        f
    }

    fn capa(se_ve: bool) -> (u16, Vec<u8>) {
        let mut t = vec![
            u8::from(se_ve),
            0,
            0,
            0,
            0,
            0,
            0,
            0,
            0,
            0,
            0,
            0,
            255,
            0,
            0,
            0,
        ];
        t.extend([1, 0, b'a']);
        (0x2004, t)
    }

    fn punto(capa: u16, x: i16, color: [u8; 4]) -> (u16, Vec<u8>) {
        let mut t = capa.to_le_bytes().to_vec();
        t.extend(x.to_le_bytes());
        t.extend([0, 0, 255, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 0, 1, 0]);
        t.extend(color);
        (0x2005, t)
    }

    fn archivo(cuadros: &[Vec<u8>]) -> Vec<u8> {
        let mut b = vec![0; 128];
        b[4..6].copy_from_slice(&[0xE0, 0xA5]);
        b[6] = cuadros.len() as u8;
        (b[8], b[10], b[12], b[14]) = (2, 1, 32, 1);
        b.extend(cuadros.concat());
        b
    }

    fn puntos(png: &[u8]) -> Vec<u8> {
        let i = png.windows(4).position(|v| v == b"IDAT").expect("puntos");
        let mut sale = Vec::new();
        flate2::read::ZlibDecoder::new(&png[i + 4..])
            .read_to_end(&mut sale)
            .expect("zlib");
        sale
    }

    #[test]
    fn se_ven_sus_capas_y_se_mueve() {
        let uno = cuadro(&[
            capa(true),
            capa(false),
            punto(0, 0, [255, 0, 0, 255]),
            punto(1, 1, [0, 255, 0, 255]),
        ]);
        let png = leer(&archivo(std::slice::from_ref(&uno))).expect("se lee");
        assert_eq!(puntos(&png), [0, 255, 0, 0, 255, 0, 0, 0, 0]);
        assert!(!png.windows(4).any(|v| v == b"acTL"));
        let dos = cuadro(&[punto(0, 1, [0, 0, 255, 255])]);
        let png = leer(&archivo(&[uno, dos])).expect("se lee");
        assert_eq!(png.windows(4).filter(|v| *v == b"fcTL").count(), 2);
    }

    #[test]
    fn lo_que_miente_no_reserva_memoria() {
        let mut b = archivo(&[cuadro(&[capa(true)])]);
        b[8..12].fill(0xFF);
        b[6..8].fill(0xFF);
        assert_eq!(leer(&b), Err(Falla::Demasiado));
        assert_eq!(leer(&b[..100]), Err(Falla::Danado));
    }
}
