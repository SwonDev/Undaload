//! Imágenes que macOS no abre, descomprimidas aquí, y la vista previa que muchos programas dejan dentro de sus
//! archivos. Lo que sale se le da al sistema como un TIFF sin comprimir, y sigue el camino de cualquier otra.

mod ase;
mod fits;
mod pict;
mod xcf;

use std::io::Read as _;

use flate2::read::GzDecoder;

use crate::paquete::Paquete;
use crate::{Falla, Fuente, Res};

/// Puntos de una de estas: son de otra época o de un programa de dibujo.
const MAX_PUNTOS: usize = 256 << 20;
/// Lo que se mira de un archivo sin forma conocida buscando una imagen.
const MAX_BUSCADO: u64 = 48 << 20;
/// Una vista previa más pequeña que esto es un icono de otra cosa.
const MENOR: u32 = 48;
/// Un dibujo de estos, entero.
const MAX_ENTERO: u64 = 512 << 20;
/// Un dibujo por trazos comprimido, ya sin comprimir.
const MAX_SVG: u64 = 64 << 20;

/// Una imagen ya descomprimida.
pub struct Mapa {
    ancho: usize,
    alto: usize,
    /// Rojo, verde, azul y opacidad, por filas.
    pub puntos: Vec<u8>,
}

impl Mapa {
    pub fn nuevo(ancho: usize, alto: usize) -> Res<Self> {
        let cuantos = ancho.checked_mul(alto).ok_or(Falla::Danado)?;
        if cuantos == 0 {
            return Err(Falla::Danado);
        }
        if cuantos > MAX_PUNTOS {
            return Err(Falla::Demasiado);
        }
        Ok(Self {
            ancho,
            alto,
            puntos: vec![0; cuantos * 4],
        })
    }

    fn poner(&mut self, x: usize, y: usize, color: [u8; 4]) {
        if x < self.ancho && y < self.alto {
            let i = (y * self.ancho + x) * 4;
            self.puntos[i..i + 4].copy_from_slice(&color);
        }
    }

    /// Un TIFF de una sola tira, sin comprimir.
    pub fn en_tiff(self) -> Vec<u8> {
        const CAMPOS: u16 = 11;
        let datos = 8 + 2 + u32::from(CAMPOS) * 12 + 4 + 8;
        let bits = datos - 8;
        let mide = self.puntos.len() as u32;
        let mut b = Vec::with_capacity(self.puntos.len() + datos as usize);
        b.extend(b"II*\0\x08\0\0\0");
        b.extend(CAMPOS.to_le_bytes());
        let mut campo = |cual: u16, tipo: u16, cuantos: u32, valor: u32| {
            b.extend(cual.to_le_bytes());
            b.extend(tipo.to_le_bytes());
            b.extend(cuantos.to_le_bytes());
            b.extend(valor.to_le_bytes());
        };
        campo(256, 4, 1, self.ancho as u32);
        campo(257, 4, 1, self.alto as u32);
        campo(258, 3, 4, bits);
        campo(259, 3, 1, 1);
        campo(262, 3, 1, 2);
        campo(273, 4, 1, datos);
        campo(277, 3, 1, 4);
        campo(278, 4, 1, self.alto as u32);
        campo(279, 4, 1, mide);
        campo(284, 3, 1, 1);
        // La opacidad va aparte del color.
        campo(338, 3, 1, 2);
        b.extend([0; 4]);
        b.extend([8, 0, 8, 0, 8, 0, 8, 0]);
        b.extend(self.puntos);
        b
    }
}

/// La imagen de un formato que macOS no conoce, en otro que sí. Nada si no es de estos.
///
/// # Errors
/// Si lo es y está dañada o pasa de los límites.
pub fn traducir(
    fuente: &mut dyn Fuente,
    cabeza: &[u8],
    nombre: &str,
) -> Result<Option<Vec<u8>>, Falla> {
    let extension = crate::extension(nombre);
    let texto = || String::from_utf8_lossy(&cabeza[..cabeza.len().min(1024)]);
    let que: fn(&[u8]) -> Res<Mapa> = if cabeza.starts_with(b"gimp xcf ") {
        xcf::leer
    } else if fits::lo_es(cabeza) {
        fits::leer
    } else if cabeza.starts_with(b"qoif") {
        qoi
    } else if cabeza.starts_with(b"farbfeld") {
        farbfeld
    } else if cabeza.starts_with(b"\x59\xa6\x6a\x95") {
        ras
    } else if es_pcx(cabeza) {
        pcx
    } else if cabeza.len() > 2
        && cabeza[0] == b'P'
        && matches!(cabeza[1], b'1'..=b'7')
        && cabeza[2].is_ascii_whitespace()
    {
        pnm
    } else if extension == "wbmp" && cabeza.starts_with(b"\0\0") {
        wbmp
    } else if texto().contains("/* XPM") {
        xpm
    } else if texto().trim_start().starts_with("#define") && texto().contains("_width") {
        xbm
    } else if cabeza.starts_with(b"PK\x03\x04") {
        if !con_dibujo_entero(cabeza, &extension) {
            return Ok(None);
        }
        fuente.rewind()?;
        // A los que se guardan sin él les queda la vista previa, más pequeña.
        let mut p = Paquete::abrir(fuente)?;
        return Ok(
            ["mergedimage.png", "preview.png", "Thumbnails/thumbnail.png"]
                .iter()
                .find_map(|cual| p.leer(cual, MAX_ENTERO).ok()),
        );
    } else if ase::lo_es(cabeza) || pict::lo_es(cabeza) || es_cursor(cabeza) {
        let tamano = fuente.seek(std::io::SeekFrom::End(0))?;
        fuente.rewind()?;
        let b = crate::entero(fuente, tamano, MAX_ENTERO)?;
        if es_cursor(&b) {
            return cursor(b).map(Some);
        }
        if ase::lo_es(&b) {
            return ase::leer(&b).map(Some);
        }
        return pict::leer(&b).map(|s| {
            Some(match s {
                pict::Sale::Puntos(m) => m.en_tiff(),
                pict::Sale::Foto(f) => f,
            })
        });
    } else if cabeza.starts_with(b"\x1f\x8b") && (extension == "svgz" || extension == "svg") {
        fuente.rewind()?;
        let mut b = Vec::new();
        GzDecoder::new(fuente)
            .take(MAX_SVG + 1)
            .read_to_end(&mut b)?;
        if b.len() as u64 > MAX_SVG {
            return Err(Falla::Demasiado);
        }
        return Ok(Some(b));
    } else {
        return Ok(None);
    };
    let tamano = fuente.seek(std::io::SeekFrom::End(0))?;
    fuente.rewind()?;
    let b = crate::entero(fuente, tamano, 1 << 30)?;
    que(&b).map(|m| Some(m.en_tiff()))
}

/// Krita y OpenRaster guardan, junto a sus capas, cómo queda el dibujo entero. Lo dice la primera entrada del paquete,
/// que va sin comprimir.
#[must_use]
pub fn con_dibujo_entero(cabeza: &[u8], extension: &str) -> bool {
    let primera = cabeza.get(30..).unwrap_or_default();
    ["application/x-krita", "image/openraster"].iter().any(|t| {
        primera
            .strip_prefix(b"mimetype")
            .is_some_and(|r| r.starts_with(t.as_bytes()))
    }) || matches!(extension, "kra" | "ora")
}

/// Un puntero de Windows, solo o en una animación.
fn es_cursor(cabeza: &[u8]) -> bool {
    cabeza.starts_with(&[0, 0, 2, 0]) && cabeza.get(5) == Some(&0) && cabeza.len() > 22
        || cabeza.starts_with(b"RIFF") && cabeza.get(8..12) == Some(b"ACON")
}

/// Por dentro es un icono, que dice en vez de sus colores en qué punto señala. De los que se mueven, el primer cuadro.
fn cursor(mut b: Vec<u8>) -> Res<Vec<u8>> {
    if b.starts_with(b"RIFF") {
        let i = b
            .windows(4)
            .position(|v| v == b"icon")
            .ok_or(Falla::Danado)?;
        let mide = b.get(i + 4..i + 8).ok_or(Falla::Danado)?;
        let mide = u32::from_le_bytes([mide[0], mide[1], mide[2], mide[3]]) as usize;
        let fin = (i + 8).saturating_add(mide).min(b.len());
        b = b[i + 8..fin].to_vec();
    }
    if b.len() < 22 {
        return Err(Falla::Danado);
    }
    b[2] = 1;
    let cuantos = usize::from(b[4]);
    for ficha in b[6..].as_chunks_mut::<16>().0.iter_mut().take(cuantos) {
        ficha[4..8].copy_from_slice(&[1, 0, 32, 0]);
    }
    Ok(b)
}

fn numero(b: &[u8], i: usize) -> Res<usize> {
    let s = b.get(i..i + 4).ok_or(Falla::Danado)?;
    Ok(u32::from_be_bytes([s[0], s[1], s[2], s[3]]) as usize)
}

fn es_pcx(c: &[u8]) -> bool {
    c.len() > 128
        && c[0] == 10
        && matches!(c[1], 0 | 2..=5)
        && c[2] == 1
        && matches!(c[3], 1 | 2 | 4 | 8)
        && matches!(c[65], 1..=4)
}

fn pcx(b: &[u8]) -> Res<Mapa> {
    if !es_pcx(b) {
        return Err(Falla::Danado);
    }
    let n = |i: usize| usize::from(b[i]) | usize::from(b[i + 1]) << 8;
    let (ancho, alto) = (
        (n(8) + 1).checked_sub(n(4)).ok_or(Falla::Danado)?,
        (n(10) + 1).checked_sub(n(6)).ok_or(Falla::Danado)?,
    );
    let (bits, planos, fila) = (usize::from(b[3]), usize::from(b[65]), n(66));
    let mut m = Mapa::nuevo(ancho, alto)?;
    // Los 256 colores van al final, detrás de un 12.
    let paleta = b
        .len()
        .checked_sub(769)
        .filter(|i| bits == 8 && planos == 1 && b[*i] == 12)
        .map(|i| &b[i + 1..]);
    let mut entra = b[128..].iter().copied();
    let mut linea = vec![0_u8; fila * planos];
    for y in 0..alto {
        let mut x = 0;
        while x < linea.len() {
            let Some(c) = entra.next() else {
                return Ok(m);
            };
            let (veces, c) = if c & 0xC0 == 0xC0 {
                (usize::from(c & 0x3F), entra.next().unwrap_or(0))
            } else {
                (1, c)
            };
            let hasta = (x + veces).min(linea.len());
            linea[x..hasta].fill(c);
            x += veces.max(1);
        }
        for x in 0..ancho {
            let de = |plano: usize| -> usize {
                let bit = x * bits;
                let byte = linea.get(plano * fila + bit / 8).copied().unwrap_or(0);
                usize::from(byte) >> (8 - bits - bit % 8) & ((1 << bits) - 1)
            };
            let color = if bits == 8 && planos >= 3 {
                [de(0) as u8, de(1) as u8, de(2) as u8, 255]
            } else {
                let cual = (0..planos).fold(0, |n, p| n | de(p) << (p * bits));
                let c = match paleta {
                    Some(p) => p.get(cual * 3..cual * 3 + 3),
                    None if bits == 1 && planos == 1 => {
                        Some(if cual == 0 { &[0_u8; 3][..] } else { &[255; 3] })
                    }
                    None => b.get(16 + (cual & 15) * 3..19 + (cual & 15) * 3),
                };
                let c = c.unwrap_or(&[0; 3]);
                [c[0], c[1], c[2], 255]
            };
            m.poner(x, y, color);
        }
    }
    Ok(m)
}

fn qoi(b: &[u8]) -> Res<Mapa> {
    let mut m = Mapa::nuevo(numero(b, 4)?, numero(b, 8)?)?;
    let mut tabla = [[0_u8; 4]; 64];
    let mut p = [0, 0, 0, 255_u8];
    let mut entra = b.get(14..).ok_or(Falla::Danado)?.iter().copied();
    let mut veces = 0;
    for punto in m.puntos.as_chunks_mut::<4>().0 {
        if veces > 0 {
            veces -= 1;
        } else {
            // Si se acaba antes, queda lo que haya.
            let Some(c) = entra.next() else { break };
            let mut otro = || entra.next().unwrap_or(0);
            match c {
                0xFE => p = [otro(), otro(), otro(), p[3]],
                0xFF => p = [otro(), otro(), otro(), otro()],
                _ => match c >> 6 {
                    0 => p = tabla[usize::from(c)],
                    1 => {
                        for (i, de) in [4, 2, 0].into_iter().enumerate() {
                            p[i] = p[i].wrapping_add(c >> de & 3).wrapping_sub(2);
                        }
                    }
                    2 => {
                        let (verde, d) = ((c & 63).wrapping_sub(32), otro());
                        p[0] = p[0]
                            .wrapping_add(verde)
                            .wrapping_add(d >> 4)
                            .wrapping_sub(8);
                        p[1] = p[1].wrapping_add(verde);
                        p[2] = p[2]
                            .wrapping_add(verde)
                            .wrapping_add(d & 15)
                            .wrapping_sub(8);
                    }
                    _ => veces = c & 63,
                },
            }
            let n = [3, 5, 7, 11]
                .iter()
                .zip(p)
                .map(|(k, v)| k * usize::from(v))
                .sum::<usize>();
            tabla[n % 64] = p;
        }
        *punto = p;
    }
    Ok(m)
}

fn farbfeld(b: &[u8]) -> Res<Mapa> {
    let mut m = Mapa::nuevo(numero(b, 8)?, numero(b, 12)?)?;
    for (punto, suyo) in m.puntos.iter_mut().zip(b[16..].as_chunks::<2>().0) {
        *punto = suyo[0];
    }
    Ok(m)
}

/// La de las estaciones de Sun.
fn ras(b: &[u8]) -> Res<Mapa> {
    let (ancho, alto, hondo) = (numero(b, 4)?, numero(b, 8)?, numero(b, 12)?);
    let (tipo, de_paleta) = (numero(b, 20)?, numero(b, 28)?);
    let mut m = Mapa::nuevo(ancho, alto)?;
    let paleta = b
        .get(32..32_usize.saturating_add(de_paleta))
        .ok_or(Falla::Danado)?;
    let crudo = &b[32 + de_paleta..];
    let fila = (ancho * hondo).div_ceil(16) * 2;
    let apretado;
    let datos = if tipo == 2 {
        let mut sale = Vec::new();
        let mut entra = crudo.iter().copied();
        while let Some(c) = entra.next() {
            if sale.len() >= fila * alto {
                break;
            }
            match (c, (c == 0x80).then(|| entra.next()).flatten()) {
                (0x80, Some(0)) => sale.push(0x80),
                (0x80, Some(n)) => {
                    let c = entra.next().unwrap_or(0);
                    sale.extend(std::iter::repeat_n(c, usize::from(n) + 1));
                }
                (c, _) => sale.push(c),
            }
        }
        apretado = sale;
        &apretado[..]
    } else {
        crudo
    };
    let colores = paleta.len() / 3;
    for y in 0..alto {
        for x in 0..ancho {
            let en = |i: usize| datos.get(y * fila + i).copied().unwrap_or(0);
            let color = match hondo {
                1 => {
                    let v = if en(x / 8) >> (7 - x % 8) & 1 == 0 {
                        255
                    } else {
                        0
                    };
                    [v, v, v, 255]
                }
                8 => {
                    let v = usize::from(en(x));
                    let de = |p: usize| paleta.get(p * colores + v).copied().unwrap_or(v as u8);
                    [de(0), de(1), de(2), 255]
                }
                24 | 32 => {
                    let (paso, i) = (hondo / 8, x * hondo / 8 + usize::from(hondo == 32));
                    debug_assert!(paso >= 3, "{hondo} bits");
                    let c = [en(i), en(i + 1), en(i + 2)];
                    // Con el tipo tres va al derecho; con los demás, del revés.
                    if tipo == 3 {
                        [c[0], c[1], c[2], 255]
                    } else {
                        [c[2], c[1], c[0], 255]
                    }
                }
                _ => return Err(Falla::NoEs),
            };
            m.poner(x, y, color);
        }
    }
    Ok(m)
}

/// Las de Netpbm: blanco y negro, grises y color, en texto y en bytes.
fn pnm(b: &[u8]) -> Res<Mapa> {
    let tipo = b[1];
    let mut i = 2;
    let palabra = |i: &mut usize| -> Option<&[u8]> {
        loop {
            match b.get(*i)? {
                b'#' => *i += b[*i..].iter().position(|b| *b == b'\n')?,
                c if c.is_ascii_whitespace() => *i += 1,
                _ => break,
            }
        }
        let desde = *i;
        *i += b[desde..]
            .iter()
            .position(u8::is_ascii_whitespace)
            .unwrap_or(b.len() - desde);
        Some(&b[desde..*i])
    };
    let entero = |p: Option<&[u8]>| -> Res<usize> {
        p.and_then(|p| std::str::from_utf8(p).ok()?.parse().ok())
            .ok_or(Falla::Danado)
    };
    let (mut ancho, mut alto, mut canales, mut tope) =
        (0, 0, if matches!(tipo, b'3' | b'6') { 3 } else { 1 }, 1);
    if tipo == b'7' {
        loop {
            match palabra(&mut i).ok_or(Falla::Danado)? {
                b"WIDTH" => ancho = entero(palabra(&mut i))?,
                b"HEIGHT" => alto = entero(palabra(&mut i))?,
                b"DEPTH" => canales = entero(palabra(&mut i))?,
                b"MAXVAL" => tope = entero(palabra(&mut i))?,
                b"TUPLTYPE" => _ = palabra(&mut i),
                b"ENDHDR" => break,
                _ => return Err(Falla::Danado),
            }
        }
    } else {
        ancho = entero(palabra(&mut i))?;
        alto = entero(palabra(&mut i))?;
        if !matches!(tipo, b'1' | b'4') {
            tope = entero(palabra(&mut i))?;
        }
    }
    if !(1..=65_535).contains(&tope) || !(1..=4).contains(&canales) {
        return Err(Falla::Danado);
    }
    let mut m = Mapa::nuevo(ancho, alto)?;
    i += 1;
    let desde = i;
    let en_texto = matches!(tipo, b'1'..=b'3');
    let doble = tope > 255;
    for n in 0..ancho * alto {
        let mut c = [0_u8; 4];
        for (k, c) in c.iter_mut().enumerate().take(canales) {
            let v = match tipo {
                // En texto, los de blanco y negro pueden ir pegados.
                b'1' => {
                    let Some(salta) = b
                        .get(i..)
                        .and_then(|r| r.iter().position(|b| matches!(b, b'0' | b'1')))
                    else {
                        return Ok(m);
                    };
                    i += salta + 1;
                    usize::from(b[i - 1] == b'0')
                }
                b'4' => {
                    let (x, y) = (n % ancho, n / ancho);
                    let byte = b.get(desde + y * ancho.div_ceil(8) + x / 8);
                    usize::from(byte.copied().unwrap_or(0) >> (7 - x % 8) & 1 == 0)
                }
                _ if en_texto => match palabra(&mut i) {
                    Some(p) => entero(Some(p))?,
                    None => return Ok(m),
                },
                _ => {
                    let e = desde + (n * canales + k) * if doble { 2 } else { 1 };
                    let alto = usize::from(b.get(e).copied().unwrap_or(0));
                    if doble {
                        alto << 8 | usize::from(b.get(e + 1).copied().unwrap_or(0))
                    } else {
                        alto
                    }
                }
            };
            *c = (v.min(tope) * 255 / tope) as u8;
        }
        let color = match canales {
            1 => [c[0], c[0], c[0], 255],
            2 => [c[0], c[0], c[0], c[1]],
            3 => [c[0], c[1], c[2], 255],
            _ => c,
        };
        m.poner(n % ancho, n / ancho, color);
    }
    Ok(m)
}

/// La de los primeros móviles.
fn wbmp(b: &[u8]) -> Res<Mapa> {
    let mut i = 2;
    let mut largo = || -> Res<usize> {
        let mut n = 0;
        for _ in 0..4 {
            let c = *b.get(i).ok_or(Falla::Danado)?;
            i += 1;
            n = n << 7 | usize::from(c & 0x7F);
            if c & 0x80 == 0 {
                return Ok(n);
            }
        }
        Err(Falla::Danado)
    };
    let (ancho, alto) = (largo()?, largo()?);
    let mut m = Mapa::nuevo(ancho, alto)?;
    for y in 0..alto {
        for x in 0..ancho {
            let byte = b.get(i + y * ancho.div_ceil(8) + x / 8).copied();
            let v = if byte.unwrap_or(0) >> (7 - x % 8) & 1 == 0 {
                0
            } else {
                255
            };
            m.poner(x, y, [v, v, v, 255]);
        }
    }
    Ok(m)
}

fn xbm(b: &[u8]) -> Res<Mapa> {
    let texto = String::from_utf8_lossy(b);
    let de = |cual: &str| {
        texto
            .lines()
            .filter(|l| l.trim_start().starts_with("#define"))
            .find_map(|l| l.split_once(cual)?.1.trim().parse::<usize>().ok())
            .ok_or(Falla::Danado)
    };
    let (ancho, alto) = (de("_width")?, de("_height")?);
    let mut m = Mapa::nuevo(ancho, alto)?;
    let datos: Vec<u8> = texto
        .split_once('{')
        .ok_or(Falla::Danado)?
        .1
        .split([',', '}'])
        .filter_map(|n| u8::from_str_radix(n.trim().trim_start_matches("0x"), 16).ok())
        .collect();
    for y in 0..alto {
        for x in 0..ancho {
            let byte = datos.get(y * ancho.div_ceil(8) + x / 8).copied();
            let v = if byte.unwrap_or(0) >> (x % 8) & 1 == 1 {
                0
            } else {
                255
            };
            m.poner(x, y, [v, v, v, 255]);
        }
    }
    Ok(m)
}

fn xpm(b: &[u8]) -> Res<Mapa> {
    let texto = String::from_utf8_lossy(b);
    // Todo lo que va entre comillas, en su orden.
    let mut lineas = texto.split('"').skip(1).step_by(2);
    let cabeza: Vec<usize> = lineas
        .next()
        .ok_or(Falla::Danado)?
        .split_whitespace()
        .filter_map(|n| n.parse().ok())
        .collect();
    let [ancho, alto, colores, letras, ..] = cabeza[..] else {
        return Err(Falla::Danado);
    };
    if !(1..=8).contains(&letras) || colores > 1 << 20 {
        return Err(Falla::Danado);
    }
    let mut paleta = std::collections::HashMap::new();
    for _ in 0..colores {
        let l = lineas.next().ok_or(Falla::Danado)?;
        let (clave, resto) = l.split_at_checked(letras).ok_or(Falla::Danado)?;
        let p: Vec<&str> = resto.split_whitespace().collect();
        let dicho = p
            .iter()
            .position(|t| *t == "c")
            .and_then(|i| p.get(i + 1))
            .copied()
            .unwrap_or("black");
        paleta.insert(clave, color_de(dicho));
    }
    let mut m = Mapa::nuevo(ancho, alto)?;
    for (y, l) in lineas.take(alto).enumerate() {
        for x in 0..ancho {
            let color = l
                .get(x * letras..(x + 1) * letras)
                .and_then(|clave| paleta.get(clave));
            m.poner(x, y, color.copied().unwrap_or([0; 4]));
        }
    }
    Ok(m)
}

fn color_de(dicho: &str) -> [u8; 4] {
    if let Some(h) = dicho.strip_prefix('#') {
        let cada = h.len() / 3;
        let de = |i: usize| {
            let c = h.get(i * cada..i * cada + cada.min(2)).unwrap_or("0");
            u8::from_str_radix(c, 16).unwrap_or(0)
        };
        return [de(0), de(1), de(2), 255];
    }
    match dicho.to_ascii_lowercase().as_str() {
        "none" => [0; 4],
        "white" => [255; 4],
        "red" => [255, 0, 0, 255],
        "green" => [0, 128, 0, 255],
        "blue" => [0, 0, 255, 255],
        "yellow" => [255, 255, 0, 255],
        "gray" | "grey" => [190, 190, 190, 255],
        _ => [0, 0, 0, 255],
    }
}

/// La vista previa que lleva dentro un archivo que no se sabe leer: la que dejó el programa que lo hizo.
///
/// # Errors
/// Si no se puede leer.
pub fn previa(fuente: &mut dyn Fuente, cabeza: &[u8]) -> Result<Option<Vec<u8>>, Falla> {
    fuente.rewind()?;
    if cabeza.starts_with(b"PK\x03\x04") {
        return Ok(de_paquete(&mut Paquete::abrir(fuente)?));
    }
    let mut b = Vec::new();
    fuente.take(MAX_BUSCADO).read_to_end(&mut b)?;
    if let Some(dwg) = de_autocad(&b) {
        return Ok(Some(dwg));
    }
    if crate::postscript::lo_es(cabeza) {
        return Ok(crate::postscript::previa(&b).or_else(|| la_mayor(&b).map(<[u8]>::to_vec)));
    }
    if cabeza.starts_with(b"BLENDER") {
        return Ok(de_blender(&b).map(Mapa::en_tiff));
    }
    Ok(la_mayor(&b).map(<[u8]>::to_vec))
}

/// Las que tienen un sitio fijo: Krita, OpenRaster, Sketch, Procreate, FreeCAD, Office, iWork…
fn de_paquete(p: &mut Paquete<'_>) -> Option<Vec<u8>> {
    const FIJAS: [&str; 10] = [
        "mergedimage.png",
        "previews/preview.png",
        "preview.jpg",
        "quicklook/preview.jpg",
        "quicklook/thumbnail.jpg",
        "quicklook/thumbnail.png",
        "thumbnails/thumbnail.png",
        "metadata/thumbnail.png",
        "docprops/thumbnail.jpeg",
        "preview.png",
    ];
    let cual = FIJAS
        .iter()
        .find(|f| p.tiene(f))
        .map(|f| (*f).to_owned())
        .or_else(|| {
            let suya = |n: &&str| {
                let n = n.to_ascii_lowercase();
                (n.contains("thumbnail") || n.contains("preview"))
                    && [".png", ".jpg", ".jpeg"].iter().any(|e| n.ends_with(e))
            };
            p.nombres().find(suya).map(str::to_owned)
        })?;
    p.leer(&cual, 64 << 20).ok()
}

/// La mayor de las imágenes PNG y JPEG que haya sueltas entre los bytes.
fn la_mayor(b: &[u8]) -> Option<&[u8]> {
    let mut mejor: Option<(u64, &[u8])> = None;
    let mut i = 0;
    while let Some(n) = b[i..]
        .windows(4)
        .position(|v| v == b"\x89PNG" || v.starts_with(b"\xff\xd8\xff"))
    {
        i += n;
        let suya = if b[i] == 0x89 {
            fin_de_png(&b[i..])
        } else {
            b[i..]
                .windows(2)
                .position(|v| v == b"\xff\xd9")
                .map(|f| f + 2)
        };
        if let Some(fin) = suya
            && let Some((ancho, alto)) = crate::imagen::medida(&b[i..i + fin])
            && ancho >= MENOR
            && alto >= MENOR
        {
            let puntos = u64::from(ancho) * u64::from(alto);
            if mejor.is_none_or(|(p, _)| puntos > p) {
                mejor = Some((puntos, &b[i..i + fin]));
            }
            if b[i] == 0x89 {
                i += fin;
                continue;
            }
        }
        i += 4;
    }
    mejor.map(|(_, suya)| suya)
}

fn fin_de_png(b: &[u8]) -> Option<usize> {
    let mut i = 8;
    loop {
        let mide = numero(b, i).ok()?;
        let tipo = b.get(i + 4..i + 8)?;
        i = i.checked_add(mide)?.checked_add(12)?;
        if i > b.len() {
            return None;
        }
        if tipo == b"IEND" {
            return Some(i);
        }
    }
}

/// Un DWG dice en su cabecera dónde deja la vista previa.
fn de_autocad(b: &[u8]) -> Option<Vec<u8>> {
    const MARCA: [u8; 4] = [0x1F, 0x25, 0x6D, 0x07];
    let n =
        |i: usize| Some(u32::from_le_bytes(b.get(i..i.checked_add(4)?)?.try_into().ok()?) as usize);
    if !b.starts_with(b"AC10") {
        return None;
    }
    let donde = n(13)?;
    if b.get(donde..donde.checked_add(4)?)? != MARCA {
        return None;
    }
    let cuantas = usize::from(*b.get(donde + 20)?);
    let mut bmp = None;
    for e in 0..cuantas.min(16) {
        let i = donde + 21 + e * 9;
        let (tipo, desde, mide) = (*b.get(i)?, n(i + 1)?, n(i + 5)?);
        let suya = b.get(desde..desde.checked_add(mide)?);
        match (tipo, suya) {
            (6, Some(png)) => return Some(png.to_vec()),
            // Le falta la cabecera de archivo, que dice dónde empiezan los puntos.
            (2, Some(d)) if d.len() > 40 => {
                let bits = u32::from(d[14]);
                let dichos = u32::from_le_bytes([d[32], d[33], d[34], d[35]]);
                let colores = match (bits, dichos) {
                    (1..=8, 0) => 1 << bits,
                    (1..=8, n) => n.min(256),
                    _ => 0,
                };
                let mut entero = b"BM".to_vec();
                entero.extend((d.len() as u32 + 14).to_le_bytes());
                entero.extend([0; 4]);
                entero.extend((14 + 40 + colores * 4).to_le_bytes());
                entero.extend(d);
                bmp = Some(entero);
            }
            _ => {}
        }
    }
    bmp
}

/// Un `.blend` sin comprimir guarda la suya en un bloque que se llama TEST.
fn de_blender(b: &[u8]) -> Option<Mapa> {
    let donde = b.windows(4).take(1 << 20).position(|v| v == b"TEST")?;
    let n =
        |i: usize| Some(u32::from_le_bytes(b.get(i..i.checked_add(4)?)?.try_into().ok()?) as usize);
    // Según la versión, delante de los puntos hay más o menos cabecera.
    for cabecera in [20, 24, 32] {
        let i = donde + cabecera;
        let (ancho, alto) = (n(i)?, n(i + 4)?);
        if !(MENOR as usize..=1024).contains(&ancho) || !(MENOR as usize..=1024).contains(&alto) {
            continue;
        }
        let datos = b.get(i + 8..i + 8 + ancho * alto * 4)?;
        let mut m = Mapa::nuevo(ancho, alto).ok()?;
        // La primera fila es la de abajo.
        for (fila, suya) in m
            .puntos
            .chunks_exact_mut(ancho * 4)
            .rev()
            .zip(datos.chunks_exact(ancho * 4))
        {
            fila.copy_from_slice(suya);
        }
        return Some(m);
    }
    None
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use std::io::Cursor;

    fn de(b: &[u8], nombre: &str) -> Res<Option<Vec<u8>>> {
        traducir(
            &mut Cursor::new(b.to_vec()),
            &b[..b.len().min(4096)],
            nombre,
        )
    }

    /// Los puntos que van detrás de la cabecera de un TIFF nuestro.
    fn puntos(tiff: &[u8]) -> &[u8] {
        &tiff[8 + 2 + 11 * 12 + 4 + 8..]
    }

    #[test]
    fn las_de_antes_salen_con_su_color() {
        let ppm = de(b"P3\n# nota\n2 1\n255\n255 0 0  0 0 255\n", "a.ppm")
            .expect("ppm")
            .expect("es suya");
        assert_eq!(puntos(&ppm), [255, 0, 0, 255, 0, 0, 255, 255]);
        let pbm = de(b"P1\n2 1\n10\n", "a.pbm")
            .expect("pbm")
            .expect("es suya");
        assert_eq!(puntos(&pbm), [0, 0, 0, 255, 255, 255, 255, 255]);
        let xpm = de(b"/* XPM */\nstatic char *a[] = {\n\"2 1 2 1\",\n\". c None\",\n\"# c #00FF00\",\n\".#\"};", "a.xpm")
            .expect("xpm")
            .expect("es suya");
        assert_eq!(puntos(&xpm), [0, 0, 0, 0, 0, 255, 0, 255]);
        let mut q = b"qoif".to_vec();
        q.extend(2_u32.to_be_bytes());
        q.extend(1_u32.to_be_bytes());
        q.extend([4, 0, 0xFE, 10, 20, 30, 0xC0, 0, 0, 0, 0, 0, 0, 0, 1]);
        let q = de(&q, "a.qoi").expect("qoi").expect("es suya");
        assert_eq!(puntos(&q), [10, 20, 30, 255, 10, 20, 30, 255]);
    }

    #[test]
    fn lo_que_miente_en_su_medida_no_reserva_memoria() {
        let mut q = b"qoif".to_vec();
        q.extend([0xFF; 8]);
        q.extend([4, 0]);
        assert_eq!(de(&q, "a.qoi"), Err(Falla::Demasiado));
        assert_eq!(de(b"P6\n0 0\n255\n", "a.ppm"), Err(Falla::Danado));
        assert_eq!(de(b"hola", "a.txt"), Ok(None));
    }

    #[test]
    fn de_varias_imagenes_sueltas_se_queda_la_mayor() {
        let png = |lado: u32| {
            let mut b = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
            b.extend(lado.to_be_bytes());
            b.extend(lado.to_be_bytes());
            b.extend([8, 6, 0, 0, 0, 0, 0, 0, 0]);
            b.extend(b"\0\0\0\0IEND\xae\x42\x60\x82");
            b
        };
        let junto = [b"basura".to_vec(), png(64), vec![0; 9], png(256), png(16)].concat();
        assert_eq!(la_mayor(&junto), Some(&png(256)[..]));
        assert_eq!(la_mayor(&png(16)), None);
    }
}
