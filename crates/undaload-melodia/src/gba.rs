//! Música de Game Boy Advance: el programa del juego que la tocaba, con lo que necesita de la consola. Sin imagen y sin
//! mandos. Las rutinas del sistema están escritas de nuevo, desde la documentación pública.

use std::collections::VecDeque;

use crate::arm::{AVISO, Arm, Memoria, SISTEMA, SUPERVISOR};
use crate::bytes::{le32, trozo};
use crate::gameboy::Apu;
use crate::portatil::{self, Trozos as _};
use crate::{Maquina, Res};

const RITMO: u32 = 32_768;
/// Vueltas del procesador por cada muestra, por cada paso del sonido de Game Boy y por cada línea de la pantalla.
const POR_MUESTRA: i32 = 512;
const POR_PASO: u32 = 16;
const LINEA: u32 = 1232;
const LINEAS: u16 = 228;
const PANTALLA: u16 = 160;
/// Mientras espera un aviso, el tiempo va de esto en esto.
const ESPERA: u32 = 16;
const MAX_CARTUCHO: usize = 32 << 20;

/// Lo que hace el sistema con un aviso: guarda lo suyo, llama a quien diga el juego y vuelve.
const RUTINA: [(usize, u32); 8] = [
    (0x04, 0xEAFF_FFFE),
    (0x18, 0xE92D_500F),
    (0x1C, 0xE3A0_0404),
    (0x20, 0xE28F_E000),
    (0x24, 0xE510_F004),
    (0x28, 0xE8BD_500F),
    (0x2C, 0xE25E_F004),
    (0x00, 0xEAFF_FFFE),
];

#[derive(Clone, Copy, Default)]
struct Reloj {
    vuelve: u16,
    modo: u16,
    cuenta: u32,
    resto: u32,
}

#[derive(Clone, Copy, Default)]
struct Mudanza {
    de: u32,
    a: u32,
    n: u16,
    modo: u16,
    /// Por dónde va: se fija al ponerla en marcha.
    va_de: u32,
    va_a: u32,
}

/// Las grabaciones que va dejando el juego.
#[derive(Default)]
struct Cola {
    bytes: VecDeque<i8>,
    suena: i8,
}

struct Placa {
    sistema: [u8; 0x40],
    lenta: Vec<u8>,
    rapida: Vec<u8>,
    imagen: Vec<u8>,
    cartucho: Vec<u8>,
    /// La de las partidas: hay programas que no arrancan si no la encuentran.
    partidas: Vec<u8>,
    /// Lo que se escribe en los registros, tal cual.
    r: [u8; 0x400],
    relojes: [Reloj; 4],
    mudanzas: [Mudanza; 4],
    colas: [Cola; 2],
    apu: Apu,
    ondas: [[u8; 16]; 2],
    /// Los avisos que esperan.
    hay: u16,
    linea: u16,
    en_linea: u32,
    para_apu: u32,
    parar: bool,
    vueltas: u32,
}

impl Placa {
    fn registro(&self, a: usize) -> u16 {
        u16::from_le_bytes([self.r[a], self.r[a + 1]])
    }

    fn leer_registro(&self, a: usize) -> u8 {
        let de = |v: u16| v.to_le_bytes()[a & 1];
        match a {
            0x04 => {
                let quieta = self.linea >= PANTALLA && self.linea < LINEAS - 1;
                let igual = self.linea == u16::from(self.r[5]);
                let entre = self.en_linea > 1006;
                self.r[4] & 0xF8 | u8::from(quieta) | u8::from(entre) << 1 | u8::from(igual) << 2
            }
            0x06 | 0x07 => de(self.linea),
            0x60..0xA0 => self.leer_sonido(a),
            0x100..0x110 if a & 2 == 0 => de(self.relojes[(a / 4) & 3].cuenta as u16),
            0x130 => 0xFF,
            0x131 => 3,
            0x202 | 0x203 => de(self.hay),
            _ => self.r.get(a).copied().unwrap_or(0),
        }
    }

    /// Los registros de la Game Boy, que aquí están más separados.
    fn de_game_boy(a: usize) -> Option<u8> {
        const SITIOS: [(usize, u8); 21] = [
            (0x60, 0x10),
            (0x62, 0x11),
            (0x63, 0x12),
            (0x64, 0x13),
            (0x65, 0x14),
            (0x68, 0x16),
            (0x69, 0x17),
            (0x6C, 0x18),
            (0x6D, 0x19),
            (0x70, 0x1A),
            (0x72, 0x1B),
            (0x73, 0x1C),
            (0x74, 0x1D),
            (0x75, 0x1E),
            (0x78, 0x20),
            (0x79, 0x21),
            (0x7C, 0x22),
            (0x7D, 0x23),
            (0x80, 0x24),
            (0x81, 0x25),
            (0x84, 0x26),
        ];
        SITIOS.iter().find(|s| s.0 == a).map(|s| s.1)
    }

    fn leer_sonido(&self, a: usize) -> u8 {
        match a {
            0x90.. => self.ondas[usize::from(self.r[0x70] & 0x40 == 0)][a & 15],
            0x82 | 0x83 | 0x88 | 0x89 | 0x70 | 0x73 => self.r[a],
            _ => Self::de_game_boy(a).map_or(0, |r| self.apu.leer(r)),
        }
    }

    fn poner_registro(&mut self, a: usize, v: u8) {
        let Some(r) = self.r.get_mut(a) else {
            return;
        };
        let antes = std::mem::replace(r, v);
        match a {
            0x60..0xA0 => self.poner_sonido(a, v),
            0xA0..0xA8 => {
                let cola = &mut self.colas[(a - 0xA0) / 4].bytes;
                if cola.len() == 32 {
                    cola.clear();
                }
                cola.push_back(v as i8);
            }
            0xB0..0xE0 => {
                let n = (a - 0xB0) / 12;
                let r = 0xB0 + n * 12;
                let m = &mut self.mudanzas[n];
                m.de = le32(&self.r, r).unwrap_or(0) & 0x0FFF_FFFF;
                m.a = le32(&self.r, r + 4).unwrap_or(0) & 0x0FFF_FFFF;
                m.n = u16::from_le_bytes([self.r[r + 8], self.r[r + 9]]);
                m.modo = u16::from_le_bytes([self.r[r + 10], self.r[r + 11]]);
                if a == r + 11 && v & 0x80 != 0 && antes & 0x80 == 0 {
                    (m.va_de, m.va_a) = (m.de, m.a);
                    if m.modo >> 12 & 3 == 0 {
                        self.mudar(n);
                    }
                }
            }
            0x100..0x110 => {
                let i = a & !3;
                let (vuelve, modo) = (self.registro(i), self.registro(i + 2));
                let t = &mut self.relojes[(a / 4) & 3];
                if modo & 0x80 != 0 && t.modo & 0x80 == 0 {
                    (t.cuenta, t.resto) = (vuelve.into(), 0);
                }
                (t.vuelve, t.modo) = (vuelve, modo);
            }
            // Un uno dice que ya se ha atendido.
            0x202 | 0x203 => self.hay &= !(u16::from(v) << (8 * (a & 1))),
            0x301 => self.parar = true,
            _ => {}
        }
    }

    fn poner_sonido(&mut self, a: usize, v: u8) {
        match a {
            0x90.. => self.ondas[usize::from(self.r[0x70] & 0x40 == 0)][a & 15] = v,
            0x73 => {
                self.apu.tres_cuartos = v & 0x80 != 0;
                self.apu.escribir(0x1C, v & 0x60);
            }
            0x70 => {
                // Suena la mitad elegida, y se escribe en la otra.
                let onda = self.ondas[usize::from(v & 0x40 != 0)];
                for (i, o) in onda.into_iter().enumerate() {
                    self.apu.escribir(0x30 + i as u8, o);
                }
                self.apu.escribir(0x1A, v);
            }
            0x75 if v & 0x80 != 0 => {
                let onda = self.ondas[usize::from(self.r[0x70] & 0x40 != 0)];
                for (i, o) in onda.into_iter().enumerate() {
                    self.apu.escribir(0x30 + i as u8, o);
                }
                self.apu.escribir(0x1E, v);
            }
            0x83 => {
                for (n, c) in self.colas.iter_mut().enumerate() {
                    if v >> (3 + n * 4) & 1 != 0 {
                        c.bytes.clear();
                    }
                }
            }
            _ => {
                if let Some(r) = Self::de_game_boy(a) {
                    self.apu.escribir(r, v);
                }
            }
        }
    }

    /// Mueve memoria de una vez.
    fn mudar(&mut self, n: usize) {
        let m = self.mudanzas[n];
        let al_sonido = m.modo >> 12 & 3 == 3 && (n == 1 || n == 2);
        let largo = m.modo & 0x400 != 0 || al_sonido;
        let tope = if n == 3 { 0x1_0000 } else { 0x4000 };
        let cuantos = match u32::from(m.n) & (tope - 1) {
            _ if al_sonido => 4,
            0 => tope,
            c => c,
        };
        let paso = |como: u16| {
            let n = if largo { 4_u32 } else { 2 };
            match como & 3 {
                0 | 3 => n,
                1 => n.wrapping_neg(),
                _ => 0,
            }
        };
        let de = paso(m.modo >> 7);
        let a = if al_sonido { 0 } else { paso(m.modo >> 5) };
        let (mut va_de, mut va_a) = (m.va_de, m.va_a);
        for _ in 0..cuantos {
            if largo {
                let v = self.leer32(va_de & !3);
                self.poner32(va_a & !3, v);
            } else {
                let v = self.leer16(va_de & !1);
                self.poner16(va_a & !1, v);
            }
            (va_de, va_a) = (va_de.wrapping_add(de), va_a.wrapping_add(a));
        }
        let m = &mut self.mudanzas[n];
        (m.va_de, m.va_a) = (va_de, if m.modo >> 5 & 3 == 3 { m.a } else { va_a });
        if m.modo & 0x4000 != 0 {
            self.hay |= 1 << (8 + n);
        }
        if m.modo & 0x200 == 0 || m.modo >> 12 & 3 == 0 {
            m.modo &= !0x8000;
            self.r[0xB0 + n * 12 + 11] &= 0x7F;
        }
    }

    fn mudar_las_de(&mut self, cuando: u16) {
        for n in 0..4 {
            let modo = self.mudanzas[n].modo;
            if modo & 0x8000 != 0 && modo >> 12 & 3 == cuando {
                self.mudar(n);
            }
        }
    }

    /// Pasa el tiempo.
    fn pasar(&mut self, vueltas: u32) {
        self.para_apu += vueltas;
        while self.para_apu >= POR_PASO {
            self.para_apu -= POR_PASO;
            self.apu.paso();
        }
        self.en_linea += vueltas;
        while self.en_linea >= LINEA {
            self.en_linea -= LINEA;
            self.otra_linea();
        }
        let mut llega = false;
        for n in 0..4 {
            let t = &mut self.relojes[n];
            if t.modo & 0x80 == 0 {
                llega = false;
                continue;
            }
            if t.modo & 4 != 0 && n > 0 {
                t.cuenta += u32::from(llega);
            } else {
                let mueve = [0, 6, 8, 10][usize::from(t.modo & 3)];
                let total = t.resto + vueltas;
                t.resto = total & ((1 << mueve) - 1);
                t.cuenta += total >> mueve;
            }
            llega = t.cuenta > 0xFFFF;
            if llega {
                let vuelta = 0x1_0000 - u32::from(t.vuelve);
                t.cuenta = u32::from(t.vuelve) + (t.cuenta - 0x1_0000) % vuelta;
                if t.modo & 0x40 != 0 {
                    self.hay |= 8 << n;
                }
                if n < 2 {
                    self.otra_grabada(n as u8);
                }
            }
        }
    }

    fn otra_linea(&mut self) {
        self.linea = (self.linea + 1) % LINEAS;
        let pide = self.r[4];
        if self.linea == PANTALLA {
            if pide & 8 != 0 {
                self.hay |= 1;
            }
            self.mudar_las_de(1);
        }
        if self.linea < PANTALLA {
            if pide & 16 != 0 {
                self.hay |= 2;
            }
            self.mudar_las_de(2);
        }
        if self.linea == u16::from(self.r[5]) && pide & 32 != 0 {
            self.hay |= 4;
        }
    }

    /// Un reloj de los que llevan el ritmo de las grabaciones ha llegado: la muestra siguiente.
    fn otra_grabada(&mut self, reloj: u8) {
        for n in 0..2 {
            if self.r[0x83] >> (2 + n * 4) & 1 != reloj {
                continue;
            }
            let c = &mut self.colas[n];
            if let Some(v) = c.bytes.pop_front() {
                c.suena = v;
            }
            if c.bytes.len() > 16 {
                continue;
            }
            let cola = 0x0400_00A0 + n as u32 * 4;
            for m in 1..3 {
                let x = self.mudanzas[m];
                if x.modo & 0xB000 == 0xB000 && x.va_a & !3 == cola {
                    self.mudar(m);
                }
            }
        }
    }

    fn mezclar(&mut self) -> [i16; 2] {
        let (bajo, alto) = (self.r[0x82], self.r[0x83]);
        let suave = [0.25, 0.5, 1.0, 1.0][usize::from(bajo & 3)];
        let apu = self.apu.sacar();
        let encendido = self.r[0x84] & 0x80 != 0;
        [0, 1].map(|lado| {
            let mut v = apu[lado] * suave;
            for (n, c) in self.colas.iter().enumerate() {
                // El primer bit es el de la derecha.
                if alto >> (n * 4 + 1 - lado) & 1 != 0 && encendido {
                    let entero = bajo >> (2 + n) & 1 != 0;
                    v += f32::from(c.suena) / if entero { 128.0 } else { 256.0 };
                }
            }
            (v.clamp(-1.0, 1.0) * 32_000.0) as i16
        })
    }

    fn donde(&self, a: u32) -> (&[u8], usize) {
        let i = a as usize;
        match a >> 24 {
            0 => (&self.sistema, i),
            2 => (&self.lenta, i & 0x3_FFFF),
            3 => (&self.rapida, i & 0x7FFF),
            5..=7 => (&self.imagen, i & 0x1_FFFF),
            8..=13 => (&self.cartucho, i & (MAX_CARTUCHO - 1)),
            14 | 15 => (&self.partidas, i & 0xFFFF),
            _ => (&[], 0),
        }
    }

    fn gastar(&mut self, a: u32, largo: bool) {
        let (corta, larga) = match a >> 24 {
            2 => (3, 6),
            8..=13 => (3, 5),
            _ => (1, 1),
        };
        self.vueltas += if largo { larga } else { corta };
    }

    fn poner_byte(&mut self, a: u32, v: u8) {
        let i = a as usize;
        match a >> 24 {
            2 => self.lenta[i & 0x3_FFFF] = v,
            3 => self.rapida[i & 0x7FFF] = v,
            4 => self.poner_registro(i & 0xFF_FFFF, v),
            5..=7 => self.imagen[i & 0x1_FFFF] = v,
            14 | 15 => self.partidas[i & 0xFFFF] = v,
            _ => {}
        }
    }
}

impl Memoria for Placa {
    fn leer8(&mut self, a: u32) -> u8 {
        self.gastar(a, false);
        if a >> 24 == 4 {
            return self.leer_registro(a as usize & 0xFF_FFFF);
        }
        let (m, i) = self.donde(a);
        m.get(i).copied().unwrap_or(0)
    }

    fn leer16(&mut self, a: u32) -> u16 {
        self.gastar(a, false);
        if a >> 24 == 4 {
            let i = a as usize & 0xFF_FFFF;
            return u16::from_le_bytes([self.leer_registro(i), self.leer_registro(i + 1)]);
        }
        let (m, i) = self.donde(a);
        m.get(i..i + 2)
            .map_or(0, |b| u16::from_le_bytes([b[0], b[1]]))
    }

    fn leer32(&mut self, a: u32) -> u32 {
        if a >> 24 == 4 {
            return u32::from(self.leer16(a)) | u32::from(self.leer16(a + 2)) << 16;
        }
        self.gastar(a, true);
        let (m, i) = self.donde(a);
        le32(m, i).unwrap_or(0)
    }

    fn poner8(&mut self, a: u32, v: u8) {
        self.gastar(a, false);
        self.poner_byte(a, v);
    }

    fn poner16(&mut self, a: u32, v: u16) {
        self.gastar(a, false);
        for (i, v) in v.to_le_bytes().into_iter().enumerate() {
            self.poner_byte(a + i as u32, v);
        }
    }

    fn poner32(&mut self, a: u32, v: u32) {
        self.gastar(a, true);
        for (i, v) in v.to_le_bytes().into_iter().enumerate() {
            self.poner_byte(a + i as u32, v);
        }
    }
}

struct Advance {
    cpu: Arm,
    placa: Placa,
    debe: i32,
    /// Espera a que el juego apunte que ha llegado uno de estos avisos, y desde dónde.
    espera: Option<(u16, u32)>,
    colgada: bool,
}

/// Cada capa dice por dónde se empieza, dónde va y cuánto ocupa.
pub fn maquina(capas: &[Vec<u8>]) -> Res<Box<dyn Maquina>> {
    let mut placa = Placa {
        sistema: [0; 0x40],
        lenta: vec![0; 0x4_0000],
        rapida: vec![0; 0x8000],
        imagen: vec![0; 0x2_0000],
        cartucho: Vec::new(),
        partidas: vec![0xFF; 0x1_0000],
        r: [0; 0x400],
        relojes: Default::default(),
        mudanzas: Default::default(),
        colas: Default::default(),
        apu: Apu::nueva(),
        ondas: Default::default(),
        hay: 0,
        linea: 0,
        en_linea: 0,
        para_apu: 0,
        parar: false,
        vueltas: 0,
    };
    for (i, op) in RUTINA {
        placa.sistema[i..i + 4].copy_from_slice(&op.to_le_bytes());
    }
    let mut empieza = 0;
    for c in capas {
        let (entra, donde, mide) = (le32(c, 0)?, le32(c, 4)?, le32(c, 8)? as usize);
        let suyo = trozo(c, 12, mide.min(c.len() - 12))?;
        empieza = entra;
        if donde >> 24 == 2 {
            let i = donde as usize & 0x3_FFFF;
            let n = suyo.len().min(0x4_0000 - i);
            placa.lenta[i..i + n].copy_from_slice(&suyo[..n]);
        } else {
            let i = donde as usize & (MAX_CARTUCHO - 1);
            let n = suyo.len().min(MAX_CARTUCHO - i);
            if placa.cartucho.len() < i + n {
                placa.cartucho.resize(i + n, 0);
            }
            placa.cartucho[i..i + n].copy_from_slice(&suyo[..n]);
        }
    }
    // Lo que no dice por dónde empezar, por el principio del cartucho.
    if !matches!(empieza >> 24, 2 | 3 | 8..=13) {
        empieza = 0x0800_0000;
    }
    placa.r[0x89] = 2;
    let mut cpu = Arm::new(false);
    for (modo, pila) in [
        (SUPERVISOR, 0x0300_7FE0),
        (AVISO, 0x0300_7FA0),
        (SISTEMA, 0x0300_7F00),
    ] {
        cpu.poner_estado(modo);
        cpu.r[13] = pila;
    }
    cpu.pc = empieza & !3;
    Ok(Box::new(Advance {
        cpu,
        placa,
        debe: 0,
        espera: None,
        colgada: false,
    }))
}

/// Dónde apunta el juego los avisos que ha atendido.
const APUNTADOS: u32 = 0x0300_7FF8;

impl Advance {
    fn instruccion(&mut self) {
        let p = &mut self.placa;
        let pedidos = p.registro(0x200);
        if p.hay & pedidos != 0 {
            self.cpu.parado = false;
            if p.r[0x208] & 1 != 0 {
                self.cpu.aviso();
            }
        }
        if let Some((cuales, desde)) = self.espera
            && self.cpu.pc == desde
        {
            let ya = p.leer16(APUNTADOS);
            if ya & cuales != 0 {
                p.poner16(APUNTADOS, ya & !cuales);
                self.espera = None;
            } else {
                self.cpu.parado = true;
            }
        }
        if self.cpu.parado {
            p.pasar(ESPERA);
            self.debe -= ESPERA as i32;
            return;
        }
        (p.vueltas, self.cpu.vueltas) = (0, 0);
        self.cpu.paso(p);
        if let Some(n) = self.cpu.pide.take() {
            self.sistema(n);
        }
        let p = &mut self.placa;
        self.cpu.parado |= std::mem::take(&mut p.parar);
        // Un salto a donde no hay nada ya no vuelve.
        self.colgada |= matches!(self.cpu.pc >> 24, 1 | 4 | 14..);
        let n = p.vueltas + self.cpu.vueltas;
        p.pasar(n);
        self.debe -= n as i32;
    }

    /// Las rutinas del sistema.
    fn sistema(&mut self, n: u8) {
        let [a, b, c, _] = [self.cpu.r[0], self.cpu.r[1], self.cpu.r[2], self.cpu.r[3]];
        match n {
            0x00 => self.colgada = true,
            0x01 => {
                let p = &mut self.placa;
                if a & 1 != 0 {
                    p.lenta.fill(0);
                }
                if a & 2 != 0 {
                    p.rapida[..0x7E00].fill(0);
                }
                if a & 0x1C != 0 {
                    p.imagen.fill(0);
                }
            }
            0x02 | 0x03 => self.cpu.parado = true,
            0x04 | 0x05 => {
                let cuales = if n == 5 { 1 } else { b as u16 };
                if n == 5 || a != 0 {
                    let ya = self.placa.leer16(APUNTADOS);
                    self.placa.poner16(APUNTADOS, ya & !cuales);
                }
                self.placa.r[0x208] = 1;
                self.espera = Some((cuales, self.cpu.pc));
            }
            0x06 | 0x07 => {
                let (a, b) = if n == 6 { (a, b) } else { (b, a) };
                let (a, b) = (a as i32, b as i32);
                let q = if b == 0 {
                    a.signum()
                } else {
                    a.wrapping_div(b)
                };
                self.cpu.r[0] = q as u32;
                self.cpu.r[1] = if b == 0 { a } else { a.wrapping_rem(b) } as u32;
                self.cpu.r[3] = q.unsigned_abs();
            }
            0x08 => self.cpu.r[0] = a.isqrt(),
            0x09 => {
                let v = f64::from(a as i16) / 16_384.0;
                self.cpu.r[0] = (v.atan() / std::f64::consts::PI * 32_768.0) as i32 as u32;
            }
            0x0A => {
                let v = f64::from(b as i16).atan2(f64::from(a as i16));
                self.cpu.r[0] = (v / std::f64::consts::PI * 32_768.0) as i32 as u32 & 0xFFFF;
            }
            0x0B | 0x0C => {
                let largo = n == 0x0C || c & 0x400_0000 != 0;
                let mut cuantos = c & 0x1F_FFFF;
                if n == 0x0C {
                    cuantos = cuantos.next_multiple_of(8);
                }
                // Más no cabe en ninguna memoria.
                let cuantos = cuantos.min(0x4_0000);
                portatil::copiar(&mut self.placa, a, b, cuantos, largo, c & 0x100_0000 != 0);
            }
            0x10 => self.desplegar_bits(a, b, c),
            0x11 | 0x12 => {
                let v = self.placa.sin_repetir(a);
                self.dejar(b, &v);
            }
            0x13 => {
                let v = self.placa.de_huffman(a);
                self.dejar(b, &v);
            }
            0x14 | 0x15 => {
                let v = self.placa.sin_contar(a);
                self.dejar(b, &v);
            }
            0x16..=0x18 => {
                let v = self.placa.sumando(a, n == 0x18);
                self.dejar(b, &v);
            }
            0x1F => {
                // El ritmo de una nota: la suya, más las teclas y lo que haya entre tecla y tecla.
                let base = self.placa.leer32(a.wrapping_add(4) & !3);
                let tecla = f64::from(b & 0xFF) + f64::from(c & 0xFF) / 256.0;
                let v = f64::from(base) / 2_f64.powf((180.0 - tecla) / 12.0);
                self.cpu.r[0] = v as u32;
            }
            _ => {}
        }
    }

    /// Lo abierto, de dos en dos bytes: la memoria de la imagen no admite menos.
    fn dejar(&mut self, a: u32, v: &[u8]) {
        for (i, v) in v.iter().enumerate() {
            self.placa.poner_byte(a.wrapping_add(i as u32), *v);
        }
        self.placa.vueltas += v.len() as u32 * 4;
    }

    fn desplegar_bits(&mut self, de: u32, a: u32, como: u32) {
        let p = &mut self.placa;
        let (n, junta) = (p.leer16(como & !1), p.leer32(como.wrapping_add(4) & !3));
        let (entra, sale) = (p.leer8(como.wrapping_add(2)), p.leer8(como.wrapping_add(3)));
        if !matches!(entra, 1 | 2 | 4 | 8) || !matches!(sale, 1 | 2 | 4 | 8 | 16 | 32) {
            return;
        }
        let (mut palabra, mut bits, mut va) = (0_u32, 0, a);
        for i in 0..u32::from(n) {
            let byte = p.leer8(de.wrapping_add(i));
            for k in 0..8 / entra {
                let v = u32::from(byte >> (k * entra)) & ((1 << entra) - 1);
                let mas = if v != 0 || junta >> 31 != 0 {
                    junta & 0x7FFF_FFFF
                } else {
                    0
                };
                palabra |= v.wrapping_add(mas) << bits;
                bits += u32::from(sale);
                if bits >= 32 {
                    p.poner32(va & !3, palabra);
                    (palabra, bits, va) = (0, 0, va.wrapping_add(4));
                }
            }
        }
    }
}

impl Maquina for Advance {
    fn ritmo(&self) -> u32 {
        RITMO
    }

    fn llenar(&mut self, sale: &mut [[i16; 2]]) {
        for s in sale {
            self.debe += POR_MUESTRA;
            while self.debe > 0 && !self.colgada {
                self.instruccion();
            }
            *s = self.placa.mezclar();
        }
    }

    fn acabada(&self) -> bool {
        self.colgada
    }
}
