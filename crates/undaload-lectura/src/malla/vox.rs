//! MagicaVoxel: dibujos hechos de cubitos, muy de juegos. Solo se pinta la cara de cada cubo que da al aire.

use std::collections::HashMap;

use super::{Malla, V3};
use crate::{Falla, Res, trozo};

struct Lector<'a>(&'a [u8], usize);

impl<'a> Lector<'a> {
    fn n(&mut self) -> Res<i32> {
        let t = self.trozo(4)?;
        Ok(i32::from_le_bytes([t[0], t[1], t[2], t[3]]))
    }

    fn trozo(&mut self, n: usize) -> Res<&'a [u8]> {
        trozo(self.0, &mut self.1, n)
    }

    /// Unos cuantos pares de textos: «_t» y «10 0 5».
    fn pares(&mut self) -> Res<HashMap<String, String>> {
        let n = self.n()?;
        let mut p = HashMap::new();
        for _ in 0..n.clamp(0, 1000) {
            let mut texto = || -> Res<String> {
                let mide = usize::try_from(self.n()?).map_err(|_| Falla::Danado)?;
                Ok(String::from_utf8_lossy(self.trozo(mide)?).into_owned())
            };
            let clave = texto()?;
            p.insert(clave, texto()?);
        }
        Ok(p)
    }
}

/// Lo que cuelga de un nudo de la escena.
enum Nudo {
    Mueve {
        hijo: i32,
        sitio: [i32; 3],
        giro: u8,
    },
    Grupo(Vec<i32>),
    Forma(Vec<i32>),
}

/// Un modelo: lo que mide y sus cubos, cada uno con su sitio y su color.
type Modelo<'a> = ([i32; 3], &'a [[u8; 4]]);

pub(super) fn leer(b: &[u8]) -> Res<Malla> {
    let mut l = Lector(b, 8);
    let mut modelos: Vec<Modelo<'_>> = Vec::new();
    let mut medida = [0; 3];
    let mut paleta: Option<&[[u8; 4]]> = None;
    let mut nudos = HashMap::new();
    while let Ok(marca) = l.trozo(4) {
        let (mide, _) = (l.n()?, l.n()?);
        if marca == b"MAIN" {
            continue;
        }
        let mide = usize::try_from(mide).map_err(|_| Falla::Danado)?;
        let mut t = Lector(l.trozo(mide)?, 0);
        match marca {
            b"SIZE" => medida = [t.n()?, t.n()?, t.n()?],
            b"XYZI" => {
                let n = usize::try_from(t.n()?).map_err(|_| Falla::Danado)?;
                let suyos = t.0[4..].as_chunks::<4>().0;
                modelos.push((medida, &suyos[..n.min(suyos.len())]));
            }
            b"RGBA" => paleta = Some(t.0.as_chunks::<4>().0),
            b"nTRN" => {
                let id = t.n()?;
                t.pares()?;
                let hijo = t.n()?;
                t.trozo(12)?;
                let p = t.pares()?;
                let mut sitio = [0; 3];
                if let Some(s) = p.get("_t") {
                    for (s, n) in sitio.iter_mut().zip(s.split_whitespace()) {
                        *s = n.parse::<i32>().unwrap_or(0).clamp(-100_000, 100_000);
                    }
                }
                let giro = p.get("_r").and_then(|r| r.parse().ok()).unwrap_or(0b100);
                nudos.insert(id, Nudo::Mueve { hijo, sitio, giro });
            }
            b"nGRP" | b"nSHP" => {
                let id = t.n()?;
                t.pares()?;
                let n = t.n()?.clamp(0, 100_000);
                let mut suyos = Vec::new();
                for _ in 0..n {
                    suyos.push(t.n()?);
                    if marca == b"nSHP" {
                        t.pares()?;
                    }
                }
                let nudo = if marca == b"nGRP" {
                    Nudo::Grupo(suyos)
                } else {
                    Nudo::Forma(suyos)
                };
                nudos.insert(id, nudo);
            }
            _ => {}
        }
    }
    let mut m = Malla::nueva(t!("Dibujo de cubos MagicaVoxel"));
    let color = |i: u8| {
        let c = paleta.and_then(|p| p.get(usize::from(i).checked_sub(1)?));
        c.map_or_else(|| de_serie(i), |c| [c[0], c[1], c[2]])
    };
    // Sin escena, el único modelo donde está.
    if nudos.is_empty() {
        for modelo in &modelos {
            cubos(&mut m, modelo, &|p| p, &color)?;
        }
        return m.acabar(true);
    }
    let mut pendientes = vec![(0, [0; 3], Giro::nada(), 0)];
    let mut vistos = 0;
    while let Some((id, sitio, giro, hondo)) = pendientes.pop() {
        vistos += 1;
        if vistos > 100_000 || hondo > 64 {
            return Err(Falla::Danado);
        }
        match nudos.get(&id) {
            Some(Nudo::Mueve {
                hijo,
                sitio: s,
                giro: g,
            }) => {
                let s = giro.a(*s);
                let sitio = [0, 1, 2].map(|i| sitio[i] + s[i]);
                pendientes.push((*hijo, sitio, giro.con(&Giro::de(*g)), hondo + 1));
            }
            Some(Nudo::Grupo(hijos)) => {
                pendientes.extend(hijos.iter().map(|h| (*h, sitio, giro, hondo + 1)));
            }
            Some(Nudo::Forma(suyos)) => {
                for n in suyos {
                    let Some(modelo) = usize::try_from(*n).ok().and_then(|n| modelos.get(n)) else {
                        continue;
                    };
                    let medio = modelo.0.map(|n| n / 2);
                    let poner = |p: V3| {
                        let p = [0, 1, 2].map(|i| p[i] - medio[i] as f32);
                        let p = giro.a_puntos(p);
                        [0, 1, 2].map(|i| p[i] + sitio[i] as f32)
                    };
                    cubos(&mut m, modelo, &poner, &color)?;
                }
            }
            None => {}
        }
    }
    m.acabar(true)
}

/// Un giro de cuartos de vuelta: de qué eje sale cada uno, y si va del revés.
#[derive(Clone, Copy)]
struct Giro([[i32; 3]; 3]);

impl Giro {
    fn nada() -> Self {
        Self([[1, 0, 0], [0, 1, 0], [0, 0, 1]])
    }

    fn de(r: u8) -> Self {
        let (a, b) = (usize::from(r & 3).min(2), usize::from(r >> 2 & 3).min(2));
        if a == b {
            return Self::nada();
        }
        let ejes = [a, b, 3 - a - b];
        let mut g = [[0; 3]; 3];
        for (i, e) in ejes.into_iter().enumerate() {
            g[i][e] = if r >> (4 + i) & 1 != 0 { -1 } else { 1 };
        }
        Self(g)
    }

    fn a(&self, p: [i32; 3]) -> [i32; 3] {
        self.0.map(|f| f[0] * p[0] + f[1] * p[1] + f[2] * p[2])
    }

    fn a_puntos(&self, p: V3) -> V3 {
        self.0
            .map(|f| f[0] as f32 * p[0] + f[1] as f32 * p[1] + f[2] as f32 * p[2])
    }

    fn con(&self, otro: &Self) -> Self {
        Self(
            self.0
                .map(|f| [0, 1, 2].map(|c| (0..3).map(|k| f[k] * otro.0[k][c]).sum())),
        )
    }
}

fn cubos(
    m: &mut Malla,
    (_, suyos): &Modelo<'_>,
    poner: &dyn Fn(V3) -> V3,
    color: &dyn Fn(u8) -> [u8; 3],
) -> Res<()> {
    // Cada modelo mide como mucho 256 de lado: un bit por sitio.
    let mut hay = vec![0_u64; 1 << 18];
    let bit = |p: [i32; 3]| -> Option<usize> {
        p.iter()
            .all(|n| (0..256).contains(n))
            .then(|| (p[0] | p[1] << 8 | p[2] << 16) as usize)
    };
    for c in *suyos {
        if let Some(i) = bit([c[0], c[1], c[2]].map(i32::from)) {
            hay[i / 64] |= 1 << (i % 64);
        }
    }
    for c in *suyos {
        let p = [c[0], c[1], c[2]].map(i32::from);
        for eje in 0..3 {
            for lado in [0, 1] {
                let mut otro = p;
                otro[eje] += lado * 2 - 1;
                if bit(otro).is_some_and(|i| hay[i / 64] >> (i % 64) & 1 != 0) {
                    continue;
                }
                let base = m.puntos.len() as u32;
                let (u, v) = ((eje + 1) % 3, (eje + 2) % 3);
                for (a, b) in [(0, 0), (1, 0), (1, 1), (0, 1)] {
                    let mut q = p;
                    q[eje] += lado;
                    (q[u], q[v]) = (q[u] + a, q[v] + b);
                    m.punto(poner(q.map(|n| n as f32)))?;
                }
                let vuelta = if lado == 1 {
                    [0, 1, 2, 3]
                } else {
                    [3, 2, 1, 0]
                };
                m.poligono(&vuelta.map(|n| base + n), Some(color(c[3])))?;
            }
        }
    }
    Ok(())
}

/// Los colores que pone MagicaVoxel si el archivo no trae los suyos: un cubo de seis tonos por lado, y luego los puros.
fn de_serie(i: u8) -> [u8; 3] {
    let i = usize::from(i).saturating_sub(1);
    if i < 215 {
        return [i / 36 % 6, i / 6 % 6, i % 6].map(|n| 255 - n as u8 * 51);
    }
    let resto = i - 215;
    let tono = [238, 221, 187, 170, 136, 119, 85, 68, 34, 17][resto % 10];
    match resto / 10 {
        0 => [tono, 0, 0],
        1 => [0, tono, 0],
        2 => [0, 0, tono],
        _ => [tono; 3],
    }
}
