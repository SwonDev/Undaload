//! Música de Atari ST (SNDH): el programa que la tocaba, con su procesador, sus relojes, el chip de sonido y, en los STE,
//! el que toca grabaciones. Escrito desde la documentación pública del ordenador y del formato.

use crate::ay::Ay;
use crate::bytes::{be16, be32, nombre, trozo, u8_en};
use crate::m68::{M68, Memoria};
use crate::{Cartel, Falla, Maquina, Pista, Res};

const RITMO: u32 = 44_100;
/// Lo que da el reloj del procesador en un segundo. El del chip de sonido va a la cuarta parte.
const RELOJ: u32 = 8_010_613;
const RELOJ_MFP: u32 = 2_457_600;
/// Un paso del chip de sonido.
const POR_PASO: u32 = 32;
const MEMORIA: usize = 4 << 20;
const PROGRAMA: u32 = 0x1_0000;
const MAX_PROGRAMA: usize = 2 << 20;
const MAX_CANCIONES: usize = 99;
/// Aquí vuelve el programa cuando acaba lo que se le pide.
const VUELTA: u32 = 0x600;
/// Por aquí se sale de un aviso al que nadie atiende.
const NADIE: u32 = 0x610;
const NADIE_MFP: u32 = 0x620;
/// Las rutinas del sistema: se conocen por dónde se las llama.
const GEMDOS: u32 = 0x640;
const XBIOS: u32 = 0x650;
const GALLETAS: u32 = 0x700;
/// Lo que se le deja para prepararse, en segundos.
const MAX_ARRANQUE: u32 = 10;

pub fn lo_es(cabeza: &[u8], extension: &str) -> bool {
    cabeza.get(12..16) == Some(b"SNDH")
        // Comprimido puede ir cualquier cosa del Atari: se mira al abrirlo.
        || cabeza.starts_with(b"ICE!") && matches!(extension, "" | "sndh")
}

struct Ficha {
    b: Vec<u8>,
    cartel: Cartel,
    /// Veces por segundo que se llama al programa.
    veces: u32,
}

fn leer(b: &[u8]) -> Res<Ficha> {
    let b = if b.starts_with(b"ICE!") {
        sin_ice(b)?
    } else {
        b.to_vec()
    };
    if b.get(12..16) != Some(b"SNDH") || b.len() > MAX_PROGRAMA {
        return Err(Falla::NoEs);
    }
    let mut c = Cartel {
        formato: "Música de Atari ST".to_owned(),
        ..Cartel::default()
    };
    let (mut cuantas, mut veces) = (1, 50);
    let (mut segundos, mut cuadros, mut titulos) = (Vec::new(), Vec::new(), Vec::new());
    let mut va = 16;
    while va + 2 <= b.len() {
        let t = &b[va..];
        let numero = |desde: usize| {
            let n = t.get(desde..).unwrap_or_default();
            let n = n.iter().take(4).take_while(|c| c.is_ascii_digit());
            n.fold(0_u32, |v, c| v * 10 + u32::from(c - b'0'))
        };
        let hasta_el_cero = t.iter().position(|c| *c == 0).unwrap_or(t.len());
        match (t[0], t[1], t.get(2..4).unwrap_or_default()) {
            (b'H', b'D', b"NS") => break,
            (b'T', b'I', b"TL") => c.album = nombre(&t[4..]),
            (b'C', b'O', b"MM") => c.autor = nombre(&t[4..]),
            (b'Y', b'E', b"AR") => c.derechos = nombre(&t[4..]),
            (b'#', b'#', _) => cuantas = (numero(2) as usize).clamp(1, MAX_CANCIONES),
            (b'#', b'!', b"SN") | (b'!', b'#', b"SN") => {
                // Dónde está cada título, contado desde la marca o desde la propia tabla.
                let primero = usize::from(be16(t, 4)?);
                let base = if primero == cuantas * 2 { 4 } else { 0 };
                let mut fin = 4 + cuantas * 2;
                for i in 0..cuantas {
                    let d = base + usize::from(be16(t, 4 + i * 2)?);
                    let suyo = t.get(d..).unwrap_or_default();
                    titulos.push(nombre(suyo));
                    fin = fin.max(d + suyo.iter().position(|c| *c == 0).unwrap_or(0));
                }
                va += fin;
                continue;
            }
            (b'!', b'#', _) => c.primera = (numero(2) as usize).saturating_sub(1),
            (b'T', b'A'..=b'D', _) | (b'!', b'V', _) if numero(2) > 0 => {
                veces = numero(2).clamp(1, 1000);
            }
            (b'T', b'I', b"ME") => {
                for i in 0..cuantas {
                    segundos.push(f64::from(be16(t, 4 + i * 2)?));
                }
                va += 4 + cuantas * 2;
                continue;
            }
            (b'F', b'R', b"MS") => {
                for i in 0..cuantas {
                    cuadros.push(be32(t, 4 + i * 4)?);
                }
                va += 4 + cuantas * 4;
                continue;
            }
            (b'R', b'I', b"PP") | (b'C', b'O', b"NV") | (b'F', b'L', b"AG") => {}
            _ => {
                va += 1;
                continue;
            }
        }
        va += hasta_el_cero.max(2);
    }
    for n in 0..cuantas {
        let dice = segundos.get(n).copied().unwrap_or(0.0);
        let cuadros = cuadros
            .get(n)
            .map_or(0.0, |c| f64::from(*c) / f64::from(veces));
        let segundos = if cuadros > 0.0 { cuadros } else { dice };
        c.pistas.push(Pista {
            titulo: titulos.get(n).cloned().unwrap_or_default(),
            segundos: (segundos > 0.0).then_some(segundos),
            fundido: None,
        });
    }
    if cuantas == 1 {
        let suyo = std::mem::take(&mut c.album);
        if c.pistas[0].titulo.is_empty() {
            c.pistas[0].titulo = suyo;
        } else if suyo != c.pistas[0].titulo {
            c.album = suyo;
        }
    }
    Ok(Ficha {
        b,
        cartel: c,
        veces,
    })
}

pub fn cartel(b: &[u8]) -> Res<Cartel> {
    Ok(leer(b)?.cartel)
}

/// Uno de los cuatro relojes del MFP.
#[derive(Clone, Copy, Default)]
struct Contador {
    modo: u8,
    dato: u8,
    cuenta: u8,
    resto: u32,
}

impl Contador {
    /// Pasa el tiempo. Dice si ha llegado a cero.
    fn pasar(&mut self, vueltas: u32) -> bool {
        const DIVIDE: [u32; 8] = [0, 4, 10, 16, 50, 64, 100, 200];
        // Con el bit 3 cuenta lo que le llega de fuera, no el tiempo.
        if self.modo == 0 || self.modo & 8 != 0 {
            return false;
        }
        // Todo en la misma unidad: las vueltas de los dos relojes, multiplicadas en cruz.
        self.resto += vueltas * (RELOJ_MFP / 100);
        let cada = DIVIDE[usize::from(self.modo & 7)] * (RELOJ / 100);
        let mut llega = false;
        while self.resto >= cada {
            self.resto -= cada;
            llega |= self.contar();
        }
        llega
    }

    fn contar(&mut self) -> bool {
        self.cuenta = self.cuenta.wrapping_sub(1);
        if self.cuenta == 0 {
            self.cuenta = self.dato;
            return true;
        }
        false
    }

    fn poner_modo(&mut self, v: u8) {
        if self.modo == 0 && v != 0 {
            self.resto = 0;
        }
        self.modo = v;
    }

    fn poner_dato(&mut self, v: u8) {
        self.dato = v;
        if self.modo == 0 {
            self.cuenta = v;
        }
    }
}

/// El sitio de cada reloj entre los dieciséis avisos.
const AVISOS: [u8; 4] = [13, 8, 5, 4];

#[derive(Default)]
struct Mfp {
    relojes: [Contador; 4],
    /// Cuáles se piden, cuáles han llegado, cuáles se atienden y cuáles se dejan pasar.
    pedidos: u16,
    llegados: u16,
    atendidos: u16,
    pasan: u16,
    base: u8,
}

impl Mfp {
    fn leer(&self, r: u32) -> u8 {
        let alto = |v: u16| (v >> 8) as u8;
        match r {
            0x01 => 0xFF,
            0x07 => alto(self.pedidos),
            0x09 => self.pedidos as u8,
            0x0B => alto(self.llegados),
            0x0D => self.llegados as u8,
            0x0F => alto(self.atendidos),
            0x11 => self.atendidos as u8,
            0x13 => alto(self.pasan),
            0x15 => self.pasan as u8,
            0x17 => self.base,
            0x19 => self.relojes[0].modo,
            0x1B => self.relojes[1].modo,
            0x1D => self.relojes[2].modo << 4 | self.relojes[3].modo,
            0x1F..=0x25 if r & 1 != 0 => self.relojes[(r as usize - 0x1F) / 2].cuenta,
            _ => 0,
        }
    }

    fn poner(&mut self, r: u32, v: u8) {
        let (alto, bajo) = (u16::from(v) << 8, u16::from(v));
        match r {
            0x07 => self.pedidos = self.pedidos & 0xFF | alto,
            0x09 => self.pedidos = self.pedidos & 0xFF00 | bajo,
            // Aquí solo se quita: donde haya un cero.
            0x0B => self.llegados &= alto | 0xFF,
            0x0D => self.llegados &= bajo | 0xFF00,
            0x0F => self.atendidos &= alto | 0xFF,
            0x11 => self.atendidos &= bajo | 0xFF00,
            0x13 => self.pasan = self.pasan & 0xFF | alto,
            0x15 => self.pasan = self.pasan & 0xFF00 | bajo,
            0x17 => {
                self.base = v;
                if v & 8 == 0 {
                    self.atendidos = 0;
                }
            }
            0x19 => self.relojes[0].poner_modo(v & 15),
            0x1B => self.relojes[1].poner_modo(v & 15),
            0x1D => {
                self.relojes[2].poner_modo(v >> 4 & 7);
                self.relojes[3].poner_modo(v & 7);
            }
            0x1F..=0x25 if r & 1 != 0 => self.relojes[(r as usize - 0x1F) / 2].poner_dato(v),
            _ => {}
        }
        self.llegados &= self.pedidos;
    }

    fn llega(&mut self, cual: u8) {
        self.llegados |= 1 << cual & self.pedidos;
    }

    /// El aviso que toca, si no hay otro más importante a medias.
    fn toca(&self) -> Option<u8> {
        let hay = self.llegados & self.pasan;
        let cual = 15_u32.checked_sub(hay.leading_zeros())? as u8;
        (self.atendidos >> cual == 0).then_some(cual)
    }

    fn atender(&mut self, cual: u8) -> u32 {
        self.llegados &= !(1 << cual);
        if self.base & 8 != 0 {
            self.atendidos |= 1 << cual;
        }
        u32::from(self.base & 0xF0 | cual)
    }
}

/// El que toca grabaciones en los STE.
#[derive(Default)]
struct Grabaciones {
    puesto: bool,
    repite: bool,
    desde: u32,
    hasta: u32,
    va: u32,
    modo: u8,
    fase: u32,
    sale: [i8; 2],
    /// Del mezclador: lo que se le ha dicho, por un cable, bit a bit.
    dicho: u16,
    mascara: u16,
    /// Vueltas que faltan para que acabe de pasar por el cable. Mientras, la máscara va girando.
    pasando: u32,
    volumen: [f32; 3],
}

/// Lo que tarda cada bit en pasar.
const POR_BIT: u32 = 8;

impl Grabaciones {
    fn mascara(&self) -> u16 {
        let bits = self.pasando.div_ceil(POR_BIT);
        self.mascara.rotate_left((16 - bits) & 15)
    }
}

struct Placa {
    ram: Vec<u8>,
    ay: Ay,
    elegido: u8,
    mfp: Mfp,
    dma: Grabaciones,
}

impl Placa {
    fn chip8(&mut self, a: u32) -> u8 {
        match a {
            0xFF_8800..0xFF_8900 if a & 1 == 0 => self.ay.leer(self.elegido),
            0xFF_8900..0xFF_8940 => {
                let d = &self.dma;
                let byte = |v: u32, n: u32| (v >> (16 - 8 * n)) as u8;
                match a & 0x3F {
                    0x01 => u8::from(d.puesto) | u8::from(d.repite) << 1,
                    r @ (0x03 | 0x05 | 0x07) => byte(d.desde, (r - 3) / 2),
                    r @ (0x09 | 0x0B | 0x0D) => byte(d.va, (r - 9) / 2),
                    r @ (0x0F | 0x11 | 0x13) => byte(d.hasta, (r - 15) / 2),
                    0x21 => d.modo,
                    0x22 => (d.dicho >> 8) as u8,
                    0x23 => d.dicho as u8,
                    0x24 => (d.mascara() >> 8) as u8,
                    0x25 => d.mascara() as u8,
                    _ => 0,
                }
            }
            0xFF_FA00..0xFF_FA40 => self.mfp.leer(a & 0x3F),
            _ => 0,
        }
    }

    fn poner_chip(&mut self, a: u32, v: u8) {
        match a {
            0xFF_8800..0xFF_8900 => match a & 3 {
                0 => self.elegido = v,
                2 if self.elegido < 16 => self.ay.escribir(self.elegido, v),
                _ => {}
            },
            0xFF_8900..0xFF_8940 => self.poner_dma(a & 0x3F, v),
            0xFF_FA00..0xFF_FA40 => self.mfp.poner(a & 0x3F, v),
            _ => {}
        }
    }

    fn poner_dma(&mut self, r: u32, v: u8) {
        let d = &mut self.dma;
        let byte = |donde: &mut u32, n: u32| {
            let m = 16 - 8 * n;
            *donde = *donde & !(0xFF << m) | u32::from(v) << m;
        };
        match r {
            0x01 => {
                if v & 1 != 0 && !d.puesto {
                    (d.va, d.fase) = (d.desde, 0);
                }
                (d.puesto, d.repite) = (v & 1 != 0, v & 2 != 0);
            }
            0x03 | 0x05 | 0x07 => byte(&mut d.desde, (r - 3) / 2),
            0x0F | 0x11 | 0x13 => byte(&mut d.hasta, (r - 15) / 2),
            0x21 => d.modo = v,
            0x22 => d.dicho = d.dicho & 0xFF | u16::from(v) << 8,
            0x23 => {
                d.dicho = d.dicho & 0xFF00 | u16::from(v);
                self.al_mezclador();
            }
            0x24 => d.mascara = d.mascara & 0xFF | u16::from(v) << 8,
            0x25 => d.mascara = d.mascara & 0xFF00 | u16::from(v),
            _ => {}
        }
    }

    /// Once bits de los que deja la máscara: dos de a quién, tres de qué y seis de cuánto.
    fn al_mezclador(&mut self) {
        let d = &mut self.dma;
        let orden = (0..16)
            .rev()
            .filter(|i| d.mascara >> i & 1 != 0)
            .fold(0_u16, |v, i| v << 1 | (d.dicho >> i & 1));
        d.pasando = 16 * POR_BIT;
        if orden >> 9 & 3 != 2 {
            return;
        }
        let (que, cuanto) = (orden >> 6 & 7, orden & 0x3F);
        let baja = |tope: u16| {
            let n = tope.saturating_sub(cuanto);
            10_f32.powf(-f32::from(n) * 2.0 / 20.0)
        };
        match que {
            3 => d.volumen[0] = baja(40),
            4 => d.volumen[2] = baja(20),
            5 => d.volumen[1] = baja(20),
            _ => {}
        }
    }

    /// Lo que suena de las grabaciones en un paso del chip de sonido.
    fn grabacion(&mut self) -> [f32; 2] {
        let d = &mut self.dma;
        if d.puesto {
            // El más rápido da una muestra cada 160 vueltas del procesador.
            d.fase += POR_PASO << (d.modo & 3);
            while d.fase >= 160 << 3 {
                d.fase -= 160 << 3;
                if d.va >= d.hasta {
                    d.va = d.desde;
                    let r = &mut self.mfp.relojes[0];
                    if r.modo == 8 && r.contar() {
                        self.mfp.llega(AVISOS[0]);
                    }
                    self.mfp.llega(15);
                    if !d.repite || d.hasta <= d.desde {
                        d.puesto = false;
                        break;
                    }
                }
                let de = |a: u32| self.ram.get(a as usize).map_or(0, |v| *v as i8);
                if d.modo & 0x80 != 0 {
                    d.sale = [de(d.va); 2];
                    d.va += 1;
                } else {
                    d.sale = [de(d.va), de(d.va + 1)];
                    d.va += 2;
                }
            }
        }
        [0, 1].map(|l| f32::from(d.sale[l]) / 128.0 * d.volumen[0] * d.volumen[1 + l])
    }
}

impl Memoria for Placa {
    fn leer8(&mut self, a: u32) -> u8 {
        let a = a & 0xFF_FFFF;
        match self.ram.get(a as usize) {
            Some(v) => *v,
            None => self.chip8(a),
        }
    }

    fn leer16(&mut self, a: u32) -> u16 {
        u16::from(self.leer8(a)) << 8 | u16::from(self.leer8(a.wrapping_add(1)))
    }

    fn poner8(&mut self, a: u32, v: u8) {
        let a = a & 0xFF_FFFF;
        match self.ram.get_mut(a as usize) {
            Some(x) => *x = v,
            None => self.poner_chip(a, v),
        }
    }

    fn poner16(&mut self, a: u32, v: u16) {
        self.poner8(a, (v >> 8) as u8);
        self.poner8(a.wrapping_add(1), v as u8);
    }
}

struct Atari {
    cpu: M68,
    placa: Placa,
    veces: u32,
    /// Lo que falta para llamar al programa y para otra pantalla, en vueltas por segundo.
    toca: u32,
    pantalla: u32,
    /// Vueltas del procesador sin contar en el chip de sonido, y pasos de él dentro de una muestra.
    debe: u32,
    fase: u32,
    monton: u32,
    continua: [f32; 2],
    colgado: bool,
}

pub fn maquina(b: &[u8], cual: usize) -> Res<Box<dyn Maquina>> {
    let f = leer(b)?;
    let mut ram = vec![0; MEMORIA];
    let desde = PROGRAMA as usize;
    ram[desde..desde + f.b.len()].copy_from_slice(&f.b);
    let mut a = Atari {
        cpu: M68::nuevo(),
        placa: Placa {
            ram,
            ay: Ay::nuevo(),
            elegido: 0,
            mfp: Mfp {
                base: 0x48,
                ..Mfp::default()
            },
            dma: Grabaciones {
                volumen: [1.0; 3],
                mascara: 0x7FF,
                ..Grabaciones::default()
            },
        },
        veces: f.veces,
        toca: 0,
        pantalla: 0,
        debe: 0,
        fase: 0,
        monton: 0x20_0000,
        continua: [0.0; 2],
        colgado: false,
    };
    a.arrancar(cual as u32 + 1);
    Ok(Box::new(a))
}

impl Atari {
    /// Deja el ordenador como lo encontraría un programa y le pide que se prepare.
    fn arrancar(&mut self, cancion: u32) {
        let p = &mut self.placa;
        let mut largo = |a: u32, v: u32| {
            p.poner16(a, (v >> 16) as u16);
            p.poner16(a + 2, v as u16);
        };
        for n in 2..256 {
            largo(n * 4, if n >= 64 { NADIE_MFP } else { NADIE });
        }
        largo(33 * 4, GEMDOS);
        largo(46 * 4, XBIOS);
        for (a, v) in [
            (0x420, 0x7520_19F3),
            (0x42E, MEMORIA as u32),
            (0x432, 0x8_0000),
            (0x436, MEMORIA as u32 - 0x8000),
            (0x44E, MEMORIA as u32 - 0x8000),
            (0x5A0, GALLETAS),
            // Que es un STE y lo que suena en él.
            (GALLETAS, u32::from_be_bytes(*b"_MCH")),
            (GALLETAS + 4, 0x1_0000),
            (GALLETAS + 8, u32::from_be_bytes(*b"_SND")),
            (GALLETAS + 12, 3),
        ] {
            largo(a, v);
        }
        // Dar vueltas en el sitio, y salir de un aviso.
        p.poner16(VUELTA, 0x60FE);
        p.poner16(NADIE, 0x4E73);
        for (i, v) in [0x4238, 0xFA0F, 0x4238, 0xFA11, 0x4E73]
            .into_iter()
            .enumerate()
        {
            p.poner16(NADIE_MFP + i as u32 * 2, v);
        }
        self.cpu.a[7] = 0x8000;
        self.cpu.pc = VUELTA;
        self.cpu.poner_estado(0x2300);
        self.llamar(0, cancion);
        let tope = RELOJ * MAX_ARRANQUE;
        let mut van = 0;
        while self.cpu.pc != VUELTA && van < tope {
            van += self.instruccion();
        }
        self.colgado |= van >= tope;
        self.debe = 0;
    }

    /// Llama a una de las tres entradas del programa.
    fn llamar(&mut self, entrada: u32, con: u32) {
        self.cpu.apilar(&mut self.placa, VUELTA);
        self.cpu.d[0] = con;
        self.cpu.pc = PROGRAMA + entrada;
    }

    /// Una instrucción, o un rato de espera, y lo que pasa mientras. Dice cuánto ha tardado.
    fn instruccion(&mut self) -> u32 {
        let vueltas = match self.cpu.pc {
            GEMDOS | XBIOS => {
                self.sistema();
                100
            }
            VUELTA => POR_PASO,
            _ => self.cpu.paso(&mut self.placa),
        };
        for n in 0..4 {
            if self.placa.mfp.relojes[n].pasar(vueltas) {
                self.placa.mfp.llega(AVISOS[n]);
            }
        }
        self.placa.dma.pasando = self.placa.dma.pasando.saturating_sub(vueltas);
        self.pantalla += vueltas * 50;
        if self.pantalla >= RELOJ {
            self.pantalla -= RELOJ;
            for a in [0x462, 0x466] {
                let v = be32(&self.placa.ram, a).unwrap_or(0).wrapping_add(1);
                self.placa.ram[a..a + 4].copy_from_slice(&v.to_be_bytes());
            }
            self.cpu.aviso(&mut self.placa, 4, 28);
        }
        if let Some(cual) = self.placa.mfp.toca()
            && self.cpu.nivel < 6
        {
            let vector = self.placa.mfp.atender(cual);
            self.cpu.aviso(&mut self.placa, 6, vector);
        }
        vueltas
    }

    /// Las pocas rutinas del sistema que usa una música. Lo que piden está en la pila, detrás de a dónde se vuelve.
    fn sistema(&mut self) {
        let p = &mut self.placa;
        let pila = self.cpu.a[7] as usize + 6;
        let corto = |n: usize| be16(&p.ram, pila + n).unwrap_or(0);
        let largo = |n: usize| be32(&p.ram, pila + n).unwrap_or(0);
        let mut sale = 0;
        let mut otra = NADIE;
        match (self.cpu.pc, corto(0)) {
            (GEMDOS, 0x48) => {
                let n = largo(2).min(MEMORIA as u32);
                if n < MEMORIA as u32 - 0x1_0000 - self.monton {
                    sale = self.monton;
                    self.monton += n.next_multiple_of(4);
                }
            }
            (XBIOS, 38) => {
                // La rutina se ejecuta y al acabar se sale del aviso.
                otra = largo(2);
                self.cpu.apilar(p, NADIE);
            }
            (XBIOS, 13) => {
                let (n, a) = (u32::from(corto(2) & 15), largo(4));
                self.poner_aviso(n, a);
            }
            (XBIOS, 26 | 27) => {
                let (n, si) = (corto(2) & 15, corto(0) == 27);
                let m = &mut p.mfp;
                m.pedidos = m.pedidos & !(1 << n) | u16::from(si) << n;
                m.pasan = m.pasan & !(1 << n) | u16::from(si) << n;
            }
            (XBIOS, 28) => {
                let (v, r) = (corto(2) as u8, corto(4));
                if r & 0x80 != 0 {
                    p.ay.escribir((r & 15) as u8, v);
                }
                sale = p.ay.leer((r & 15) as u8).into();
            }
            (XBIOS, 31) => {
                let (cual, modo, dato) = (corto(2) as usize & 3, corto(4) as u8, corto(6) as u8);
                let a = largo(8);
                p.mfp.relojes[cual].poner_modo(0);
                p.mfp.relojes[cual].poner_dato(dato);
                p.mfp.relojes[cual].poner_modo(modo & 15);
                self.poner_aviso(AVISOS[cual].into(), a);
            }
            _ => {}
        }
        self.cpu.d[0] = sale;
        self.cpu.pc = otra;
    }

    /// Pone quién atiende un aviso del MFP, y lo enciende.
    fn poner_aviso(&mut self, n: u32, a: u32) {
        let donde = (u32::from(self.placa.mfp.base & 0xF0) + n) * 4;
        self.placa.poner16(donde, (a >> 16) as u16);
        self.placa.poner16(donde + 2, a as u16);
        self.placa.mfp.pedidos |= 1 << n;
        self.placa.mfp.pasan |= 1 << n;
    }
}

impl Maquina for Atari {
    fn ritmo(&self) -> u32 {
        RITMO
    }

    fn llenar(&mut self, sale: &mut [[i16; 2]]) {
        for s in sale {
            let (mut suma, mut cuantos) = ([0.0; 2], 0.0);
            // Los pasos del chip de sonido que caben en una muestra.
            self.fase += RELOJ / POR_PASO;
            while self.fase >= RITMO {
                self.fase -= RITMO;
                while self.debe < POR_PASO {
                    if self.toca >= RELOJ && self.cpu.pc == VUELTA {
                        self.toca %= RELOJ;
                        self.llamar(8, 0);
                    }
                    let n = self.instruccion();
                    self.debe += n;
                    self.toca = self.toca.saturating_add(n * self.veces);
                }
                self.debe -= POR_PASO;
                let (v, g) = (self.placa.ay.paso()[0] * 0.45, self.placa.grabacion());
                suma = [0, 1].map(|l| suma[l] + v + g[l] * 0.5);
                cuantos += 1.0;
            }
            for l in 0..2 {
                let v = suma[l] / cuantos;
                self.continua[l] += (v - self.continua[l]) * 0.0007;
                s[l] = ((v - self.continua[l]) * 32_767.0).clamp(-32_768.0, 32_767.0) as i16;
            }
        }
    }

    fn acabada(&self) -> bool {
        self.colgado
    }
}

/// Lo comprimido con ICE!, el compresor del Atari: se lee del final al principio.
fn sin_ice(b: &[u8]) -> Res<Vec<u8>> {
    let (mide, entero) = (be32(b, 4)? as usize, be32(b, 8)? as usize);
    if entero > MAX_PROGRAMA {
        return Err(Falla::Demasiado);
    }
    let mut e = Ice {
        b: trozo(b, 0, mide)?,
        va: mide,
        bits: 0,
    };
    // En el primer byte, detrás del último uno no hay nada.
    e.bits = u32::from(e.byte()?);
    let mut sale = vec![0; entero];
    let mut hasta = entero;
    while hasta > 0 {
        if e.sacar(1)? != 0 {
            let mut n = 1;
            for (bits, tope) in [(1, 1), (2, 3), (2, 3), (3, 7), (8, 255), (15, usize::MAX)] {
                let v = e.sacar(bits)?;
                n += v;
                if v != tope {
                    break;
                }
            }
            for _ in 0..n.min(hasta) {
                hasta -= 1;
                sale[hasta] = e.byte()?;
            }
            if hasta == 0 {
                break;
            }
        }
        let mut cual = 0;
        while cual < 4 && e.sacar(1)? != 0 {
            cual += 1;
        }
        let largo = [0, 1, 2, 4, 8][cual] + e.sacar([0, 0, 1, 2, 10][cual])?;
        let lejos = if largo == 0 {
            if e.sacar(1)? != 0 {
                64 + e.sacar(9)?
            } else {
                e.sacar(6)?
            }
        } else {
            let mut cual = 0;
            while cual < 2 && e.sacar(1)? != 0 {
                cual += 1;
            }
            let d = [32, 0, 288][cual] + e.sacar([8, 5, 12][cual])?;
            if d == 0 { 0 } else { d + largo }
        };
        for _ in 0..(largo + 2).min(hasta) {
            hasta -= 1;
            sale[hasta] = u8_en(&sale, hasta + lejos + 1)?;
        }
    }
    Ok(sale)
}

struct Ice<'a> {
    b: &'a [u8],
    va: usize,
    /// Los bits que quedan, con un uno detrás que dice dónde acaban.
    bits: u32,
}

impl Ice<'_> {
    fn byte(&mut self) -> Res<u8> {
        self.va = self
            .va
            .checked_sub(1)
            .filter(|v| *v >= 12)
            .ok_or(Falla::Danado)?;
        Ok(self.b[self.va])
    }

    fn sacar(&mut self, n: usize) -> Res<usize> {
        let mut v = 0;
        for _ in 0..n {
            let mut bit = self.bits & 0x80;
            self.bits = self.bits << 1 & 0xFF;
            if self.bits == 0 {
                let otro = u32::from(self.byte()?);
                bit = otro & 0x80;
                self.bits = otro << 1 & 0xFF | 1;
            }
            v = v << 1 | usize::from(bit != 0);
        }
        Ok(v)
    }
}
