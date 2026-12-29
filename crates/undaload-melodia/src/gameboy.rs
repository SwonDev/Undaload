//! Música de Game Boy: el programa que la tocaba, su procesador y su chip de sonido.

use std::collections::VecDeque;

use crate::bytes::{le16, nombre, trozo};
use crate::{Cartel, Falla, Maquina, Pista, Res};

const RITMO: u32 = 44_100;
/// Pasos del procesador en un segundo.
pub const PASOS: u32 = 1_048_576;
/// De una pantalla a otra: 59,7 por segundo.
const PANTALLA: u32 = 17_556;
const CABECERA: usize = 0x70;
/// Aquí vuelve el programa cuando acaba lo que se le pide. No hay memoria: nadie más pasa.
const VUELTA: u16 = 0xFEA0;

/// Los cuatro canales de la consola.
pub struct Apu {
    /// Tal como se escribieron, desde el 0x10.
    regs: [u8; 0x30],
    canal: [Canal; 4],
    encendida: bool,
    /// Cuándo toca mover duraciones, barridos y envolventes.
    reloj: u32,
    compas: u8,
    suma: [f32; 2],
    cuantas: u32,
    mezcla: [f32; 2],
    cambia: bool,
    /// Lo que lleva cargado el condensador de la salida.
    carga: [f32; 2],
    /// La onda suena a tres cuartos, diga lo que diga su volumen: solo en la Advance.
    pub tres_cuartos: bool,
}

#[derive(Clone, Copy, Default)]
struct Canal {
    suena: bool,
    dac: bool,
    queda: u16,
    cuenta: u32,
    fase: u8,
    volumen: u8,
    envolvente: u8,
    barrido: u8,
    sombra: u16,
    barre: bool,
    ruido: u16,
}

/// Los bits que siempre se leen puestos.
const MASCARAS: [u8; 0x17] = [
    0x80, 0x3F, 0x00, 0xFF, 0xBF, 0xFF, 0x3F, 0x00, 0xFF, 0xBF, 0x7F, 0xFF, 0x9F, 0xFF, 0xBF, 0xFF,
    0xFF, 0x00, 0x00, 0xBF, 0x00, 0x00, 0x70,
];

impl Apu {
    pub fn nueva() -> Self {
        let mut a = Self {
            regs: [0; 0x30],
            canal: [Canal::default(); 4],
            encendida: true,
            reloj: 2048,
            compas: 0,
            suma: [0.0; 2],
            cuantas: 0,
            mezcla: [0.0; 2],
            cambia: false,
            carga: [0.0; 2],
            tres_cuartos: false,
        };
        a.regs[0x14] = 0x77;
        a.regs[0x15] = 0xFF;
        a
    }

    fn frecuencia(&self, n: usize) -> u16 {
        u16::from(self.regs[n * 5 + 3]) | u16::from(self.regs[n * 5 + 4] & 7) << 8
    }

    fn periodo(&self, n: usize) -> u32 {
        if n == 3 {
            let r = self.regs[0x12];
            let divisor = [2, 4, 8, 12, 16, 20, 24, 28][usize::from(r & 7)];
            return divisor << (r >> 4);
        }
        2048 - u32::from(self.frecuencia(n))
    }

    /// `r` cuenta desde 0xFF00.
    pub fn leer(&self, r: u8) -> u8 {
        let i = usize::from(r.wrapping_sub(0x10));
        match i {
            0x16 => {
                let suenan = (0..4).fold(0, |s, n| s | u8::from(self.canal[n].suena) << n);
                0x70 | u8::from(self.encendida) << 7 | suenan
            }
            ..0x16 => self.regs[i] | MASCARAS[i],
            0x20..0x30 => self.regs[i],
            _ => 0xFF,
        }
    }

    pub fn escribir(&mut self, r: u8, v: u8) {
        let i = usize::from(r.wrapping_sub(0x10));
        if i >= 0x30 || i < 0x16 && !self.encendida {
            return;
        }
        self.cambia = true;
        if i == 0x16 {
            let ahora = v & 0x80 != 0;
            if !ahora {
                self.regs[..0x16].fill(0);
                self.canal = [Canal::default(); 4];
            }
            self.encendida = ahora;
            return;
        }
        self.regs[i] = v;
        if i >= 0x14 {
            return;
        }
        let (n, cual) = (i / 5, i % 5);
        let c = &mut self.canal[n];
        match (n, cual) {
            (2, 0) => {
                c.dac = v & 0x80 != 0;
                c.suena &= c.dac;
            }
            (2, 1) => c.queda = 256 - u16::from(v),
            (_, 1) => c.queda = 64 - u16::from(v & 63),
            (0 | 1 | 3, 2) => {
                c.dac = v & 0xF8 != 0;
                c.suena &= c.dac;
            }
            (_, 4) if v & 0x80 != 0 => self.empezar(n),
            _ => {}
        }
    }

    fn empezar(&mut self, n: usize) {
        let (periodo, frecuencia) = (self.periodo(n), self.frecuencia(n));
        let (volumen, barrido) = (self.regs[n * 5 + 2], self.regs[0]);
        let c = &mut self.canal[n];
        c.suena = c.dac;
        if c.queda == 0 {
            c.queda = if n == 2 { 256 } else { 64 };
        }
        c.cuenta = periodo;
        c.volumen = volumen >> 4;
        c.envolvente = volumen & 7;
        match n {
            0 => {
                let (cada, cuanto) = (barrido >> 4 & 7, barrido & 7);
                c.sombra = frecuencia;
                c.barrido = if cada == 0 { 8 } else { cada };
                c.barre = cada != 0 || cuanto != 0;
                if cuanto != 0 && self.barrida().is_none() {
                    self.canal[0].suena = false;
                }
            }
            2 => c.fase = 0,
            3 => c.ruido = 0x7FFF,
            _ => {}
        }
    }

    /// La frecuencia siguiente del barrido, si no se sale.
    fn barrida(&self) -> Option<u16> {
        let (s, r) = (self.canal[0].sombra, self.regs[0]);
        let paso = s >> (r & 7);
        let f = if r & 8 != 0 { s - paso } else { s + paso };
        (f < 2048).then_some(f)
    }

    fn un_compas(&mut self) {
        self.compas = (self.compas + 1) & 7;
        if self.compas & 1 == 0 {
            for n in 0..4 {
                let acaba = self.regs[n * 5 + 4] & 0x40 != 0;
                let c = &mut self.canal[n];
                if acaba && c.queda > 0 {
                    c.queda -= 1;
                    if c.queda == 0 {
                        c.suena = false;
                        self.cambia = true;
                    }
                }
            }
        }
        if self.compas & 3 == 2 && self.canal[0].barre {
            let c = &mut self.canal[0];
            c.barrido = c.barrido.saturating_sub(1);
            if c.barrido == 0 {
                let r = self.regs[0];
                let cada = r >> 4 & 7;
                c.barrido = if cada == 0 { 8 } else { cada };
                if cada != 0 {
                    match self.barrida() {
                        Some(f) if r & 7 != 0 => {
                            self.canal[0].sombra = f;
                            self.regs[3] = f as u8;
                            self.regs[4] = self.regs[4] & 0xF8 | (f >> 8) as u8;
                            if self.barrida().is_none() {
                                self.canal[0].suena = false;
                            }
                        }
                        Some(_) => {}
                        None => self.canal[0].suena = false,
                    }
                    self.cambia = true;
                }
            }
        }
        if self.compas == 7 {
            for n in [0, 1, 3] {
                let r = self.regs[n * 5 + 2];
                let c = &mut self.canal[n];
                if r & 7 == 0 || c.envolvente == 0 {
                    continue;
                }
                c.envolvente -= 1;
                if c.envolvente == 0 {
                    c.envolvente = r & 7;
                    if r & 8 != 0 && c.volumen < 15 {
                        c.volumen += 1;
                    } else if r & 8 == 0 && c.volumen > 0 {
                        c.volumen -= 1;
                    }
                    self.cambia = true;
                }
            }
        }
    }

    /// Un paso del procesador.
    pub fn paso(&mut self) {
        self.reloj -= 1;
        if self.reloj == 0 {
            self.reloj = 2048;
            if self.encendida {
                self.un_compas();
            }
        }
        for n in 0..4 {
            if !self.canal[n].suena {
                continue;
            }
            // El de la onda va el doble de deprisa.
            let menos = if n == 2 { 2 } else { 1 };
            if self.canal[n].cuenta > menos {
                self.canal[n].cuenta -= menos;
                continue;
            }
            let periodo = self.periodo(n);
            let corto = self.regs[0x12] & 8 != 0;
            let c = &mut self.canal[n];
            c.cuenta = (c.cuenta + periodo).saturating_sub(menos).max(1);
            match n {
                2 => c.fase = (c.fase + 1) & 31,
                3 => {
                    let bit = (c.ruido ^ c.ruido >> 1) & 1;
                    c.ruido = c.ruido >> 1 | bit << 14;
                    if corto {
                        c.ruido = c.ruido & !0x40 | bit << 6;
                    }
                }
                _ => c.fase = (c.fase + 1) & 7,
            }
            self.cambia = true;
        }
        if self.cambia {
            self.cambia = false;
            self.mezclar();
        }
        self.suma[0] += self.mezcla[0];
        self.suma[1] += self.mezcla[1];
        self.cuantas += 1;
    }

    fn mezclar(&mut self) {
        const CICLOS: [u8; 4] = [0b0000_0001, 0b1000_0001, 0b1000_0111, 0b0111_1110];
        self.mezcla = [0.0; 2];
        let (reparto, maestro) = (self.regs[0x15], self.regs[0x14]);
        for n in 0..4 {
            let c = &self.canal[n];
            if !c.dac {
                continue;
            }
            let nivel = match n {
                _ if !c.suena => 0,
                2 => {
                    let par = self.regs[0x20 + usize::from(c.fase / 2)];
                    let v = if c.fase & 1 == 0 { par >> 4 } else { par & 15 };
                    match self.regs[0x0C] >> 5 & 3 {
                        _ if self.tres_cuartos => v * 3 / 4,
                        0 => 0,
                        k => v >> (k - 1),
                    }
                }
                3 => c.volumen * u8::from(c.ruido & 1 == 0),
                _ => {
                    let ciclo = CICLOS[usize::from(self.regs[n * 5 + 1] >> 6)];
                    c.volumen * (ciclo >> (7 - c.fase) & 1)
                }
            };
            let v = f32::from(nivel) / 7.5 - 1.0;
            if reparto >> (n + 4) & 1 != 0 {
                self.mezcla[0] += v;
            }
            if reparto >> n & 1 != 0 {
                self.mezcla[1] += v;
            }
        }
        self.mezcla[0] *= f32::from((maestro >> 4 & 7) + 1) / 32.0;
        self.mezcla[1] *= f32::from((maestro & 7) + 1) / 32.0;
    }

    /// Lo que ha sonado de media desde la última vez, ya sin la componente continua, que se la come el condensador.
    pub fn sacar(&mut self) -> [f32; 2] {
        let n = self.cuantas.max(1) as f32;
        let mut sale = [0.0; 2];
        for ((s, carga), suma) in sale.iter_mut().zip(&mut self.carga).zip(&self.suma) {
            let v = suma / n;
            *s = v - *carga;
            *carga = v - *s * 0.996;
        }
        self.suma = [0.0; 2];
        self.cuantas = 0;
        sale
    }
}

pub fn cartel(b: &[u8]) -> Res<Cartel> {
    let c = trozo(b, 0, CABECERA)?;
    if !c.starts_with(b"GBS\x01") || c[4] == 0 {
        return Err(Falla::Danado);
    }
    Ok(Cartel {
        formato: "Música de Game Boy".to_owned(),
        album: nombre(&c[0x10..0x30]),
        autor: nombre(&c[0x30..0x50]),
        derechos: nombre(&c[0x50..0x70]),
        pistas: vec![Pista::default(); usize::from(c[4])],
        primera: usize::from(c[5]).saturating_sub(1),
        ..Cartel::default()
    })
}

/// Lo que el procesador ve: el cartucho, la memoria y el sonido.
struct Placa {
    /// El programa desde el principio del cartucho, por bancos de 16 KB.
    rom: Vec<u8>,
    banco: usize,
    ram: Box<[u8; 0x8000]>,
    apu: Apu,
    salen: VecDeque<[i16; 2]>,
    fase: u32,
    pasos: u64,
}

impl Placa {
    fn paso(&mut self) {
        self.apu.paso();
        self.pasos += 1;
        self.fase += RITMO;
        if self.fase >= PASOS {
            self.fase -= PASOS;
            let v = self.apu.sacar();
            self.salen
                .push_back(v.map(|v| (v * 30_000.0).clamp(-32_767.0, 32_767.0) as i16));
        }
    }

    fn leer(&mut self, a: u16) -> u8 {
        self.paso();
        self.ver(a)
    }

    fn ver(&self, a: u16) -> u8 {
        let i = usize::from(a);
        match a {
            0..0x4000 => self.rom.get(i).copied().unwrap_or(0xFF),
            0x4000..0x8000 => {
                let i = self.banco * 0x4000 + i - 0x4000;
                self.rom.get(i).copied().unwrap_or(0xFF)
            }
            0xFF10..0xFF40 => self.apu.leer(a as u8),
            0xE000..0xFE00 => self.ram[i - 0xA000],
            _ => self.ram[i - 0x8000],
        }
    }

    fn poner(&mut self, a: u16, v: u8) {
        self.paso();
        let i = usize::from(a);
        match a {
            0x2000..0x4000 => self.banco = usize::from(v).max(1),
            0..0x8000 => {}
            0xFF10..0xFF40 => self.apu.escribir(a as u8, v),
            0xE000..0xFE00 => self.ram[i - 0xA000] = v,
            _ => self.ram[i - 0x8000] = v,
        }
    }
}

const Z: u8 = 0x80;
const N: u8 = 0x40;
const H: u8 = 0x20;
const C: u8 = 0x10;

struct Gb {
    placa: Placa,
    /// B, C, D, E, H, L, los indicadores y A.
    r: [u8; 8],
    sp: u16,
    pc: u16,
    toca: u16,
    pila: u16,
    /// En qué paso toca llamar otra vez al programa.
    siguiente: u64,
}

const F: usize = 6;
const A: usize = 7;

pub fn maquina(b: &[u8], cual: usize) -> Res<Box<dyn Maquina>> {
    let c = trozo(b, 0, CABECERA)?;
    let (carga, empieza, toca, pila) = (le16(c, 6)?, le16(c, 8)?, le16(c, 10)?, le16(c, 12)?);
    if !(0x400..0x8000).contains(&carga) || cual >= usize::from(c[4]) {
        return Err(Falla::Danado);
    }
    let mut rom = vec![0; usize::from(carga)];
    rom.extend(&b[CABECERA..]);
    if rom.len() > 4 << 20 {
        return Err(Falla::Demasiado);
    }
    // Los atajos del procesador saltan al mismo sitio, pero desde donde empieza el programa.
    for n in 0..8_u16 {
        let a = usize::from(n * 8);
        let [bajo, alto] = (carga + n * 8).to_le_bytes();
        rom[a..a + 3].copy_from_slice(&[0xC3, bajo, alto]);
    }
    let mut g = Gb {
        placa: Placa {
            rom,
            banco: 1,
            ram: Box::new([0; 0x8000]),
            apu: Apu::nueva(),
            salen: VecDeque::new(),
            fase: 0,
            pasos: 0,
        },
        r: [0; 8],
        sp: pila,
        pc: VUELTA,
        toca,
        pila,
        siguiente: 0,
    };
    g.placa.ram[0x7F06] = c[14];
    g.placa.ram[0x7F07] = c[15];
    g.r[A] = cual as u8;
    g.llamar(empieza);
    Ok(Box::new(g))
}

impl Gb {
    fn llamar(&mut self, a: u16) {
        self.sp = self.pila;
        self.meter(VUELTA);
        self.pc = a;
        // Si la de antes se alargó, no se acumula el retraso.
        self.siguiente = self.siguiente.max(self.placa.pasos) + u64::from(self.cada());
    }

    /// Los pasos entre una llamada y la siguiente: los del temporizador, si lo ha encendido, o los de la pantalla.
    fn cada(&self) -> u32 {
        let (modulo, control) = (self.placa.ram[0x7F06], self.placa.ram[0x7F07]);
        if control & 4 == 0 {
            return PANTALLA;
        }
        let vuelta = [256, 4, 16, 64][usize::from(control & 3)];
        ((vuelta * (256 - u32::from(modulo))) >> u32::from(control >> 7)).max(16)
    }

    fn sigue(&mut self) -> u8 {
        let v = self.placa.leer(self.pc);
        self.pc = self.pc.wrapping_add(1);
        v
    }

    fn sigue16(&mut self) -> u16 {
        let bajo = self.sigue();
        u16::from_le_bytes([bajo, self.sigue()])
    }

    fn par(&self, i: usize) -> u16 {
        u16::from_be_bytes([self.r[i * 2], self.r[i * 2 + 1]])
    }

    fn poner_par(&mut self, i: usize, v: u16) {
        [self.r[i * 2], self.r[i * 2 + 1]] = v.to_be_bytes();
    }

    fn hl(&self) -> u16 {
        self.par(2)
    }

    fn uno(&mut self, i: u8) -> u8 {
        match i {
            6 => self.placa.leer(self.hl()),
            7 => self.r[A],
            i => self.r[usize::from(i)],
        }
    }

    fn poner_uno(&mut self, i: u8, v: u8) {
        match i {
            6 => self.placa.poner(self.hl(), v),
            7 => self.r[A] = v,
            i => self.r[usize::from(i)] = v,
        }
    }

    fn meter(&mut self, v: u16) {
        let [bajo, alto] = v.to_le_bytes();
        self.sp = self.sp.wrapping_sub(1);
        self.placa.poner(self.sp, alto);
        self.sp = self.sp.wrapping_sub(1);
        self.placa.poner(self.sp, bajo);
    }

    fn sacar(&mut self) -> u16 {
        let bajo = self.placa.leer(self.sp);
        let alto = self.placa.leer(self.sp.wrapping_add(1));
        self.sp = self.sp.wrapping_add(2);
        u16::from_le_bytes([bajo, alto])
    }

    fn si(&self, cual: u8) -> bool {
        let f = self.r[F];
        match cual & 3 {
            0 => f & Z == 0,
            1 => f & Z != 0,
            2 => f & C == 0,
            _ => f & C != 0,
        }
    }

    fn operar(&mut self, que: u8, v: u8) {
        let a = self.r[A];
        let lleva = u8::from(self.r[F] & C != 0 && matches!(que, 1 | 3));
        let (r, f) = match que {
            0 | 1 => {
                let s = u16::from(a) + u16::from(v) + u16::from(lleva);
                let medio = (a & 15) + (v & 15) + lleva > 15;
                (s as u8, marca(medio, H) | marca(s > 255, C))
            }
            2 | 3 | 7 => {
                let s = i16::from(a) - i16::from(v) - i16::from(lleva);
                let medio = (a & 15) < (v & 15) + lleva;
                (s as u8, N | marca(medio, H) | marca(s < 0, C))
            }
            4 => (a & v, H),
            5 => (a ^ v, 0),
            _ => (a | v, 0),
        };
        self.r[F] = f | marca(r == 0, Z);
        if que != 7 {
            self.r[A] = r;
        }
    }

    fn rotar(&mut self, que: u8, v: u8) -> u8 {
        let lleva = u8::from(self.r[F] & C != 0);
        let (r, sale) = match que {
            0 => (v.rotate_left(1), v >> 7),
            1 => (v.rotate_right(1), v & 1),
            2 => (v << 1 | lleva, v >> 7),
            3 => (v >> 1 | lleva << 7, v & 1),
            4 => (v << 1, v >> 7),
            5 => (v >> 1 | v & 0x80, v & 1),
            6 => (v.rotate_left(4), 0),
            _ => (v >> 1, v & 1),
        };
        self.r[F] = marca(r == 0, Z) | marca(sale != 0, C);
        r
    }

    fn sp_mas(&mut self) -> u16 {
        let d = self.sigue();
        let s = self.sp;
        self.r[F] =
            marca((s & 15) + u16::from(d & 15) > 15, H) | marca((s & 255) + u16::from(d) > 255, C);
        s.wrapping_add_signed(i16::from(d as i8))
    }

    /// Una instrucción.
    fn instruccion(&mut self) {
        let op = self.sigue();
        let (y, z) = (op >> 3 & 7, op & 7);
        let p = usize::from(op >> 4 & 3);
        match op {
            0x00 | 0x10 | 0xF3 | 0xFB => {}
            // Dormida hasta que la despierten: aquí, hasta que se la llame otra vez.
            0x76 => {
                if self.placa.pasos >= self.siguiente {
                    self.siguiente = self.placa.pasos + u64::from(self.cada());
                } else {
                    self.pc = self.pc.wrapping_sub(1);
                }
            }
            0x40..0x80 => {
                let v = self.uno(z);
                self.poner_uno(y, v);
            }
            0x80..0xC0 => {
                let v = self.uno(z);
                self.operar(y, v);
            }
            0x08 => {
                let a = self.sigue16();
                let [bajo, alto] = self.sp.to_le_bytes();
                self.placa.poner(a, bajo);
                self.placa.poner(a.wrapping_add(1), alto);
            }
            0x18 | 0x20 | 0x28 | 0x30 | 0x38 => {
                let d = self.sigue() as i8;
                if op == 0x18 || self.si(y) {
                    self.placa.paso();
                    self.pc = self.pc.wrapping_add_signed(i16::from(d));
                }
            }
            0x01 | 0x11 | 0x21 | 0x31 => {
                let v = self.sigue16();
                if p == 3 {
                    self.sp = v;
                } else {
                    self.poner_par(p, v);
                }
            }
            0x09 | 0x19 | 0x29 | 0x39 => {
                let (a, b) = (self.hl(), if p == 3 { self.sp } else { self.par(p) });
                self.placa.paso();
                self.r[F] = self.r[F] & Z
                    | marca((a & 0xFFF) + (b & 0xFFF) > 0xFFF, H)
                    | marca(a.checked_add(b).is_none(), C);
                self.poner_par(2, a.wrapping_add(b));
            }
            0x02 | 0x12 | 0x22 | 0x32 | 0x0A | 0x1A | 0x2A | 0x3A => {
                let a = if p < 2 { self.par(p) } else { self.hl() };
                if op & 8 == 0 {
                    self.placa.poner(a, self.r[A]);
                } else {
                    self.r[A] = self.placa.leer(a);
                }
                match p {
                    2 => self.poner_par(2, a.wrapping_add(1)),
                    3 => self.poner_par(2, a.wrapping_sub(1)),
                    _ => {}
                }
            }
            0x03 | 0x13 | 0x23 | 0x33 | 0x0B | 0x1B | 0x2B | 0x3B => {
                let mas = if op & 8 == 0 { 1 } else { u16::MAX };
                self.placa.paso();
                if p == 3 {
                    self.sp = self.sp.wrapping_add(mas);
                } else {
                    self.poner_par(p, self.par(p).wrapping_add(mas));
                }
            }
            0x07 | 0x0F | 0x17 | 0x1F => {
                let v = self.r[A];
                self.r[A] = self.rotar(y, v);
                self.r[F] &= C;
            }
            0x27 => {
                let (mut a, f) = (self.r[A], self.r[F]);
                let mut suma = 0;
                if f & H != 0 || f & N == 0 && a & 15 > 9 {
                    suma = 6;
                }
                let pasa = f & C != 0 || f & N == 0 && a > 0x99;
                if pasa {
                    suma |= 0x60;
                }
                a = if f & N != 0 {
                    a.wrapping_sub(suma)
                } else {
                    a.wrapping_add(suma)
                };
                self.r[A] = a;
                self.r[F] = f & N | marca(a == 0, Z) | marca(pasa, C);
            }
            0x2F => {
                self.r[A] = !self.r[A];
                self.r[F] |= N | H;
            }
            0x37 => self.r[F] = self.r[F] & Z | C,
            0x3F => self.r[F] = (self.r[F] & (Z | C)) ^ C,
            ..0x40 => match z {
                4 | 5 => {
                    let v = self.uno(y);
                    let r = if z == 4 {
                        v.wrapping_add(1)
                    } else {
                        v.wrapping_sub(1)
                    };
                    let medio = if z == 4 { v & 15 == 15 } else { v & 15 == 0 };
                    self.r[F] =
                        self.r[F] & C | marca(r == 0, Z) | marca(z == 5, N) | marca(medio, H);
                    self.poner_uno(y, r);
                }
                _ => {
                    let v = self.sigue();
                    self.poner_uno(y, v);
                }
            },
            0xC6 | 0xCE | 0xD6 | 0xDE | 0xE6 | 0xEE | 0xF6 | 0xFE => {
                let v = self.sigue();
                self.operar(y, v);
            }
            0xC1 | 0xD1 | 0xE1 | 0xF1 => {
                let v = self.sacar();
                if p == 3 {
                    [self.r[A], self.r[F]] = v.to_be_bytes();
                    self.r[F] &= 0xF0;
                } else {
                    self.poner_par(p, v);
                }
            }
            0xC5 | 0xD5 | 0xE5 | 0xF5 => {
                let v = if p == 3 {
                    u16::from_be_bytes([self.r[A], self.r[F]])
                } else {
                    self.par(p)
                };
                self.placa.paso();
                self.meter(v);
            }
            0xC0 | 0xC8 | 0xD0 | 0xD8 => {
                self.placa.paso();
                if self.si(y) {
                    self.pc = self.sacar();
                    self.placa.paso();
                }
            }
            0xC9 | 0xD9 => {
                self.pc = self.sacar();
                self.placa.paso();
            }
            0xC2 | 0xCA | 0xD2 | 0xDA | 0xC3 => {
                let a = self.sigue16();
                if op == 0xC3 || self.si(y) {
                    self.placa.paso();
                    self.pc = a;
                }
            }
            0xC4 | 0xCC | 0xD4 | 0xDC | 0xCD => {
                let a = self.sigue16();
                if op == 0xCD || self.si(y) {
                    self.placa.paso();
                    self.meter(self.pc);
                    self.pc = a;
                }
            }
            0xC7 | 0xCF | 0xD7 | 0xDF | 0xE7 | 0xEF | 0xF7 | 0xFF => {
                self.placa.paso();
                self.meter(self.pc);
                self.pc = u16::from(op & 0x38);
            }
            0xE0 | 0xF0 | 0xE2 | 0xF2 => {
                let bajo = if op & 2 == 0 { self.sigue() } else { self.r[1] };
                let a = 0xFF00 | u16::from(bajo);
                if op < 0xF0 {
                    self.placa.poner(a, self.r[A]);
                } else {
                    self.r[A] = self.placa.leer(a);
                }
            }
            0xEA | 0xFA => {
                let a = self.sigue16();
                if op == 0xEA {
                    self.placa.poner(a, self.r[A]);
                } else {
                    self.r[A] = self.placa.leer(a);
                }
            }
            0xE8 => {
                self.sp = self.sp_mas();
                self.placa.paso();
                self.placa.paso();
            }
            0xF8 => {
                let v = self.sp_mas();
                self.poner_par(2, v);
                self.placa.paso();
            }
            0xE9 => self.pc = self.hl(),
            0xF9 => {
                self.sp = self.hl();
                self.placa.paso();
            }
            0xCB => {
                let op = self.sigue();
                let (y, z) = (op >> 3 & 7, op & 7);
                let v = self.uno(z);
                match op >> 6 {
                    0 => {
                        let r = self.rotar(y, v);
                        self.poner_uno(z, r);
                    }
                    1 => self.r[F] = self.r[F] & C | H | marca(v >> y & 1 == 0, Z),
                    2 => self.poner_uno(z, v & !(1 << y)),
                    _ => self.poner_uno(z, v | 1 << y),
                }
            }
            // Las que no existen cuelgan la consola.
            _ => self.pc = VUELTA,
        }
    }
}

fn marca(si: bool, cual: u8) -> u8 {
    if si { cual } else { 0 }
}

impl Maquina for Gb {
    fn ritmo(&self) -> u32 {
        RITMO
    }

    fn llenar(&mut self, sale: &mut [[i16; 2]]) {
        while self.placa.salen.len() < sale.len() {
            if self.pc != VUELTA {
                self.instruccion();
            } else if self.placa.pasos < self.siguiente {
                self.placa.paso();
            } else {
                self.llamar(self.toca);
            }
        }
        let cuantas = sale.len();
        for (s, v) in sale.iter_mut().zip(self.placa.salen.drain(..cuantas)) {
            *s = v;
        }
    }
}
