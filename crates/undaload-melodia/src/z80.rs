//! Música de ordenadores con un Z80: la de Spectrum y Amstrad (AY) y la de MSX (KSS).

use iz80::{Cpu, Machine, Reg8, Reg16};
use sn76489::{ChipVariant, Sn76489};

use crate::ay::Ay;
use crate::bytes::{be16, le16, nombre, trozo, u8_en};
use crate::chips::{Paso, Scc};
use crate::fm::Opll;
use crate::{Cartel, Falla, Maquina, Pista, Res};

const RITMO: u32 = 44_100;
const RELOJ_MSX: u32 = 3_579_545;
const RELOJ_SPECTRUM: u32 = 3_546_900;

/// Los punteros de un AY cuentan desde donde están escritos.
fn puntero(b: &[u8], i: usize) -> Res<usize> {
    let d = isize::from(be16(b, i)? as i16);
    if d == 0 {
        return Err(Falla::Danado);
    }
    i.checked_add_signed(d).ok_or(Falla::Danado)
}

pub fn cartel_ay(b: &[u8]) -> Res<Cartel> {
    let texto = |i: usize| {
        puntero(b, i)
            .ok()
            .and_then(|p| b.get(p..))
            .map(nombre)
            .unwrap_or_default()
    };
    let n = usize::from(u8_en(b, 16)?) + 1;
    let canciones = puntero(b, 18)?;
    let mut c = Cartel {
        formato: "Música de Spectrum o Amstrad".to_owned(),
        autor: texto(12),
        derechos: texto(14),
        primera: usize::from(u8_en(b, 17)?),
        ..Cartel::default()
    };
    for i in 0..n {
        let suya = canciones + i * 4;
        let datos = puntero(b, suya + 2)?;
        let en = |i: usize| be16(b, datos + i).map(|v| f64::from(v) / 50.0);
        let (dura, apagarse) = (en(4)?, en(6)?);
        c.pistas.push(Pista {
            titulo: texto(suya),
            segundos: (dura > 0.0).then_some(dura),
            fundido: (dura > 0.0).then_some(apagarse),
        });
    }
    Ok(c)
}

pub fn cartel_kss(b: &[u8]) -> Res<Cartel> {
    let c = trozo(b, 0, 16)?;
    let extra = usize::from(c[14]);
    // Los de antes no dicen cuántas lleva: hay que probarlas.
    let (desde, hasta) = if c.starts_with(b"KSSX") && extra >= 12 {
        (le16(b, 0x18)?, le16(b, 0x1A)?)
    } else {
        (0, 255)
    };
    let n = usize::from(hasta.saturating_sub(desde).min(255)) + 1;
    Ok(Cartel {
        formato: "Música de MSX".to_owned(),
        pistas: vec![Pista::default(); n],
        ..Cartel::default()
    })
}

/// Lo que hay fuera del procesador.
struct Placa {
    ram: Box<[u8; 0x1_0000]>,
    ay: Ay,
    elegido: u8,
    altavoz: bool,
    /// Lo que un Amstrad deja en su puerto antes de decir para qué es.
    dato: u8,
    /// Ha usado los puertos del Amstrad: el chip va a otro ritmo.
    amstrad: bool,
    msx: Option<Msx>,
}

struct Msx {
    /// Los trozos de cartucho que se ponen y se quitan.
    bancos: Vec<u8>,
    primero: usize,
    /// De ocho en ocho kilos, como los de Konami.
    de_ocho: bool,
    a_la_vista: [Option<usize>; 2],
    scc: Scc,
    con_scc: bool,
    fm: Option<Opll>,
    elegido_fm: u8,
    psg: Option<Sn76489>,
}

impl Msx {
    fn banco(&self, n: u8) -> Option<usize> {
        let mide = if self.de_ocho { 0x2000 } else { 0x4000 };
        let i = usize::from(n).checked_sub(self.primero)? * mide;
        (i < self.bancos.len()).then_some(i)
    }
}

impl Machine for Placa {
    fn peek(&mut self, a: u16) -> u8 {
        if let Some(m) = &self.msx
            && (0x8000..0xC000).contains(&a)
        {
            let i = usize::from(a - 0x8000);
            let (cual, dentro) = if m.de_ocho {
                (i / 0x2000, i % 0x2000)
            } else {
                (0, i)
            };
            if let Some(b) = m.a_la_vista[cual] {
                return m.bancos.get(b + dentro).copied().unwrap_or(0xFF);
            }
        }
        self.ram[usize::from(a)]
    }

    fn poke(&mut self, a: u16, v: u8) {
        if let Some(m) = &mut self.msx
            && (0x8000..0xC000).contains(&a)
        {
            if m.con_scc && a & 0xDF00 == 0x9800 {
                m.scc.escribir_msx(a as u8, v, a >= 0xB800);
                return;
            }
            if m.de_ocho {
                match a {
                    0x9000 => m.a_la_vista[0] = m.banco(v),
                    0xB000 => m.a_la_vista[1] = m.banco(v),
                    _ => {}
                }
            }
            // El cartucho no se puede escribir.
            if m.a_la_vista[usize::from(m.de_ocho && a >= 0xA000)].is_some() {
                return;
            }
        }
        self.ram[usize::from(a)] = v;
    }

    fn port_in(&mut self, a: u16) -> u8 {
        match a as u8 {
            0xA2 if self.msx.is_some() => self.ay.leer(self.elegido),
            0xFD if self.msx.is_none() && a & 0xC000 == 0xC000 => self.ay.leer(self.elegido),
            _ => 0xFF,
        }
    }

    fn port_out(&mut self, a: u16, v: u8) {
        if let Some(m) = &mut self.msx {
            match a as u8 {
                0xA0 => self.elegido = v,
                0xA1 => self.ay.escribir(self.elegido, v),
                0xFE => m.a_la_vista[0] = m.banco(v),
                0x7C | 0xF0 => m.elegido_fm = v,
                0x7D | 0xF1 => {
                    if let Some(f) = &mut m.fm {
                        f.escribir(m.elegido_fm, v);
                    }
                }
                0x7E | 0x7F => {
                    if let Some(p) = &mut m.psg {
                        p.write(v);
                    }
                }
                _ => {}
            }
            return;
        }
        match (a >> 8) as u8 {
            0xF4 => {
                self.dato = v;
                self.amstrad = true;
            }
            0xF6 => match v & 0xC0 {
                0xC0 => self.elegido = self.dato,
                0x80 => self.ay.escribir(self.elegido, self.dato),
                _ => {}
            },
            _ if a & 1 == 0 => self.altavoz = v & 0x10 != 0,
            _ if a & 2 == 0 && a & 0xC000 == 0xC000 => self.elegido = v,
            _ if a & 2 == 0 && a & 0x8000 != 0 => self.ay.escribir(self.elegido, v),
            _ => {}
        }
    }
}

struct Z80 {
    cpu: Cpu,
    placa: Placa,
    reloj: u32,
    /// En ciclos: por dónde va, cada cuánto se avisa y cuándo toca.
    van: u64,
    cada: u64,
    aviso: u64,
    /// La rutina que se llama en cada aviso, si no se avisa por interrupción.
    toca: Option<u16>,
    fase: u32,
    paso_ay: Paso,
    paso_fm: Paso,
    /// Lo que lleva cargado el condensador de la salida.
    continua: f32,
}

/// Aquí vuelve la rutina de un MSX, y se queda durmiendo.
const VUELTA: u16 = 0x0004;
const PILA: usize = 0xF37E;

pub fn maquina_ay(b: &[u8], cual: usize) -> Res<Box<dyn Maquina>> {
    let canciones = puntero(b, 18)?;
    let datos = puntero(b, canciones + cual * 4 + 2)?;
    let (alto, bajo) = (u8_en(b, datos + 8)?, u8_en(b, datos + 9)?);
    let puntos = puntero(b, datos + 10)?;
    let (pila, empieza, toca) = (be16(b, puntos)?, be16(b, puntos + 2)?, be16(b, puntos + 4)?);
    let mut ram = Box::new([0; 0x1_0000]);
    ram[..0x100].fill(0xC9);
    ram[0x100..0x4000].fill(0xFF);
    let (mut bloque, mut primero) = (puntero(b, datos + 12)?, None);
    for _ in 0..256 {
        let a = be16(b, bloque)?;
        if a == 0 {
            break;
        }
        let (mide, d) = (usize::from(be16(b, bloque + 2)?), puntero(b, bloque + 4)?);
        primero.get_or_insert(a);
        let suyos = b.get(d..).unwrap_or_default();
        let sitio = &mut ram[usize::from(a)..];
        let n = mide.min(suyos.len()).min(sitio.len());
        sitio[..n].copy_from_slice(&suyos[..n]);
        bloque += 6;
    }
    let empieza = if empieza == 0 {
        primero.ok_or(Falla::Danado)?
    } else {
        empieza
    };
    // DI; CALL empieza; y luego IM; EI; HALT; y, si la hay, CALL toca.
    let [b0, b1] = empieza.to_le_bytes();
    let mut arranque = vec![0xF3, 0xCD, b0, b1, 0xED, 0x5E, 0xFB, 0x76];
    if toca != 0 {
        let [t0, t1] = toca.to_le_bytes();
        arranque[5] = 0x56;
        arranque.extend([0xCD, t0, t1]);
    }
    let vuelve = -(arranque.len() as i8 + 2 - 4);
    arranque.extend([0x18, vuelve as u8]);
    ram[..arranque.len()].copy_from_slice(&arranque);
    ram[0x38..0x3A].copy_from_slice(&[0xFB, 0xC9]);
    let mut cpu = Cpu::new_z80();
    let r = cpu.registers();
    let todos = u16::from_be_bytes([alto, bajo]);
    for par in [
        Reg16::AF,
        Reg16::BC,
        Reg16::DE,
        Reg16::HL,
        Reg16::IX,
        Reg16::IY,
    ] {
        r.set16(par, todos);
    }
    r.set8(Reg8::I, 3);
    r.set16(Reg16::SP, pila);
    r.set_pc(0);
    Ok(Box::new(Z80::nuevo(
        cpu,
        ram,
        RELOJ_SPECTRUM,
        50.0,
        None,
        None,
    )))
}

pub fn maquina_kss(b: &[u8], cual: usize) -> Res<Box<dyn Maquina>> {
    let c = trozo(b, 0, 16)?;
    let (carga, mide, empieza, toca) = (le16(c, 4)?, le16(c, 6)?, le16(c, 8)?, le16(c, 10)?);
    let aparatos = c[15];
    let sega = aparatos & 2 != 0;
    let desde = 16 + usize::from(if c.starts_with(b"KSSX") { c[14] } else { 0 });
    let programa = b.get(desde..).ok_or(Falla::Danado)?;
    let mide = usize::from(mide).min(programa.len());
    let mut ram = Box::new([0xC9; 0x1_0000]);
    // Lo justo del sistema: escribir y leer el chip de sonido.
    ram[0x0040..0x0048].copy_from_slice(&[0xD3, 0xA0, 0xF5, 0x7B, 0xD3, 0xA1, 0xF1, 0xC9]);
    ram[0x0048..0x004D].copy_from_slice(&[0xD3, 0xA0, 0xDB, 0xA2, 0xC9]);
    ram[0x0093..0x0099].copy_from_slice(&[0xC3, 0x40, 0x00, 0xC3, 0x48, 0x00]);
    ram[usize::from(VUELTA)..][..3].copy_from_slice(&[0x76, 0x18, 0xFD]);
    ram[0x4000..].fill(0);
    let sitio = &mut ram[usize::from(carga)..];
    let n = mide.min(sitio.len());
    sitio[..n].copy_from_slice(&programa[..n]);
    let de_ocho = c[13] & 0x80 != 0;
    let bancos = if c[13] & 0x7F == 0 {
        Vec::new()
    } else {
        programa[mide..].to_vec()
    };
    let mut m = Msx {
        con_scc: !sega,
        de_ocho,
        primero: usize::from(c[12]),
        a_la_vista: [None; 2],
        scc: Scc::nuevo(RELOJ_MSX, RITMO),
        fm: (aparatos & 1 != 0).then(Opll::nuevo),
        elegido_fm: 0,
        psg: sega.then(|| Sn76489::new(ChipVariant::SegaVdp)),
        bancos,
    };
    if !m.bancos.is_empty() {
        m.a_la_vista[0] = m.banco(c[12]);
        if de_ocho {
            m.a_la_vista[1] = m.banco(c[12].wrapping_add(1));
        }
    }
    let numero = if c.starts_with(b"KSSX") && c[14] >= 12 {
        le16(b, 0x18)?
    } else {
        0
    };
    let mut cpu = Cpu::new_z80();
    let r = cpu.registers();
    r.set_a(numero.wrapping_add(cual as u16) as u8);
    r.set16(Reg16::SP, PILA as u16);
    r.set_pc(empieza);
    ram[PILA..PILA + 2].copy_from_slice(&VUELTA.to_le_bytes());
    let hz = if aparatos & 0x40 != 0 { 50.0 } else { 60.0 };
    Ok(Box::new(Z80::nuevo(
        cpu,
        ram,
        RELOJ_MSX,
        hz,
        Some(toca),
        Some(m),
    )))
}

impl Z80 {
    fn nuevo(
        cpu: Cpu,
        ram: Box<[u8; 0x1_0000]>,
        reloj: u32,
        hz: f64,
        toca: Option<u16>,
        msx: Option<Msx>,
    ) -> Self {
        let cada = (f64::from(reloj) / hz) as u64;
        Self {
            cpu,
            placa: Placa {
                ram,
                ay: Ay::nuevo(),
                elegido: 0,
                altavoz: false,
                dato: 0,
                amstrad: false,
                msx,
            },
            reloj,
            van: 0,
            cada,
            aviso: cada,
            toca,
            fase: 0,
            // El chip va a la mitad que el procesador y hace un paso cada ocho vueltas.
            paso_ay: Paso::nuevo(f64::from(reloj) / 16.0),
            paso_fm: Paso::nuevo(f64::from(reloj) / 72.0),
            continua: 0.0,
        }
    }

    /// Una instrucción, o el aviso si toca. Dice cuántos ciclos han pasado.
    fn sigue(&mut self) -> u64 {
        let avisa = self.van >= self.aviso;
        let pc = self.cpu.registers().pc();
        if let Some(rutina) = self.toca {
            if (VUELTA..VUELTA + 3).contains(&pc) {
                if !avisa {
                    return 16;
                }
                self.placa.ram[PILA..PILA + 2].copy_from_slice(&VUELTA.to_le_bytes());
                let r = self.cpu.registers();
                r.set16(Reg16::SP, PILA as u16);
                r.set_pc(rutina);
                self.aviso = self.van + self.cada;
            }
        } else if avisa {
            self.cpu.signal_interrupt(true);
            self.aviso += self.cada;
        } else if self.cpu.is_halted() {
            return 16;
        }
        let antes = self.cpu.cycle_count();
        self.cpu.execute_instruction(&mut self.placa);
        // El aviso dura un momento: si el programa no lo atiende, se lo pierde.
        self.cpu.signal_interrupt(false);
        self.cpu.cycle_count().wrapping_sub(antes).clamp(1, 64)
    }
}

impl Maquina for Z80 {
    fn ritmo(&self) -> u32 {
        RITMO
    }

    fn llenar(&mut self, sale: &mut [[i16; 2]]) {
        for s in sale {
            let (mut ciclos, mut alto) = (0, 0);
            while self.fase < self.reloj {
                let n = self.sigue();
                self.van += n;
                self.fase += n as u32 * RITMO;
                ciclos += n;
                alto += if self.placa.altavoz { n } else { 0 };
            }
            self.fase -= self.reloj;
            let p = &mut self.placa;
            if p.amstrad {
                p.amstrad = false;
                self.paso_ay = Paso::nuevo(125_000.0);
            }
            let mut v = self.paso_ay.sacar(&mut || p.ay.paso())[0] * 0.25;
            if ciclos > 0 {
                v += alto as f32 / ciclos as f32 * 0.4;
            }
            if let Some(m) = &mut p.msx {
                v += m.scc.paso() * 0.9;
                if let Some(f) = &mut m.fm {
                    v += self.paso_fm.sacar(&mut || [f.paso() as f32 / 32_768.0; 2])[0] * 1.4;
                }
                if let Some(g) = &mut m.psg {
                    let mut suya = [[0.0; 2]];
                    g.mix_stereo_f32(RITMO, 0.6, &mut suya);
                    v += suya[0][0];
                }
            }
            self.continua += (v - self.continua) * 0.0007;
            let v = ((v - self.continua) * 32_767.0).clamp(-32_767.0, 32_767.0) as i16;
            *s = [v; 2];
        }
    }
}
