//! Música de Atari ST apuntada pantalla a pantalla (YM): lo que valía cada registro del chip en cada una. Casi siempre va
//! comprimida con LHA.

use crate::ay::Ay;
use crate::bytes::{be16, be32, le16, le32, nombre, trozo, u8_en};
use crate::chips::Paso;
use crate::{Cartel, Falla, Maquina, Pista, Res};

const RITMO: u32 = 44_100;
const MAX_DENTRO: usize = 16 << 20;

pub fn lo_es(cabeza: &[u8]) -> bool {
    let suya = |b: &[u8]| {
        [&b"YM2!"[..], b"YM3!", b"YM3b", b"YM5!", b"YM6!"]
            .iter()
            .any(|m| b.starts_with(m))
    };
    // Comprimida, solo se sabe que lo está: lo de dentro se mira al abrirla.
    suya(cabeza) || cabeza.get(2..7) == Some(b"-lh5-")
}

struct Ficha {
    b: Vec<u8>,
    datos: usize,
    cuadros: usize,
    registros: usize,
    /// Todos los valores de un registro seguidos, y luego los del siguiente.
    por_registros: bool,
    reloj: u32,
    por_segundo: u32,
    vuelve: usize,
    titulo: String,
    autor: String,
}

fn leer(b: &[u8]) -> Res<Ficha> {
    let b = if b.get(2..7) == Some(b"-lh5-") {
        de_lha(b)?
    } else {
        b.to_vec()
    };
    let mut f = Ficha {
        datos: 4,
        cuadros: 0,
        registros: 14,
        por_registros: true,
        reloj: 2_000_000,
        por_segundo: 50,
        vuelve: 0,
        titulo: String::new(),
        autor: String::new(),
        b: Vec::new(),
    };
    match trozo(&b, 0, 4)? {
        b"YM2!" | b"YM3!" => f.cuadros = (b.len() - 4) / 14,
        b"YM3b" => {
            f.cuadros = (b.len() - 8) / 14;
            f.vuelve = be32(&b, b.len() - 4)? as usize;
        }
        b"YM5!" | b"YM6!" => {
            if trozo(&b, 4, 8)? != b"LeOnArD!" {
                return Err(Falla::Danado);
            }
            f.cuadros = be32(&b, 12)? as usize;
            f.por_registros = be32(&b, 16)? & 1 != 0;
            f.registros = 16;
            f.reloj = be32(&b, 22)?.clamp(100_000, 10_000_000);
            f.por_segundo = u32::from(be16(&b, 26)?).clamp(10, 400);
            f.vuelve = be32(&b, 28)? as usize;
            let mut va = 34 + usize::from(be16(&b, 32)?);
            for _ in 0..be16(&b, 20)? {
                va = va
                    .checked_add(4 + be32(&b, va)? as usize)
                    .ok_or(Falla::Danado)?;
            }
            for i in 0..3 {
                let t = b.get(va..).ok_or(Falla::Danado)?;
                let fin = t.iter().position(|c| *c == 0).ok_or(Falla::Danado)?;
                match i {
                    0 => f.titulo = nombre(&t[..fin]),
                    1 => f.autor = nombre(&t[..fin]),
                    _ => {}
                }
                va += fin + 1;
            }
            f.datos = va;
        }
        _ => return Err(Falla::NoEs),
    }
    f.cuadros = f.cuadros.min(b.len().saturating_sub(f.datos) / f.registros);
    if f.cuadros == 0 {
        return Err(Falla::Vacio);
    }
    f.b = b;
    Ok(f)
}

pub fn cartel(b: &[u8]) -> Res<Cartel> {
    let f = leer(b)?;
    Ok(Cartel {
        formato: "Música de Atari ST".to_owned(),
        autor: f.autor,
        pistas: vec![Pista {
            titulo: f.titulo,
            segundos: Some(f.cuadros as f64 / f64::from(f.por_segundo)),
            fundido: Some(0.0),
        }],
        ..Cartel::default()
    })
}

struct St {
    f: Ficha,
    ay: Ay,
    paso: Paso,
    cuadro: usize,
    falta: u32,
    continua: f32,
}

pub fn maquina(b: &[u8]) -> Res<Box<dyn Maquina>> {
    let f = leer(b)?;
    Ok(Box::new(St {
        paso: Paso::nuevo(f64::from(f.reloj) / 8.0),
        f,
        ay: Ay::nuevo(),
        cuadro: 0,
        falta: 0,
        continua: 0.0,
    }))
}

impl St {
    fn poner(&mut self) {
        let f = &self.f;
        let de = |r: usize| {
            let i = if f.por_registros {
                r * f.cuadros + self.cuadro
            } else {
                self.cuadro * f.registros + r
            };
            f.b.get(f.datos + i).copied().unwrap_or(0)
        };
        for r in 0..13 {
            // Los bits que sobran dicen otras cosas.
            let mascara = match r {
                1 | 3 | 5 => 0x0F,
                6 | 8..=10 => 0x1F,
                _ => 0xFF,
            };
            self.ay.escribir(r as u8, de(r) & mascara);
        }
        // Un 255 es que no se toca: escribirlo empezaría la envolvente otra vez.
        if de(13) != 0xFF {
            self.ay.escribir(13, de(13) & 15);
        }
        self.cuadro += 1;
        if self.cuadro >= f.cuadros {
            self.cuadro = if f.vuelve < f.cuadros { f.vuelve } else { 0 };
        }
    }
}

impl Maquina for St {
    fn ritmo(&self) -> u32 {
        RITMO
    }

    fn llenar(&mut self, sale: &mut [[i16; 2]]) {
        for s in sale {
            if self.falta == 0 {
                self.falta = RITMO / self.f.por_segundo;
                self.poner();
            }
            self.falta -= 1;
            let v = self.paso.sacar(&mut || self.ay.paso())[0] * 0.28;
            self.continua += (v - self.continua) * 0.0007;
            *s = [((v - self.continua) * 32_767.0) as i16; 2];
        }
    }
}

/// El único archivo de un LHA, comprimido con `-lh5-`.
fn de_lha(b: &[u8]) -> Res<Vec<u8>> {
    let mide = le32(b, 7)? as usize;
    let entero = le32(b, 11)? as usize;
    let nivel = u8_en(b, 20)?;
    let mut datos = usize::from(u8_en(b, 0)?) + 2;
    match nivel {
        0 => {}
        1 => {
            // Detrás van más fichas, y cada una dice lo que ocupa la siguiente.
            let mut otra = usize::from(le16(b, datos - 2)?);
            while otra != 0 {
                datos += otra;
                otra = usize::from(le16(b, datos - 2)?);
            }
        }
        2 => datos = usize::from(le16(b, 0)?),
        _ => return Err(Falla::NoEs),
    }
    if entero > MAX_DENTRO {
        return Err(Falla::Demasiado);
    }
    let hasta = datos.saturating_add(mide).min(b.len());
    lh5(b.get(datos..hasta).ok_or(Falla::Danado)?, entero)
}

struct Bits<'a> {
    b: &'a [u8],
    /// En bits.
    va: usize,
}

impl Bits<'_> {
    /// Los 16 siguientes, sin gastarlos. Pasado el final, ceros.
    fn ver(&self) -> u32 {
        let i = self.va / 8;
        let de = |n: usize| u32::from(self.b.get(i + n).copied().unwrap_or(0));
        (de(0) << 16 | de(1) << 8 | de(2)) >> (8 - self.va % 8) & 0xFFFF
    }

    fn sacar(&mut self, n: u32) -> u32 {
        if n == 0 {
            return 0;
        }
        let v = self.ver() >> (16 - n);
        self.va += n as usize;
        v
    }
}

/// Un código de Huffman, en una tabla de 16 bits: qué letra es y cuánto ocupa.
struct Arbol(Vec<(u16, u8)>);

impl Arbol {
    fn de(largos: &[u8]) -> Res<Self> {
        let mut t = vec![(0, 0); 1 << 16];
        let mut va = 0_usize;
        for largo in 1..=16_u8 {
            for (letra, _) in largos.iter().enumerate().filter(|l| *l.1 == largo) {
                let cuantas = 1 << (16 - largo);
                let sitio = t.get_mut(va..va + cuantas).ok_or(Falla::Danado)?;
                sitio.fill((letra as u16, largo));
                va += cuantas;
            }
        }
        Ok(Self(t))
    }

    fn una(letra: u32) -> Self {
        Self(vec![(letra as u16, 0); 1 << 16])
    }

    fn leer(&self, b: &mut Bits<'_>) -> usize {
        let (letra, largo) = self.0[b.ver() as usize];
        b.va += usize::from(largo);
        usize::from(letra)
    }
}

/// Los largos de un código de los pequeños. En el hueco `salto` puede haber unos cuantos seguidos a cero.
fn largos(b: &mut Bits<'_>, cuantos: usize, bits: u32, salto: usize) -> Res<Arbol> {
    let n = b.sacar(bits) as usize;
    if n == 0 {
        return Ok(Arbol::una(b.sacar(bits)));
    }
    let mut l = Vec::with_capacity(cuantos);
    while l.len() < n.min(cuantos) {
        let mut c = b.sacar(3);
        if c == 7 {
            while b.sacar(1) != 0 && c < 16 {
                c += 1;
            }
        }
        l.push(c as u8);
        if l.len() == salto {
            let ceros = b.sacar(2) as usize;
            l.extend(std::iter::repeat_n(0, ceros));
        }
    }
    Arbol::de(&l)
}

fn lh5(b: &[u8], entero: usize) -> Res<Vec<u8>> {
    let mut b = Bits { b, va: 0 };
    let mut sale = Vec::with_capacity(entero.min(1 << 20));
    let (mut quedan, mut letras, mut lejos) = (0, Arbol::una(0), Arbol::una(0));
    while sale.len() < entero {
        if b.va > b.b.len() * 8 {
            return Err(Falla::Danado);
        }
        if quedan == 0 {
            quedan = b.sacar(16);
            let largos_de = largos(&mut b, 19, 5, 3)?;
            let n = b.sacar(9) as usize;
            letras = if n == 0 {
                Arbol::una(b.sacar(9))
            } else {
                let mut l: Vec<u8> = Vec::with_capacity(510);
                while l.len() < n.min(510) {
                    let ceros = match largos_de.leer(&mut b) {
                        0 => 1,
                        1 => b.sacar(4) + 3,
                        2 => b.sacar(9) + 20,
                        c => {
                            l.push(c as u8 - 2);
                            continue;
                        }
                    };
                    l.extend(std::iter::repeat_n(0, ceros as usize));
                }
                Arbol::de(&l)?
            };
            lejos = largos(&mut b, 14, 4, usize::MAX)?;
            if quedan == 0 {
                return Err(Falla::Danado);
            }
        }
        quedan -= 1;
        let c = letras.leer(&mut b);
        if c < 256 {
            sale.push(c as u8);
            continue;
        }
        let p = lejos.leer(&mut b) as u32;
        let p = if p > 1 {
            (1 << (p - 1)) + b.sacar(p - 1) as usize
        } else {
            p as usize
        };
        for _ in 0..c - 253 {
            // Antes del principio hay espacios.
            let v = sale.len().checked_sub(p + 1).map_or(b' ', |i| sale[i]);
            sale.push(v);
        }
    }
    sale.truncate(entero);
    Ok(sale)
}
