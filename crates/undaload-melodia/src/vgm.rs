//! VGM: lo que un juego le fue mandando a los chips de sonido, apuntado muestra a muestra. Mega Drive, Master System,
//! recreativas, MSX, PC Engine, Game Boy, NES y PC con AdLib.

use oplon::Opl2;
use opn2::{ChipVariant, Opn2};
use rp2a03::{Region, Rp2a03};
use sn76489::{ChipVariant as Psg, OutputFilter, OutputPolarity, Sn76489};

use crate::adpcm::{AdpcmA, AdpcmB};
use crate::ay::Ay;
use crate::bytes::{le16, le32, limpio, sin_gzip, trozo, u8_en};
use crate::chips::{Huc, Oki, Paso, Pwm, Ricoh, Scc, SegaPcm};
use crate::fm::{Opll, Opm};
use crate::gameboy::{Apu, PASOS};
use crate::{Cartel, Falla, Maquina, Pista, Res};

/// El tiempo de un VGM se cuenta así.
const RITMO: u32 = 44_100;
const MAX_DENTRO: u64 = 128 << 20;
/// Lo que se apaga una pista que da vueltas.
const FUNDIDO: f64 = 8.0;
/// Órdenes seguidas sin que pase el tiempo: más es un archivo hecho para no acabar.
const SEGUIDAS: u32 = 4_000_000;

/// Los que lleva la cabecera y aquí no suenan, y dónde está su reloj.
const MUDOS: [(usize, &str); 24] = [
    (0x60, "YMF278B"),
    (0x64, "YMF271"),
    (0x68, "YMZ280B"),
    (0x88, "MultiPCM"),
    (0x8C, "uPD7759"),
    (0x90, "OKIM6258"),
    (0xA0, "K054539"),
    (0xA8, "C140"),
    (0xAC, "K053260"),
    (0xB0, "Pokey"),
    (0xB4, "QSound"),
    (0xB8, "SCSP"),
    (0xC0, "WonderSwan"),
    (0xC4, "Virtual Boy"),
    (0xC8, "SAA1099"),
    (0xCC, "ES5503"),
    (0xD0, "ES5506"),
    (0xD8, "X1-010"),
    (0xDC, "C352"),
    (0xE0, "GA20"),
    (0xE4, "Mikey"),
    (0xE8, "K007232"),
    (0xEC, "K005289"),
    (0xF0, "MSM5205"),
];
/// Los que sí.
const SUENAN: [usize; 21] = [
    0x0C, 0x10, 0x2C, 0x30, 0x38, 0x40, 0x44, 0x48, 0x4C, 0x50, 0x54, 0x58, 0x5C, 0x6C, 0x70, 0x74,
    0x80, 0x84, 0x98, 0x9C, 0xA4,
];

struct Ficha {
    b: Vec<u8>,
    datos: usize,
    /// Dónde vuelve, si da vueltas.
    vuelta: Option<usize>,
    muestras: u32,
    por_vuelta: u32,
}

impl Ficha {
    fn leer(b: &[u8]) -> Res<Self> {
        let b = if b.starts_with(b"\x1f\x8b") {
            sin_gzip(b, MAX_DENTRO)?
        } else {
            b.to_vec()
        };
        if !b.starts_with(b"Vgm ") {
            return Err(Falla::NoEs);
        }
        let version = le32(&b, 8)?;
        let datos = match le32(&b, 0x34)? {
            d if version >= 0x150 && d != 0 => 0x34 + d as usize,
            _ => 0x40,
        };
        let vuelta = Some(le32(&b, 0x1C)? as usize)
            .filter(|v| *v != 0)
            .map(|v| v + 0x1C)
            .filter(|v| *v >= datos && *v < b.len());
        Ok(Self {
            datos,
            vuelta,
            muestras: le32(&b, 0x18)?,
            por_vuelta: le32(&b, 0x20)?,
            b,
        })
    }

    /// Un campo de la cabecera, si la cabecera llega hasta él.
    fn campo(&self, i: usize) -> u32 {
        if i + 4 <= self.datos && (i < 0x40 || self.datos > 0x40) {
            le32(&self.b, i).unwrap_or(0)
        } else {
            0
        }
    }

    /// El reloj de un chip y cuántos hay.
    fn reloj(&self, i: usize) -> Option<(u32, usize)> {
        let v = self.campo(i);
        // En los de antes de 2006, el del YM2413 vale también para los otros dos.
        let hz = v & 0x3FFF_FFFF;
        (hz >= 1000).then_some((hz.min(100_000_000), 1 + (v >> 30 & 1) as usize))
    }
}

pub fn cartel(b: &[u8]) -> Res<Cartel> {
    let f = Ficha::leer(b)?;
    let mudos: Vec<&str> = MUDOS
        .iter()
        .filter(|(i, _)| f.reloj(*i).is_some())
        .map(|(_, n)| *n)
        .collect();
    if !SUENAN.iter().any(|i| f.reloj(*i).is_some()) {
        return Err(Falla::SinChip);
    }
    let da_vueltas = f.vuelta.is_some() && f.por_vuelta > 0;
    let muestras = u64::from(f.muestras)
        + if da_vueltas {
            u64::from(f.por_vuelta)
        } else {
            0
        };
    let mut c = Cartel {
        formato: "Música de consola o recreativa".to_owned(),
        pistas: vec![Pista {
            segundos: Some(muestras as f64 / f64::from(RITMO)).filter(|s| *s > 0.0),
            fundido: Some(if da_vueltas { FUNDIDO } else { 0.0 }),
            ..Pista::default()
        }],
        ..Cartel::default()
    };
    if !mudos.is_empty() {
        c.reparos
            .push(format!("no suena lo que lleva para {}", mudos.join(", ")));
    }
    if f.reloj(0x48).is_some() {
        c.reparos
            .push("no suena la percusión que el YM2608 lleva grabada".to_owned());
    }
    let etiquetas = f.campo(0x14) as usize;
    if etiquetas != 0 && trozo(&f.b, 0x14 + etiquetas, 4) == Ok(b"Gd3 ") {
        nombres(&f.b[0x14 + etiquetas..], &mut c);
    }
    Ok(c)
}

/// Once textos en UTF-16 acabados en cero, cada cosa en inglés y en japonés.
fn nombres(b: &[u8], c: &mut Cartel) {
    let letras: Vec<u16> = b
        .get(12..)
        .unwrap_or_default()
        .as_chunks::<2>()
        .0
        .iter()
        .take(8192)
        .map(|p| u16::from_le_bytes(*p))
        .collect();
    let suyos: Vec<String> = letras
        .split(|l| *l == 0)
        .map(|t| limpio(&String::from_utf16_lossy(t)))
        .collect();
    let de = |i: usize| {
        [i, i + 1]
            .iter()
            .filter_map(|i| suyos.get(*i))
            .find(|t| !t.is_empty())
            .cloned()
            .unwrap_or_default()
    };
    c.pistas[0].titulo = de(0);
    c.album = de(2);
    let consola = de(4);
    if !consola.is_empty() {
        c.formato = format!("Música de {consola}");
    }
    c.autor = de(6);
}

/// Uno de los de la familia del YM2203: FM como la de la Mega Drive, un AY y, según cuál, grabaciones.
struct Opn {
    fm: Opn2,
    ay: Ay,
    paso_ay: Paso,
    a: Option<(AdpcmA, Paso)>,
    b: Option<(AdpcmB, Paso)>,
    /// La memoria de sus grabaciones: para unas y para las otras.
    rom: [Vec<u8>; 2],
}

enum Chip {
    Psg(Box<Sn76489>),
    Mega(Box<Opn2>),
    Opn(Box<Opn>),
    Opm(Box<Opm>, Paso),
    Opll(Box<Opll>, Paso),
    Opl(Box<Opl2>),
    Ay(Ay, Paso),
    Gb(Box<Apu>, Paso),
    Nes(Box<Rp2a03>, Vec<u8>),
    Scc(Box<Scc>),
    Huc(Box<Huc>),
    Oki(Oki, Paso, Vec<u8>),
    Sega(Box<SegaPcm>, Paso, Vec<u8>),
    Ricoh(Box<Ricoh>, Paso),
    Pwm(Pwm),
}

/// Un chip, con qué orden se le habla y cuál es de los dos si hay dos.
struct Puesto {
    clase: u8,
    cual: usize,
    fuerza: f32,
    chip: Chip,
}

/// Un trozo de sonido que se va mandando solo a un chip mientras el resto sigue.
#[derive(Clone, Copy, Default)]
struct Chorro {
    clase: u8,
    cual: usize,
    puerto: u8,
    registro: u8,
    banco: u8,
    cada: usize,
    ritmo: f64,
    fase: f64,
    donde: usize,
    quedan: usize,
    empieza: usize,
    mide: usize,
    vuelve: bool,
    suena: bool,
}

/// Lo grabado de una clase, seguido, y dónde empieza y acaba cada trozo.
type Banco = (Vec<u8>, Vec<(usize, usize)>);

struct Vgm {
    f: Ficha,
    va: usize,
    espera: u32,
    chips: Vec<Puesto>,
    /// Las grabaciones sueltas, por clase, y dónde empieza cada trozo.
    bancos: Vec<Banco>,
    en_banco: usize,
    chorros: Vec<Chorro>,
    fuerza: f32,
    acabada: bool,
    lienzo: Vec<[f32; 2]>,
    continua: [f32; 2],
}

pub fn maquina(b: &[u8]) -> Res<Box<dyn Maquina>> {
    let f = Ficha::leer(b)?;
    let mut chips = Vec::new();
    let mut poner = |donde: usize, clase: u8, fuerza: f32, hacer: &dyn Fn(u32) -> Chip| {
        let Some((hz, cuantos)) = f.reloj(donde) else {
            return;
        };
        for cual in 0..cuantos {
            chips.push(Puesto {
                clase,
                cual,
                fuerza,
                chip: hacer(hz),
            });
        }
    };
    let de_ritmo = |hz: u32, entre: f64| Paso::nuevo(f64::from(hz) / entre);
    let mega = f.reloj(0x2C).is_some();
    let ruido = f.campo(0x28) & 0xFFFF;
    poner(0x0C, 0x50, if mega { 0.45 } else { 0.7 }, &|hz| {
        // Lo que retumba el ruido dice de qué marca es.
        let clase = if ruido == 3 || ruido == 6 {
            Psg::TiSn76489
        } else {
            Psg::SegaGameGear
        };
        let mut p = Sn76489::new(clase)
            .with_master_clock(hz)
            .with_output_polarity(OutputPolarity::Unipolar)
            .with_output_filter(OutputFilter::DcBlock);
        p.write_stereo(0xFF);
        Chip::Psg(Box::new(p))
    });
    poner(0x2C, 0x52, 1.5, &|hz| {
        Chip::Mega(Box::new(
            Opn2::new(ChipVariant::Ym3438Asic).with_master_clock(hz),
        ))
    });
    // El YM2203 hace el doble de muestras que los demás con el mismo reloj.
    let opn = |hz: u32, doble: u32, a: bool, b: Option<u32>| {
        let mut fm = Opn2::new(ChipVariant::Ym3438Asic).with_master_clock(hz * doble);
        for c in 0..6 {
            fm.write_register(c / 3, 0xB4 + c % 3, 0xC0);
        }
        Chip::Opn(Box::new(Opn {
            fm,
            ay: Ay::nuevo(),
            paso_ay: de_ritmo(hz, 16.0 * if doble == 2 { 1.0 } else { 2.0 }),
            a: a.then(|| (AdpcmA::nuevo(), de_ritmo(hz, 432.0))),
            b: b.map(|m| (AdpcmB::nuevo(m), de_ritmo(hz, 144.0))),
            rom: Default::default(),
        }))
    };
    poner(0x44, 0x55, 1.2, &|hz| opn(hz, 2, false, None));
    poner(0x48, 0x56, 1.2, &|hz| opn(hz, 1, false, Some(0)));
    poner(0x4C, 0x58, 1.2, &|hz| opn(hz, 1, true, Some(8)));
    poner(0x30, 0x54, 0.8, &|hz| {
        Chip::Opm(Box::new(Opm::nuevo()), de_ritmo(hz, 64.0))
    });
    poner(0x10, 0x51, 1.4, &|hz| {
        Chip::Opll(Box::new(Opll::nuevo()), de_ritmo(hz, 72.0))
    });
    for (donde, clase) in [(0x50, 0x5A), (0x54, 0x5B), (0x58, 0x5C)] {
        poner(donde, clase, 0.9, &|hz| {
            Chip::Opl(Box::new(Opl2::with_chip_clock(hz, RITMO)))
        });
    }
    poner(0x5C, 0x5E, 0.9, &|hz| {
        Chip::Opl(Box::new(Opl2::with_native_rate(hz / 288, RITMO)))
    });
    // Con el bit bajo de sus ajustes, el YM va a la mitad.
    let entre = if f.campo(0x78) & 0x1000 != 0 {
        16.0
    } else {
        8.0
    };
    poner(0x74, 0xA0, 0.3, &|hz| {
        Chip::Ay(Ay::nuevo(), de_ritmo(hz, entre))
    });
    poner(0x80, 0xB3, 0.9, &|_| {
        Chip::Gb(Box::new(Apu::nueva()), Paso::nuevo(f64::from(PASOS)))
    });
    poner(0x84, 0xB4, 0.9, &|hz| {
        let n = Rp2a03::new(Region::Ntsc).with_clock_hz(hz);
        Chip::Nes(
            Box::new(n.with_output_filter(rp2a03::OutputFilter::NesAnalog)),
            vec![0; 0x1_0000],
        )
    });
    poner(0x9C, 0xD2, 0.8, &|hz| {
        Chip::Scc(Box::new(Scc::nuevo(hz, RITMO)))
    });
    poner(0xA4, 0xB9, 1.6, &|hz| {
        Chip::Huc(Box::new(Huc::nuevo(hz, RITMO)))
    });
    let pin = f.campo(0x98) >> 31 != 0;
    poner(0x98, 0xB8, 1.2, &|hz| {
        Chip::Oki(
            Oki::nuevo(),
            de_ritmo(hz, if pin { 132.0 } else { 165.0 }),
            Vec::new(),
        )
    });
    let como = f.campo(0x3C);
    poner(0x38, 0xC0, 1.0, &|hz| {
        Chip::Sega(
            Box::new(SegaPcm::nuevo(como)),
            de_ritmo(hz, 128.0),
            Vec::new(),
        )
    });
    for (donde, clase) in [(0x40, 0xB0), (0x6C, 0xB1)] {
        poner(donde, clase, 1.0, &|hz| {
            Chip::Ricoh(Box::new(Ricoh::nuevo()), de_ritmo(hz, 384.0))
        });
    }
    poner(0x70, 0xB2, 0.4, &|_| Chip::Pwm(Pwm::default()));
    if chips.is_empty() {
        return Err(Falla::SinChip);
    }
    let volumen = (f.campo(0x7C) & 0xFF) as u8 as i8;
    Ok(Box::new(Vgm {
        va: f.datos,
        f,
        espera: 0,
        chips,
        bancos: vec![Default::default(); 0x40],
        en_banco: 0,
        chorros: Vec::new(),
        fuerza: 0.8 * 2_f32.powf(f32::from(volumen.clamp(-32, 32)) / 32.0),
        acabada: false,
        lienzo: Vec::new(),
        continua: [0.0; 2],
    }))
}

impl Puesto {
    fn escribir(&mut self, puerto: u8, r: u8, v: u8) {
        match &mut self.chip {
            Chip::Psg(p) => p.write(v),
            Chip::Mega(m) => m.write_register(puerto & 1, r, v),
            Chip::Opn(o) => o.escribir(puerto & 1, r, v),
            Chip::Opm(o, _) => o.escribir(r, v),
            Chip::Opll(o, _) => o.escribir(r, v),
            Chip::Opl(o) if puerto & 1 == 0 => o.write_reg(r, v),
            Chip::Opl(o) => o.write_reg_high(r, v),
            Chip::Ay(a, _) => a.escribir(r, v),
            Chip::Gb(g, _) => g.escribir(r.wrapping_add(0x10), v),
            Chip::Nes(n, ram) => {
                let a = match r {
                    0..0x20 => 0x4000 + u16::from(r),
                    0x3F => 0x4023,
                    0x20..0x3F => 0x4080 + u16::from(r - 0x20),
                    0x40..0x80 => 0x4040 + u16::from(r - 0x40),
                    _ => return,
                };
                if a < 0x4020 {
                    let mut leer = |a: u16| ram[usize::from(a)];
                    n.write_register_with_dma(a, v, &mut leer);
                } else {
                    n.write_expansion(a, v);
                }
            }
            Chip::Scc(s) => s.escribir(puerto, r, v),
            Chip::Huc(h) => h.escribir(r, v),
            Chip::Oki(o, _, rom) => o.escribir(r, v, rom),
            Chip::Sega(s, ..) => s.escribir(u16::from(r), v),
            Chip::Ricoh(c, _) => c.escribir(r, v),
            Chip::Pwm(_) => {}
        }
    }

    fn sonar(&mut self, sale: &mut [[f32; 2]]) {
        let g = self.fuerza;
        let mut cada = |v: &mut dyn FnMut() -> [f32; 2]| {
            for s in &mut *sale {
                let v = v();
                s[0] += v[0] * g;
                s[1] += v[1] * g;
            }
        };
        match &mut self.chip {
            Chip::Psg(p) => p.mix_stereo_f32(RITMO, g, sale),
            Chip::Mega(m) => m.mix_stereo_f32(RITMO, g, sale),
            Chip::Opn(o) => o.sonar(g, sale),
            Chip::Opm(o, p) => cada(&mut || p.sacar(&mut || o.paso().map(|v| v as f32 / 32_768.0))),
            Chip::Opll(o, p) => cada(&mut || p.sacar(&mut || [o.paso() as f32 / 32_768.0; 2])),
            Chip::Opl(o) => cada(&mut || {
                let (a, b) = o.render_frame();
                [a, b].map(|v| v as f32 / 32_768.0)
            }),
            Chip::Ay(a, p) => cada(&mut || p.sacar(&mut || a.paso())),
            Chip::Gb(a, p) => cada(&mut || {
                p.contar(&mut || a.paso());
                a.sacar()
            }),
            Chip::Nes(n, ram) => {
                let mut leer = |a: u16| ram[usize::from(a)];
                let mut suyas = vec![[0.0; 2]; sale.len()];
                n.render_stereo_f32_with_dma(RITMO, &mut suyas, &mut leer);
                for (s, v) in sale.iter_mut().zip(suyas) {
                    s[0] += v[0] * g;
                    s[1] += v[1] * g;
                }
            }
            Chip::Scc(s) => cada(&mut || [s.paso(); 2]),
            Chip::Huc(h) => cada(&mut || h.paso()),
            Chip::Oki(o, p, rom) => cada(&mut || p.sacar(&mut || [o.paso(rom); 2])),
            Chip::Sega(s, p, rom) => cada(&mut || p.sacar(&mut || s.paso(rom))),
            Chip::Ricoh(c, p) => cada(&mut || p.sacar(&mut || c.paso())),
            Chip::Pwm(p) => cada(&mut || p.paso()),
        }
    }
}

impl Opn {
    fn escribir(&mut self, puerto: u8, r: u8, v: u8) {
        match (puerto, r) {
            (0, 0..0x10) => self.ay.escribir(r, v),
            // En la Neo Geo, la voz de ritmo libre va en el primer puerto y las otras seis en el segundo; en el
            // YM2608, la libre va en el segundo.
            (0, 0x10..0x1C) if self.a.is_some() => {
                if let Some((b, _)) = &mut self.b {
                    b.escribir(r - 0x10, v);
                }
            }
            (1, 0..0x30) if self.a.is_some() => {
                if let Some((a, _)) = &mut self.a {
                    a.escribir(r, v);
                }
            }
            (1, 0..0x11) => {
                if let Some((b, _)) = &mut self.b
                    && let Some((donde, v)) = b.escribir(r, v)
                    && donde < 1 << 18
                {
                    let ram = &mut self.rom[1];
                    if ram.len() < 1 << 18 {
                        ram.resize(1 << 18, 0);
                    }
                    ram[donde as usize] = v;
                }
            }
            // Los relojes: aquí no hacen falta.
            (0, 0x2D..0x30) => {}
            _ => self.fm.write_register(puerto, r, v),
        }
    }

    fn sonar(&mut self, g: f32, sale: &mut [[f32; 2]]) {
        self.fm.mix_stereo_f32(RITMO, g, sale);
        for s in sale {
            let mut suma = self.paso_ay.sacar(&mut || self.ay.paso()).map(|v| v * 0.14);
            if let Some((a, p)) = &mut self.a {
                let v = p.sacar(&mut || a.paso(&self.rom[0]).map(|v| v as f32 / 32_768.0));
                suma = [suma[0] + v[0] * 0.8, suma[1] + v[1] * 0.8];
            }
            if let Some((b, p)) = &mut self.b {
                let v = p.sacar(&mut || b.paso(&self.rom[1]).map(|v| v as f32 / 32_768.0));
                suma = [suma[0] + v[0], suma[1] + v[1]];
            }
            s[0] += suma[0] * g;
            s[1] += suma[1] * g;
        }
    }
}

impl Vgm {
    fn a(&mut self, clase: u8, cual: usize, puerto: u8, r: u8, v: u8) {
        for c in &mut self.chips {
            if c.clase == clase && c.cual == cual {
                c.escribir(puerto, r, v);
            }
        }
    }

    /// Hace lo siguiente que ponga. Falla donde se acaba lo escrito.
    fn orden(&mut self) -> Res<()> {
        let b = &self.f.b;
        let op = u8_en(b, self.va)?;
        let mide = match op {
            0x30..=0x3F | 0x4F | 0x50 | 0x94 => 2,
            0x40..=0x4E | 0x51..=0x5F | 0x61 | 0xA0..=0xBF => 3,
            0x62 | 0x63 | 0x66 | 0x70..=0x8F => 1,
            0xC0..=0xDF => 4,
            0xE0..=0xFF | 0x90 | 0x91 | 0x95 => 5,
            0x92 => 6,
            0x93 => 11,
            0x67 => return self.datos(),
            0x68 => 12,
            _ => return Err(Falla::Danado),
        };
        let mut o = [0; 12];
        o[..mide].copy_from_slice(trozo(b, self.va, mide)?);
        self.va += mide;
        match op {
            0x50 => self.a(0x50, 0, 0, 0, o[1]),
            0x30 => self.a(0x50, 1, 0, 0, o[1]),
            0x4F | 0x3F => {
                let cual = usize::from(op == 0x3F);
                for c in &mut self.chips {
                    if let Chip::Psg(p) = &mut c.chip
                        && c.cual == cual
                    {
                        p.write_stereo(o[1]);
                    }
                }
            }
            0x51..=0x5F | 0xA1..=0xAF => {
                let (op, cual) = if op >= 0xA0 { (op - 0x50, 1) } else { (op, 0) };
                // Los de dos puertos usan dos órdenes seguidas.
                let (clase, puerto) = match op {
                    0x53 | 0x57 | 0x59 | 0x5F => (op - 1, 1),
                    _ => (op, 0),
                };
                self.a(clase, cual, puerto, o[1], o[2]);
            }
            0x61 => self.espera = u32::from(le16(&o, 1)?),
            0x62 => self.espera = 735,
            0x63 => self.espera = 882,
            0x66 => match self.f.vuelta {
                Some(v) if self.f.por_vuelta > 0 => self.va = v,
                _ => self.acabada = true,
            },
            0x70..=0x7F => self.espera = u32::from(op & 15) + 1,
            0x80..=0x8F => {
                let v = self.bancos[0].0.get(self.en_banco).copied().unwrap_or(0x80);
                self.en_banco += 1;
                self.a(0x52, 0, 0, 0x2A, v);
                self.espera = u32::from(op & 15);
            }
            0x90..=0x95 => self.chorro(op, &o),
            0xA0 => self.a(0xA0, usize::from(o[1] >> 7), 0, o[1] & 0x7F, o[2]),
            0xB2 => {
                let v = u16::from(o[1] & 15) << 8 | u16::from(o[2]);
                for c in &mut self.chips {
                    if let Chip::Pwm(p) = &mut c.chip {
                        p.escribir(o[1] >> 4, v);
                    }
                }
            }
            0xB0..=0xBF => self.a(op, usize::from(o[1] >> 7), 0, o[1] & 0x7F, o[2]),
            0xC0 => self.a(0xC0, usize::from(o[2] >> 7), 0, o[1], o[3]),
            0xC1 | 0xC2 => {
                let donde = usize::from(le16(&o, 1)?);
                self.en_ricoh(op - 0x11, &mut |c| c.guardar(donde, o[3]));
            }
            0xD2 => self.a(0xD2, usize::from(o[1] >> 7), o[1] & 0x7F, o[2], o[3]),
            0xE0 => self.en_banco = le32(&o, 1)? as usize,
            0x68 => {
                let de = |i: usize| {
                    usize::from(o[i]) | usize::from(o[i + 1]) << 8 | usize::from(o[i + 2]) << 16
                };
                let (desde, hasta, cuanto) = (de(3), de(6), de(9));
                let suyos = self.bancos.get(usize::from(o[2])).map(|b| {
                    let fin = desde.saturating_add(cuanto).min(b.0.len());
                    b.0.get(desde..fin).unwrap_or_default().to_vec()
                });
                let clase = if o[2] == 1 { 0xB0 } else { 0xB1 };
                self.en_ricoh(clase, &mut |c| {
                    for (i, v) in suyos.iter().flatten().enumerate() {
                        c.guardar(hasta + i, *v);
                    }
                });
            }
            _ => {}
        }
        Ok(())
    }

    fn en_ricoh(&mut self, clase: u8, que: &mut dyn FnMut(&mut Ricoh)) {
        for c in &mut self.chips {
            if let Chip::Ricoh(r, _) = &mut c.chip
                && c.clase == clase
            {
                que(r);
            }
        }
    }

    /// Un bloque de datos: sonido suelto, la memoria de un chip o lo que se le va escribiendo.
    fn datos(&mut self) -> Res<()> {
        let b = &self.f.b;
        let clase = u8_en(b, self.va + 2)?;
        let mide = le32(b, self.va + 3)?;
        let (cual, mide) = ((mide >> 31) as usize, (mide & 0x7FFF_FFFF) as usize);
        let suyos = trozo(b, self.va + 7, mide)?.to_vec();
        self.va += 7 + mide;
        // Al volver a empezar no se guarda otra vez.
        match clase {
            0..0x40 => {
                let banco = &mut self.bancos[usize::from(clase)];
                if banco.0.len() + suyos.len() <= MAX_DENTRO as usize {
                    banco.1.push((banco.0.len(), suyos.len()));
                    banco.0.extend(suyos);
                }
            }
            0x80..0xC0 => {
                let (entero, desde) = (le32(&suyos, 0)? as usize, le32(&suyos, 4)? as usize);
                let suyos = &suyos[8..];
                if desde.saturating_add(suyos.len()) > MAX_DENTRO as usize {
                    return Err(Falla::Demasiado);
                }
                let entero = entero.min(MAX_DENTRO as usize).max(desde + suyos.len());
                for c in self.chips.iter_mut().filter(|c| c.cual == cual) {
                    let rom = match (&mut c.chip, clase) {
                        (Chip::Sega(_, _, rom), 0x80) | (Chip::Oki(_, _, rom), 0x8B) => rom,
                        (Chip::Opn(o), 0x82) if c.clase == 0x58 => &mut o.rom[0],
                        (Chip::Opn(o), 0x81) if c.clase == 0x56 => &mut o.rom[1],
                        (Chip::Opn(o), 0x83) if c.clase == 0x58 => &mut o.rom[1],
                        _ => continue,
                    };
                    if rom.len() < entero {
                        rom.resize(entero, 0);
                    }
                    rom[desde..desde + suyos.len()].copy_from_slice(suyos);
                    // Sin memoria propia para la voz libre, usa la de las otras.
                    if let Chip::Opn(o) = &mut c.chip
                        && clase == 0x82
                        && o.rom[1].is_empty()
                    {
                        o.rom[1] = o.rom[0].clone();
                    }
                }
            }
            0xC0..0xE0 => {
                let desde = usize::from(le16(&suyos, 0)?);
                let suyos = &suyos[2..];
                match clase {
                    0xC0 | 0xC1 => self.en_ricoh(clase - 0x10, &mut |c| {
                        for (i, v) in suyos.iter().enumerate() {
                            c.guardar(desde + i, *v);
                        }
                    }),
                    0xC2 => {
                        for c in self.chips.iter_mut().filter(|c| c.cual == cual) {
                            if let Chip::Nes(_, ram) = &mut c.chip {
                                for (d, v) in ram[desde..].iter_mut().zip(suyos) {
                                    *d = *v;
                                }
                            }
                        }
                    }
                    _ => {}
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn chorro(&mut self, op: u8, o: &[u8; 12]) {
        let n = usize::from(o[1]);
        if self.chorros.len() <= n {
            self.chorros.resize(n + 1, Chorro::default());
        }
        let c = &mut self.chorros[n];
        match op {
            0x90 => {
                c.clase = match o[2] & 0x7F {
                    0 => 0x50,
                    1 => 0x51,
                    2 => 0x52,
                    3 => 0x54,
                    0x11 => 0xB2,
                    0x14 => 0xB4,
                    0x1B => 0xB9,
                    _ => 0,
                };
                c.cual = usize::from(o[2] >> 7);
                (c.puerto, c.registro) = (o[3], o[4]);
            }
            0x91 => (c.banco, c.cada) = (o[2] & 0x3F, usize::from(o[3]).max(1)),
            0x92 => {
                c.ritmo = f64::from(u32::from_le_bytes([o[2], o[3], o[4], o[5]])) / f64::from(RITMO)
            }
            0x93 => {
                let desde = u32::from_le_bytes([o[2], o[3], o[4], o[5]]);
                if desde != u32::MAX {
                    c.empieza = desde as usize;
                }
                let cuanto = u32::from_le_bytes([o[7], o[8], o[9], o[10]]) as usize;
                let hay = self.bancos[usize::from(c.banco)].0.len();
                c.mide = match o[6] & 3 {
                    1 => cuanto,
                    2 => (cuanto as f64 * c.ritmo * f64::from(RITMO) / 1000.0) as usize,
                    _ => hay.saturating_sub(c.empieza) / c.cada.max(1),
                };
                c.vuelve = o[6] & 0x80 != 0;
                (c.donde, c.quedan, c.suena, c.fase) = (c.empieza, c.mide, true, 1.0);
            }
            0x94 => {
                if o[1] == 0xFF {
                    self.chorros.iter_mut().for_each(|c| c.suena = false);
                } else {
                    c.suena = false;
                }
            }
            _ => {
                let i = usize::from(u16::from_le_bytes([o[2], o[3]]));
                if let Some((desde, cuanto)) = self.bancos[usize::from(c.banco)].1.get(i) {
                    (c.empieza, c.mide) = (*desde, cuanto / c.cada.max(1));
                    c.vuelve = o[4] & 1 != 0;
                    (c.donde, c.quedan, c.suena, c.fase) = (c.empieza, c.mide, true, 1.0);
                }
            }
        }
    }

    /// Manda lo que toque de cada chorro en esta muestra.
    fn chorrear(&mut self) {
        for n in 0..self.chorros.len() {
            let c = &mut self.chorros[n];
            if !c.suena {
                continue;
            }
            c.fase += c.ritmo;
            if c.fase < 1.0 {
                continue;
            }
            // De más de una por muestra, solo se oye la última.
            let van = c.fase as usize;
            c.fase -= van as f64;
            c.donde += (van - 1) * c.cada;
            c.quedan = c.quedan.saturating_sub(van - 1);
            if c.quedan == 0 {
                if !c.vuelve || c.mide == 0 {
                    c.suena = false;
                    continue;
                }
                (c.donde, c.quedan) = (c.empieza, c.mide);
            }
            let v = self.bancos[usize::from(c.banco)].0.get(c.donde).copied();
            c.donde += c.cada;
            c.quedan -= 1;
            let c = *c;
            if let Some(v) = v {
                self.a(c.clase, c.cual, c.puerto, c.registro, v);
            }
        }
    }
}

impl Maquina for Vgm {
    fn ritmo(&self) -> u32 {
        RITMO
    }

    fn acabada(&self) -> bool {
        self.acabada
    }

    fn llenar(&mut self, sale: &mut [[i16; 2]]) {
        let mut lienzo = std::mem::take(&mut self.lienzo);
        lienzo.clear();
        lienzo.resize(sale.len(), [0.0; 2]);
        let (mut va, mut seguidas) = (0, 0);
        while va < sale.len() && !self.acabada {
            if self.espera == 0 {
                seguidas += 1;
                self.acabada |= self.orden().is_err() || seguidas > SEGUIDAS;
                continue;
            }
            seguidas = 0;
            let de_uno = self.chorros.iter().any(|c| c.suena);
            let n = if de_uno { 1 } else { self.espera as usize };
            let n = n.min(sale.len() - va);
            if de_uno {
                self.chorrear();
            }
            for c in &mut self.chips {
                c.sonar(&mut lienzo[va..va + n]);
            }
            va += n;
            self.espera -= n as u32;
        }
        for (s, v) in sale.iter_mut().zip(&lienzo) {
            for lado in 0..2 {
                // Los chips que solo suben de cero dejan un nivel fijo, que se quita.
                let v = v[lado] * self.fuerza;
                self.continua[lado] += (v - self.continua[lado]) * 0.0007;
                s[lado] = ((v - self.continua[lado]) * 32_767.0).clamp(-32_767.0, 32_767.0) as i16;
            }
        }
        self.lienzo = lienzo;
    }
}
