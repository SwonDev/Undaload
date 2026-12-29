//! Un codificador de FLAC sencillo: predictores fijos y restos en Rice. La música de chip se queda en menos de la mitad
//! y, a diferencia de un WAV, lleva sus etiquetas.

use std::io::{Seek, SeekFrom, Write};

use crate::Res;

/// Muestras de cada bloque.
pub const BLOQUE: usize = 4096;
/// Los trozos en que se parte el resto de un bloque, como potencia de dos.
const MAX_PARTIR: u32 = 5;

/// Un FLAC de 16 bits y dos canales que se va escribiendo.
pub struct Flac<D: Write + Seek> {
    donde: D,
    ritmo: u32,
    /// Lo que aún no llena un bloque.
    espera: Vec<[i16; 2]>,
    bloques: u32,
    muestras: u64,
    bits: Bits,
}

#[derive(Default)]
struct Bits {
    b: Vec<u8>,
    van: u64,
    hay: u32,
}

impl Bits {
    /// Pone los `n` bits bajos de `v`, con `n` hasta 32.
    fn poner(&mut self, v: u32, n: u32) {
        if n == 0 {
            return;
        }
        let v = u64::from(v) & ((1 << n) - 1);
        self.van = self.van << n | v;
        self.hay += n;
        while self.hay >= 8 {
            self.hay -= 8;
            self.b.push((self.van >> self.hay) as u8);
        }
    }

    fn unario(&mut self, mut n: u32) {
        while n >= 32 {
            self.poner(0, 32);
            n -= 32;
        }
        self.poner(1, n + 1);
    }

    fn cuadrar(&mut self) {
        if self.hay > 0 {
            self.poner(0, 8 - self.hay);
        }
    }
}

const fn tabla8() -> [u8; 256] {
    let mut t = [0; 256];
    let mut i = 0;
    while i < 256 {
        let (mut c, mut k) = (i as u8, 0);
        while k < 8 {
            c = if c & 0x80 != 0 { c << 1 ^ 0x07 } else { c << 1 };
            k += 1;
        }
        t[i] = c;
        i += 1;
    }
    t
}

const fn tabla16() -> [u16; 256] {
    let mut t = [0; 256];
    let mut i = 0;
    while i < 256 {
        let (mut c, mut k) = ((i as u16) << 8, 0);
        while k < 8 {
            c = if c & 0x8000 != 0 {
                c << 1 ^ 0x8005
            } else {
                c << 1
            };
            k += 1;
        }
        t[i] = c;
        i += 1;
    }
    t
}

static T8: [u8; 256] = tabla8();
static T16: [u16; 256] = tabla16();

fn crc8(b: &[u8]) -> u8 {
    b.iter().fold(0, |c, v| T8[usize::from(c ^ v)])
}

fn crc16(b: &[u8]) -> u16 {
    b.iter()
        .fold(0, |c, v| c << 8 ^ T16[usize::from((c >> 8) as u8 ^ v)])
}

/// Los restos de predecir `v` con el predictor fijo de cada orden: gana el que menos deja.
fn mejor(v: &[i32]) -> (usize, Vec<i32>) {
    let mut actual = v.to_vec();
    let mut gana = (0, actual.clone());
    let suma = |r: &[i32]| r.iter().map(|x| u64::from(x.unsigned_abs())).sum::<u64>();
    let mut menos = suma(&actual[4.min(v.len())..]);
    for orden in 1..=4.min(v.len().saturating_sub(1)) {
        for i in (orden..actual.len()).rev() {
            actual[i] -= actual[i - 1];
        }
        let suya = suma(&actual[4.min(v.len())..]);
        if suya < menos {
            menos = suya;
            gana = (orden, actual.clone());
        }
    }
    gana
}

/// El parámetro de Rice que menos ocupa, y lo que ocupa.
fn rice(r: &[i32]) -> (u32, u64) {
    let suma: u64 = r.iter().map(|x| u64::from(zigzag(*x))).sum();
    let n = r.len().max(1) as u64;
    let cerca = (suma / n).checked_ilog2().unwrap_or(0).min(14);
    (cerca.saturating_sub(1)..=(cerca + 1).min(14))
        .map(|k| {
            let ocupa: u64 = r.iter().map(|x| u64::from(zigzag(*x) >> k)).sum();
            (k, ocupa + n * u64::from(k + 1))
        })
        .min_by_key(|x| x.1)
        .unwrap_or((0, 0))
}

fn zigzag(x: i32) -> u32 {
    (x << 1 ^ x >> 31) as u32
}

fn canal(sale: &mut Bits, v: &[i32], bits: u32) {
    if v.iter().all(|x| *x == v[0]) {
        sale.poner(0, 8);
        sale.poner(v[0] as u32, bits);
        return;
    }
    let (orden, r) = mejor(v);
    let restos = &r[orden..];
    // Se parte en trozos iguales mientras compense.
    let mut parte = (0, u64::MAX, Vec::new());
    for p in 0..=MAX_PARTIR {
        let cada = v.len() >> p;
        if cada << p != v.len() || cada <= orden || cada < 16 && p > 0 {
            break;
        }
        let (mut ocupa, mut suyos, mut desde) = (0, Vec::with_capacity(1 << p), 0);
        for t in 0..1_usize << p {
            let hasta = cada * (t + 1) - orden;
            let (k, n) = rice(&restos[desde..hasta]);
            ocupa += n + 4;
            suyos.push((k, desde..hasta));
            desde = hasta;
        }
        if ocupa < parte.1 {
            parte = (p, ocupa, suyos);
        }
    }
    if parte.1 >= v.len() as u64 * u64::from(bits) {
        sale.poner(0b0000_0010, 8);
        for x in v {
            sale.poner(*x as u32, bits);
        }
        return;
    }
    sale.poner(0b001_000 << 1 | (orden as u32) << 1, 8);
    for x in &r_calientes(v, orden) {
        sale.poner(*x as u32, bits);
    }
    sale.poner(0, 2);
    sale.poner(parte.0, 4);
    for (k, suyos) in parte.2 {
        sale.poner(k, 4);
        for x in &restos[suyos] {
            let u = zigzag(*x);
            sale.unario(u >> k);
            sale.poner(u, k);
        }
    }
}

/// Las primeras, que no tienen con qué predecirse, van tal cual.
fn r_calientes(v: &[i32], orden: usize) -> Vec<i32> {
    v[..orden].to_vec()
}

impl<D: Write + Seek> Flac<D> {
    /// Empieza uno en `donde`, que ha de dejar volver atrás.
    ///
    /// # Errors
    /// Si no se puede escribir.
    pub fn nuevo(mut donde: D, ritmo: u32, etiquetas: &[(&str, String)]) -> Res<Self> {
        donde.write_all(b"fLaC")?;
        donde.write_all(&Self::ficha(ritmo, 0))?;
        let mut c = Vec::new();
        let texto = |c: &mut Vec<u8>, t: &str| {
            c.extend((t.len() as u32).to_le_bytes());
            c.extend(t.as_bytes());
        };
        texto(&mut c, "Undaload");
        c.extend((etiquetas.len() as u32).to_le_bytes());
        for (clave, valor) in etiquetas {
            texto(&mut c, &format!("{clave}={valor}"));
        }
        // El de las etiquetas es el último de la cabecera.
        donde.write_all(&(0x8400_0000 | c.len() as u32 & 0xFF_FFFF).to_be_bytes())?;
        donde.write_all(&c)?;
        Ok(Self {
            donde,
            ritmo,
            espera: Vec::with_capacity(BLOQUE * 2),
            bloques: 0,
            muestras: 0,
            bits: Bits::default(),
        })
    }

    fn ficha(ritmo: u32, muestras: u64) -> Vec<u8> {
        let mut f = Bits::default();
        f.poner(34, 32);
        f.poner(BLOQUE as u32, 16);
        f.poner(BLOQUE as u32, 16);
        // Lo que ocupa cada bloque no se dice.
        f.poner(0, 24);
        f.poner(0, 24);
        f.poner(ritmo, 20);
        f.poner(1, 3);
        f.poner(15, 5);
        f.poner((muestras >> 32) as u32, 4);
        f.poner(muestras as u32, 32);
        f.b.extend([0; 16]);
        f.b
    }

    /// Añade sonido.
    ///
    /// # Errors
    /// Si no se puede escribir.
    pub fn poner(&mut self, suyas: &[[i16; 2]]) -> Res<()> {
        self.espera.extend_from_slice(suyas);
        let mut desde = 0;
        while self.espera.len() - desde >= BLOQUE {
            self.bloque(desde, BLOQUE)?;
            desde += BLOQUE;
        }
        self.espera.drain(..desde);
        Ok(())
    }

    /// Añade `cuantas` muestras de silencio.
    ///
    /// # Errors
    /// Si no se puede escribir.
    pub fn callar(&mut self, mut cuantas: u64) -> Res<()> {
        while cuantas > 0 {
            let n = cuantas.min(BLOQUE as u64);
            self.poner(&[[0; 2]; BLOQUE][..n as usize])?;
            cuantas -= n;
        }
        Ok(())
    }

    fn bloque(&mut self, desde: usize, cuantas: usize) -> Res<()> {
        let suyas = &self.espera[desde..desde + cuantas];
        let lado = |i: usize| -> Vec<i32> { suyas.iter().map(|m| i32::from(m[i])).collect() };
        let (izq, der) = (lado(0), lado(1));
        let resta: Vec<i32> = izq.iter().zip(&der).map(|(a, b)| a - b).collect();
        let cuesta = |v: &[i32]| -> u64 {
            v.windows(2)
                .map(|w| u64::from((w[1] - w[0]).unsigned_abs()))
                .sum()
        };
        let (a, b, c) = (cuesta(&izq), cuesta(&der), cuesta(&resta));
        // Izquierda y derecha, izquierda y su diferencia, o su diferencia y derecha.
        let (reparto, uno, otro) = if c >= a.max(b) {
            (1, (&izq, 16), (&der, 16))
        } else if a <= b {
            (8, (&izq, 16), (&resta, 17))
        } else {
            (9, (&resta, 17), (&der, 16))
        };
        let s = &mut self.bits;
        s.b.clear();
        (s.van, s.hay) = (0, 0);
        s.poner(0b1111_1111_1111_1000, 16);
        s.poner(if cuantas == BLOQUE { 12 } else { 7 }, 4);
        s.poner(0, 4);
        s.poner(reparto, 4);
        s.poner(4, 3);
        s.poner(0, 1);
        numero(s, self.bloques);
        if cuantas != BLOQUE {
            s.poner(cuantas as u32 - 1, 16);
        }
        let c = crc8(&s.b);
        s.poner(u32::from(c), 8);
        canal(s, uno.0, uno.1);
        canal(s, otro.0, otro.1);
        s.cuadrar();
        let c = crc16(&s.b);
        s.poner(u32::from(c), 16);
        self.donde.write_all(&s.b)?;
        self.bloques += 1;
        self.muestras += cuantas as u64;
        Ok(())
    }

    /// Escribe lo que queda y dice cuántas muestras ha puesto.
    ///
    /// # Errors
    /// Si no se puede escribir.
    pub fn acabar(mut self) -> Res<u64> {
        if !self.espera.is_empty() {
            // Con menos de 16, el último bloque no vale.
            while self.espera.len() < 16 {
                self.espera.push([0; 2]);
            }
            self.bloque(0, self.espera.len())?;
        }
        self.donde.seek(SeekFrom::Start(4))?;
        self.donde
            .write_all(&Self::ficha(self.ritmo, self.muestras))?;
        self.donde.flush()?;
        Ok(self.muestras)
    }
}

/// El número del bloque, escrito como un carácter de UTF-8.
fn numero(s: &mut Bits, n: u32) {
    if n < 0x80 {
        s.poner(n, 8);
        return;
    }
    let detras = match n {
        ..0x800 => 1,
        0x800..0x1_0000 => 2,
        0x1_0000..0x20_0000 => 3,
        0x20_0000..0x400_0000 => 4,
        _ => 5,
    };
    s.poner(0xFF00 >> (detras + 1) & 0xFF | n >> (6 * detras), 8);
    for i in (0..detras).rev() {
        s.poner(0x80 | n >> (6 * i) & 0x3F, 8);
    }
}
