//! Escenas de Blender. El archivo es la memoria del programa tal cual, con un diccionario que dice cómo está colocada: con
//! él se encuentran las piezas de cualquier versión, dónde va cada una y de qué color es. No se aplican modificadores, ni
//! se ejecuta ningún guion que traiga.

use std::collections::HashMap;
use std::io::Read as _;

use super::gltf::{IGUAL, M4, mover, por};
use super::{Malla, V3};
use crate::{Falla, Res};

/// Una escena ya sin comprimir.
const MAX_DENTRO: u64 = 1 << 30;

pub(super) fn lo_es(cabeza: &[u8], extension: &str) -> bool {
    cabeza.starts_with(b"BLENDER")
        || (extension == "blend" || extension == "blend1")
            && (cabeza.starts_with(b"\x1f\x8b") || cabeza.starts_with(b"\x28\xb5\x2f\xfd"))
}

/// Desde la 3.0 se comprimen a trozos con Zstandard; antes, con GZIP.
fn suelto(b: Vec<u8>) -> Res<Vec<u8>> {
    let mut sale = Vec::new();
    if b.starts_with(b"\x1f\x8b") {
        flate2::read::GzDecoder::new(&b[..])
            .take(MAX_DENTRO + 1)
            .read_to_end(&mut sale)?;
    } else if b.starts_with(b"\x28\xb5\x2f\xfd") {
        let mut quedan = &b[..];
        while quedan.starts_with(b"\x28\xb5\x2f\xfd") && sale.len() as u64 <= MAX_DENTRO {
            let trozo =
                ruzstd::decoding::StreamingDecoder::new(&mut quedan).map_err(|_| Falla::Danado)?;
            trozo.take(MAX_DENTRO + 1).read_to_end(&mut sale)?;
        }
    } else {
        return Ok(b);
    }
    if sale.len() as u64 > MAX_DENTRO {
        return Err(Falla::Demasiado);
    }
    Ok(sale)
}

fn u16_en(b: &[u8], i: usize) -> Option<usize> {
    let t = b.get(i..i.checked_add(2)?)?;
    Some(usize::from(u16::from_le_bytes([t[0], t[1]])))
}

fn u32_en(b: &[u8], i: usize) -> Option<u32> {
    Some(u32::from_le_bytes(
        b.get(i..i.checked_add(4)?)?.try_into().ok()?,
    ))
}

fn f32_en(b: &[u8], i: usize) -> Option<f32> {
    u32_en(b, i).map(f32::from_bits)
}

/// Un campo de una estructura.
struct Campo {
    donde: usize,
    clase: usize,
}

struct Clase {
    tipo: usize,
    campos: HashMap<String, Campo>,
}

struct Bloque {
    marca: [u8; 4],
    clase: usize,
    donde: usize,
    mide: usize,
    cuantos: usize,
}

struct Archivo {
    b: Vec<u8>,
    /// Lo que ocupa un puntero.
    ancho: usize,
    tipos: Vec<String>,
    miden: Vec<usize>,
    clases: Vec<Clase>,
    bloques: Vec<Bloque>,
    /// Dónde estaba cada bloque en la memoria del programa. Dos pueden haber estado en el mismo sitio, uno después de
    /// otro.
    por_puntero: HashMap<u64, Vec<usize>>,
}

/// Algo de una clase, en un sitio del archivo.
#[derive(Clone, Copy)]
struct Cosa {
    clase: usize,
    donde: usize,
}

impl Archivo {
    fn abrir(b: Vec<u8>) -> Res<Self> {
        let b = suelto(b)?;
        // La cabecera dice lo que ocupa un puntero, el orden de los bytes y la versión.
        let (ancho, mut va, nueva) = match b.get(7..12).ok_or(Falla::Danado)? {
            [p @ (b'_' | b'-'), b'v', ..] => (if *p == b'_' { 4 } else { 8 }, 12, false),
            [a, c, b'-', ..] if a.is_ascii_digit() && c.is_ascii_digit() => {
                (8, usize::from(a - b'0') * 10 + usize::from(c - b'0'), true)
            }
            // De un ordenador con los bytes al revés.
            _ => return Err(Falla::NoEs),
        };
        let mut a = Self {
            ancho,
            tipos: Vec::new(),
            miden: Vec::new(),
            clases: Vec::new(),
            bloques: Vec::new(),
            por_puntero: HashMap::new(),
            b,
        };
        let mut diccionario = None;
        loop {
            let b = &a.b;
            let Some(marca) = b.get(va..va + 4) else {
                break;
            };
            let marca = [marca[0], marca[1], marca[2], marca[3]];
            if &marca == b"ENDB" {
                break;
            }
            let n = |i: usize| u32_en(b, va + i).map(|n| n as usize);
            let leido = if nueva {
                (|| Some((n(4)?, a.puntero_en(va + 8)?, n(16)?, n(24)?, 32)))()
            } else {
                (|| {
                    Some((
                        n(8 + ancho)?,
                        a.puntero_en(va + 8)?,
                        n(4)?,
                        n(12 + ancho)?,
                        16 + ancho,
                    ))
                })()
            };
            let Some((clase, puntero, mide, cuantos, cabecera)) = leido else {
                break;
            };
            let donde = va + cabecera;
            if &marca == b"DNA1" {
                diccionario = b.get(donde..donde.saturating_add(mide));
            }
            va = donde.checked_add(mide).ok_or(Falla::Danado)?;
            // De uno cortado, lo que haya llegado: pero sin diccionario no hay nada que hacer.
            if va > b.len() {
                break;
            }
            a.por_puntero
                .entry(puntero)
                .or_default()
                .push(a.bloques.len());
            a.bloques.push(Bloque {
                marca,
                clase,
                donde,
                mide,
                cuantos,
            });
        }
        let d = diccionario.ok_or(Falla::Danado)?.to_vec();
        a.aprender(&d).ok_or(Falla::Danado)?;
        Ok(a)
    }

    fn aprender(&mut self, d: &[u8]) -> Option<()> {
        let mut va = 4;
        let textos = |va: &mut usize, marca: &[u8]| -> Option<Vec<String>> {
            *va = va.next_multiple_of(4);
            if d.get(*va..*va + 4)? != marca {
                return None;
            }
            let n = u32_en(d, *va + 4)? as usize;
            *va += 8;
            let mut t = Vec::new();
            for _ in 0..n {
                let resto = d.get(*va..)?;
                let fin = resto.iter().position(|c| *c == 0)?;
                t.push(String::from_utf8_lossy(&resto[..fin]).into_owned());
                *va += fin + 1;
            }
            Some(t)
        };
        let nombres = textos(&mut va, b"NAME")?;
        self.tipos = textos(&mut va, b"TYPE")?;
        va = va.next_multiple_of(4) + 4;
        self.miden = (0..self.tipos.len())
            .map(|i| u16_en(d, va + i * 2))
            .collect::<Option<_>>()?;
        va = (va + self.tipos.len() * 2).next_multiple_of(4) + 4;
        let n = u32_en(d, va)? as usize;
        va += 4;
        for _ in 0..n {
            let (tipo, campos) = (u16_en(d, va)?, u16_en(d, va + 2)?);
            va += 4;
            let (mut donde, mut suyos) = (0, HashMap::new());
            for _ in 0..campos {
                let (clase, nombre) = (u16_en(d, va)?, nombres.get(u16_en(d, va + 2)?)?);
                va += 4;
                let veces: usize = nombre
                    .split('[')
                    .skip(1)
                    .filter_map(|n| n.trim_end_matches(']').parse::<usize>().ok())
                    .product();
                let suelto = nombre.split('[').next()?;
                let mide = if suelto.starts_with('*') || suelto.starts_with('(') {
                    self.ancho
                } else {
                    *self.miden.get(clase)?
                };
                let limpio = suelto.trim_start_matches('*').to_owned();
                suyos.insert(limpio, Campo { donde, clase });
                donde += mide.checked_mul(veces)?;
            }
            self.clases.push(Clase {
                tipo,
                campos: suyos,
            });
        }
        Some(())
    }

    fn puntero_en(&self, i: usize) -> Option<u64> {
        let bajo = u64::from(u32_en(&self.b, i)?);
        if self.ancho == 4 {
            return Some(bajo);
        }
        Some(u64::from(u32_en(&self.b, i + 4)?) << 32 | bajo)
    }

    fn campo(&self, c: Cosa, cual: &str) -> Option<usize> {
        Some(c.donde + self.clases.get(c.clase)?.campos.get(cual)?.donde)
    }

    /// Lo que va dentro de otra cosa, y no apuntado.
    fn dentro(&self, c: Cosa, cual: &str) -> Option<Cosa> {
        let campo = self.clases.get(c.clase)?.campos.get(cual)?;
        let clase = self.clases.iter().position(|s| s.tipo == campo.clase)?;
        Some(Cosa {
            clase,
            donde: c.donde + campo.donde,
        })
    }

    fn entero(&self, c: Cosa, cual: &str) -> Option<usize> {
        let campo = self.clases.get(c.clase)?.campos.get(cual)?;
        let i = c.donde + campo.donde;
        match self.miden.get(campo.clase)? {
            1 => self.b.get(i).map(|n| usize::from(*n)),
            2 => u16_en(&self.b, i),
            _ => u32_en(&self.b, i).map(|n| n as usize),
        }
    }

    fn reales<const N: usize>(&self, c: Cosa, cual: &str) -> Option<[f32; N]> {
        let i = self.campo(c, cual)?;
        let mut n = [0.0; N];
        for (k, n) in n.iter_mut().enumerate() {
            *n = f32_en(&self.b, i + k * 4)?;
        }
        Some(n)
    }

    fn a_quien(&self, c: Cosa, cual: &str) -> Option<&Bloque> {
        let i = self.campo(c, cual)?;
        self.apuntado(self.puntero_en(i)?, i)
    }

    /// El bloque de un puntero que está escrito en `desde`. Lo de cada cosa va detrás de ella: de varios, el primero.
    fn apuntado(&self, p: u64, desde: usize) -> Option<&Bloque> {
        if p == 0 {
            return None;
        }
        let suyos = self.por_puntero.get(&p)?;
        let detras = suyos.partition_point(|i| self.bloques[*i].donde < desde);
        self.bloques.get(*suyos.get(detras).or(suyos.last())?)
    }

    fn bytes(&self, b: &Bloque) -> &[u8] {
        &self.b[b.donde..b.donde + b.mide]
    }

    fn primero(&self, b: &Bloque) -> Cosa {
        Cosa {
            clase: b.clase,
            donde: b.donde,
        }
    }

    /// Las cosas de un bloque, una detrás de otra.
    fn todas(&self, b: &Bloque) -> Vec<Cosa> {
        let Some(mide) = self
            .clases
            .get(b.clase)
            .and_then(|c| self.miden.get(c.tipo))
        else {
            return Vec::new();
        };
        let caben = b.mide.checked_div(*mide).unwrap_or(0);
        (0..b.cuantos.min(caben))
            .map(|i| Cosa {
                clase: b.clase,
                donde: b.donde + i * mide,
            })
            .collect()
    }

    /// Los datos de una pieza que se llaman así: hay tres maneras de guardarlos, según la versión.
    fn capa(&self, malla: Cosa, donde: &str, nombre: &str) -> Option<&[u8]> {
        let de_antes = || {
            let datos = self.dentro(malla, donde)?;
            let capas = self.a_quien(datos, "layers")?;
            let suya = self.todas(capas).into_iter().find(|c| {
                self.campo(*c, "name")
                    .and_then(|i| self.b.get(i..i + nombre.len() + 1))
                    .is_some_and(|t| {
                        t[..nombre.len()] == *nombre.as_bytes() && t[nombre.len()] == 0
                    })
            })?;
            Some(self.bytes(self.a_quien(suya, "data")?))
        };
        let de_ahora = || {
            let todos = self.dentro(malla, "attribute_storage")?;
            let lista = self.a_quien(todos, "dna_attributes")?;
            let suyo = self.todas(lista).into_iter().find(|c| {
                self.a_quien(*c, "name").is_some_and(|b| {
                    self.bytes(b).split(|c| *c == 0).next() == Some(nombre.as_bytes())
                })
            })?;
            let datos = self.primero(self.a_quien(suyo, "data")?);
            Some(self.bytes(self.a_quien(datos, "data")?))
        };
        de_ahora().or_else(de_antes)
    }

    fn sitio(&self, o: Cosa, hondo: u32) -> M4 {
        let lleva: V3 = self.reales(o, "loc").unwrap_or_default();
        let crece: V3 = self.reales(o, "size").unwrap_or([1.0; 3]);
        let mut m = IGUAL;
        m[12..15].copy_from_slice(&lleva);
        m = por(&m, &self.giro(o));
        let mut e = IGUAL;
        (e[0], e[5], e[10]) = (crece[0], crece[1], crece[2]);
        m = por(&m, &e);
        // El padre de su propio padre no acabaría nunca.
        let padre = (hondo < 64).then(|| self.a_quien(o, "parent")).flatten();
        if let Some(p) = padre.filter(|p| &p.marca[..2] == b"OB") {
            let inversa: M4 = self.reales(o, "parentinv").unwrap_or(IGUAL);
            m = por(&por(&self.sitio(self.primero(p), hondo + 1), &inversa), &m);
        }
        m
    }

    fn giro(&self, o: Cosa) -> M4 {
        let modo = self.entero(o, "rotmode").unwrap_or(1) as u16 as i16;
        let [w, x, y, z] = match modo {
            0 => self.reales(o, "quat").unwrap_or([1.0, 0.0, 0.0, 0.0]),
            -1 => {
                let [x, y, z]: V3 = self.reales(o, "rotAxis").unwrap_or_default();
                let [a]: [f32; 1] = self.reales(o, "rotAngle").unwrap_or_default();
                let l = (x * x + y * y + z * z).sqrt().max(1e-9);
                let (s, c) = (a / 2.0).sin_cos();
                [c, x / l * s, y / l * s, z / l * s]
            }
            _ => {
                let r: V3 = self.reales(o, "rot").unwrap_or_default();
                // En qué orden se dan los tres giros.
                let orden = match modo {
                    2 => [0, 2, 1],
                    3 => [1, 0, 2],
                    4 => [1, 2, 0],
                    5 => [2, 0, 1],
                    6 => [2, 1, 0],
                    _ => [0, 1, 2],
                };
                let mut m = IGUAL;
                for eje in orden {
                    let (s, c) = r[eje].sin_cos();
                    let (a, b) = ((eje + 1) % 3, (eje + 2) % 3);
                    let mut g = IGUAL;
                    (g[a * 5], g[b * 5]) = (c, c);
                    (g[a * 4 + b], g[b * 4 + a]) = (s, -s);
                    m = por(&g, &m);
                }
                return m;
            }
        };
        [
            1.0 - 2.0 * (y * y + z * z),
            2.0 * (x * y + z * w),
            2.0 * (x * z - y * w),
            0.0,
            2.0 * (x * y - z * w),
            1.0 - 2.0 * (x * x + z * z),
            2.0 * (y * z + x * w),
            0.0,
            2.0 * (x * z + y * w),
            2.0 * (y * z - x * w),
            1.0 - 2.0 * (x * x + y * y),
            0.0,
            0.0,
            0.0,
            0.0,
            1.0,
        ]
    }

    fn colores(&self, malla: Cosa) -> Vec<Option<[u8; 3]>> {
        let Some(lista) = self.a_quien(malla, "mat") else {
            return Vec::new();
        };
        (0..(lista.mide / self.ancho).min(1000))
            .map(|i| {
                let m =
                    self.apuntado(self.puntero_en(lista.donde + i * self.ancho)?, lista.donde)?;
                let m = self.primero(m);
                let de = |cual| self.reales::<1>(m, cual).map(|n| n[0]);
                let c = [de("r")?, de("g")?, de("b")?];
                Some(c.map(|n| (n.clamp(0.0, 1.0).powf(1.0 / 2.2) * 255.0) as u8))
            })
            .collect()
    }

    fn pieza(&self, m: &mut Malla, malla: Cosa, donde: &M4) -> Res<()> {
        let base = m.puntos.len() as u32;
        let colores = self.colores(malla);
        let color = |i: usize| colores.get(i).copied().flatten();
        // Los vértices: sueltos en una lista de ternas o, en los de antes, cada uno con más cosas.
        if let Some(p) = self.capa(malla, "vdata", "position") {
            for p in p.as_chunks::<12>().0 {
                let n = |i| f32_en(p, i).unwrap_or(f32::NAN);
                m.punto(mover(donde, [n(0), n(4), n(8)]))?;
            }
        } else if let Some(v) = self.a_quien(malla, "mvert") {
            for v in self.todas(v) {
                let p = self.reales(v, "co").ok_or(Falla::Danado)?;
                m.punto(mover(donde, p))?;
            }
        } else {
            return Ok(());
        }
        // Las caras: dónde empieza cada una en la lista de sus esquinas.
        let esquinas = self.capa(malla, "ldata", ".corner_vert");
        if let (Some(e), Some(o)) = (esquinas, self.a_quien(malla, "poly_offset_indices")) {
            let materiales = self.capa(malla, "pdata", "material_index");
            let cortes = self.bytes(o).as_chunks::<4>().0;
            for (i, par) in cortes.windows(2).enumerate() {
                let [de, a] = [par[0], par[1]].map(|n| u32::from_le_bytes(n) as usize);
                let suyas = de
                    .checked_mul(4)
                    .zip(a.checked_mul(4))
                    .and_then(|(d, a)| e.get(d..a));
                let lados: Vec<u32> = suyas
                    .unwrap_or_default()
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .map(|n| base.saturating_add(u32::from_le_bytes(*n)))
                    .collect();
                let cual = materiales.and_then(|m| u32_en(m, i * 4)).unwrap_or(0);
                if lados.len() >= 3 {
                    m.poligono(&lados, color(cual as usize))?;
                }
            }
        } else if let (Some(caras), Some(e)) =
            (self.a_quien(malla, "mpoly"), self.a_quien(malla, "mloop"))
        {
            let esquinas = self.todas(e);
            for c in self.todas(caras) {
                let de = self.entero(c, "loopstart").unwrap_or(0);
                let n = self.entero(c, "totloop").unwrap_or(0);
                let suyas = de
                    .checked_add(n)
                    .and_then(|a| esquinas.get(de..a))
                    .unwrap_or_default();
                let lados: Vec<u32> = suyas
                    .iter()
                    .filter_map(|e| Some(base.saturating_add(self.entero(*e, "v")? as u32)))
                    .collect();
                if lados.len() >= 3 {
                    m.poligono(&lados, color(self.entero(c, "mat_nr").unwrap_or(0)))?;
                }
            }
        } else if let Some(caras) = self.a_quien(malla, "mface") {
            for c in self.todas(caras) {
                let v = ["v1", "v2", "v3", "v4"].map(|v| self.entero(c, v).unwrap_or(0) as u32);
                // Con un cero al final, solo tiene tres lados.
                let n = if v[3] == 0 { 3 } else { 4 };
                let lados = v.map(|v| base.saturating_add(v));
                m.poligono(&lados[..n], color(self.entero(c, "mat_nr").unwrap_or(0)))?;
            }
        }
        Ok(())
    }
}

pub(super) fn leer(b: Vec<u8>) -> Res<Malla> {
    let a = Archivo::abrir(b)?;
    let mut m = Malla::nueva(t!("Escena de Blender"));
    for o in a.bloques.iter().filter(|b| &b.marca == b"OB\0\0") {
        let o = a.primero(o);
        // Hay cámaras, luces y huesos: aquí, solo las piezas.
        let Some(malla) = a.a_quien(o, "data").filter(|b| &b.marca == b"ME\0\0") else {
            continue;
        };
        a.pieza(&mut m, a.primero(malla), &a.sitio(o, 0))?;
    }
    m.reparos
        .push(t!("se ve sin sus modificadores ni sus texturas").to_owned());
    m.unidad = Some("m");
    m.acabar(true)
}
