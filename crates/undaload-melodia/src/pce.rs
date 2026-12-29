//! Música de PC Engine (HES): un trozo del cartucho, con su procesador y su chip.

use crate::bytes::{le16, le32, trozo};
use crate::chips::Huc;
use crate::{Cartel, Falla, Maquina, Pista, Res};

const RITMO: u32 = 44_100;
/// El procesador, y el chip a la mitad.
const RELOJ: u32 = 7_159_091;
const PANTALLA: u32 = 119_318;
/// Aquí vuelve el programa: una dirección a la que ninguno va.
const VUELTA: u16 = 0x1FFE;

pub fn cartel(b: &[u8]) -> Res<Cartel> {
    trozo(b, 0, 0x20)?;
    // No dice cuántas lleva ni cómo se llaman: se prueban todas y las mudas se saltan.
    Ok(Cartel {
        formato: "Música de PC Engine".to_owned(),
        pistas: vec![Pista::default(); 256],
        primera: usize::from(b[5]),
        ..Cartel::default()
    })
}

const N: u8 = 0x80;
const V: u8 = 0x40;
const T: u8 = 0x20;
const B: u8 = 0x10;
const D: u8 = 8;
const I: u8 = 4;
const Z: u8 = 2;
const C: u8 = 1;

struct Pce {
    /// El cartucho entero, en trozos de ocho kilos, y la memoria.
    rom: Vec<u8>,
    ram: Box<[u8; 0x2000]>,
    mpr: [u8; 8],
    psg: Huc,
    a: u8,
    x: u8,
    y: u8,
    s: u8,
    p: u8,
    pc: u16,
    ciclos: u32,
    lento: bool,
    // El temporizador y los avisos.
    temporiza: bool,
    recarga: u8,
    cuenta: u8,
    entre: u32,
    calla: u8,
    pide: u8,
    // El chip de la imagen, solo por sus avisos.
    vdc: u8,
    vdc_avisa: bool,
    pantalla: u32,
    fase: u32,
    continua: [f32; 2],
}

pub fn maquina(b: &[u8], cual: usize) -> Res<Box<dyn Maquina>> {
    let c = trozo(b, 0, 0x20)?;
    let mut mpr = [0; 8];
    mpr.copy_from_slice(&c[8..16]);
    let mut rom = Vec::new();
    let mut va = 0x10;
    while let (Ok(b"DATA"), Ok(mide), Ok(donde)) =
        (trozo(b, va, 4), le32(b, va + 4), le32(b, va + 8))
    {
        va += 16;
        let suyos = &b[va.min(b.len())..va.saturating_add(mide as usize).min(b.len())];
        let donde = donde as usize;
        if donde + suyos.len() > 2 << 20 {
            return Err(Falla::Danado);
        }
        rom.resize(rom.len().max(donde + suyos.len()), 0xFF);
        rom[donde..donde + suyos.len()].copy_from_slice(suyos);
        va += mide as usize;
    }
    if rom.is_empty() {
        return Err(Falla::Danado);
    }
    let mut p = Pce {
        rom,
        ram: Box::new([0; 0x2000]),
        mpr,
        psg: Huc::nuevo(RELOJ / 2, RITMO),
        a: cual as u8,
        x: 0,
        y: 0,
        s: 0xFF,
        p: I,
        pc: le16(c, 6)?,
        ciclos: 0,
        lento: false,
        temporiza: false,
        recarga: 0,
        cuenta: 0,
        entre: 0,
        calla: 0,
        pide: 0,
        vdc: 0,
        vdc_avisa: false,
        pantalla: 0,
        fase: 0,
        continua: [0.0; 2],
    };
    p.meter16(VUELTA - 1);
    Ok(Box::new(p))
}

fn si(v: bool, cual: u8) -> u8 {
    if v { cual } else { 0 }
}

/// De dónde sale lo que se opera.
#[derive(Clone, Copy)]
enum Modo {
    Aqui,
    Cero,
    CeroX,
    CeroY,
    Entero,
    EnteroX,
    EnteroY,
    Dentro,
    DentroX,
    DentroY,
}

impl Pce {
    fn leer(&mut self, a: u16) -> u8 {
        let (pagina, i) = (self.mpr[usize::from(a >> 13)], usize::from(a & 0x1FFF));
        match pagina {
            0xF8..=0xFB => self.ram[i],
            0xFF => match i {
                0..0x400 if i & 3 == 0 => {
                    // Mirarlo da el aviso por visto.
                    let v = si(self.pide & 2 != 0, 0x20);
                    self.pide &= !2;
                    v
                }
                0xC00..0x1000 => self.cuenta,
                0x1402 => self.calla,
                0x1403 => self.pide,
                _ => 0,
            },
            p => {
                let i = usize::from(p) * 0x2000 + i;
                self.rom.get(i).copied().unwrap_or(0xFF)
            }
        }
    }

    fn poner(&mut self, a: u16, v: u8) {
        let (pagina, i) = (self.mpr[usize::from(a >> 13)], usize::from(a & 0x1FFF));
        match pagina {
            0xF8..=0xFB => self.ram[i] = v,
            0xFF => self.poner_chip(i, v),
            _ => {}
        }
    }

    fn poner_chip(&mut self, i: usize, v: u8) {
        match i {
            0..0x400 => match i & 3 {
                0 => self.vdc = v & 31,
                2 if self.vdc == 5 => self.vdc_avisa = v & 8 != 0,
                _ => {}
            },
            0x800..0xC00 => self.psg.escribir(i as u8 & 15, v),
            0xC00..0x1000 if i & 1 == 0 => self.recarga = v & 0x7F,
            0xC00..0x1000 => {
                if v & 1 != 0 && !self.temporiza {
                    (self.cuenta, self.entre) = (self.recarga, 1024);
                }
                self.temporiza = v & 1 != 0;
            }
            0x1402 => self.calla = v & 7,
            0x1403 => self.pide &= !4,
            _ => {}
        }
    }

    fn sigue(&mut self) -> u8 {
        let v = self.leer(self.pc);
        self.pc = self.pc.wrapping_add(1);
        v
    }

    fn sigue16(&mut self) -> u16 {
        let b = self.sigue();
        u16::from_le_bytes([b, self.sigue()])
    }

    /// Dos bytes de la página cero, que aquí es la uno del mapa.
    fn par(&mut self, z: u8) -> u16 {
        let b = self.leer(0x2000 | u16::from(z));
        u16::from_le_bytes([b, self.leer(0x2000 | u16::from(z.wrapping_add(1)))])
    }

    fn meter(&mut self, v: u8) {
        self.poner(0x2100 | u16::from(self.s), v);
        self.s = self.s.wrapping_sub(1);
    }

    fn meter16(&mut self, v: u16) {
        let [b, a] = v.to_le_bytes();
        self.meter(a);
        self.meter(b);
    }

    fn sacar(&mut self) -> u8 {
        self.s = self.s.wrapping_add(1);
        self.leer(0x2100 | u16::from(self.s))
    }

    fn sacar16(&mut self) -> u16 {
        let b = self.sacar();
        u16::from_le_bytes([b, self.sacar()])
    }

    fn nz(&mut self, v: u8) -> u8 {
        self.p = self.p & !(N | Z) | v & N | si(v == 0, Z);
        v
    }

    fn donde(&mut self, m: Modo) -> u16 {
        let cero = |z: u8| 0x2000 | u16::from(z);
        match m {
            Modo::Aqui => {
                self.pc = self.pc.wrapping_add(1);
                self.pc.wrapping_sub(1)
            }
            Modo::Cero => cero(self.sigue()),
            Modo::CeroX => cero(self.sigue().wrapping_add(self.x)),
            Modo::CeroY => cero(self.sigue().wrapping_add(self.y)),
            Modo::Entero => self.sigue16(),
            Modo::EnteroX => self.sigue16().wrapping_add(u16::from(self.x)),
            Modo::EnteroY => self.sigue16().wrapping_add(u16::from(self.y)),
            Modo::Dentro => {
                let z = self.sigue();
                self.par(z)
            }
            Modo::DentroX => {
                let z = self.sigue().wrapping_add(self.x);
                self.par(z)
            }
            Modo::DentroY => {
                let z = self.sigue();
                self.par(z).wrapping_add(u16::from(self.y))
            }
        }
    }

    fn sumar(&mut self, a: u8, v: u8) -> u8 {
        let c = u16::from(self.p & C);
        if self.p & D != 0 {
            let mut bajo = u16::from(a & 15) + u16::from(v & 15) + c;
            let mut alto = u16::from(a >> 4) + u16::from(v >> 4);
            if bajo > 9 {
                bajo += 6;
                alto += 1;
            }
            if alto > 9 {
                alto += 6;
            }
            self.p = self.p & !C | si(alto > 15, C);
            return self.nz((alto << 4) as u8 | bajo as u8 & 15);
        }
        let r = u16::from(a) + u16::from(v) + c;
        let pasa = (a ^ r as u8) & (v ^ r as u8) & 0x80 != 0;
        self.p = self.p & !(C | V) | si(r > 255, C) | si(pasa, V);
        self.nz(r as u8)
    }

    fn restar(&mut self, v: u8) {
        if self.p & D != 0 {
            let c = i16::from(self.p & C ^ 1);
            let mut bajo = i16::from(self.a & 15) - i16::from(v & 15) - c;
            let mut alto = i16::from(self.a >> 4) - i16::from(v >> 4);
            if bajo < 0 {
                bajo += 10;
                alto -= 1;
            }
            self.p = self.p & !C | si(alto >= 0, C);
            if alto < 0 {
                alto += 10;
            }
            self.a = self.nz((alto << 4) as u8 | bajo as u8 & 15);
        } else {
            self.a = self.sumar(self.a, !v);
        }
    }

    fn comparar(&mut self, a: u8, v: u8) {
        self.p = self.p & !C | si(a >= v, C);
        self.nz(a.wrapping_sub(v));
    }

    fn rotar(&mut self, que: u8, v: u8) -> u8 {
        let c = self.p & C;
        let (r, sale) = match que {
            0 => (v << 1, v >> 7),
            1 => (v << 1 | c, v >> 7),
            2 => (v >> 1, v & 1),
            _ => (v >> 1 | c << 7, v & 1),
        };
        self.p = self.p & !C | sale;
        self.nz(r)
    }

    fn saltar(&mut self, si: bool) {
        let d = self.sigue() as i8;
        if si {
            self.pc = self.pc.wrapping_add_signed(i16::from(d));
            self.ciclos += 2;
        }
    }

    fn avisar(&mut self, vector: u16, marca: u8) {
        self.meter16(self.pc);
        self.meter(self.p & !B | marca);
        self.p = self.p & !(D | T) | I;
        let b = self.leer(vector);
        self.pc = u16::from_le_bytes([b, self.leer(vector + 1)]);
        self.ciclos += 8;
    }

    /// Mueve un bloque de memoria de una vez.
    fn mover(&mut self, op: u8) {
        let (de, a, n) = (self.sigue16(), self.sigue16(), self.sigue16());
        let n = if n == 0 { 0x1_0000 } else { u32::from(n) };
        for i in 0..n {
            let (i, par) = (i as u16, (i & 1) as u16);
            let (d, h) = match op {
                0x73 => (de.wrapping_add(i), a.wrapping_add(i)),
                0xC3 => (de.wrapping_sub(i), a.wrapping_sub(i)),
                0xD3 => (de.wrapping_add(i), a),
                0xE3 => (de.wrapping_add(i), a.wrapping_add(par)),
                _ => (de.wrapping_add(par), a.wrapping_add(i)),
            };
            let v = self.leer(d);
            self.poner(h, v);
        }
        self.ciclos += 17 + 6 * n;
    }

    /// Lo que se hace con el acumulador, o con la memoria a la que apunta X si se ha pedido justo antes.
    fn operar(&mut self, que: u8, v: u8, en_memoria: bool) {
        let donde = 0x2000 | u16::from(self.x);
        let a = if en_memoria { self.leer(donde) } else { self.a };
        let r = match que {
            0 => self.nz(a | v),
            1 => self.nz(a & v),
            2 => self.nz(a ^ v),
            _ => self.sumar(a, v),
        };
        if en_memoria {
            self.poner(donde, r);
            self.ciclos += 3;
        } else {
            self.a = r;
        }
    }

    fn instruccion(&mut self) {
        use Modo::*;
        let pendiente = self.pide & !self.calla;
        if self.p & I == 0 && pendiente != 0 {
            // Primero el temporizador, y luego la pantalla.
            if pendiente & 4 != 0 {
                self.avisar(0xFFFA, 0);
            } else if pendiente & 2 != 0 {
                self.avisar(0xFFF8, 0);
            }
            return;
        }
        let op = self.sigue();
        let en_memoria = self.p & T != 0;
        self.p &= !T;
        self.ciclos += 4;
        let modo = match op & 0x1F {
            0x01 => DentroX,
            0x04..=0x06 => Cero,
            0x09 => Aqui,
            0x0C..=0x0E => Entero,
            0x11 => DentroY,
            0x12 => Dentro,
            0x14..=0x16 => CeroX,
            0x19 => EnteroY,
            _ => EnteroX,
        };
        match op {
            0x01 | 0x05 | 0x09 | 0x0D | 0x11 | 0x12 | 0x15 | 0x19 | 0x1D | 0x21 | 0x25 | 0x29
            | 0x2D | 0x31 | 0x32 | 0x35 | 0x39 | 0x3D | 0x41 | 0x45 | 0x49 | 0x4D | 0x51 | 0x52
            | 0x55 | 0x59 | 0x5D | 0x61 | 0x65 | 0x69 | 0x6D | 0x71 | 0x72 | 0x75 | 0x79 | 0x7D => {
                let d = self.donde(modo);
                let v = self.leer(d);
                self.operar(op >> 5, v, en_memoria);
            }
            0x81 | 0x85 | 0x8D | 0x91 | 0x92 | 0x95 | 0x99 | 0x9D => {
                let d = self.donde(modo);
                self.poner(d, self.a);
            }
            0xA1 | 0xA5 | 0xA9 | 0xAD | 0xB1 | 0xB2 | 0xB5 | 0xB9 | 0xBD => {
                let d = self.donde(modo);
                let v = self.leer(d);
                self.a = self.nz(v);
            }
            0xC1 | 0xC5 | 0xC9 | 0xCD | 0xD1 | 0xD2 | 0xD5 | 0xD9 | 0xDD => {
                let d = self.donde(modo);
                let v = self.leer(d);
                self.comparar(self.a, v);
            }
            0xE1 | 0xE5 | 0xE9 | 0xED | 0xF1 | 0xF2 | 0xF5 | 0xF9 | 0xFD => {
                let d = self.donde(modo);
                let v = self.leer(d);
                self.restar(v);
            }
            0x06 | 0x0E | 0x16 | 0x1E | 0x26 | 0x2E | 0x36 | 0x3E | 0x46 | 0x4E | 0x56 | 0x5E
            | 0x66 | 0x6E | 0x76 | 0x7E => {
                let d = self.donde(modo);
                let v = self.leer(d);
                let r = self.rotar(op >> 5, v);
                self.poner(d, r);
                self.ciclos += 2;
            }
            0x0A | 0x2A | 0x4A | 0x6A => self.a = self.rotar(op >> 5, self.a),
            0xC6 | 0xCE | 0xD6 | 0xDE | 0xE6 | 0xEE | 0xF6 | 0xFE => {
                let d = self.donde(modo);
                let v = self.leer(d);
                let r = self.nz(if op & 0x20 != 0 {
                    v.wrapping_add(1)
                } else {
                    v.wrapping_sub(1)
                });
                self.poner(d, r);
                self.ciclos += 2;
            }
            0x1A => self.a = self.nz(self.a.wrapping_add(1)),
            0x3A => self.a = self.nz(self.a.wrapping_sub(1)),
            0xE8 => self.x = self.nz(self.x.wrapping_add(1)),
            0xCA => self.x = self.nz(self.x.wrapping_sub(1)),
            0xC8 => self.y = self.nz(self.y.wrapping_add(1)),
            0x88 => self.y = self.nz(self.y.wrapping_sub(1)),
            0xA2 | 0xA6 | 0xAE | 0xB6 | 0xBE => {
                let d = self.donde(match op {
                    0xA2 => Aqui,
                    0xB6 => CeroY,
                    0xBE => EnteroY,
                    _ => modo,
                });
                let v = self.leer(d);
                self.x = self.nz(v);
            }
            0xA0 | 0xA4 | 0xAC | 0xB4 | 0xBC => {
                let d = self.donde(if op == 0xA0 { Aqui } else { modo });
                let v = self.leer(d);
                self.y = self.nz(v);
            }
            0x86 | 0x8E | 0x96 => {
                let d = self.donde(if op == 0x96 { CeroY } else { modo });
                self.poner(d, self.x);
            }
            0x84 | 0x8C | 0x94 => {
                let d = self.donde(modo);
                self.poner(d, self.y);
            }
            0x64 | 0x74 | 0x9C | 0x9E => {
                let d = self.donde(match op {
                    0x64 => Cero,
                    0x74 => CeroX,
                    0x9C => Entero,
                    _ => EnteroX,
                });
                self.poner(d, 0);
            }
            0xE0 | 0xE4 | 0xEC | 0xC0 | 0xC4 | 0xCC => {
                let d = self.donde(if op & 15 == 0 { Aqui } else { modo });
                let v = self.leer(d);
                self.comparar(if op >= 0xE0 { self.x } else { self.y }, v);
            }
            0x24 | 0x2C | 0x34 | 0x3C | 0x89 => {
                let d = self.donde(match op {
                    0x89 => Aqui,
                    0x34 => CeroX,
                    0x3C => EnteroX,
                    _ => modo,
                });
                let v = self.leer(d);
                self.p = self.p & !(N | V | Z) | v & (N | V) | si(v & self.a == 0, Z);
            }
            // Mira unos bits de la memoria con otros que van en la instrucción.
            0x83 | 0x93 | 0xA3 | 0xB3 => {
                let m = self.sigue();
                let d = self.donde(match op {
                    0x83 => Cero,
                    0x93 => Entero,
                    0xA3 => CeroX,
                    _ => EnteroX,
                });
                let v = self.leer(d);
                self.p = self.p & !(N | V | Z) | v & (N | V) | si(v & m == 0, Z);
                self.ciclos += 3;
            }
            0x04 | 0x0C | 0x14 | 0x1C => {
                let d = self.donde(if op & 8 == 0 { Cero } else { Entero });
                let v = self.leer(d);
                self.p = self.p & !(N | V | Z) | v & (N | V) | si(v & self.a == 0, Z);
                let r = if op < 0x10 { v | self.a } else { v & !self.a };
                self.poner(d, r);
                self.ciclos += 2;
            }
            0x10 => self.saltar(self.p & N == 0),
            0x30 => self.saltar(self.p & N != 0),
            0x50 => self.saltar(self.p & V == 0),
            0x70 => self.saltar(self.p & V != 0),
            0x90 => self.saltar(self.p & C == 0),
            0xB0 => self.saltar(self.p & C != 0),
            0xD0 => self.saltar(self.p & Z == 0),
            0xF0 => self.saltar(self.p & Z != 0),
            0x80 => self.saltar(true),
            _ if op & 15 == 15 => {
                let z = self.sigue();
                let v = self.leer(0x2000 | u16::from(z));
                self.saltar(v >> (op >> 4 & 7) & 1 == op >> 7);
            }
            _ if op & 15 == 7 => {
                let d = self.donde(Cero);
                let v = self.leer(d);
                let bit = 1 << (op >> 4 & 7);
                self.poner(d, if op & 0x80 != 0 { v | bit } else { v & !bit });
                self.ciclos += 3;
            }
            0x4C => self.pc = self.sigue16(),
            0x6C | 0x7C => {
                let d = self.donde(if op == 0x6C { Entero } else { EnteroX });
                let b = self.leer(d);
                self.pc = u16::from_le_bytes([b, self.leer(d.wrapping_add(1))]);
                self.ciclos += 3;
            }
            0x20 => {
                let a = self.sigue16();
                self.meter16(self.pc.wrapping_sub(1));
                self.pc = a;
                self.ciclos += 3;
            }
            0x44 => {
                let d = self.sigue() as i8;
                self.meter16(self.pc.wrapping_sub(1));
                self.pc = self.pc.wrapping_add_signed(i16::from(d));
                self.ciclos += 4;
            }
            0x60 => {
                self.pc = self.sacar16().wrapping_add(1);
                self.ciclos += 3;
            }
            0x40 => {
                self.p = self.sacar();
                self.pc = self.sacar16();
                self.ciclos += 3;
            }
            0x00 => {
                self.pc = self.pc.wrapping_add(1);
                self.avisar(0xFFF6, B);
            }
            0x48 => self.meter(self.a),
            0xDA => self.meter(self.x),
            0x5A => self.meter(self.y),
            0x08 => self.meter(self.p | B),
            0x68 => {
                let v = self.sacar();
                self.a = self.nz(v);
            }
            0xFA => {
                let v = self.sacar();
                self.x = self.nz(v);
            }
            0x7A => {
                let v = self.sacar();
                self.y = self.nz(v);
            }
            0x28 => self.p = self.sacar(),
            0xAA => self.x = self.nz(self.a),
            0xA8 => self.y = self.nz(self.a),
            0x8A => self.a = self.nz(self.x),
            0x98 => self.a = self.nz(self.y),
            0xBA => self.x = self.nz(self.s),
            0x9A => self.s = self.x,
            0x02 => std::mem::swap(&mut self.x, &mut self.y),
            0x22 => std::mem::swap(&mut self.a, &mut self.x),
            0x42 => std::mem::swap(&mut self.a, &mut self.y),
            0x62 => self.a = 0,
            0x82 => self.x = 0,
            0xC2 => self.y = 0,
            0x18 => self.p &= !C,
            0x38 => self.p |= C,
            0x58 => self.p &= !I,
            0x78 => self.p |= I,
            0xB8 => self.p &= !V,
            0xD8 => self.p &= !D,
            0xF8 => self.p |= D,
            0xF4 => self.p |= T,
            0x54 => self.lento = true,
            0xD4 => self.lento = false,
            // Los registros de la memoria: a cuáles va el acumulador, o cuál se lee.
            0x53 => {
                let m = self.sigue();
                for n in 0..8 {
                    if m >> n & 1 != 0 {
                        self.mpr[n] = self.a;
                    }
                }
            }
            0x43 => {
                let m = self.sigue();
                if m != 0 {
                    self.a = self.mpr[m.trailing_zeros() as usize];
                }
            }
            0x03 | 0x13 | 0x23 => {
                let v = self.sigue();
                self.poner_chip(
                    match op {
                        0x03 => 0,
                        0x13 => 2,
                        _ => 3,
                    },
                    v,
                );
            }
            0x73 | 0xC3 | 0xD3 | 0xE3 | 0xF3 => self.mover(op),
            _ => {}
        }
    }

    /// Una instrucción y lo que hagan los relojes mientras.
    fn paso(&mut self) -> u32 {
        self.ciclos = 0;
        if self.pc == VUELTA && self.pide & !self.calla == 0 {
            // Ya ha preparado la canción: ahora todo lo hacen los avisos.
            self.p &= !I;
            self.ciclos = 12;
        } else {
            self.instruccion();
        }
        let n = if self.lento {
            self.ciclos * 4
        } else {
            self.ciclos
        };
        self.pantalla += n;
        if self.pantalla >= PANTALLA {
            self.pantalla -= PANTALLA;
            if self.vdc_avisa {
                self.pide |= 2;
            }
        }
        let mut queda = n;
        while self.temporiza && queda >= self.entre {
            queda -= self.entre;
            self.entre = 1024;
            if self.cuenta == 0 {
                self.cuenta = self.recarga;
                self.pide |= 4;
            } else {
                self.cuenta -= 1;
            }
        }
        if self.temporiza {
            self.entre -= queda;
        }
        n
    }
}

impl Maquina for Pce {
    fn ritmo(&self) -> u32 {
        RITMO
    }

    fn llenar(&mut self, sale: &mut [[i16; 2]]) {
        for s in sale {
            // En cuartos de vuelta, que mover un bloque entero son cuatrocientas mil.
            while self.fase < RELOJ / 4 {
                self.fase = self
                    .fase
                    .saturating_add(self.paso().saturating_mul(RITMO / 4));
            }
            self.fase -= RELOJ / 4;
            let v = self.psg.paso();
            for lado in 0..2 {
                self.continua[lado] += (v[lado] - self.continua[lado]) * 0.0007;
                s[lado] =
                    ((v[lado] - self.continua[lado]) * 40_000.0).clamp(-32_767.0, 32_767.0) as i16;
            }
        }
    }
}
