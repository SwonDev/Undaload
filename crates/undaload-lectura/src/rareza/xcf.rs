//! GIMP: las capas que se ven, una encima de otra. Los modos de mezcla raros se ponen como el normal.

use std::io::Read as _;

use super::{Mapa, numero};
use crate::{Falla, Res};

const MAX_CAPAS: usize = 2_000;
const LOSETA: usize = 64;

struct Hoja<'a> {
    b: &'a [u8],
    /// Desde la versión 11 los sitios ocupan el doble.
    largo: bool,
    /// Bytes que ocupa cada canal: uno, dos o cuatro.
    canal: usize,
    decimal: bool,
    comprime: u8,
    /// Color, grises o con paleta.
    base: usize,
    paleta: Vec<[u8; 3]>,
}

struct Capa {
    ancho: usize,
    alto: usize,
    x: i32,
    y: i32,
    visible: bool,
    opaca: u8,
    tipo: usize,
    es_grupo: bool,
    datos: usize,
    mascara: usize,
}

impl Hoja<'_> {
    fn sitio(&self, i: &mut usize) -> Res<usize> {
        let n = if self.largo {
            let alto = numero(self.b, *i)?;
            *i += 4;
            if alto != 0 {
                return Err(Falla::Danado);
            }
            numero(self.b, *i)?
        } else {
            numero(self.b, *i)?
        };
        *i += 4;
        Ok(n)
    }

    /// Llama con cada propiedad y deja `i` detrás de la última.
    fn propiedades(&self, i: &mut usize, mut cada: impl FnMut(usize, &[u8])) -> Res<()> {
        loop {
            let (cual, mide) = (numero(self.b, *i)?, numero(self.b, *i + 4)?);
            *i += 8;
            let suyo = i
                .checked_add(mide)
                .and_then(|fin| self.b.get(*i..fin))
                .ok_or(Falla::Danado)?;
            *i += mide;
            if cual == 0 {
                return Ok(());
            }
            cada(cual, suyo);
        }
    }

    fn capa(&self, mut i: usize) -> Res<Capa> {
        let mut c = Capa {
            ancho: numero(self.b, i)?,
            alto: numero(self.b, i + 4)?,
            tipo: numero(self.b, i + 8)?,
            x: 0,
            y: 0,
            visible: true,
            opaca: 255,
            es_grupo: false,
            datos: 0,
            mascara: 0,
        };
        i += 12;
        i = i.checked_add(4 + numero(self.b, i)?).ok_or(Falla::Danado)?;
        let mut con_mascara = true;
        self.propiedades(&mut i, |cual, v| {
            let n = |e: usize| numero(v, e).unwrap_or(0);
            match cual {
                6 => c.opaca = n(0).min(255) as u8,
                8 => c.visible = n(0) != 0,
                11 => con_mascara = n(0) != 0,
                15 => (c.x, c.y) = (n(0) as u32 as i32, n(4) as u32 as i32),
                29 => c.es_grupo = true,
                _ => {}
            }
        })?;
        c.datos = self.sitio(&mut i)?;
        c.mascara = self.sitio(&mut i)?;
        if !con_mascara {
            c.mascara = 0;
        }
        Ok(c)
    }

    /// Los bytes de un dibujo hecho de losetas, con todos sus canales.
    fn losetas(&self, mut i: usize, ancho: usize, alto: usize) -> Res<(Vec<u8>, usize)> {
        if (numero(self.b, i)?, numero(self.b, i + 4)?) != (ancho, alto) {
            return Err(Falla::Danado);
        }
        let hondo = numero(self.b, i + 8)?;
        if !(1..=16).contains(&hondo) || hondo % self.canal != 0 {
            return Err(Falla::Danado);
        }
        let canales = hondo / self.canal;
        i += 12;
        let mut nivel = self.sitio(&mut i)?;
        nivel += 8;
        // Que quepa se mira antes de reservar.
        Mapa::nuevo(ancho, alto).map(drop)?;
        let mut sale = vec![0; ancho * alto * canales];
        for ty in 0..alto.div_ceil(LOSETA) {
            for tx in 0..ancho.div_ceil(LOSETA) {
                let donde = self.sitio(&mut nivel)?;
                if donde == 0 {
                    return Ok((sale, canales));
                }
                let (w, h) = (
                    LOSETA.min(ancho - tx * LOSETA),
                    LOSETA.min(alto - ty * LOSETA),
                );
                let crudo = self.b.get(donde..).ok_or(Falla::Danado)?;
                let suyo = self.loseta(crudo, w * h, hondo)?;
                for n in 0..w * h {
                    let (x, y) = (tx * LOSETA + n % w, ty * LOSETA + n / w);
                    for c in 0..canales {
                        let e = (n * canales + c) * self.canal;
                        sale[(y * ancho + x) * canales + c] = self.a_byte(&suyo[e..e + self.canal]);
                    }
                }
            }
        }
        Ok((sale, canales))
    }

    fn a_byte(&self, b: &[u8]) -> u8 {
        match (b, self.decimal) {
            ([n], _) => *n,
            ([alto, _], false) => *alto,
            ([alto, _, _, _], false) => *alto,
            ([a, b], true) => {
                // Medio decimal: signo, cinco bits de exponente y diez de resto.
                let n = u16::from_be_bytes([*a, *b]);
                let resto = f32::from(n & 0x3FF) / 1024.0;
                let v = match i32::from(n >> 10 & 31) {
                    0 => resto * 2_f32.powi(-14),
                    e => (1.0 + resto) * 2_f32.powi(e - 15),
                };
                (v * 255.0) as u8
            }
            ([a, b, c, d], true) => (f32::from_be_bytes([*a, *b, *c, *d]) * 255.0) as u8,
            _ => 0,
        }
    }

    fn loseta(&self, crudo: &[u8], puntos: usize, hondo: usize) -> Res<Vec<u8>> {
        let mide = puntos * hondo;
        let mut sale = vec![0; mide];
        match self.comprime {
            0 => sale.copy_from_slice(crudo.get(..mide).ok_or(Falla::Danado)?),
            1 => {
                // Cada byte de un punto va por su lado, y sus repeticiones, contadas.
                let mut entra = crudo.iter().copied();
                let mut otro = || entra.next().ok_or(Falla::Danado);
                for canal in 0..hondo {
                    let mut n = 0;
                    while n < puntos {
                        let c = usize::from(otro()?);
                        let igual = c < 128;
                        let mut veces = if igual { c + 1 } else { 256 - c };
                        if c == 127 || c == 128 {
                            veces = usize::from(otro()?) << 8 | usize::from(otro()?);
                        }
                        if veces == 0 || n + veces > puntos {
                            return Err(Falla::Danado);
                        }
                        let fijo = if igual { otro()? } else { 0 };
                        for _ in 0..veces {
                            sale[n * hondo + canal] = if igual { fijo } else { otro()? };
                            n += 1;
                        }
                    }
                }
            }
            2 => flate2::read::ZlibDecoder::new(crudo).read_exact(&mut sale)?,
            _ => return Err(Falla::NoEs),
        }
        Ok(sale)
    }

    fn color(&self, p: &[u8], tipo: usize) -> [u8; 4] {
        let opaco = |n: usize| {
            if tipo % 2 == 1 {
                p.get(n).copied().unwrap_or(255)
            } else {
                255
            }
        };
        match self.base {
            0 if p.len() >= 3 => [p[0], p[1], p[2], opaco(3)],
            2 => {
                let c = self
                    .paleta
                    .get(usize::from(p[0]))
                    .copied()
                    .unwrap_or([0; 3]);
                [c[0], c[1], c[2], opaco(1)]
            }
            _ => [p[0], p[0], p[0], opaco(1)],
        }
    }
}

pub(super) fn leer(b: &[u8]) -> Res<Mapa> {
    let version: usize = match b.get(9..13).ok_or(Falla::Danado)? {
        b"file" => 0,
        v => std::str::from_utf8(&v[1..])
            .ok()
            .and_then(|v| v.parse().ok())
            .ok_or(Falla::Danado)?,
    };
    let (ancho, alto) = (numero(b, 14)?, numero(b, 18)?);
    let mut h = Hoja {
        b,
        largo: version >= 11,
        canal: 1,
        decimal: false,
        comprime: 0,
        base: numero(b, 22)?,
        paleta: Vec::new(),
    };
    let mut i = 26;
    if version >= 4 {
        let precision = numero(b, i)?;
        i += 4;
        (h.canal, h.decimal) = match precision {
            100..=175 => (1, false),
            200..=275 => (2, false),
            300..=375 => (4, false),
            500..=575 => (2, true),
            600..=675 => (4, true),
            // Antes de la 7 se contaba de otra manera.
            0 => (1, false),
            1 => (2, false),
            2 => (4, false),
            3 => (2, true),
            4 => (4, true),
            _ => return Err(Falla::NoEs),
        };
    }
    let (mut comprime, mut paleta) = (0, Vec::new());
    h.propiedades(&mut i, |cual, v| match cual {
        1 => paleta = v.get(4..).unwrap_or_default().as_chunks::<3>().0.to_vec(),
        17 => comprime = v.first().copied().unwrap_or(0),
        _ => {}
    })?;
    (h.comprime, h.paleta) = (comprime, paleta);
    let mut m = Mapa::nuevo(ancho, alto)?;
    let mut capas = Vec::new();
    loop {
        let donde = h.sitio(&mut i)?;
        if donde == 0 || capas.len() >= MAX_CAPAS {
            break;
        }
        capas.push(h.capa(donde)?);
    }
    if capas.is_empty() {
        return Err(Falla::Vacio);
    }
    // La primera es la de encima.
    for c in capas.iter().rev() {
        if !c.visible || c.es_grupo || c.opaca == 0 {
            continue;
        }
        let (puntos, canales) = h.losetas(c.datos, c.ancho, c.alto)?;
        // La máscara es un canal con su nombre, sus propiedades y sus losetas.
        let mascara = (c.mascara != 0)
            .then(|| -> Res<Vec<u8>> {
                let mut i = c.mascara + 8;
                i = i.checked_add(4 + numero(b, i)?).ok_or(Falla::Danado)?;
                h.propiedades(&mut i, |_, _| {})?;
                let donde = h.sitio(&mut i)?;
                Ok(h.losetas(donde, c.ancho, c.alto)?.0)
            })
            .and_then(Result::ok);
        for (n, p) in puntos.chunks_exact(canales).enumerate() {
            let x = i64::from(c.x) + (n % c.ancho) as i64;
            let y = i64::from(c.y) + (n / c.ancho) as i64;
            let (Ok(x), Ok(y)) = (usize::try_from(x), usize::try_from(y)) else {
                continue;
            };
            if x >= ancho || y >= alto {
                continue;
            }
            let color = h.color(p, c.tipo);
            let tapa = mascara
                .as_ref()
                .and_then(|m| m.get(n))
                .copied()
                .unwrap_or(255);
            let a = f32::from(color[3]) * f32::from(c.opaca) * f32::from(tapa) / 16_581_375.0;
            let e = (y * ancho + x) * 4;
            let antes = f32::from(m.puntos[e + 3]) / 255.0;
            let junta = a + antes * (1.0 - a);
            if junta <= 0.0 {
                continue;
            }
            for (k, c) in color.iter().take(3).enumerate() {
                let debajo = f32::from(m.puntos[e + k]);
                m.puntos[e + k] = ((f32::from(*c) * a + debajo * antes * (1.0 - a)) / junta) as u8;
            }
            m.puntos[e + 3] = (junta * 255.0).round() as u8;
        }
    }
    Ok(m)
}
