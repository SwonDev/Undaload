//! Música de Commodore 64: un programa para su procesador y su chip de sonido, el SID. Va con lo justo del ordenador:
//! los relojes que avisan, la línea que pinta la pantalla y unas pocas rutinas propias en el sitio de las suyas.

use mos6510::{Bus, Cpu, Model};
use sidera::{ChipModel, NTSC_CLOCK, PAL_CLOCK, Sid};

use crate::bytes::{be16, be32, le16, nombre, trozo};
use crate::{Cartel, Falla, Maquina, Pista, Res};

const RITMO: u32 = 44_100;
const CABECERA: usize = 0x76;
/// Aquí espera el procesador entre una llamada y otra. Es un hueco entre los chips: nadie pasa por él.
const VUELTA: u16 = 0xDFF0;

struct Ficha {
    /// Necesita el ordenador entero: pone él sus avisos.
    entero: bool,
    carga: u16,
    empieza: u16,
    toca: u16,
    canciones: u16,
    primera: u16,
    ritmos: u32,
    ntsc: bool,
    modelos: [ChipModel; 3],
    /// Dónde están el segundo y el tercer chip.
    otros: [u16; 2],
    programa: usize,
}

fn leer(b: &[u8]) -> Res<Ficha> {
    trozo(b, 0, CABECERA)?;
    let (version, mut programa) = (be16(b, 4)?, usize::from(be16(b, 6)?));
    let mut carga = be16(b, 8)?;
    if carga == 0 {
        carga = le16(b, programa)?;
        programa += 2;
    }
    if programa >= b.len() {
        return Err(Falla::Danado);
    }
    let marcas = if version >= 2 { be16(b, 0x76)? } else { 0 };
    let modelo = |bits: u16, si_no: ChipModel| match bits & 3 {
        1 => ChipModel::Mos6581,
        2 => ChipModel::Mos8580,
        _ => si_no,
    };
    let principal = modelo(marcas >> 4, ChipModel::Mos6581);
    let donde = |i: usize, desde: u16| -> u16 {
        let n = b.get(i).copied().filter(|n| version >= desde && n & 1 == 0);
        match n {
            Some(n @ (0x42..=0x7E | 0xE0..=0xFE)) => 0xD000 | u16::from(n) << 4,
            _ => 0,
        }
    };
    let empieza = be16(b, 10)?;
    let f = Ficha {
        entero: b.starts_with(b"RSID"),
        carga,
        empieza: if empieza == 0 { carga } else { empieza },
        toca: be16(b, 12)?,
        canciones: be16(b, 14)?.clamp(1, 256),
        primera: be16(b, 16)?,
        ritmos: be32(b, 18)?,
        ntsc: marcas >> 2 & 3 == 2,
        modelos: [
            principal,
            modelo(marcas >> 6, principal),
            modelo(marcas >> 8, principal),
        ],
        otros: [donde(0x7A, 3), donde(0x7B, 4)],
        programa,
    };
    // Los que están escritos en BASIC necesitan el BASIC, que no es nuestro.
    if f.entero && marcas & 2 != 0 {
        return Err(Falla::SinChip);
    }
    Ok(f)
}

pub fn cartel(b: &[u8]) -> Res<Cartel> {
    let f = leer(b)?;
    Ok(Cartel {
        formato: "Música de Commodore 64".to_owned(),
        album: nombre(&b[0x16..0x36]),
        autor: nombre(&b[0x36..0x56]),
        derechos: nombre(&b[0x56..0x76]),
        pistas: vec![Pista::default(); usize::from(f.canciones)],
        primera: usize::from(f.primera).saturating_sub(1),
        ..Cartel::default()
    })
}

/// Uno de los dos chips de los que salen los avisos. Solo sus temporizadores.
#[derive(Default)]
struct Cia {
    /// Lo que cuenta cada temporizador, desde dónde y si anda.
    queda: [u16; 2],
    desde: [u16; 2],
    control: [u8; 2],
    avisa: u8,
    pasado: u8,
}

impl Cia {
    fn paso(&mut self) {
        let mut acabo = false;
        for n in 0..2 {
            let c = self.control[n];
            // El segundo puede contar las vueltas del primero en vez de los ciclos.
            let anda = c & 1 != 0 && (n == 0 || c & 0x40 == 0 || acabo);
            if !anda || n == 1 && c & 0x60 == 0x20 {
                continue;
            }
            if self.queda[n] == 0 {
                self.queda[n] = self.desde[n];
                self.pasado |= 1 << n;
                if c & 8 != 0 {
                    self.control[n] &= !1;
                }
                acabo = n == 0;
            } else {
                self.queda[n] -= 1;
            }
        }
    }

    fn llama(&self) -> bool {
        self.pasado & self.avisa & 0x1F != 0
    }

    fn leer(&mut self, r: u8) -> u8 {
        match r {
            4..=7 => self.queda[usize::from(r / 2 - 2)].to_le_bytes()[usize::from(r & 1)],
            13 => {
                let v = self.pasado | if self.llama() { 0x80 } else { 0 };
                self.pasado = 0;
                v
            }
            14 | 15 => self.control[usize::from(r - 14)],
            0 | 1 => 0xFF,
            _ => 0,
        }
    }

    fn poner(&mut self, r: u8, v: u8) {
        match r {
            4..=7 => {
                let n = usize::from(r / 2 - 2);
                let mut suyo = self.desde[n].to_le_bytes();
                suyo[usize::from(r & 1)] = v;
                self.desde[n] = u16::from_le_bytes(suyo);
                if r & 1 == 1 && self.control[n] & 1 == 0 {
                    self.queda[n] = self.desde[n];
                }
            }
            13 if v & 0x80 != 0 => self.avisa |= v & 0x1F,
            13 => self.avisa &= !v,
            14 | 15 => {
                let n = usize::from(r - 14);
                self.control[n] = v & !0x10;
                if v & 0x10 != 0 {
                    self.queda[n] = self.desde[n];
                }
            }
            _ => {}
        }
    }
}

struct Placa {
    ram: Box<[u8; 0x1_0000]>,
    /// Lo que hay a la vista: lo dice el puerto del procesador.
    bancos: u8,
    sids: Vec<(u16, Sid)>,
    cia: [Cia; 2],
    /// La línea que se está pintando y por qué ciclo va.
    linea: u16,
    ciclo: u16,
    por_linea: u16,
    lineas: u16,
    /// En qué línea avisa, si ha pasado y si se le hace caso.
    linea_que_avisa: u16,
    vic_pasado: u8,
    vic_avisa: u8,
    vic: [u8; 64],
}

/// Las rutinas del sistema por las que pasan los avisos, escritas aquí: guardan el estado y saltan a donde diga el
/// programa. El resto de esa memoria son vueltas inmediatas.
const RUTINAS: [(u16, &[u8]); 7] = [
    // Llega un aviso: PHA TXA PHA TYA PHA JMP ($0314)
    (0xFF48, &[0x48, 0x8A, 0x48, 0x98, 0x48, 0x6C, 0x14, 0x03]),
    // Lo que hace el sistema por su cuenta: LDA $DC0D y se vuelve.
    (0xEA31, &[0xAD, 0x0D, 0xDC, 0x4C, 0x81, 0xEA]),
    (0xEA7E, &[0xAD, 0x0D, 0xDC]),
    // PLA TAY PLA TAX PLA RTI
    (0xEA81, &[0x68, 0xA8, 0x68, 0xAA, 0x68, 0x40]),
    // El otro aviso: SEI JMP ($0318), y lo que hay si nadie lo cambia.
    (0xFE43, &[0x78, 0x6C, 0x18, 0x03]),
    (0xFE47, &[0x40]),
    (0xFFFA, &[0x43, 0xFE, 0xE2, 0xFC, 0x48, 0xFF]),
];

impl Placa {
    fn ve_chips(&self) -> bool {
        self.bancos & 4 != 0 && self.bancos & 3 != 0
    }

    fn de_sistema(a: u16) -> u8 {
        RUTINAS
            .iter()
            .find_map(|(desde, r)| r.get(usize::from(a.checked_sub(*desde)?)))
            .copied()
            // Volver.
            .unwrap_or(0x60)
    }

    fn chip(&mut self, a: u16) -> usize {
        // Sin chip propio en esa dirección, contesta el primero.
        let suya = a & 0xFFE0;
        self.sids.iter().position(|s| s.0 == suya).unwrap_or(0)
    }

    fn reloj(&mut self) {
        self.cia[0].paso();
        self.cia[1].paso();
        self.ciclo += 1;
        if self.ciclo == self.por_linea {
            self.ciclo = 0;
            self.linea = (self.linea + 1) % self.lineas;
            if self.linea == self.linea_que_avisa {
                self.vic_pasado |= 1;
            }
        }
    }
}

impl Bus for Placa {
    fn read(&mut self, a: u16) -> u8 {
        let ram = self.ram[usize::from(a)];
        match a {
            VUELTA => 0x4C,
            0xDFF1 => VUELTA as u8,
            0xDFF2 => (VUELTA >> 8) as u8,
            0xA000..0xC000 if self.bancos & 3 == 3 => 0x60,
            0xE000.. if self.bancos & 2 != 0 => Self::de_sistema(a),
            0xD000..0xE000 if self.ve_chips() => match a {
                0xD000..0xD400 => match a & 0x3F {
                    0x11 => self.vic[0x11] & 0x7F | ((self.linea >> 1) as u8 & 0x80),
                    0x12 => self.linea as u8,
                    0x19 => {
                        self.vic_pasado
                            | 0x70
                            | if self.vic_pasado & self.vic_avisa != 0 {
                                0x80
                            } else {
                                0
                            }
                    }
                    0x1A => self.vic_avisa | 0xF0,
                    r => self.vic[usize::from(r)],
                },
                0xD400..0xD800 | 0xDE00.. => {
                    let i = self.chip(a);
                    self.sids[i].1.read_register(a as u8 & 0x1F)
                }
                0xDC00..0xDD00 => self.cia[0].leer(a as u8 & 15),
                0xDD00..0xDE00 => self.cia[1].leer(a as u8 & 15),
                _ => ram,
            },
            _ => ram,
        }
    }

    fn write(&mut self, a: u16, v: u8) {
        if !(0xD000..0xE000).contains(&a) || !self.ve_chips() {
            self.ram[usize::from(a)] = v;
            return;
        }
        match a {
            0xD000..0xD400 => match a & 0x3F {
                r @ (0x11 | 0x12) => {
                    self.vic[usize::from(r)] = v;
                    self.linea_que_avisa =
                        u16::from(self.vic[0x12]) | u16::from(self.vic[0x11] & 0x80) << 1;
                }
                0x19 => self.vic_pasado &= !v,
                0x1A => self.vic_avisa = v & 15,
                r => self.vic[usize::from(r)] = v,
            },
            0xD400..0xD800 | 0xDE00.. => {
                let i = self.chip(a);
                self.sids[i].1.write_register(a as u8 & 0x1F, v);
            }
            0xDC00..0xDD00 => self.cia[0].poner(a as u8 & 15, v),
            0xDD00..0xDE00 => self.cia[1].poner(a as u8 & 15, v),
            _ => self.ram[usize::from(a)] = v,
        }
    }
}

struct C64 {
    cpu: Cpu,
    placa: Placa,
    ficha: Ficha,
    reloj: u32,
    fase: u32,
    /// Cada cuántos ciclos se llama al programa, y cuántos faltan. Los que ponen sus avisos no se llaman.
    llamada: Option<(u32, u32)>,
}

pub fn maquina(b: &[u8], cual: usize) -> Res<Box<dyn Maquina>> {
    let f = leer(b)?;
    if cual >= usize::from(f.canciones) {
        return Err(Falla::NoEs);
    }
    let reloj = if f.ntsc { NTSC_CLOCK } else { PAL_CLOCK };
    let mut ram = Box::new([0; 0x1_0000]);
    let programa = &b[f.programa..];
    let cabe = programa.len().min(0x1_0000 - usize::from(f.carga));
    ram[usize::from(f.carga)..][..cabe].copy_from_slice(&programa[..cabe]);
    for (a, v) in [(0x0314, 0xEA31_u16), (0x0316, 0xFE66), (0x0318, 0xFE47)] {
        // Si el programa cae encima, manda él.
        if !(usize::from(f.carga)..usize::from(f.carga) + cabe).contains(&a) {
            ram[a..a + 2].copy_from_slice(&v.to_le_bytes());
        }
    }
    ram[0x02A6] = u8::from(!f.ntsc);
    let mut sids = Vec::new();
    for (i, donde) in [0xD400, f.otros[0], f.otros[1]].into_iter().enumerate() {
        if donde == 0 {
            continue;
        }
        let mut s = Sid::new(reloj);
        s.set_chip_clock(reloj);
        s.set_model(f.modelos[i]);
        s.write_register(0x18, 15);
        sids.push((donde, s));
    }
    let mut cia = [Cia::default(), Cia::default()];
    // Como lo deja el sistema al arrancar: sesenta avisos por segundo.
    let sesenta = if f.ntsc { 17_045 } else { 16_421 };
    cia[0].desde[0] = sesenta;
    cia[0].queda[0] = sesenta;
    if f.entero {
        cia[0].avisa = 1;
        cia[0].control[0] = 1;
    }
    let (por_linea, lineas) = if f.ntsc { (65, 263) } else { (63, 312) };
    let mut c = C64 {
        cpu: Cpu::new(Model::Mos6510),
        placa: Placa {
            ram,
            bancos: 7,
            sids,
            cia,
            linea: 0,
            ciclo: 0,
            por_linea,
            lineas,
            linea_que_avisa: 0x137,
            vic_pasado: 0,
            vic_avisa: 0,
            vic: [0; 64],
        },
        reloj,
        fase: 0,
        llamada: None,
        ficha: f,
    };
    c.placa.vic[0x11] = 0x1B;
    c.placa.vic[0x12] = 0x37;
    c.cpu.set_port_input(0x17);
    c.cpu.a = cual as u8;
    c.cpu.s = 0xFF;
    c.llamar(c.ficha.empieza);
    if c.ficha.toca != 0 && !c.ficha.entero {
        // Una vez por pantalla o, si lo pide, las del temporizador.
        let por_pantalla = u32::from(por_linea) * u32::from(lineas);
        let del_reloj = c.ficha.ritmos >> cual.min(31) & 1 != 0;
        let cada = if del_reloj { 0 } else { por_pantalla };
        c.llamada = Some((cada, por_pantalla));
    }
    Ok(Box::new(c))
}

impl C64 {
    /// Pone al procesador a hacer una rutina, y que al acabar espere.
    fn llamar(&mut self, a: u16) {
        let bancos = if self.ficha.entero {
            0x37
        } else {
            match a {
                0..0xA000 => 0x37,
                0xA000..0xD000 => 0x36,
                0xD000..0xE000 => 0x34,
                _ => 0x35,
            }
        };
        self.cpu.set_port_registers(0x2F, bancos);
        let [bajo, alto] = VUELTA.wrapping_sub(1).to_le_bytes();
        for v in [alto, bajo] {
            self.placa.ram[0x100 | usize::from(self.cpu.s)] = v;
            self.cpu.s = self.cpu.s.wrapping_sub(1);
        }
        self.cpu.p = if self.ficha.entero { 0x20 } else { 0x24 };
        self.cpu.jump(a);
    }

    fn ciclo(&mut self) -> i32 {
        self.placa.bancos = self.cpu.port_pins() & 7;
        self.cpu.tick(&mut self.placa);
        self.placa.reloj();
        let vic = self.placa.vic_pasado & self.placa.vic_avisa != 0;
        self.cpu.set_irq(vic || self.placa.cia[0].llama());
        self.cpu.set_nmi(self.placa.cia[1].llama());
        if let Some((cada, falta)) = &mut self.llamada {
            *falta = falta.saturating_sub(1);
            let en_espera = (VUELTA..VUELTA + 3).contains(&self.cpu.pc) || self.cpu.jammed();
            if *falta == 0 && en_espera && self.cpu.at_instruction_boundary() {
                *falta = if *cada == 0 {
                    u32::from(self.placa.cia[0].desde[0]).max(1000)
                } else {
                    *cada
                };
                self.cpu.s = 0xFF;
                self.llamar(self.ficha.toca);
            }
        }
        self.placa
            .sids
            .iter_mut()
            .map(|(_, s)| i32::from(s.clock()))
            .sum()
    }
}

impl Maquina for C64 {
    fn ritmo(&self) -> u32 {
        RITMO
    }

    fn llenar(&mut self, sale: &mut [[i16; 2]]) {
        let cuantos = self.placa.sids.len() as i32;
        for s in sale {
            let (mut suma, mut n) = (0, 0);
            while self.fase < self.reloj {
                self.fase += RITMO;
                suma += self.ciclo();
                n += 1;
            }
            self.fase -= self.reloj;
            let v = (suma / (n * cuantos).max(1)).clamp(-32_767, 32_767) as i16;
            *s = [v; 2];
        }
    }
}
